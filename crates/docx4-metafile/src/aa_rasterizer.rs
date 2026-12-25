// SPDX-License-Identifier: MIT OR Apache-2.0
//! Antialiased RGBA software rasterizer with analytical/supersampled coverage, `ScanRegion`
//! clip stack, multi-stop gradient & hatch brush evaluation, and widened path stroke rendering.

use crate::gradient_brush::{
    blend_porter_duff, BlendMode, GradientColorSpace, GradientSpread, GradientStop,
    HatchCompositor, LinearGradientEval,
};
use crate::path_stroke::{
    flatten_path_verbs, widen_polyline, widen_stroke_path, StrokeExpandOptions,
};
use crate::region_bool::{RegionOp, ScanRegion};
use crate::text_metrics::{build_text_stroke_paths, layout_text_run, TextAlignH, TextAlignV};
use crate::{
    ArcMode, BrushSpec, ColorRgba, FillRule, LineCapStyle, LineDashStyle, LineJoinStyle,
    MetafileCommand, MetafileError, MetafilePicture, PathVerb, PenSpec, PointF, RectF,
};
use docx4_image::budget::PixelBudget;
use docx4_image::DecodedImage;

/// Supersampling antialiasing quality preset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AaQuality {
    Aliased,
    Msaa4,
    Analytical8,
}

impl AaQuality {
    fn samples_per_axis(self) -> usize {
        match self {
            Self::Aliased => 1,
            Self::Msaa4 => 4,
            Self::Analytical8 => 8,
        }
    }
}

/// Configuration for antialiased metafile software rendering.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AaRenderConfig {
    pub width: u32,
    pub height: u32,
    pub quality: AaQuality,
    pub background: ColorRgba,
    pub flatness_tolerance: f32,
}

impl AaRenderConfig {
    /// Creates a standard 4x MSAA opaque-white render configuration.
    pub fn msaa4(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            quality: AaQuality::Msaa4,
            background: ColorRgba::WHITE,
            flatness_tolerance: 0.35,
        }
    }
}

/// Renders a `MetafilePicture` into an antialiased RGBA8 image enforcing `PixelBudget`.
pub fn render_picture_antialiased(
    pic: &MetafilePicture,
    cfg: AaRenderConfig,
    budget: &PixelBudget,
) -> Result<DecodedImage, MetafileError> {
    let mut rgba = budget.alloc_rgba8(cfg.width, cfg.height)?;
    for px in rgba.as_chunks_mut::<4>().0 {
        px[0] = cfg.background.r;
        px[1] = cfg.background.g;
        px[2] = cfg.background.b;
        px[3] = cfg.background.a;
    }
    let bounds = pic.bounds_twip.normalized();
    let sx = (cfg.width as f32) / bounds.width().max(1.0);
    let sy = (cfg.height as f32) / bounds.height().max(1.0);
    let mut ctx = RasterContext {
        width: cfg.width,
        height: cfg.height,
        rgba: &mut rgba,
        bounds_left: bounds.left,
        bounds_top: bounds.top,
        sx,
        sy,
        samples: cfg.quality.samples_per_axis(),
        flatness: cfg.flatness_tolerance.max(0.05),
        clip: ScanRegion::from_rect_i32(0, 0, cfg.width as i32, cfg.height as i32),
        clip_stack: Vec::new(),
    };
    for cmd in &pic.commands {
        ctx.execute_command(cmd)?;
    }
    Ok(DecodedImage {
        width: cfg.width,
        height: cfg.height,
        rgba,
    })
}

struct RasterContext<'a> {
    width: u32,
    height: u32,
    rgba: &'a mut [u8],
    bounds_left: f32,
    bounds_top: f32,
    sx: f32,
    sy: f32,
    samples: usize,
    flatness: f32,
    clip: ScanRegion,
    clip_stack: Vec<ScanRegion>,
}

