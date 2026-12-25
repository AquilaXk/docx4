// SPDX-License-Identifier: MIT OR Apache-2.0
//! PDF 1.7 Graphics State (`/ExtGState` alpha, blend modes, overprint, line cap/join/miter) and
//! Type 2 Axial / Type 3 Radial smooth gradient `/Shading` + `/Pattern` dictionary compilers.

use std::fmt::Write as _;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PdfBlendMode {
    Normal,
    Multiply,
    Screen,
    Overlay,
    Darken,
    Lighten,
    ColorDodge,
    ColorBurn,
    HardLight,
    SoftLight,
    Difference,
    Exclusion,
    Hue,
    Saturation,
    Color,
    Luminosity,
}

impl PdfBlendMode {
    pub const ALL: [PdfBlendMode; 16] = [
        Self::Normal,
        Self::Multiply,
        Self::Screen,
        Self::Overlay,
        Self::Darken,
        Self::Lighten,
        Self::ColorDodge,
        Self::ColorBurn,
        Self::HardLight,
        Self::SoftLight,
        Self::Difference,
        Self::Exclusion,
        Self::Hue,
        Self::Saturation,
        Self::Color,
        Self::Luminosity,
    ];

    pub fn pdf_name(self) -> &'static str {
        match self {
            Self::Normal => "/Normal",
            Self::Multiply => "/Multiply",
            Self::Screen => "/Screen",
            Self::Overlay => "/Overlay",
            Self::Darken => "/Darken",
            Self::Lighten => "/Lighten",
            Self::ColorDodge => "/ColorDodge",
            Self::ColorBurn => "/ColorBurn",
            Self::HardLight => "/HardLight",
            Self::SoftLight => "/SoftLight",
            Self::Difference => "/Difference",
            Self::Exclusion => "/Exclusion",
            Self::Hue => "/Hue",
            Self::Saturation => "/Saturation",
            Self::Color => "/Color",
            Self::Luminosity => "/Luminosity",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PdfLineCap {
    Butt,
    Round,
    ProjectingSquare,
}

impl PdfLineCap {
    pub fn code(self) -> u8 {
        match self {
            Self::Butt => 0,
            Self::Round => 1,
            Self::ProjectingSquare => 2,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PdfLineJoin {
    Miter,
    Round,
    Bevel,
}

impl PdfLineJoin {
    pub fn code(self) -> u8 {
        match self {
            Self::Miter => 0,
            Self::Round => 1,
            Self::Bevel => 2,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PdfExtGState {
    pub fill_alpha: f32,
    pub stroke_alpha: f32,
    pub blend_mode: PdfBlendMode,
    pub alpha_is_shape: bool,
    pub text_knockout: Option<bool>,
    pub overprint_fill: Option<bool>,
    pub overprint_stroke: Option<bool>,
    pub overprint_mode: Option<u8>,
    pub line_cap: Option<PdfLineCap>,
    pub line_join: Option<PdfLineJoin>,
    pub miter_limit: Option<f32>,
    pub flatness: Option<f32>,
}

impl Default for PdfExtGState {
    fn default() -> Self {
        Self {
            fill_alpha: 1.0,
            stroke_alpha: 1.0,
            blend_mode: PdfBlendMode::Normal,
            alpha_is_shape: false,
            text_knockout: None,
            overprint_fill: None,
            overprint_stroke: None,
            overprint_mode: None,
            line_cap: None,
            line_join: None,
            miter_limit: None,
            flatness: None,
        }
    }
}

impl PdfExtGState {
    pub fn with_alpha(fill_alpha: f32, stroke_alpha: f32) -> Self {
        Self {
            fill_alpha: fill_alpha.clamp(0.0, 1.0),
            stroke_alpha: stroke_alpha.clamp(0.0, 1.0),
            ..Self::default()
        }
    }

    pub fn to_pdf_dict_bytes(&self) -> Vec<u8> {
        let mut s = String::from("<< /Type /ExtGState");
        let _ = write!(
            s,
            " /ca {:.4} /CA {:.4} /BM {} /AIS {}",
            self.fill_alpha.clamp(0.0, 1.0),
            self.stroke_alpha.clamp(0.0, 1.0),
            self.blend_mode.pdf_name(),
            if self.alpha_is_shape { "true" } else { "false" }
        );
        if let Some(tk) = self.text_knockout {
            let _ = write!(s, " /TK {}", if tk { "true" } else { "false" });
        }
        if let Some(op) = self.overprint_fill {
            let _ = write!(s, " /op {}", if op { "true" } else { "false" });
        }
        if let Some(op_s) = self.overprint_stroke {
            let _ = write!(s, " /OP {}", if op_s { "true" } else { "false" });
        }
        if let Some(opm) = self.overprint_mode {
            let _ = write!(s, " /OPM {}", opm.min(1));
        }
        if let Some(lc) = self.line_cap {
            let _ = write!(s, " /LC {}", lc.code());
        }
        if let Some(lj) = self.line_join {
            let _ = write!(s, " /LJ {}", lj.code());
        }
        if let Some(ml) = self.miter_limit {
            let _ = write!(s, " /ML {:.3}", ml.max(1.0));
        }
        if let Some(fl) = self.flatness {
            let _ = write!(s, " /FL {:.2}", fl.clamp(0.2, 100.0));
        }
        s.push_str(" >>");
        s.into_bytes()
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GradientStopRgb {
    pub offset: f32,
    pub rgb: [f32; 3],
}

#[derive(Debug, Clone, PartialEq)]
pub enum PdfGradientSpec {
    LinearAxial {
        x0_pt: f64,
        y0_pt: f64,
        x1_pt: f64,
        y1_pt: f64,
        stops: Vec<GradientStopRgb>,
        extend_start: bool,
        extend_end: bool,
    },
    RadialConcentric {
        x0_pt: f64,
        y0_pt: f64,
        r0_pt: f64,
        x1_pt: f64,
        y1_pt: f64,
        r1_pt: f64,
        stops: Vec<GradientStopRgb>,
        extend_start: bool,
        extend_end: bool,
    },
}

pub fn compile_interpolation_function(
    stops: &[GradientStopRgb],
) -> Result<Vec<u8>, crate::PdfError> {
    compile_interpolation_function_inner(stops).map_err(crate::PdfError::from)
}

fn compile_interpolation_function_inner(stops: &[GradientStopRgb]) -> Result<Vec<u8>, String> {
    if stops.len() < 2 {
        return Err(String::from("gradient requires at least 2 color stops"));
    }
    let mut sorted = stops.to_vec();
    sorted.sort_by(|a, b| {
        a.offset
            .partial_cmp(&b.offset)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    if sorted.len() == 2 {
        let c0 = sorted[0].rgb;
        let c1 = sorted[1].rgb;
        return Ok(format!(
            "<< /FunctionType 2 /Domain [0.0 1.0] /C0 [{:.4} {:.4} {:.4}] /C1 [{:.4} {:.4} {:.4}] /N 1.0 >>",
            c0[0].clamp(0.0, 1.0),
            c0[1].clamp(0.0, 1.0),
            c0[2].clamp(0.0, 1.0),
            c1[0].clamp(0.0, 1.0),
            c1[1].clamp(0.0, 1.0),
            c1[2].clamp(0.0, 1.0)
        )
        .into_bytes());
    }

    let seg_count = sorted.len() - 1;
    let mut funcs = String::from("[");
    let mut bounds = String::from("[");
    let mut encode = String::from("[");

    for i in 0..seg_count {
        if i > 0 {
            funcs.push(' ');
            encode.push(' ');
        }
        let c0 = sorted[i].rgb;
        let c1 = sorted[i + 1].rgb;
        let _ = write!(
            funcs,
            "<< /FunctionType 2 /Domain [0.0 1.0] /C0 [{:.4} {:.4} {:.4}] /C1 [{:.4} {:.4} {:.4}] /N 1.0 >>",
            c0[0].clamp(0.0, 1.0),
            c0[1].clamp(0.0, 1.0),
            c0[2].clamp(0.0, 1.0),
            c1[0].clamp(0.0, 1.0),
            c1[1].clamp(0.0, 1.0),
            c1[2].clamp(0.0, 1.0)
        );
        encode.push_str("0.0 1.0");
        if i + 1 < seg_count {
            if i > 0 {
                bounds.push(' ');
            }
            let b = sorted[i + 1].offset.clamp(0.0001, 0.9999);
            let _ = write!(bounds, "{:.4}", b);
        }
    }
    funcs.push(']');
    bounds.push(']');
    encode.push(']');

    Ok(format!(
        "<< /FunctionType 3 /Domain [0.0 1.0] /Functions {} /Bounds {} /Encode {} >>",
        funcs, bounds, encode
    )
    .into_bytes())
}

pub fn compile_shading_and_pattern_dicts(
    spec: &PdfGradientSpec,
    func_obj_id: u32,
    shading_obj_id: u32,
) -> (Vec<u8>, Vec<u8>) {
    let shading_dict = match spec {
        PdfGradientSpec::LinearAxial {
            x0_pt,
            y0_pt,
            x1_pt,
            y1_pt,
            extend_start,
            extend_end,
            ..
        } => format!(
            "<< /ShadingType 2 /ColorSpace /DeviceRGB /Coords [{:.3} {:.3} {:.3} {:.3}] /Function {} 0 R /Extend [{} {}] >>",
            x0_pt,
            y0_pt,
            x1_pt,
            y1_pt,
            func_obj_id,
            if *extend_start { "true" } else { "false" },
            if *extend_end { "true" } else { "false" }
        ),
        PdfGradientSpec::RadialConcentric {
            x0_pt,
            y0_pt,
            r0_pt,
            x1_pt,
            y1_pt,
            r1_pt,
            extend_start,
            extend_end,
            ..
        } => format!(
            "<< /ShadingType 3 /ColorSpace /DeviceRGB /Coords [{:.3} {:.3} {:.3} {:.3} {:.3} {:.3}] /Function {} 0 R /Extend [{} {}] >>",
            x0_pt,
            y0_pt,
            r0_pt.max(0.0),
            x1_pt,
            y1_pt,
            r1_pt.max(0.0),
            func_obj_id,
            if *extend_start { "true" } else { "false" },
            if *extend_end { "true" } else { "false" }
        ),
    };
    let pattern_dict = format!(
        "<< /Type /Pattern /PatternType 2 /Shading {} 0 R >>",
        shading_obj_id
    );
    (shading_dict.into_bytes(), pattern_dict.into_bytes())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HatchTilingKind {
    HorizontalLines,
    VerticalLines,
    DiagonalForward,
    DiagonalBackward,
    CrossGrid,
    DiagonalCross,
    PolkaDots,
}

pub fn compile_tiling_pattern_stream(
    kind: HatchTilingKind,
    cell_step_pt: f64,
    fg_rgb: [f32; 3],
    bg_rgb: Option<[f32; 3]>,
    line_width_pt: f64,
) -> Vec<u8> {
    let step = cell_step_pt.max(2.0);
    let lw = line_width_pt.clamp(0.25, step * 0.5);
    let mut body = String::with_capacity(256);

    if let Some([br, bg, bb]) = bg_rgb {
        let _ = writeln!(
            body,
            "{:.3} {:.3} {:.3} rg 0 0 {:.3} {:.3} re f",
            br, bg, bb, step, step
        );
    }
    let _ = writeln!(
        body,
        "{:.3} {:.3} {:.3} RG {:.3} {:.3} {:.3} rg {:.3} w",
        fg_rgb[0], fg_rgb[1], fg_rgb[2], fg_rgb[0], fg_rgb[1], fg_rgb[2], lw
    );

    match kind {
        HatchTilingKind::HorizontalLines => {
            let y = step * 0.5;
            let _ = writeln!(body, "0 {:.3} m {:.3} {:.3} l S", y, step, y);
        }
        HatchTilingKind::VerticalLines => {
            let x = step * 0.5;
            let _ = writeln!(body, "{:.3} 0 m {:.3} {:.3} l S", x, x, step);
        }
        HatchTilingKind::DiagonalForward => {
            let _ = writeln!(body, "0 0 m {:.3} {:.3} l S", step, step);
        }
        HatchTilingKind::DiagonalBackward => {
            let _ = writeln!(body, "0 {:.3} m {:.3} 0 l S", step, step);
        }
        HatchTilingKind::CrossGrid => {
            let m = step * 0.5;
            let _ = writeln!(
                body,
                "0 {:.3} m {:.3} {:.3} l {:.3} 0 m {:.3} {:.3} l S",
                m, step, m, m, m, step
            );
        }
        HatchTilingKind::DiagonalCross => {
            let _ = writeln!(
                body,
                "0 0 m {:.3} {:.3} l 0 {:.3} m {:.3} 0 l S",
                step, step, step, step
            );
        }
        HatchTilingKind::PolkaDots => {
            let r = (step * 0.2).max(0.5);
            let c = step * 0.5;
            let _ = writeln!(
                body,
                "{:.3} {:.3} {:.3} {:.3} re f",
                c - r,
                c - r,
                r * 2.0,
                r * 2.0
            );
        }
    }

    let hdr = format!(
        "<< /Type /Pattern /PatternType 1 /PaintType 1 /TilingType 1 /BBox [0 0 {:.3} {:.3}] /XStep {:.3} /YStep {:.3} /Resources << >> /Length {} >>\nstream\n",
        step,
        step,
        step,
        step,
        body.len()
    );
    let mut out = Vec::with_capacity(hdr.len() + body.len() + 16);
    out.extend_from_slice(hdr.as_bytes());
    out.extend_from_slice(body.as_bytes());
    out.extend_from_slice(b"\nendstream");
    out
}
