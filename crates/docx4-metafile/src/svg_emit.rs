// SPDX-License-Identifier: MIT OR Apache-2.0
//! High-fidelity SVG 1.1 emitter for `MetafilePicture` with `<defs>` gradient/hatch/clipPath
//! generation, compact path serialization, escapement-rotated `<text>`, and embedded PNG `<image>`.

use crate::{
    ArcMode, BrushSpec, ColorRgba, FillRule, HatchKind, LineCapStyle, LineDashStyle, LineJoinStyle,
    MetafileCommand, MetafileError, MetafilePicture, PathVerb, PenSpec, PointF, RectF,
};
use docx4_image::ico_tga_pnm::encode_png_rgba8;

const MAX_SVG_OUTPUT_BYTES: usize = 32 * 1024 * 1024;
const TWIP_TO_PT: f32 = 1.0 / 20.0;

/// Options controlling SVG coordinate scale and output size safety cap.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SvgEmitOptions {
    pub twip_scale: f32,
    pub max_output_bytes: usize,
    pub embed_bitmaps: bool,
}

impl Default for SvgEmitOptions {
    fn default() -> Self {
        Self {
            twip_scale: TWIP_TO_PT,
            max_output_bytes: MAX_SVG_OUTPUT_BYTES,
            embed_bitmaps: true,
        }
    }
}

/// Emits a complete, valid SVG 1.1 XML string for `pic` with `<defs>` gradients, hatches, and clips.
pub fn emit_picture_to_svg(
    pic: &MetafilePicture,
    opts: SvgEmitOptions,
) -> Result<String, MetafileError> {
    let b = pic.bounds_twip.normalized();
    let s = opts.twip_scale.max(1e-4);
    let mut emitter = SvgEmitter::new(s, opts);
    for cmd in &pic.commands {
        emitter.emit_command(cmd)?;
    }
    emitter.close_all_clips();
    emitter.assemble_document(
        b.left * s,
        b.top * s,
        (b.width() * s).max(1.0),
        (b.height() * s).max(1.0),
    )
}

struct SvgEmitter {
    scale: f32,
    max_bytes: usize,
    embed_bitmaps: bool,
    defs: String,
    body: String,
    next_def_id: usize,
    open_clip_groups: Vec<usize>,
}

impl SvgEmitter {
    fn new(scale: f32, opts: SvgEmitOptions) -> Self {
        Self {
            scale,
            max_bytes: opts.max_output_bytes.min(MAX_SVG_OUTPUT_BYTES),
            embed_bitmaps: opts.embed_bitmaps,
            defs: String::new(),
            body: String::new(),
            next_def_id: 1,
            open_clip_groups: Vec::new(),
        }
    }

    fn close_all_clips(&mut self) {
        while let Some(count) = self.open_clip_groups.pop() {
            for _ in 0..count {
                self.body.push_str("</g>");
            }
        }
    }