impl<'a> RasterContext<'a> {
    fn map_pt(&self, p: PointF) -> PointF {
        PointF {
            x: (p.x - self.bounds_left) * self.sx,
            y: (p.y - self.bounds_top) * self.sy,
        }
    }

    fn map_rect(&self, r: RectF) -> RectF {
        let n = r.normalized();
        let a = self.map_pt(PointF {
            x: n.left,
            y: n.top,
        });
        let b = self.map_pt(PointF {
            x: n.right,
            y: n.bottom,
        });
        RectF {
            left: a.x,
            top: a.y,
            right: b.x,
            bottom: b.y,
        }
        .normalized()
    }

    fn scale_pen(&self, pen: &PenSpec) -> PenSpec {
        let avg_scale = 0.5 * (self.sx + self.sy);
        PenSpec {
            style: pen.style,
            width_twip: (pen.width_twip * avg_scale).max(1.0),
            color: pen.color,
            cap: pen.cap,
            join: pen.join,
        }
    }

    fn map_brush(&self, brush: &BrushSpec) -> BrushSpec {
        match brush {
            BrushSpec::LinearGradient { start, end, c0, c1 } => BrushSpec::LinearGradient {
                start: self.map_pt(*start),
                end: self.map_pt(*end),
                c0: *c0,
                c1: *c1,
            },
            other => other.clone(),
        }
    }

    fn execute_command(&mut self, cmd: &MetafileCommand) -> Result<(), MetafileError> {
        match cmd {
            MetafileCommand::SaveClip => {
                if self.clip_stack.len() < 64 {
                    self.clip_stack.push(self.clip.clone());
                }
            }
            MetafileCommand::RestoreClip => {
                if let Some(prev) = self.clip_stack.pop() {
                    self.clip = prev;
                }
            }
            MetafileCommand::IntersectClip(r) => {
                let rect_rgn = ScanRegion::from_rect_f(self.map_rect(*r));
                self.clip = self.clip.combine(&rect_rgn, RegionOp::Intersect)?;
            }
            MetafileCommand::DrawText {
                origin,
                text,
                font,
                color,
                bg,
            } => {
                self.render_text(*origin, text, font, *color, *bg)?;
            }
            MetafileCommand::DrawBitmap { dest, image } => {
                self.blit_bitmap(self.map_rect(*dest), image)
            }
            other => self.execute_shape_command(other)?,
        }
        Ok(())
    }

    fn execute_shape_command(&mut self, cmd: &MetafileCommand) -> Result<(), MetafileError> {
        match cmd {
            MetafileCommand::DrawRect {
                rect,
                corner_rx,
                corner_ry,
                pen,
                brush,
            } => {
                let poly = build_rect_polygon(
                    self.map_rect(*rect),
                    corner_rx * self.sx,
                    corner_ry * self.sy,
                );
                self.fill_and_stroke_rings(
                    &[poly],
                    true,
                    pen.as_ref(),
                    brush.as_ref(),
                    FillRule::EvenOdd,
                )
            }
            MetafileCommand::DrawEllipse { rect, pen, brush } => {
                let poly = build_ellipse_polygon(self.map_rect(*rect), 48);
                self.fill_and_stroke_rings(
                    &[poly],
                    true,
                    pen.as_ref(),
                    brush.as_ref(),
                    FillRule::EvenOdd,
                )
            }
            MetafileCommand::DrawPolygon {
                points,
                closed,
                pen,
                brush,
                fill_rule,
            } => {
                let mapped: Vec<PointF> = points.iter().map(|&p| self.map_pt(p)).collect();
                self.fill_and_stroke_rings(
                    &[mapped],
                    *closed,
                    pen.as_ref(),
                    brush.as_ref(),
                    *fill_rule,
                )
            }
            MetafileCommand::DrawPolyPolygon {
                rings,
                pen,
                brush,
                fill_rule,
            } => {
                let mapped: Vec<Vec<PointF>> = rings
                    .iter()
                    .map(|r| r.iter().map(|&p| self.map_pt(p)).collect())
                    .collect();
                self.fill_and_stroke_rings(&mapped, true, pen.as_ref(), brush.as_ref(), *fill_rule)
            }
            MetafileCommand::DrawPath {
                verbs,
                pen,
                brush,
                fill_rule,
            } => self.render_path(verbs, pen.as_ref(), brush.as_ref(), *fill_rule),
            MetafileCommand::DrawArcPieChord {
                rect,
                start_deg,
                sweep_deg,
                mode,
                pen,
                brush,
            } => {
                let poly = build_arc_polygon(self.map_rect(*rect), *start_deg, *sweep_deg, *mode);
                self.fill_and_stroke_rings(
                    &[poly],
                    *mode != ArcMode::OpenArc,
                    pen.as_ref(),
                    brush.as_ref(),
                    FillRule::EvenOdd,
                )
            }
            _ => Ok(()),
        }
    }

