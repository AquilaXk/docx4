// SPDX-License-Identifier: MIT OR Apache-2.0
//! Sutherland-Hodgman polygon clipper, adaptive De Casteljau cubic Bezier flattener,
//! scanline vector RGBA8 rasterizer (`render_metafile_to_rgba`), and PDF 1.7 content-stream emitter.

use crate::{
    ArcMode, BrushSpec, ColorRgba, FillRule, HatchKind, LineDashStyle, MetafileCommand,
    MetafileError, MetafilePicture, PathVerb, PenSpec, PointF, RectF,
};
use docx4_image::budget::PixelBudget;
use docx4_image::DecodedImage;

pub(crate) fn flatten_cubic_bezier(
    p0: PointF,
    p1: PointF,
    p2: PointF,
    p3: PointF,
    out: &mut Vec<PointF>,
) {
    flatten_cubic_rec(p0, p1, p2, p3, 0, out);
}

fn flatten_cubic_rec(
    p0: PointF,
    p1: PointF,
    p2: PointF,
    p3: PointF,
    depth: u8,
    out: &mut Vec<PointF>,
) {
    let dx = p3.x - p0.x;
    let dy = p3.y - p0.y;
    let d1 = ((p1.x - p3.x) * dy - (p1.y - p3.y) * dx).abs();
    let d2 = ((p2.x - p3.x) * dy - (p2.y - p3.y) * dx).abs();
    let len_sq = dx * dx + dy * dy + 1.0;
    if depth >= 6 || ((d1 + d2) * (d1 + d2) <= 0.64 * len_sq) {
        out.push(p3);
        return;
    }
    let m01 = PointF {
        x: (p0.x + p1.x) * 0.5,
        y: (p0.y + p1.y) * 0.5,
    };
    let m12 = PointF {
        x: (p1.x + p2.x) * 0.5,
        y: (p1.y + p2.y) * 0.5,
    };
    let m23 = PointF {
        x: (p2.x + p3.x) * 0.5,
        y: (p2.y + p3.y) * 0.5,
    };
    let m012 = PointF {
        x: (m01.x + m12.x) * 0.5,
        y: (m01.y + m12.y) * 0.5,
    };
    let m123 = PointF {
        x: (m12.x + m23.x) * 0.5,
        y: (m12.y + m23.y) * 0.5,
    };
    let mid = PointF {
        x: (m012.x + m123.x) * 0.5,
        y: (m012.y + m123.y) * 0.5,
    };
    flatten_cubic_rec(p0, m01, m012, mid, depth + 1, out);
    flatten_cubic_rec(mid, m123, m23, p3, depth + 1, out);
}

pub fn clip_polygon_to_rect(poly: &[PointF], clip: RectF) -> Vec<PointF> {
    if poly.is_empty() {
        return Vec::new();
    }
    let c = clip.normalized();
    let step1 = clip_edge(poly, |p| p.x >= c.left, |a, b| intersect_x(a, b, c.left));
    let step2 = clip_edge(
        &step1,
        |p| p.x <= c.right,
        |a, b| intersect_x(a, b, c.right),
    );
    let step3 = clip_edge(&step2, |p| p.y >= c.top, |a, b| intersect_y(a, b, c.top));
    clip_edge(
        &step3,
        |p| p.y <= c.bottom,
        |a, b| intersect_y(a, b, c.bottom),
    )
}

fn intersect_x(a: PointF, b: PointF, x: f32) -> PointF {
    let dx = b.x - a.x;
    let t = if dx.abs() < 1e-6 { 0.0 } else { (x - a.x) / dx };
    PointF {
        x,
        y: a.y + t * (b.y - a.y),
    }
}

fn intersect_y(a: PointF, b: PointF, y: f32) -> PointF {
    let dy = b.y - a.y;
    let t = if dy.abs() < 1e-6 { 0.0 } else { (y - a.y) / dy };
    PointF {
        x: a.x + t * (b.x - a.x),
        y,
    }
}