    fn assemble_document(
        &self,
        vx: f32,
        vy: f32,
        vw: f32,
        vh: f32,
    ) -> Result<String, MetafileError> {
        let mut doc = String::with_capacity(self.defs.len() + self.body.len() + 256);
        doc.push_str(&format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{:.2} {:.2} {:.2} {:.2}\" width=\"{:.2}\" height=\"{:.2}\">",
            vx, vy, vw, vh, vw, vh
        ));
        if !self.defs.is_empty() {
            doc.push_str("<defs>");
            doc.push_str(&self.defs);
            doc.push_str("</defs>");
        }
        doc.push_str(&self.body);
        doc.push_str("</svg>");
        if doc.len() > self.max_bytes {
            return Err(MetafileError::CommandLimitExceeded {
                count: doc.len(),
                max: self.max_bytes,
            });
        }
        Ok(doc)
    }

    fn alloc_id(&mut self, prefix: &str) -> String {
        let id = format!("{}{}", prefix, self.next_def_id);
        self.next_def_id += 1;
        id
    }

    fn check_size(&self) -> Result<(), MetafileError> {
        let total = self.defs.len() + self.body.len();
        if total > self.max_bytes {
            Err(MetafileError::CommandLimitExceeded {
                count: total,
                max: self.max_bytes,
            })
        } else {
            Ok(())
        }
    }

    fn emit_command(&mut self, cmd: &MetafileCommand) -> Result<(), MetafileError> {
        self.check_size()?;
        match cmd {
            MetafileCommand::SaveClip => self.open_clip_groups.push(0),
            MetafileCommand::RestoreClip => {
                if let Some(count) = self.open_clip_groups.pop() {
                    for _ in 0..count {
                        self.body.push_str("</g>");
                    }
                }
            }
            MetafileCommand::IntersectClip(r) => self.emit_clip_rect(*r),
            MetafileCommand::DrawText {
                origin,
                text,
                font,
                color,
                ..
            } => {
                self.emit_text(*origin, text, font, *color);
            }
            MetafileCommand::DrawBitmap { dest, image } => {
                if self.embed_bitmaps {
                    self.emit_bitmap(*dest, image)?;
                }
            }
            other => self.emit_shape_command(other),
        }
        Ok(())
    }

    fn emit_shape_command(&mut self, cmd: &MetafileCommand) {
        match cmd {
            MetafileCommand::DrawRect {
                rect,
                corner_rx,
                corner_ry,
                pen,
                brush,
            } => {
                self.emit_rect(*rect, *corner_rx, *corner_ry, pen.as_ref(), brush.as_ref());
            }
            MetafileCommand::DrawEllipse { rect, pen, brush } => {
                self.emit_ellipse(*rect, pen.as_ref(), brush.as_ref());
            }
            MetafileCommand::DrawPolygon {
                points,
                closed,
                pen,
                brush,
                fill_rule,
            } => {
                self.emit_polygon(points, *closed, pen.as_ref(), brush.as_ref(), *fill_rule);
            }
            MetafileCommand::DrawPolyPolygon {
                rings,
                pen,
                brush,
                fill_rule,
            } => {
                self.emit_polypolygon(rings, pen.as_ref(), brush.as_ref(), *fill_rule);
            }
            MetafileCommand::DrawPath {
                verbs,
                pen,
                brush,
                fill_rule,
            } => {
                self.emit_path(verbs, pen.as_ref(), brush.as_ref(), *fill_rule);
            }
            MetafileCommand::DrawArcPieChord {
                rect,
                start_deg,
                sweep_deg,
                mode,
                pen,
                brush,
            } => {
                self.emit_arc(
                    *rect,
                    *start_deg,
                    *sweep_deg,
                    *mode,
                    pen.as_ref(),
                    brush.as_ref(),
                );
            }
            _ => {}
        }
    }

    fn emit_clip_rect(&mut self, r: RectF) {
        let n = r.normalized();
        let id = self.alloc_id("cp");
        self.defs.push_str(&format!(
            "<clipPath id=\"{}\"><rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\"/></clipPath>",
            id, n.left * self.scale, n.top * self.scale, n.width() * self.scale, n.height() * self.scale
        ));
        self.body
            .push_str(&format!("<g clip-path=\"url(#{})\">", id));
        if let Some(top) = self.open_clip_groups.last_mut() {
            *top += 1;
        } else {
            self.open_clip_groups.push(1);
        }
    }

    fn emit_rect(
        &mut self,
        r: RectF,
        rx: f32,
        ry: f32,
        pen: Option<&PenSpec>,
        brush: Option<&BrushSpec>,
    ) {
        let n = r.normalized();
        let style = self.format_paint_attrs(pen, brush, None);
        self.body.push_str(&format!(
            "<rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\"",
            n.left * self.scale,
            n.top * self.scale,
            n.width() * self.scale,
            n.height() * self.scale
        ));
        if rx > 0.5 || ry > 0.5 {
            self.body.push_str(&format!(
                " rx=\"{:.2}\" ry=\"{:.2}\"",
                rx * self.scale,
                ry * self.scale
            ));
        }
        self.body.push_str(&style);
        self.body.push_str("/>");
    }

    fn emit_ellipse(&mut self, r: RectF, pen: Option<&PenSpec>, brush: Option<&BrushSpec>) {
        let n = r.normalized();
        let cx = 0.5 * (n.left + n.right) * self.scale;
        let cy = 0.5 * (n.top + n.bottom) * self.scale;
        let rx = 0.5 * n.width() * self.scale;
        let ry = 0.5 * n.height() * self.scale;
        let style = self.format_paint_attrs(pen, brush, None);
        self.body.push_str(&format!(
            "<ellipse cx=\"{:.2}\" cy=\"{:.2}\" rx=\"{:.2}\" ry=\"{:.2}\"{}/>",
            cx, cy, rx, ry, style
        ));
    }

    fn emit_polygon(
        &mut self,
        points: &[PointF],
        closed: bool,
        pen: Option<&PenSpec>,
        brush: Option<&BrushSpec>,
        fill_rule: FillRule,
    ) {
        if points.len() < 2 {
            return;
        }
        let d = serialize_polyline_d(points, closed, self.scale);
        let eff_brush = if closed { brush } else { None };
        let style = self.format_paint_attrs(pen, eff_brush, Some(fill_rule));
        self.body.push_str(&format!("<path d=\"{}\"{}/>", d, style));
    }

    fn emit_polypolygon(
        &mut self,
        rings: &[Vec<PointF>],
        pen: Option<&PenSpec>,
        brush: Option<&BrushSpec>,
        fill_rule: FillRule,
    ) {
        let mut d = String::new();
        for ring in rings {
            if ring.len() >= 2 {
                if !d.is_empty() {
                    d.push(' ');
                }
                d.push_str(&serialize_polyline_d(ring, true, self.scale));
            }
        }
        if d.is_empty() {
            return;
        }
        let style = self.format_paint_attrs(pen, brush, Some(fill_rule));
        self.body.push_str(&format!("<path d=\"{}\"{}/>", d, style));
    }

    fn emit_path(
        &mut self,
        verbs: &[PathVerb],
        pen: Option<&PenSpec>,
        brush: Option<&BrushSpec>,
        fill_rule: FillRule,
    ) {
        if verbs.is_empty() {
            return;
        }
        let d = serialize_verbs_d(verbs, self.scale);
        let style = self.format_paint_attrs(pen, brush, Some(fill_rule));
        self.body.push_str(&format!("<path d=\"{}\"{}/>", d, style));
    }

    fn emit_arc(
        &mut self,
        rect: RectF,
        start_deg: f32,
        sweep_deg: f32,
        mode: ArcMode,
        pen: Option<&PenSpec>,
        brush: Option<&BrushSpec>,
    ) {
        let n = rect.normalized();
        let cx = 0.5 * (n.left + n.right) * self.scale;
        let cy = 0.5 * (n.top + n.bottom) * self.scale;
        let rx = (0.5 * n.width() * self.scale).max(0.1);
        let ry = (0.5 * n.height() * self.scale).max(0.1);
        let a0 = start_deg.to_radians();
        let a1 = (start_deg + sweep_deg).to_radians();
        let (x0, y0) = (cx + rx * a0.cos(), cy + ry * a0.sin());
        let (x1, y1) = (cx + rx * a1.cos(), cy + ry * a1.sin());
        let large = u8::from(sweep_deg.abs() > 180.0);
        let sweep = u8::from(sweep_deg >= 0.0);
        let mut d = if mode == ArcMode::Pie {
            format!("M {:.2} {:.2} L {:.2} {:.2} ", cx, cy, x0, y0)
        } else {
            format!("M {:.2} {:.2} ", x0, y0)
        };
        d.push_str(&format!(
            "A {:.2} {:.2} 0 {} {} {:.2} {:.2}",
            rx, ry, large, sweep, x1, y1
        ));
        if mode != ArcMode::OpenArc {
            d.push_str(" Z");
        }
        let eff_brush = if mode == ArcMode::OpenArc {
            None
        } else {
            brush
        };
        let style = self.format_paint_attrs(pen, eff_brush, None);
        self.body.push_str(&format!("<path d=\"{}\"{}/>", d, style));
    }

    fn emit_text(
        &mut self,
        origin: PointF,
        text: &str,
        font: &crate::MetafileFontSpec,
        color: ColorRgba,
    ) {
        let x = origin.x * self.scale;
        let y = origin.y * self.scale;
        let size = (font.size_twip * self.scale).max(1.0);
        self.body.push_str(&format!(
            "<text x=\"{:.2}\" y=\"{:.2}\" font-family=\"{}\" font-size=\"{:.2}\" fill=\"{}\"",
            x,
            y,
            escape_xml(&font.family),
            size,
            format_hex_rgb(color)
        ));
        if font.bold {
            self.body.push_str(" font-weight=\"bold\"");
        }
        if font.italic {
            self.body.push_str(" font-style=\"italic\"");
        }
        if font.escapement_tenths_deg != 0 {
            let deg = -(font.escapement_tenths_deg as f32) / 10.0;
            self.body.push_str(&format!(
                " transform=\"rotate({:.2} {:.2} {:.2})\"",
                deg, x, y
            ));
        }
        self.body.push('>');
        self.body.push_str(&escape_xml(text));
        self.body.push_str("</text>");
    }

    fn emit_bitmap(
        &mut self,
        dest: RectF,
        img: &docx4_image::DecodedImage,
    ) -> Result<(), MetafileError> {
        let png = encode_png_rgba8(img)?;
        let b64 = encode_base64_std(&png);
        let n = dest.normalized();
        self.body.push_str(&format!(
            "<image x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" href=\"data:image/png;base64,{}\"/>",
            n.left * self.scale, n.top * self.scale, n.width() * self.scale, n.height() * self.scale, b64
        ));
        Ok(())
    }

    fn format_paint_attrs(
        &mut self,
        pen: Option<&PenSpec>,
        brush: Option<&BrushSpec>,
        fill_rule: Option<FillRule>,
    ) -> String {
        let mut s = String::new();
        self.append_fill_attrs(brush, fill_rule, &mut s);
        if let Some(p) = pen {
            append_stroke_attrs(p, self.scale, &mut s);
        }
        s
    }

    fn append_fill_attrs(
        &mut self,
        brush: Option<&BrushSpec>,
        fill_rule: Option<FillRule>,
        s: &mut String,
    ) {
        match brush {
            Some(BrushSpec::Solid(c)) => {
                s.push_str(&format!(" fill=\"{}\"", format_hex_rgb(*c)));
                if c.a < 255 {
                    s.push_str(&format!(" fill-opacity=\"{:.3}\"", (c.a as f32) / 255.0));
                }
            }
            Some(BrushSpec::LinearGradient { start, end, c0, c1 }) => {
                let id = self.register_linear_gradient(*start, *end, *c0, *c1);
                s.push_str(&format!(" fill=\"url(#{})\"", id));
            }
            Some(BrushSpec::Hatch { kind, fg, bg }) => {
                let id = self.register_hatch_pattern(*kind, *fg, *bg);
                s.push_str(&format!(" fill=\"url(#{})\"", id));
            }
            _ => s.push_str(" fill=\"none\""),
        }
        if let Some(rule) = fill_rule {
            s.push_str(match rule {
                FillRule::EvenOdd => " fill-rule=\"evenodd\"",
                FillRule::NonZeroWinding => " fill-rule=\"nonzero\"",
            });
        }
    }

    fn register_linear_gradient(
        &mut self,
        start: PointF,
        end: PointF,
        c0: ColorRgba,
        c1: ColorRgba,
    ) -> String {
        let id = self.alloc_id("lg");
        self.defs.push_str(&format!(
            "<linearGradient id=\"{}\" gradientUnits=\"userSpaceOnUse\" x1=\"{:.2}\" y1=\"{:.2}\" x2=\"{:.2}\" y2=\"{:.2}\"><stop offset=\"0%\" stop-color=\"{}\"/><stop offset=\"100%\" stop-color=\"{}\"/></linearGradient>",
            id, start.x * self.scale, start.y * self.scale, end.x * self.scale, end.y * self.scale,
            format_hex_rgb(c0), format_hex_rgb(c1)
        ));
        id
    }

    fn register_hatch_pattern(
        &mut self,
        kind: HatchKind,
        fg: ColorRgba,
        bg: Option<ColorRgba>,
    ) -> String {
        let id = self.alloc_id("ht");
        self.defs.push_str(&format!(
            "<pattern id=\"{}\" width=\"8\" height=\"8\" patternUnits=\"userSpaceOnUse\">",
            id
        ));
        if let Some(b) = bg {
            self.defs.push_str(&format!(
                "<rect width=\"8\" height=\"8\" fill=\"{}\"/>",
                format_hex_rgb(b)
            ));
        }
        let d = match kind {
            HatchKind::Horizontal => "M 0 4 H 8",
            HatchKind::Vertical => "M 4 0 V 8",
            HatchKind::FDiagonal => "M 0 0 L 8 8",
            HatchKind::BDiagonal => "M 8 0 L 0 8",
            HatchKind::Cross => "M 0 4 H 8 M 4 0 V 8",
            HatchKind::DiagCross => "M 0 0 L 8 8 M 8 0 L 0 8",
        };
        self.defs.push_str(&format!(
            "<path d=\"{}\" stroke=\"{}\" stroke-width=\"1\" fill=\"none\"/></pattern>",
            d,
            format_hex_rgb(fg)
        ));
        id
    }
}