    fn render_path(
        &mut self,
        verbs: &[PathVerb],
        pen: Option<&PenSpec>,
        brush: Option<&BrushSpec>,
        fill_rule: FillRule,
    ) -> Result<(), MetafileError> {
        let mapped_verbs: Vec<PathVerb> = verbs
            .iter()
            .map(|&v| match v {
                PathVerb::MoveTo(p) => PathVerb::MoveTo(self.map_pt(p)),
                PathVerb::LineTo(p) => PathVerb::LineTo(self.map_pt(p)),
                PathVerb::CubicTo(a, b, c) => {
                    PathVerb::CubicTo(self.map_pt(a), self.map_pt(b), self.map_pt(c))
                }
                PathVerb::Close => PathVerb::Close,
            })
            .collect();
        if let Some(b) = brush {
            if !matches!(b, BrushSpec::Null) {
                let contours = flatten_path_verbs(&mapped_verbs, self.flatness, 100_000)?;
                let rings: Vec<Vec<PointF>> = contours.into_iter().map(|c| c.points).collect();
                let mb = self.map_brush(b);
                self.fill_rings(&rings, &mb, fill_rule);
            }
        }
        if let Some(p) = pen {
            if p.style != LineDashStyle::Null {
                let sp = self.scale_pen(p);
                let opts = StrokeExpandOptions {
                    flatness_tolerance: self.flatness,
                    ..StrokeExpandOptions::default()
                };
                let stroke_polys = widen_stroke_path(&mapped_verbs, &sp, opts)?;
                self.fill_rings(
                    &stroke_polys,
                    &BrushSpec::Solid(sp.color),
                    FillRule::NonZeroWinding,
                );
            }
        }
        Ok(())
    }

    fn fill_and_stroke_rings(
        &mut self,
        rings: &[Vec<PointF>],
        closed: bool,
        pen: Option<&PenSpec>,
        brush: Option<&BrushSpec>,
        fill_rule: FillRule,
    ) -> Result<(), MetafileError> {
        if closed {
            if let Some(b) = brush {
                if !matches!(b, BrushSpec::Null) {
                    let mb = self.map_brush(b);
                    self.fill_rings(rings, &mb, fill_rule);
                }
            }
        }
        if let Some(p) = pen {
            if p.style != LineDashStyle::Null {
                let sp = self.scale_pen(p);
                let opts = StrokeExpandOptions {
                    flatness_tolerance: self.flatness,
                    ..StrokeExpandOptions::default()
                };
                for ring in rings {
                    let polys = widen_polyline(ring, closed, &sp, opts)?;
                    self.fill_rings(
                        &polys,
                        &BrushSpec::Solid(sp.color),
                        FillRule::NonZeroWinding,
                    );
                }
            }
        }
        Ok(())
    }