fn clip_edge<I, S>(pts: &[PointF], inside: I, isect: S) -> Vec<PointF>
where
    I: Fn(PointF) -> bool,
    S: Fn(PointF, PointF) -> PointF,
{
    if pts.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(pts.len() + 2);
    let mut prev = pts[pts.len() - 1];
    let mut prev_in = inside(prev);
    for &cur in pts {
        let cur_in = inside(cur);
        if cur_in {
            if !prev_in {
                out.push(isect(prev, cur));
            }
            out.push(cur);
        } else if prev_in {
            out.push(isect(prev, cur));
        }
        prev = cur;
        prev_in = cur_in;
    }
    out
}

pub fn render_metafile_to_rgba(
    pic: &MetafilePicture,
    width: u32,
    height: u32,
) -> Result<DecodedImage, MetafileError> {
    render_metafile_with_budget(pic, width, height, &PixelBudget::default())
}

pub fn render_metafile_with_budget(
    pic: &MetafilePicture,
    width: u32,
    height: u32,
    budget: &PixelBudget,
) -> Result<DecodedImage, MetafileError> {
    let mut rgba = budget.alloc_rgba8(width, height)?;
    let sx = (width as f32) / pic.bounds_twip.width();
    let sy = (height as f32) / pic.bounds_twip.height();
    let ox = pic.bounds_twip.left;
    let oy = pic.bounds_twip.top;

    let to_px = |p: PointF| PointF {
        x: (p.x - ox) * sx,
        y: (p.y - oy) * sy,
    };
    let to_rc = |r: RectF| {
        RectF {
            left: (r.left - ox) * sx,
            top: (r.top - oy) * sy,
            right: (r.right - ox) * sx,
            bottom: (r.bottom - oy) * sy,
        }
        .normalized()
    };

    let full_clip = RectF {
        left: 0.0,
        top: 0.0,
        right: width as f32,
        bottom: height as f32,
    };
    let mut clip = full_clip;
    let mut clip_stack = Vec::new();

    for cmd in &pic.commands {
        match cmd {
            MetafileCommand::SaveClip => clip_stack.push(clip),
            MetafileCommand::RestoreClip => {
                if let Some(c) = clip_stack.pop() {
                    clip = c;
                }
            }
            MetafileCommand::IntersectClip(r) => {
                let pr = to_rc(*r);
                clip = RectF {
                    left: clip.left.max(pr.left),
                    top: clip.top.max(pr.top),
                    right: clip.right.min(pr.right),
                    bottom: clip.bottom.min(pr.bottom),
                };
            }
            MetafileCommand::DrawRect {
                rect, pen, brush, ..
            } => {
                let pr = to_rc(*rect);
                let ring = vec![
                    PointF {
                        x: pr.left,
                        y: pr.top,
                    },
                    PointF {
                        x: pr.right,
                        y: pr.top,
                    },
                    PointF {
                        x: pr.right,
                        y: pr.bottom,
                    },
                    PointF {
                        x: pr.left,
                        y: pr.bottom,
                    },
                ];
                if let Some(b) = brush {
                    fill_rings_scanline(
                        &mut rgba,
                        width,
                        height,
                        std::slice::from_ref(&ring),
                        b,
                        FillRule::EvenOdd,
                        clip,
                    );
                }
                if let Some(p) = pen {
                    stroke_polyline(&mut rgba, width, height, &ring, true, p, sx, clip);
                }
            }
            MetafileCommand::DrawEllipse { rect, pen, brush } => {
                let pr = to_rc(*rect);
                let ring = sample_ellipse_points(pr, 0.0, 360.0, ArcMode::Chord);
                if let Some(b) = brush {
                    fill_rings_scanline(
                        &mut rgba,
                        width,
                        height,
                        std::slice::from_ref(&ring),
                        b,
                        FillRule::EvenOdd,
                        clip,
                    );
                }
                if let Some(p) = pen {
                    stroke_polyline(&mut rgba, width, height, &ring, true, p, sx, clip);
                }
            }
            MetafileCommand::DrawArcPieChord {
                rect,
                start_deg,
                sweep_deg,
                mode,
                pen,
                brush,
            } => {
                let pr = to_rc(*rect);
                let pts = sample_ellipse_points(pr, *start_deg, *sweep_deg, *mode);
                if let Some(b) = brush {
                    if *mode != ArcMode::OpenArc {
                        fill_rings_scanline(
                            &mut rgba,
                            width,
                            height,
                            std::slice::from_ref(&pts),
                            b,
                            FillRule::EvenOdd,
                            clip,
                        );
                    }
                }
                if let Some(p) = pen {
                    stroke_polyline(
                        &mut rgba,
                        width,
                        height,
                        &pts,
                        *mode != ArcMode::OpenArc,
                        p,
                        sx,
                        clip,
                    );
                }
            }
            MetafileCommand::DrawPolygon {
                points,
                closed,
                pen,
                brush,
                fill_rule,
            } => {
                let pts: Vec<PointF> = points.iter().map(|&p| to_px(p)).collect();
                if *closed {
                    if let Some(b) = brush {
                        fill_rings_scanline(
                            &mut rgba,
                            width,
                            height,
                            std::slice::from_ref(&pts),
                            b,
                            *fill_rule,
                            clip,
                        );
                    }
                }
                if let Some(p) = pen {
                    stroke_polyline(&mut rgba, width, height, &pts, *closed, p, sx, clip);
                }
            }
            MetafileCommand::DrawPolyPolygon {
                rings,
                pen,
                brush,
                fill_rule,
            } => {
                let px_rings: Vec<Vec<PointF>> = rings
                    .iter()
                    .map(|r| r.iter().map(|&p| to_px(p)).collect())
                    .collect();
                if let Some(b) = brush {
                    fill_rings_scanline(&mut rgba, width, height, &px_rings, b, *fill_rule, clip);
                }
                if let Some(p) = pen {
                    for r in &px_rings {
                        stroke_polyline(&mut rgba, width, height, r, true, p, sx, clip);
                    }
                }
            }
            MetafileCommand::DrawPath {
                verbs,
                pen,
                brush,
                fill_rule,
            } => {
                let (rings, closed_flags) = verbs_to_polylines(verbs, &to_px);
                if let Some(b) = brush {
                    fill_rings_scanline(&mut rgba, width, height, &rings, b, *fill_rule, clip);
                }
                if let Some(p) = pen {
                    for (r, &cl) in rings.iter().zip(closed_flags.iter()) {
                        stroke_polyline(&mut rgba, width, height, r, cl, p, sx, clip);
                    }
                }
            }
            MetafileCommand::DrawBitmap { dest, image } => {
                let pr = to_rc(*dest);
                let dw = pr.width().round().max(1.0) as u32;
                let dh = pr.height().round().max(1.0) as u32;
                let scaled = image.resample(dw, dh);
                let x0 = pr.left.round() as i32;
                let y0 = pr.top.round() as i32;
                for sy_i in 0..scaled.height as i32 {
                    let dy = y0 + sy_i;
                    if (dy as f32) < clip.top
                        || (dy as f32) >= clip.bottom
                        || dy < 0
                        || dy >= height as i32
                    {
                        continue;
                    }
                    for sx_i in 0..scaled.width as i32 {
                        let dx = x0 + sx_i;
                        if (dx as f32) < clip.left
                            || (dx as f32) >= clip.right
                            || dx < 0
                            || dx >= width as i32
                        {
                            continue;
                        }
                        let src_off =
                            ((sy_i as usize) * (scaled.width as usize) + (sx_i as usize)) * 4;
                        let c = ColorRgba {
                            r: scaled.rgba[src_off],
                            g: scaled.rgba[src_off + 1],
                            b: scaled.rgba[src_off + 2],
                            a: scaled.rgba[src_off + 3],
                        };
                        blend_px(&mut rgba, width, dx as u32, dy as u32, c);
                    }
                }
            }
            MetafileCommand::DrawText {
                origin,
                text,
                font,
                color,
                ..
            } => {
                let p = to_px(*origin);
                let char_h = (font.size_twip * sy).clamp(4.0, 200.0);
                let char_w = (char_h * 0.55).max(3.0);
                for (ci, ch) in text.chars().enumerate() {
                    if ch.is_whitespace() {
                        continue;
                    }
                    let rx0 = p.x + (ci as f32) * char_w;
                    let ry0 = p.y;
                    let ring = vec![
                        PointF {
                            x: rx0,
                            y: ry0 + char_h * 0.2,
                        },
                        PointF {
                            x: rx0 + char_w * 0.78,
                            y: ry0 + char_h * 0.2,
                        },
                        PointF {
                            x: rx0 + char_w * 0.78,
                            y: ry0 + char_h * 0.85,
                        },
                        PointF {
                            x: rx0,
                            y: ry0 + char_h * 0.85,
                        },
                    ];
                    fill_rings_scanline(
                        &mut rgba,
                        width,
                        height,
                        &[ring],
                        &BrushSpec::Solid(*color),
                        FillRule::EvenOdd,
                        clip,
                    );
                }
            }
        }
    }

    Ok(DecodedImage {
        width,
        height,
        rgba,
    })
}