fn append_stroke_attrs(p: &PenSpec, scale: f32, s: &mut String) {
    if p.style == LineDashStyle::Null {
        return;
    }
    let w = (p.width_twip * scale).max(0.25);
    s.push_str(&format!(
        " stroke=\"{}\" stroke-width=\"{:.2}\"",
        format_hex_rgb(p.color),
        w
    ));
    if p.color.a < 255 {
        s.push_str(&format!(
            " stroke-opacity=\"{:.3}\"",
            (p.color.a as f32) / 255.0
        ));
    }
    s.push_str(match p.cap {
        LineCapStyle::Flat => " stroke-linecap=\"butt\"",
        LineCapStyle::Round => " stroke-linecap=\"round\"",
        LineCapStyle::Square => " stroke-linecap=\"square\"",
    });
    s.push_str(match p.join {
        LineJoinStyle::Miter => " stroke-linejoin=\"miter\"",
        LineJoinStyle::Round => " stroke-linejoin=\"round\"",
        LineJoinStyle::Bevel => " stroke-linejoin=\"bevel\"",
    });
    if let Some(dash) = format_dasharray(p.style, w) {
        s.push_str(&format!(" stroke-dasharray=\"{}\"", dash));
    }
}

/// Serializes `PathVerb` commands into an SVG `d` path attribute string scaled by `scale`.
pub fn serialize_verbs_d(verbs: &[PathVerb], scale: f32) -> String {
    let mut out = String::new();
    for (idx, &v) in verbs.iter().enumerate() {
        if idx > 0 {
            out.push(' ');
        }
        match v {
            PathVerb::MoveTo(p) => {
                out.push_str(&format!("M {:.2} {:.2}", p.x * scale, p.y * scale))
            }
            PathVerb::LineTo(p) => {
                out.push_str(&format!("L {:.2} {:.2}", p.x * scale, p.y * scale))
            }
            PathVerb::CubicTo(a, b, c) => out.push_str(&format!(
                "C {:.2} {:.2} {:.2} {:.2} {:.2} {:.2}",
                a.x * scale,
                a.y * scale,
                b.x * scale,
                b.y * scale,
                c.x * scale,
                c.y * scale
            )),
            PathVerb::Close => out.push('Z'),
        }
    }
    out
}