    fn render_text(
        &mut self,
        origin: PointF,
        text: &str,
        font: &crate::MetafileFontSpec,
        color: ColorRgba,
        bg: Option<ColorRgba>,
    ) -> Result<(), MetafileError> {
        let run = layout_text_run(origin, text, font, TextAlignH::Left, TextAlignV::Top, None);
        if let Some(bg_col) = bg {
            let box_poly: Vec<PointF> = run.world_corners.iter().map(|&p| self.map_pt(p)).collect();
            self.fill_rings(&[box_poly], &BrushSpec::Solid(bg_col), FillRule::EvenOdd);
        }
        let verbs = build_text_stroke_paths(&run, font);
        let stroke_w = (font.size_twip * if font.bold { 0.09 } else { 0.06 }).max(10.0);
        let pen = PenSpec {
            style: LineDashStyle::Solid,
            width_twip: stroke_w,
            color,
            cap: LineCapStyle::Round,
            join: LineJoinStyle::Round,
        };
        self.render_path(&verbs, Some(&pen), None, FillRule::NonZeroWinding)
    }

    fn fill_rings(&mut self, rings: &[Vec<PointF>], brush: &BrushSpec, fill_rule: FillRule) {
        let edges = build_aa_edges(rings);
        if edges.is_empty() {
            return;
        }
        let (min_y, max_y) = aa_y_bounds(&edges, self.height as i32);
        if min_y >= max_y {
            return;
        }
        let w = self.width as usize;
        let n_sub = self.samples;
        let max_cov = (n_sub * n_sub) as f32;
        let mut crossings = Vec::new();
        let mut cov_row = vec![0u16; w];
        for py in min_y..max_y {
            cov_row.fill(0);
            for sy in 0..n_sub {
                let yf = (py as f32) + ((sy as f32) + 0.5) / (n_sub as f32);
                collect_aa_crossings(&edges, yf, &mut crossings);
                accumulate_aa_row(&crossings, w, n_sub, fill_rule, &mut cov_row);
            }
            self.paint_aa_row(py as usize, &cov_row, max_cov, brush);
        }
    }

    fn paint_aa_row(&mut self, py: usize, cov_row: &[u16], max_cov: f32, brush: &BrushSpec) {
        let w = self.width as usize;
        for (px, &cov) in cov_row.iter().enumerate() {
            if cov == 0 || !self.clip.contains_point(px as i32, py as i32) {
                continue;
            }
            let Some(mut src) = sample_brush_pixel(brush, px as f32 + 0.5, py as f32 + 0.5) else {
                continue;
            };
            let cov_frac = (cov as f32) / max_cov;
            src.a = ((src.a as f32) * cov_frac).round().clamp(0.0, 255.0) as u8;
            if src.a == 0 {
                continue;
            }
            let o = (py * w + px) * 4;
            let dst = ColorRgba {
                r: self.rgba[o],
                g: self.rgba[o + 1],
                b: self.rgba[o + 2],
                a: self.rgba[o + 3],
            };
            let out = blend_porter_duff(src, dst, BlendMode::SrcOver);
            self.rgba[o] = out.r;
            self.rgba[o + 1] = out.g;
            self.rgba[o + 2] = out.b;
            self.rgba[o + 3] = out.a;
        }
    }

    fn blit_bitmap(&mut self, dest: RectF, img: &DecodedImage) {
        if img.width == 0 || img.height == 0 {
            return;
        }
        let x0 = dest.left.floor().max(0.0) as i32;
        let y0 = dest.top.floor().max(0.0) as i32;
        let x1 = dest.right.ceil().min(self.width as f32) as i32;
        let y1 = dest.bottom.ceil().min(self.height as f32) as i32;
        let dw = (dest.right - dest.left).max(1.0);
        let dh = (dest.bottom - dest.top).max(1.0);
        let w = self.width as usize;
        for py in y0..y1 {
            let v = (((py as f32) + 0.5 - dest.top) / dh).clamp(0.0, 1.0);
            let sy = ((v * (img.height as f32)).floor() as usize).min((img.height as usize) - 1);
            for px in x0..x1 {
                if !self.clip.contains_point(px, py) {
                    continue;
                }
                let u = (((px as f32) + 0.5 - dest.left) / dw).clamp(0.0, 1.0);
                let sx = ((u * (img.width as f32)).floor() as usize).min((img.width as usize) - 1);
                let so = (sy * (img.width as usize) + sx) * 4;
                let src = ColorRgba {
                    r: img.rgba[so],
                    g: img.rgba[so + 1],
                    b: img.rgba[so + 2],
                    a: img.rgba[so + 3],
                };
                let d_off = ((py as usize) * w + (px as usize)) * 4;
                let dst = ColorRgba {
                    r: self.rgba[d_off],
                    g: self.rgba[d_off + 1],
                    b: self.rgba[d_off + 2],
                    a: self.rgba[d_off + 3],
                };
                let out = blend_porter_duff(src, dst, BlendMode::SrcOver);
                self.rgba[d_off..d_off + 4].copy_from_slice(&[out.r, out.g, out.b, out.a]);
            }
        }
    }
}