fn verbs_to_polylines<F: Fn(PointF) -> PointF>(
    verbs: &[PathVerb],
    to_px: &F,
) -> (Vec<Vec<PointF>>, Vec<bool>) {
    let mut rings = Vec::new();
    let mut closed = Vec::new();
    let mut cur = Vec::new();
    for v in verbs {
        match *v {
            PathVerb::MoveTo(p) => {
                if cur.len() >= 2 {
                    rings.push(std::mem::take(&mut cur));
                    closed.push(false);
                } else {
                    cur.clear();
                }
                cur.push(to_px(p));
            }
            PathVerb::LineTo(p) => {
                cur.push(to_px(p));
            }
            PathVerb::CubicTo(p1, p2, p3) => {
                let p0 = cur.last().copied().unwrap_or_else(|| to_px(p1));
                flatten_cubic_bezier(p0, to_px(p1), to_px(p2), to_px(p3), &mut cur);
            }
            PathVerb::Close => {
                if cur.len() >= 2 {
                    rings.push(std::mem::take(&mut cur));
                    closed.push(true);
                } else {
                    cur.clear();
                }
            }
        }
    }
    if cur.len() >= 2 {
        rings.push(cur);
        closed.push(false);
    }
    (rings, closed)
}

fn sample_ellipse_points(r: RectF, start_deg: f32, sweep_deg: f32, mode: ArcMode) -> Vec<PointF> {
    let cx = (r.left + r.right) * 0.5;
    let cy = (r.top + r.bottom) * 0.5;
    let rx = (r.right - r.left).abs() * 0.5;
    let ry = (r.bottom - r.top).abs() * 0.5;
    let steps = 40usize;
    let mut pts = Vec::with_capacity(steps + 3);
    if mode == ArcMode::Pie && sweep_deg.abs() < 359.9 {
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

fn fill_rings_scanline(
    rgba: &mut [u8],
    width: u32,
    height: u32,
    rings: &[Vec<PointF>],
    brush: &BrushSpec,
    rule: FillRule,
    clip: RectF,
) {
    if matches!(brush, BrushSpec::Null) || rings.is_empty() {
        return;
    }
    let y_min = clip.top.floor().max(0.0) as i32;
    let y_max = clip.bottom.ceil().min(height as f32) as i32;
    let x_min_clip = clip.left.floor().max(0.0) as i32;
    let x_max_clip = clip.right.ceil().min(width as f32) as i32;
    if y_min >= y_max || x_min_clip >= x_max_clip {
        return;
    }

    let mut crossings: Vec<(f32, i32)> = Vec::new();
    for y in y_min..y_max {
        let fy = (y as f32) + 0.5;
        crossings.clear();
        for ring in rings {
            if ring.len() < 3 {
                continue;
            }
            for i in 0..ring.len() {
                let p0 = ring[i];
                let p1 = ring[(i + 1) % ring.len()];
                if (p0.y <= fy && p1.y > fy) || (p1.y <= fy && p0.y > fy) {
                    let t = (fy - p0.y) / (p1.y - p0.y);
                    let ix = p0.x + t * (p1.x - p0.x);
                    let dir = if p1.y > p0.y { 1 } else { -1 };
                    crossings.push((ix, dir));
                }
            }
        }
        if crossings.len() < 2 {
            continue;
        }
        crossings.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));

        match rule {
            FillRule::EvenOdd => {
                let mut i = 0;
                while i + 1 < crossings.len() {
                    let sx0 = (crossings[i].0.round() as i32).max(x_min_clip);
                    let sx1 = (crossings[i + 1].0.round() as i32).min(x_max_clip);
                    for x in sx0..sx1 {
                        if let Some(c) = eval_brush(brush, x as u32, y as u32) {
                            blend_px(rgba, width, x as u32, y as u32, c);
                        }
                    }
                    i += 2;
                }
            }
            FillRule::NonZeroWinding => {
                let mut wind = 0i32;
                for k in 0..crossings.len() - 1 {
                    wind += crossings[k].1;
                    if wind != 0 {
                        let sx0 = (crossings[k].0.round() as i32).max(x_min_clip);
                        let sx1 = (crossings[k + 1].0.round() as i32).min(x_max_clip);
                        for x in sx0..sx1 {
                            if let Some(c) = eval_brush(brush, x as u32, y as u32) {
                                blend_px(rgba, width, x as u32, y as u32, c);
                            }
                        }
                    }
                }
            }
        }
    }
}