fn serialize_polyline_d(points: &[PointF], closed: bool, scale: f32) -> String {
    let mut out = String::new();
    for (i, &p) in points.iter().enumerate() {
        if i == 0 {
            out.push_str(&format!("M {:.2} {:.2}", p.x * scale, p.y * scale));
        } else {
            out.push_str(&format!(" L {:.2} {:.2}", p.x * scale, p.y * scale));
        }
    }
    if closed {
        out.push_str(" Z");
    }
    out
}

fn format_hex_rgb(c: ColorRgba) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b)
}

fn format_dasharray(style: LineDashStyle, w: f32) -> Option<String> {
    match style {
        LineDashStyle::Solid | LineDashStyle::Null => None,
        LineDashStyle::Dash => Some(format!("{:.2} {:.2}", 3.0 * w, 1.5 * w)),
        LineDashStyle::Dot => Some(format!("{:.2} {:.2}", w, 1.5 * w)),
        LineDashStyle::DashDot => Some(format!(
            "{:.2} {:.2} {:.2} {:.2}",
            3.0 * w,
            1.5 * w,
            w,
            1.5 * w
        )),
        LineDashStyle::DashDotDot => Some(format!(
            "{:.2} {:.2} {:.2} {:.2} {:.2} {:.2}",
            3.0 * w,
            1.5 * w,
            w,
            1.5 * w,
            w,
            1.5 * w
        )),
    }
}

fn escape_xml(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

fn encode_base64_std(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0];
        let b1 = if chunk.len() > 1 { chunk[1] } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] } else { 0 };
        out.push(TABLE[(b0 >> 2) as usize] as char);
        out.push(TABLE[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[(((b1 & 0x0F) << 2) | (b2 >> 6)) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(b2 & 0x3F) as usize] as char
        } else {
            '='
        });
    }
    out
}