fn sample_brush_pixel(brush: &BrushSpec, x: f32, y: f32) -> Option<ColorRgba> {
    match brush {
        BrushSpec::Null => None,
        BrushSpec::Solid(c) => Some(*c),
        BrushSpec::Hatch { kind, fg, bg } => {
            HatchCompositor::from_gdi_kind(*kind, *fg, *bg).sample(x as i32, y as i32)
        }
        BrushSpec::LinearGradient { start, end, c0, c1 } => {
            let eval = LinearGradientEval {
                start: *start,
                end: *end,
                stops: vec![
                    GradientStop {
                        offset: 0.0,
                        color: *c0,
                    },
                    GradientStop {
                        offset: 1.0,
                        color: *c1,
                    },
                ],
                spread: GradientSpread::Pad,
                space: GradientColorSpace::Srgb,
            };
            Some(eval.sample(PointF { x, y }))
        }
    }
}

fn build_rect_polygon(rect: RectF, rx: f32, ry: f32) -> Vec<PointF> {
    let crx = rx.abs().min((rect.right - rect.left) * 0.5);
    let cry = ry.abs().min((rect.bottom - rect.top) * 0.5);
    if crx < 0.5 || cry < 0.5 {
        return vec![
            PointF {
                x: rect.left,
                y: rect.top,
            },
            PointF {
                x: rect.right,
                y: rect.top,
            },
            PointF {
                x: rect.right,
                y: rect.bottom,
            },
            PointF {
                x: rect.left,
                y: rect.bottom,
            },
        ];
    }
    let corners = [
        (
            rect.right - crx,
            rect.top + cry,
            -std::f32::consts::FRAC_PI_2,
            0.0,
        ),
        (
            rect.right - crx,
            rect.bottom - cry,
            0.0,
            std::f32::consts::FRAC_PI_2,
        ),
        (
            rect.left + crx,
            rect.bottom - cry,
            std::f32::consts::FRAC_PI_2,
            std::f32::consts::PI,
        ),
        (
            rect.left + crx,
            rect.top + cry,
            std::f32::consts::PI,
            1.5 * std::f32::consts::PI,
        ),
    ];
    let mut pts = Vec::with_capacity(32);
    for &(cx, cy, a0, a1) in &corners {
        for i in 0..=6 {
            let a = a0 + (a1 - a0) * ((i as f32) / 6.0);
            pts.push(PointF {
                x: cx + crx * a.cos(),
                y: cy + cry * a.sin(),
            });
        }
    }
    pts
}

fn build_ellipse_polygon(rect: RectF, segs: usize) -> Vec<PointF> {
    let cx = 0.5 * (rect.left + rect.right);
    let cy = 0.5 * (rect.top + rect.bottom);
    let rx = 0.5 * (rect.right - rect.left);
    let ry = 0.5 * (rect.bottom - rect.top);
    let mut pts = Vec::with_capacity(segs);
    for i in 0..segs {
        let a = std::f32::consts::TAU * ((i as f32) / (segs as f32));
        pts.push(PointF {
            x: cx + rx * a.cos(),
            y: cy + ry * a.sin(),
        });
    }
    pts
}