fn eval_brush(brush: &BrushSpec, x: u32, y: u32) -> Option<ColorRgba> {
    match *brush {
        BrushSpec::Null => None,
        BrushSpec::Solid(c) => Some(c),
        BrushSpec::Hatch { kind, fg, bg } => {
            let hit = match kind {
                HatchKind::Horizontal => y.is_multiple_of(6),
                HatchKind::Vertical => x.is_multiple_of(6),
                HatchKind::FDiagonal => (x + y).is_multiple_of(6),
                HatchKind::BDiagonal => (x + 6000 - (y % 6000)).is_multiple_of(6),
                HatchKind::Cross => x.is_multiple_of(6) || y.is_multiple_of(6),
                HatchKind::DiagCross => {
                    (x + y).is_multiple_of(6) || (x + 6000 - (y % 6000)).is_multiple_of(6)
                }
            };
            if hit {
                Some(fg)
            } else {
                bg
            }
        }
        BrushSpec::LinearGradient { start, end, c0, c1 } => {
            let dx = end.x - start.x;
            let dy = end.y - start.y;
            let denom = dx * dx + dy * dy;
            let t = if denom < 1e-4 {
                0.0
            } else {
                (((x as f32 - start.x) * dx + (y as f32 - start.y) * dy) / denom).clamp(0.0, 1.0)
            };
            Some(ColorRgba {
                r: (c0.r as f32 + t * (c1.r as f32 - c0.r as f32)).round() as u8,
                g: (c0.g as f32 + t * (c1.g as f32 - c0.g as f32)).round() as u8,
                b: (c0.b as f32 + t * (c1.b as f32 - c0.b as f32)).round() as u8,
                a: (c0.a as f32 + t * (c1.a as f32 - c0.a as f32)).round() as u8,
            })
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn stroke_polyline(
    rgba: &mut [u8],
    width: u32,
    height: u32,
    pts: &[PointF],
    closed: bool,
    pen: &PenSpec,
    scale_x: f32,
    clip: RectF,
) {
    if pen.style == LineDashStyle::Null || pts.len() < 2 {
        return;
    }
    let radius = (pen.width_twip * scale_x * 0.5).clamp(0.5, 24.0);
    let r_ceil = radius.ceil() as i32;
    let seg_cnt = if closed { pts.len() } else { pts.len() - 1 };

    for i in 0..seg_cnt {
        let a = pts[i];
        let b = pts[(i + 1) % pts.len()];
        let dist = ((b.x - a.x).hypot(b.y - a.y)).max(1.0);
        let steps = (dist * 1.5).ceil() as usize;
        for s in 0..=steps {
            if pen.style != LineDashStyle::Solid && (s / 4) % 2 == 1 {
                continue;
            }
            let t = (s as f32) / (steps as f32);
            let px = a.x + t * (b.x - a.x);
            let py = a.y + t * (b.y - a.y);
            let cx = px.round() as i32;
            let cy = py.round() as i32;
            for oy in -r_ceil..=r_ceil {
                let yy = cy + oy;
                if yy < 0
                    || yy >= height as i32
                    || (yy as f32) < clip.top
                    || (yy as f32) >= clip.bottom
                {
                    continue;
                }
                for ox in -r_ceil..=r_ceil {
                    let xx = cx + ox;
                    if xx < 0
                        || xx >= width as i32
                        || (xx as f32) < clip.left
                        || (xx as f32) >= clip.right
                    {
                        continue;
                    }
                    if ((ox * ox + oy * oy) as f32) <= radius * radius + 0.5 {
                        blend_px(rgba, width, xx as u32, yy as u32, pen.color);
                    }
                }
            }
        }
    }
}

fn blend_px(rgba: &mut [u8], width: u32, x: u32, y: u32, c: ColorRgba) {
    let off = ((y * width + x) as usize) * 4;
    if c.a == 255 {
        rgba[off] = c.r;
        rgba[off + 1] = c.g;
        rgba[off + 2] = c.b;
        rgba[off + 3] = 255;
    } else if c.a > 0 {
        let sa = c.a as u32;
        let inv = 255 - sa;
        rgba[off] = ((c.r as u32 * sa + rgba[off] as u32 * inv + 127) / 255) as u8;
        rgba[off + 1] = ((c.g as u32 * sa + rgba[off + 1] as u32 * inv + 127) / 255) as u8;
        rgba[off + 2] = ((c.b as u32 * sa + rgba[off + 2] as u32 * inv + 127) / 255) as u8;
        rgba[off + 3] = (sa + (rgba[off + 3] as u32 * inv + 127) / 255).min(255) as u8;
    }
}

pub fn emit_metafile_pdf_operators(
    pic: &MetafilePicture,
    dest_pt: RectF,
    page_height_pt: f32,
) -> String {
    let sx = dest_pt.width() / pic.bounds_twip.width();
    let sy = dest_pt.height() / pic.bounds_twip.height();
    let ox = pic.bounds_twip.left;
    let oy = pic.bounds_twip.top;

    let map_xy = |p: PointF| -> (f32, f32) {
        let x = dest_pt.left + (p.x - ox) * sx;
        let y_top = dest_pt.top + (p.y - oy) * sy;
        (x, page_height_pt - y_top)
    };

    let mut out = String::from("q\n");
    for cmd in &pic.commands {
        match cmd {
            MetafileCommand::SaveClip => out.push_str("q\n"),
            MetafileCommand::RestoreClip => out.push_str("Q\n"),
            MetafileCommand::IntersectClip(r) => {
                let (x0, y0) = map_xy(PointF {
                    x: r.left,
                    y: r.bottom,
                });
                let w = r.width() * sx;
                let h = r.height() * sy;
                out.push_str(&format!("{:.2} {:.2} {:.2} {:.2} re W n\n", x0, y0, w, h));
            }
            MetafileCommand::DrawRect {
                rect, pen, brush, ..
            } => {
                let op = setup_pdf_paint(
                    &mut out,
                    pen.as_ref(),
                    brush.as_ref(),
                    FillRule::EvenOdd,
                    sx,
                );
                if let Some(op_s) = op {
                    let (x0, y0) = map_xy(PointF {
                        x: rect.left,
                        y: rect.bottom,
                    });
                    out.push_str(&format!(
                        "{:.2} {:.2} {:.2} {:.2} re {}\n",
                        x0,
                        y0,
                        rect.width() * sx,
                        rect.height() * sy,
                        op_s
                    ));
                }
            }
            MetafileCommand::DrawPolygon {
                points,
                closed,
                pen,
                brush,
                fill_rule,
            } if !points.is_empty() => {
                let eff_brush = if *closed { brush.as_ref() } else { None };
                let op = setup_pdf_paint(&mut out, pen.as_ref(), eff_brush, *fill_rule, sx);
                if let Some(op_s) = op {
                    let (fx, fy) = map_xy(points[0]);
                    out.push_str(&format!("{:.2} {:.2} m\n", fx, fy));
                    for &pt in &points[1..] {
                        let (px, py) = map_xy(pt);
                        out.push_str(&format!("{:.2} {:.2} l\n", px, py));
                    }
                    if *closed {
                        out.push_str("h\n");
                    }
                    out.push_str(op_s);
                    out.push('\n');
                }
            }
            MetafileCommand::DrawPath {
                verbs,
                pen,
                brush,
                fill_rule,
            } if !verbs.is_empty() => {
                if let Some(op_s) =
                    setup_pdf_paint(&mut out, pen.as_ref(), brush.as_ref(), *fill_rule, sx)
                {
                    for v in verbs {
                        match *v {
                            PathVerb::MoveTo(p) => {
                                let (x, y) = map_xy(p);
                                out.push_str(&format!("{:.2} {:.2} m\n", x, y));
                            }
                            PathVerb::LineTo(p) => {
                                let (x, y) = map_xy(p);
                                out.push_str(&format!("{:.2} {:.2} l\n", x, y));
                            }
                            PathVerb::CubicTo(a, b, c) => {
                                let (ax, ay) = map_xy(a);
                                let (bx, by) = map_xy(b);
                                let (cx, cy) = map_xy(c);
                                out.push_str(&format!(
                                    "{:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c\n",
                                    ax, ay, bx, by, cx, cy
                                ));
                            }
                            PathVerb::Close => out.push_str("h\n"),
                        }
                    }
                    out.push_str(op_s);
                    out.push('\n');
                }
            }
            _ => {}
        }
    }
    out.push_str("Q\n");
    out
}

fn setup_pdf_paint<'a>(
    out: &mut String,
    pen: Option<&PenSpec>,
    brush: Option<&BrushSpec>,
    rule: FillRule,
    sx: f32,
) -> Option<&'a str> {
    let has_stroke = matches!(pen, Some(p) if p.style != LineDashStyle::Null);
    let fill_color = match brush {
        Some(BrushSpec::Solid(c)) => Some(*c),
        Some(BrushSpec::Hatch { fg, .. }) => Some(*fg),
        Some(BrushSpec::LinearGradient { c0, .. }) => Some(*c0),
        _ => None,
    };
    if let Some(p) = pen {
        if has_stroke {
            out.push_str(&format!(
                "{:.3} {:.3} {:.3} RG {:.2} w\n",
                p.color.r as f32 / 255.0,
                p.color.g as f32 / 255.0,
                p.color.b as f32 / 255.0,
                (p.width_twip * sx).max(0.25)
            ));
        }
    }
    if let Some(fc) = fill_color {
        out.push_str(&format!(
            "{:.3} {:.3} {:.3} rg\n",
            fc.r as f32 / 255.0,
            fc.g as f32 / 255.0,
            fc.b as f32 / 255.0
        ));
    }
    match (has_stroke, fill_color.is_some(), rule) {
        (true, true, FillRule::EvenOdd) => Some("B*"),
        (true, true, FillRule::NonZeroWinding) => Some("B"),
        (true, false, _) => Some("S"),
        (false, true, FillRule::EvenOdd) => Some("f*"),
        (false, true, FillRule::NonZeroWinding) => Some("f"),
        (false, false, _) => None,
    }
}