fn build_arc_polygon(rect: RectF, start_deg: f32, sweep_deg: f32, mode: ArcMode) -> Vec<PointF> {
    let cx = 0.5 * (rect.left + rect.right);
    let cy = 0.5 * (rect.top + rect.bottom);
    let rx = 0.5 * (rect.right - rect.left);
    let ry = 0.5 * (rect.bottom - rect.top);
    let steps = (sweep_deg.abs() / 6.0).ceil().clamp(4.0, 72.0) as usize;
    let mut pts = Vec::with_capacity(steps + 2);
    if mode == ArcMode::Pie {
        pts.push(PointF { x: cx, y: cy });
    }
    for i in 0..=steps {
        let deg = start_deg + sweep_deg * ((i as f32) / (steps as f32));
        let rad = deg.to_radians();
        pts.push(PointF {
            x: cx + rx * rad.cos(),
            y: cy + ry * rad.sin(),
        });
    }
    pts
}

struct AaEdge {
    y_min: f32,
    y_max: f32,
    x0: f32,
    y0: f32,
    inv_slope: f32,
    dir: i32,
}

fn build_aa_edges(rings: &[Vec<PointF>]) -> Vec<AaEdge> {
    let mut edges = Vec::new();
    for poly in rings {
        if poly.len() < 3 {
            continue;
        }
        for i in 0..poly.len() {
            let a = poly[i];
            let b = poly[(i + 1) % poly.len()];
            if (a.y - b.y).abs() < 1e-6 {
                continue;
            }
            let (p0, p1, dir) = if a.y < b.y { (a, b, 1) } else { (b, a, -1) };
            edges.push(AaEdge {
                y_min: p0.y,
                y_max: p1.y,
                x0: p0.x,
                y0: p0.y,
                inv_slope: (p1.x - p0.x) / (p1.y - p0.y),
                dir,
            });
        }
    }
    edges
}

fn aa_y_bounds(edges: &[AaEdge], height: i32) -> (i32, i32) {
    let mut lo = f32::INFINITY;
    let mut hi = f32::NEG_INFINITY;
    for e in edges {
        lo = lo.min(e.y_min);
        hi = hi.max(e.y_max);
    }
    let y0 = (lo.floor() as i32).clamp(0, height);
    let y1 = (hi.ceil() as i32).clamp(0, height);
    (y0, y1)
}

fn collect_aa_crossings(edges: &[AaEdge], y: f32, out: &mut Vec<(f32, i32)>) {
    out.clear();
    for e in edges {
        if y >= e.y_min && y < e.y_max {
            out.push((e.x0 + (y - e.y0) * e.inv_slope, e.dir));
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
}

fn accumulate_aa_row(
    crossings: &[(f32, i32)],
    width: usize,
    n_sub: usize,
    fill_rule: FillRule,
    cov_row: &mut [u16],
) {
    let mut winding = 0i32;
    let inv_sub = 1.0 / (n_sub as f32);
    for pair in crossings.windows(2) {
        winding += pair[0].1;
        let inside = match fill_rule {
            FillRule::EvenOdd => (winding & 1) != 0,
            FillRule::NonZeroWinding => winding != 0,
        };
        if !inside {
            continue;
        }
        let x0 = pair[0].0.max(0.0);
        let x1 = pair[1].0.min(width as f32);
        if x1 <= x0 {
            continue;
        }
        let px0 = x0.floor() as usize;
        let px1 = (x1.ceil() as usize).min(width);
        for (px, cov) in cov_row.iter_mut().enumerate().take(px1).skip(px0) {
            for sx in 0..n_sub {
                let sample_x = (px as f32) + ((sx as f32) + 0.5) * inv_sub;
                if sample_x >= x0 && sample_x < x1 {
                    *cov = cov.saturating_add(1);
                }
            }
        }
    }
}
