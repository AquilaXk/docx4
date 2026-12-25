//! DrawingML paint fills, HSL/sRGB color transforms, procedural pattern fills,
//! linear/radial/rectangular/path gradients, and 2D/3D visual effect metadata extraction.

use docx4_units::{AabbTwip, Emu, PointTwip, Twip};
use docx4_xml::XmlElement;

use crate::TessellatedContour;

/// RGBA color represented as 8-bit sRGB channels plus alpha (`0..=255`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RgbaColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl RgbaColor {
    /// Creates an opaque RGBA color from RGB components.
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    /// Parses a 6-digit hex string (with optional leading `#`) into an opaque `RgbaColor`.
    pub fn from_hex(hex: &str) -> Option<Self> {
        let h = hex.trim().trim_start_matches('#');
        if h.len() != 6 {
            return None;
        }
        let r = u8::from_str_radix(&h[0..2], 16).ok()?;
        let g = u8::from_str_radix(&h[2..4], 16).ok()?;
        let b = u8::from_str_radix(&h[4..6], 16).ok()?;
        Some(Self::rgb(r, g, b))
    }

    /// Formats the RGB channels as uppercase 6-character hex.
    pub(crate) fn to_hex(self) -> String {
        format!("{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }
}

/// OOXML DrawingML color transformation primitive applied in XML document order.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ColorTransform {
    LumMod(f64),
    LumOff(f64),
    Tint(f64),
    Shade(f64),
    Alpha(f64),
    SatMod(f64),
    SatOff(f64),
    HueMod(f64),
    HueOff(f64),
    Comp,
    Inv,
    Gray,
}

/// Gradient geometry mode parsed from `<a:gradFill>`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GradientKind {
    Linear { angle_deg: f64 },
    Radial { center_u: f64, center_v: f64 },
    Rectangular { center_u: f64, center_v: f64 },
    Path { center_u: f64, center_v: f64 },
}

/// Single stop in a `<a:gsLst>` gradient ramp (`pos` in `[0.0, 1.0]`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GradientStop {
    pub pos: f64,
    pub color: RgbaColor,
}

/// Complete DrawingML gradient fill model supporting multi-stop interpolation.
#[derive(Debug, Clone, PartialEq)]
pub struct GradientFill {
    pub kind: GradientKind,
    pub stops: Vec<GradientStop>,
}

/// OOXML preset fill pattern family (`<a:pattFill prst="..."/>`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatternPreset {
    Pct10,
    Pct25,
    Pct50,
    Pct75,
    LtHorz,
    LtVert,
    LtDnDiag,
    LtUpDiag,
    Cross,
    DiagCross,
    SmGrid,
    LgGrid,
    Brick,
    Weave,
    Plaid,
    ZigZag,
}

/// Parsed `<a:pattFill>` descriptor with foreground/background colors and procedural sampler.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PatternFill {
    pub preset: PatternPreset,
    pub fg: RgbaColor,
    pub bg: RgbaColor,
}

/// Outer drop shadow parameters extracted from `<a:outerShdw>`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OuterShadowSpec {
    pub blur_twip: Twip,
    pub dist_twip: Twip,
    pub dir_deg: f64,
    pub color: RgbaColor,
    pub scale_x_pct: f64,
    pub scale_y_pct: f64,
}

/// Inner shadow parameters extracted from `<a:innerShdw>`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InnerShadowSpec {
    pub blur_twip: Twip,
    pub dist_twip: Twip,
    pub dir_deg: f64,
    pub color: RgbaColor,
}

/// Glow effect parameters extracted from `<a:glow>`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlowEffectSpec {
    pub radius_twip: Twip,
    pub color: RgbaColor,
}

/// Reflection effect parameters extracted from `<a:reflection>`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReflectionSpec {
    pub blur_twip: Twip,
    pub dist_twip: Twip,
    pub dir_deg: f64,
    pub start_alpha: f64,
    pub end_alpha: f64,
    pub fade_dir_deg: f64,
}

/// Aggregated 2D DrawingML effects parsed from `<a:effectLst>`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EffectListSpec {
    pub outer_shadow: Option<OuterShadowSpec>,
    pub inner_shadow: Option<InnerShadowSpec>,
    pub glow: Option<GlowEffectSpec>,
    pub soft_edge_twip: Option<Twip>,
    pub reflection: Option<ReflectionSpec>,
}

/// 3D bevel specification parsed from `<a:bevelT>` / `<a:bevelB>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BevelSpec {
    pub preset: String,
    pub width_twip: Twip,
    pub height_twip: Twip,
}

/// 3D camera, lighting, and extrusion metadata parsed from `<a:scene3d>` and `<a:sp3d>`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Scene3DMetadata {
    pub camera_preset: Option<String>,
    pub light_rig: Option<String>,
    pub rot_lat_deg: f64,
    pub rot_lon_deg: f64,
    pub rot_rev_deg: f64,
    pub bevel_top: Option<BevelSpec>,
    pub bevel_bottom: Option<BevelSpec>,
    pub extrusion_twip: Twip,
    pub contour_twip: Twip,
    pub extrusion_color: Option<RgbaColor>,
    pub contour_color: Option<RgbaColor>,
}

/// Converts sRGB `[0..=255]` into HSL `(hue_deg [0, 360), sat [0, 1], lum [0, 1])`.
pub fn rgb_to_hsl(c: RgbaColor) -> (f64, f64, f64) {
    let r = (c.r as f64) / 255.0;
    let g = (c.g as f64) / 255.0;
    let b = (c.b as f64) / 255.0;
    let max_c = r.max(g).max(b);
    let min_c = r.min(g).min(b);
    let l = (max_c + min_c) * 0.5;
    let d = max_c - min_c;
    if d < 1e-9 {
        return (0.0, 0.0, l);
    }
    let s = if l > 0.5 {
        d / (2.0 - max_c - min_c).max(1e-9)
    } else {
        d / (max_c + min_c).max(1e-9)
    };
    let h_raw = if (max_c - r).abs() < 1e-9 {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if (max_c - g).abs() < 1e-9 {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (
        (h_raw * 60.0).rem_euclid(360.0),
        s.clamp(0.0, 1.0),
        l.clamp(0.0, 1.0),
    )
}

/// Converts HSL `(hue_deg, sat, lum)` and alpha back into sRGB `RgbaColor`.
pub fn hsl_to_rgb(h_deg: f64, s: f64, l: f64, alpha: u8) -> RgbaColor {
    let sc = s.clamp(0.0, 1.0);
    let lc = l.clamp(0.0, 1.0);
    if sc < 1e-9 {
        let g = (lc * 255.0).round().clamp(0.0, 255.0) as u8;
        return RgbaColor {
            r: g,
            g,
            b: g,
            a: alpha,
        };
    }
    let q = if lc < 0.5 {
        lc * (1.0 + sc)
    } else {
        lc + sc - lc * sc
    };
    let p = 2.0 * lc - q;
    let hk = h_deg.rem_euclid(360.0) / 360.0;
    let r = (hue_to_channel(p, q, hk + 1.0 / 3.0) * 255.0)
        .round()
        .clamp(0.0, 255.0) as u8;
    let g = (hue_to_channel(p, q, hk) * 255.0).round().clamp(0.0, 255.0) as u8;
    let b = (hue_to_channel(p, q, hk - 1.0 / 3.0) * 255.0)
        .round()
        .clamp(0.0, 255.0) as u8;
    RgbaColor { r, g, b, a: alpha }
}

fn hue_to_channel(p: f64, q: f64, mut t: f64) -> f64 {
    if t < 0.0 {
        t += 1.0;
    }
    if t > 1.0 {
        t -= 1.0;
    }
    if t < 1.0 / 6.0 {
        p + (q - p) * 6.0 * t
    } else if t < 0.5 {
        q
    } else if t < 2.0 / 3.0 {
        p + (q - p) * (2.0 / 3.0 - t) * 6.0
    } else {
        p
    }
}

/// Applies a single ECMA-376 color transform (`lumMod`, `lumOff`, `tint`, `shade`, `alpha`, `satMod`, `hueMod`, etc.).
pub fn apply_color_transform(base: RgbaColor, xf: ColorTransform) -> RgbaColor {
    match xf {
        ColorTransform::Tint(f) => {
            let t = f.clamp(0.0, 1.0);
            let mix = |ch: u8| {
                ((ch as f64) * t + 255.0 * (1.0 - t))
                    .round()
                    .clamp(0.0, 255.0) as u8
            };
            RgbaColor {
                r: mix(base.r),
                g: mix(base.g),
                b: mix(base.b),
                a: base.a,
            }
        }
        ColorTransform::Shade(f) => {
            let s = f.clamp(0.0, 1.0);
            let mix = |ch: u8| ((ch as f64) * s).round().clamp(0.0, 255.0) as u8;
            RgbaColor {
                r: mix(base.r),
                g: mix(base.g),
                b: mix(base.b),
                a: base.a,
            }
        }
        ColorTransform::Alpha(f) => RgbaColor {
            a: (f.clamp(0.0, 1.0) * 255.0).round() as u8,
            ..base
        },
        ColorTransform::Inv => RgbaColor {
            r: 255 - base.r,
            g: 255 - base.g,
            b: 255 - base.b,
            a: base.a,
        },
        ColorTransform::Gray => {
            let y = (0.2126 * base.r as f64 + 0.7152 * base.g as f64 + 0.0722 * base.b as f64)
                .round()
                .clamp(0.0, 255.0) as u8;
            RgbaColor {
                r: y,
                g: y,
                b: y,
                a: base.a,
            }
        }
        hsl_xf => apply_hsl_color_transform(base, hsl_xf),
    }
}

fn apply_hsl_color_transform(base: RgbaColor, xf: ColorTransform) -> RgbaColor {
    let (mut h, mut s, mut l) = rgb_to_hsl(base);
    match xf {
        ColorTransform::LumMod(f) => l = (l * f).clamp(0.0, 1.0),
        ColorTransform::LumOff(f) => l = (l + f).clamp(0.0, 1.0),
        ColorTransform::SatMod(f) => s = (s * f).clamp(0.0, 1.0),
        ColorTransform::SatOff(f) => s = (s + f).clamp(0.0, 1.0),
        ColorTransform::HueMod(f) => h = (h * f).rem_euclid(360.0),
        ColorTransform::HueOff(deg) => h = (h + deg).rem_euclid(360.0),
        ColorTransform::Comp => h = (h + 180.0).rem_euclid(360.0),
        _ => {}
    }
    hsl_to_rgb(h, s, l, base.a)
}

/// Parses a DrawingML color element (`srgbClr`, `schemeClr`, `prstClr`) and applies all child transforms.
pub fn parse_color_with_transforms(container_el: &XmlElement) -> Option<RgbaColor> {
    for c in container_el.child_elements() {
        let base = match c.local_name() {
            "srgbClr" => c.attr("val").and_then(RgbaColor::from_hex),
            "schemeClr" => Some(resolve_scheme_color(c.attr("val").unwrap_or("accent1"))),
            "prstClr" => resolve_preset_color(c.attr("val").unwrap_or("")),
            _ => None,
        };
        if let Some(mut col) = base {
            for mod_el in c.child_elements() {
                if let Some(xf) = parse_color_transform_child(mod_el) {
                    col = apply_color_transform(col, xf);
                }
            }
            return Some(col);
        }
    }
    None
}

fn parse_color_transform_child(el: &XmlElement) -> Option<ColorTransform> {
    let pct = el
        .attr("val")
        .and_then(|v| v.parse::<f64>().ok())
        .map(|v| v / 100_000.0);
    let ang_deg = el
        .attr("val")
        .and_then(|v| v.parse::<f64>().ok())
        .map(|v| v / 60_000.0);
    match el.local_name() {
        "lumMod" => Some(ColorTransform::LumMod(pct?)),
        "lumOff" => Some(ColorTransform::LumOff(pct?)),
        "tint" => Some(ColorTransform::Tint(pct?)),
        "shade" => Some(ColorTransform::Shade(pct?)),
        "alpha" => Some(ColorTransform::Alpha(pct?)),
        "satMod" => Some(ColorTransform::SatMod(pct?)),
        "satOff" => Some(ColorTransform::SatOff(pct?)),
        "hueMod" => Some(ColorTransform::HueMod(pct?)),
        "hueOff" => Some(ColorTransform::HueOff(ang_deg?)),
        "comp" => Some(ColorTransform::Comp),
        "inv" => Some(ColorTransform::Inv),
        "gray" => Some(ColorTransform::Gray),
        _ => None,
    }
}

fn resolve_scheme_color(name: &str) -> RgbaColor {
    match name {
        "dk1" | "tx1" => RgbaColor::rgb(0x1E, 0x29, 0x3B),
        "lt1" | "bg1" => RgbaColor::rgb(0xFF, 0xFF, 0xFF),
        "dk2" | "tx2" => RgbaColor::rgb(0x33, 0x41, 0x55),
        "lt2" | "bg2" => RgbaColor::rgb(0xF1, 0xF5, 0xF9),
        "accent2" => RgbaColor::rgb(0xC5, 0x5A, 0x11),
        "accent3" => RgbaColor::rgb(0x54, 0x82, 0x35),
        "accent4" => RgbaColor::rgb(0xBF, 0x90, 0x00),
        "accent5" => RgbaColor::rgb(0x2E, 0x75, 0xB6),
        "accent6" => RgbaColor::rgb(0x70, 0xAD, 0x47),
        _ => RgbaColor::rgb(0x2F, 0x55, 0x97),
    }
}

fn resolve_preset_color(name: &str) -> Option<RgbaColor> {
    let rgb = match name {
        "black" => (0, 0, 0),
        "white" => (255, 255, 255),
        "red" => (255, 0, 0),
        "green" => (0, 128, 0),
        "blue" => (0, 0, 255),
        "yellow" => (255, 255, 0),
        "orange" => (255, 165, 0),
        "navy" => (0, 0, 128),
        "teal" => (0, 128, 128),
        "gray" | "grey" => (128, 128, 128),
        "silver" => (192, 192, 192),
        "crimson" => (220, 20, 60),
        "steelBlue" => (70, 130, 180),
        "slateGray" => (112, 128, 144),
        _ => return None,
    };
    Some(RgbaColor::rgb(rgb.0, rgb.1, rgb.2))
}

impl GradientFill {
    /// Parses `<a:gradFill>` including multi-stop colors with transforms and gradient geometry.
    pub fn parse_xml(grad_el: &XmlElement) -> Option<Self> {
        let mut stops = Vec::new();
        let mut kind = GradientKind::Linear { angle_deg: 0.0 };
        for c in grad_el.child_elements() {
            match c.local_name() {
                "gsLst" => {
                    for gs in c.child_elements() {
                        if gs.local_name() == "gs" {
                            let pos = gs
                                .attr("pos")
                                .and_then(|v| v.parse::<f64>().ok())
                                .map(|v| (v / 100_000.0).clamp(0.0, 1.0))
                                .unwrap_or(0.0);
                            if let Some(color) = parse_color_with_transforms(gs) {
                                stops.push(GradientStop { pos, color });
                            }
                        }
                    }
                }
                "lin" => {
                    let ang = c
                        .attr("ang")
                        .and_then(|v| v.parse::<f64>().ok())
                        .map(|v| v / 60_000.0)
                        .unwrap_or(0.0);
                    kind = GradientKind::Linear { angle_deg: ang };
                }
                "path" => kind = parse_path_gradient_kind(c),
                _ => {}
            }
        }
        if stops.is_empty() {
            return None;
        }
        stops.sort_by(|a, b| a.pos.total_cmp(&b.pos));
        Some(Self { kind, stops })
    }

    /// Evaluates the interpolated RGBA color at normalized UV coordinates `(u, v)` in `[0, 1]^2`.
    pub(crate) fn sample_at(&self, u: f64, v: f64) -> RgbaColor {
        let t = match self.kind {
            GradientKind::Linear { angle_deg } => {
                let rad = angle_deg.to_radians();
                let (dx, dy) = (rad.cos(), rad.sin());
                ((u - 0.5) * dx + (v - 0.5) * dy + 0.5).clamp(0.0, 1.0)
            }
            GradientKind::Radial { center_u, center_v } => {
                let (du, dv) = (u - center_u, v - center_v);
                ((du * du + dv * dv).sqrt() * std::f64::consts::SQRT_2).clamp(0.0, 1.0)
            }
            GradientKind::Rectangular { center_u, center_v }
            | GradientKind::Path { center_u, center_v } => (u - center_u)
                .abs()
                .max((v - center_v).abs())
                .mul_add(2.0, 0.0)
                .clamp(0.0, 1.0),
        };
        interpolate_stops(&self.stops, t)
    }

    /// Returns a representative midpoint hex color for single-fill fallback consumers.
    pub(crate) fn representative_hex(&self) -> String {
        self.sample_at(0.5, 0.5).to_hex()
    }

    /// Tessellates a linear gradient into `bands` adjacent filled strips inside `bounds`.
    #[cfg(test)]
    pub(crate) fn tessellate_linear_bands(
        &self,
        bounds: AabbTwip,
        bands: usize,
    ) -> Vec<TessellatedContour> {
        let n = bands.clamp(2, 32);
        let w = (bounds.max_x.0 - bounds.min_x.0).max(1);
        let h = (bounds.max_y.0 - bounds.min_y.0).max(1);
        let vertical = matches!(self.kind, GradientKind::Linear { angle_deg } if (angle_deg.rem_euclid(180.0) - 90.0).abs() < 45.0);
        let mut out = Vec::with_capacity(n);
        for i in 0..n {
            let t0 = (i as f64) / (n as f64);
            let t1 = ((i + 1) as f64) / (n as f64);
            let tm = (t0 + t1) * 0.5;
            let (pts, col) = if vertical {
                let y0 = bounds.min_y.0 + ((h as f64) * t0).round() as i32;
                let y1 = bounds.min_y.0 + ((h as f64) * t1).round() as i32;
                let p = vec![
                    PointTwip::new(bounds.min_x.0, y0),
                    PointTwip::new(bounds.max_x.0, y0),
                    PointTwip::new(bounds.max_x.0, y1),
                    PointTwip::new(bounds.min_x.0, y1),
                ];
                (p, self.sample_at(0.5, tm).to_hex())
            } else {
                let x0 = bounds.min_x.0 + ((w as f64) * t0).round() as i32;
                let x1 = bounds.min_x.0 + ((w as f64) * t1).round() as i32;
                let p = vec![
                    PointTwip::new(x0, bounds.min_y.0),
                    PointTwip::new(x1, bounds.min_y.0),
                    PointTwip::new(x1, bounds.max_y.0),
                    PointTwip::new(x0, bounds.max_y.0),
                ];
                (p, self.sample_at(tm, 0.5).to_hex())
            };
            out.push(TessellatedContour {
                points: pts,
                closed: true,
                fill_hex: Some(col),
                stroke: None,
            });
        }
        out
    }
}

fn parse_path_gradient_kind(path_el: &XmlElement) -> GradientKind {
    let mut cu = 0.5f64;
    let mut cv = 0.5f64;
    if let Some(ftr) = path_el
        .child_elements()
        .find(|e| e.local_name() == "fillToRect")
    {
        let l = parse_pct_attr(ftr, "l", 0.5);
        let r = parse_pct_attr(ftr, "r", 0.5);
        let t = parse_pct_attr(ftr, "t", 0.5);
        let b = parse_pct_attr(ftr, "b", 0.5);
        cu = (l + (1.0 - r)) * 0.5;
        cv = (t + (1.0 - b)) * 0.5;
    }
    match path_el.attr("path").unwrap_or("circle") {
        "rect" => GradientKind::Rectangular {
            center_u: cu,
            center_v: cv,
        },
        "shape" => GradientKind::Path {
            center_u: cu,
            center_v: cv,
        },
        _ => GradientKind::Radial {
            center_u: cu,
            center_v: cv,
        },
    }
}

fn interpolate_stops(stops: &[GradientStop], t: f64) -> RgbaColor {
    let first = match stops.first() {
        Some(s) => s,
        None => return RgbaColor::rgb(0, 0, 0),
    };
    if t <= first.pos || stops.len() == 1 {
        return first.color;
    }
    let last = &stops[stops.len() - 1];
    if t >= last.pos {
        return last.color;
    }
    for w in stops.windows(2) {
        if t >= w[0].pos && t <= w[1].pos {
            let span = (w[1].pos - w[0].pos).max(1e-9);
            let frac = ((t - w[0].pos) / span).clamp(0.0, 1.0);
            let lerp = |a: u8, b: u8| {
                ((a as f64) + ((b as f64) - (a as f64)) * frac)
                    .round()
                    .clamp(0.0, 255.0) as u8
            };
            return RgbaColor {
                r: lerp(w[0].color.r, w[1].color.r),
                g: lerp(w[0].color.g, w[1].color.g),
                b: lerp(w[0].color.b, w[1].color.b),
                a: lerp(w[0].color.a, w[1].color.a),
            };
        }
    }
    last.color
}

impl PatternFill {
    /// Parses `<a:pattFill prst="..."><a:fgClr>...</a:fgClr><a:bgClr>...</a:bgClr></a:pattFill>`.
    pub fn parse_xml(el: &XmlElement) -> Self {
        let preset = match el.attr("prst").unwrap_or("pct25") {
            "pct10" => PatternPreset::Pct10,
            "pct50" => PatternPreset::Pct50,
            "pct75" => PatternPreset::Pct75,
            "ltHorz" | "horz" => PatternPreset::LtHorz,
            "ltVert" | "vert" => PatternPreset::LtVert,
            "ltDnDiag" | "dnDiag" => PatternPreset::LtDnDiag,
            "ltUpDiag" | "upDiag" => PatternPreset::LtUpDiag,
            "cross" => PatternPreset::Cross,
            "diagCross" => PatternPreset::DiagCross,
            "smGrid" => PatternPreset::SmGrid,
            "lgGrid" => PatternPreset::LgGrid,
            "horzBrick" | "brick" => PatternPreset::Brick,
            "weave" => PatternPreset::Weave,
            "plaid" => PatternPreset::Plaid,
            "zigZag" => PatternPreset::ZigZag,
            _ => PatternPreset::Pct25,
        };
        let mut fg = RgbaColor::rgb(0x1E, 0x29, 0x3B);
        let mut bg = RgbaColor::rgb(0xFF, 0xFF, 0xFF);
        for c in el.child_elements() {
            if c.local_name() == "fgClr" {
                if let Some(col) = parse_color_with_transforms(c) {
                    fg = col;
                }
            } else if c.local_name() == "bgClr" {
                if let Some(col) = parse_color_with_transforms(c) {
                    bg = col;
                }
            }
        }
        Self { preset, fg, bg }
    }

    /// Evaluates whether tile pixel `(x, y)` selects the foreground color (`true`) or background (`false`).
    pub(crate) fn sample_bit(self, x: u32, y: u32) -> bool {
        let (mx, my) = (x & 7, y & 7);
        match self.preset {
            PatternPreset::Pct10 => mx == 0 && my == 0,
            PatternPreset::Pct25 => (mx & 1) == 0 && (my & 1) == 0,
            PatternPreset::Pct50 => ((mx + my) & 1) == 0,
            PatternPreset::Pct75 => !((mx & 1) == 0 && (my & 1) == 0),
            PatternPreset::LtHorz => (my & 3) == 0,
            PatternPreset::LtVert => (mx & 3) == 0,
            PatternPreset::LtDnDiag => ((mx + 8 - my) & 3) == 0,
            PatternPreset::LtUpDiag => ((mx + my) & 3) == 0,
            PatternPreset::Cross => mx == 3 || my == 3,
            PatternPreset::DiagCross => mx == my || (mx + my) == 7,
            PatternPreset::SmGrid => (mx & 3) == 0 || (my & 3) == 0,
            PatternPreset::LgGrid => mx == 0 || my == 0,
            PatternPreset::Brick => {
                my == 0 || my == 4 || (my < 4 && mx == 0) || (my >= 4 && mx == 4)
            }
            PatternPreset::Weave => ((mx + my) & 3) == 0 || ((mx + 8 - my) & 3) == 2,
            PatternPreset::Plaid => (my < 4 && ((mx + my) & 1) == 0) || (my >= 4 && mx < 4),
            PatternPreset::ZigZag => my == (if mx < 4 { mx } else { 7 - mx }),
        }
    }

    /// Computes the area-averaged representative color across the 8x8 procedural pattern tile.
    pub(crate) fn blended_average_color(self) -> RgbaColor {
        let mut fg_hits = 0u32;
        for y in 0..8 {
            for x in 0..8 {
                if self.sample_bit(x, y) {
                    fg_hits += 1;
                }
            }
        }
        let f = (fg_hits as f64) / 64.0;
        let mix = |a: u8, b: u8| {
            ((a as f64) * f + (b as f64) * (1.0 - f))
                .round()
                .clamp(0.0, 255.0) as u8
        };
        RgbaColor {
            r: mix(self.fg.r, self.bg.r),
            g: mix(self.fg.g, self.bg.g),
            b: mix(self.fg.b, self.bg.b),
            a: mix(self.fg.a, self.bg.a),
        }
    }
}

/// Parses `<a:effectLst>` into structured outer/inner shadow, glow, soft-edge, and reflection specs.
pub fn parse_effect_list_xml(effect_lst: &XmlElement) -> EffectListSpec {
    let mut spec = EffectListSpec::default();
    for c in effect_lst.child_elements() {
        match c.local_name() {
            "outerShdw" => spec.outer_shadow = Some(parse_outer_shadow(c)),
            "innerShdw" => spec.inner_shadow = Some(parse_inner_shadow(c)),
            "glow" => {
                spec.glow = Some(GlowEffectSpec {
                    radius_twip: parse_emu_twip(c, "rad", Twip(60)),
                    color: parse_color_with_transforms(c)
                        .unwrap_or(RgbaColor::rgb(0xFF, 0xC0, 0x00)),
                })
            }
            "softEdge" => spec.soft_edge_twip = Some(parse_emu_twip(c, "rad", Twip(40))),
            "reflection" => spec.reflection = Some(parse_reflection(c)),
            _ => {}
        }
    }
    spec
}

/// Parses `<a:scene3d>` and `<a:sp3d>` children under `<a:spPr>` into `Scene3DMetadata`.
pub fn parse_scene_3d_metadata(sp_pr: &XmlElement) -> Option<Scene3DMetadata> {
    let mut meta = Scene3DMetadata::default();
    let mut found = false;
    for c in sp_pr.child_elements() {
        if c.local_name() == "scene3d" {
            found = true;
            parse_scene3d_node(c, &mut meta);
        } else if c.local_name() == "sp3d" {
            found = true;
            parse_sp3d_node(c, &mut meta);
        }
    }
    found.then_some(meta)
}

fn parse_outer_shadow(el: &XmlElement) -> OuterShadowSpec {
    OuterShadowSpec {
        blur_twip: parse_emu_twip(el, "blurRad", Twip(60)),
        dist_twip: parse_emu_twip(el, "dist", Twip(40)),
        dir_deg: parse_ang_deg(el, "dir", 45.0),
        color: parse_color_with_transforms(el).unwrap_or(RgbaColor {
            r: 0,
            g: 0,
            b: 0,
            a: 102,
        }),
        scale_x_pct: parse_pct_attr(el, "sx", 1.0),
        scale_y_pct: parse_pct_attr(el, "sy", 1.0),
    }
}

fn parse_inner_shadow(el: &XmlElement) -> InnerShadowSpec {
    InnerShadowSpec {
        blur_twip: parse_emu_twip(el, "blurRad", Twip(60)),
        dist_twip: parse_emu_twip(el, "dist", Twip(40)),
        dir_deg: parse_ang_deg(el, "dir", 45.0),
        color: parse_color_with_transforms(el).unwrap_or(RgbaColor {
            r: 0,
            g: 0,
            b: 0,
            a: 128,
        }),
    }
}

fn parse_reflection(el: &XmlElement) -> ReflectionSpec {
    ReflectionSpec {
        blur_twip: parse_emu_twip(el, "blurRad", Twip(10)),
        dist_twip: parse_emu_twip(el, "dist", Twip(0)),
        dir_deg: parse_ang_deg(el, "dir", 90.0),
        start_alpha: parse_pct_attr(el, "stA", 0.5),
        end_alpha: parse_pct_attr(el, "endA", 0.0),
        fade_dir_deg: parse_ang_deg(el, "fadeDir", 90.0),
    }
}

fn parse_scene3d_node(scene_el: &XmlElement, meta: &mut Scene3DMetadata) {
    for c in scene_el.child_elements() {
        if c.local_name() == "camera" {
            meta.camera_preset = c.attr("prst").map(str::to_string);
            if let Some(rot) = c.child_elements().find(|r| r.local_name() == "rot") {
                meta.rot_lat_deg = parse_ang_deg(rot, "lat", 0.0);
                meta.rot_lon_deg = parse_ang_deg(rot, "lon", 0.0);
                meta.rot_rev_deg = parse_ang_deg(rot, "rev", 0.0);
            }
        } else if c.local_name() == "lightRig" {
            meta.light_rig = c.attr("rig").map(str::to_string);
        }
    }
}

fn parse_sp3d_node(sp3d: &XmlElement, meta: &mut Scene3DMetadata) {
    meta.extrusion_twip = parse_emu_twip(sp3d, "extrusionH", Twip::ZERO);
    meta.contour_twip = parse_emu_twip(sp3d, "contourW", Twip::ZERO);
    for c in sp3d.child_elements() {
        match c.local_name() {
            "bevelT" => meta.bevel_top = Some(parse_bevel_el(c)),
            "bevelB" => meta.bevel_bottom = Some(parse_bevel_el(c)),
            "extrusionClr" => meta.extrusion_color = parse_color_with_transforms(c),
            "contourClr" => meta.contour_color = parse_color_with_transforms(c),
            _ => {}
        }
    }
}

fn parse_bevel_el(el: &XmlElement) -> BevelSpec {
    BevelSpec {
        preset: el.attr("prst").unwrap_or("circle").to_string(),
        width_twip: parse_emu_twip(el, "w", Twip(120)),
        height_twip: parse_emu_twip(el, "h", Twip(120)),
    }
}

fn parse_emu_twip(el: &XmlElement, attr: &str, default_v: Twip) -> Twip {
    el.attr(attr)
        .and_then(|v| v.parse::<i64>().ok())
        .map(|e| Emu(e).round_to_twip())
        .unwrap_or(default_v)
}

fn parse_ang_deg(el: &XmlElement, attr: &str, def: f64) -> f64 {
    el.attr(attr)
        .and_then(|v| v.parse::<f64>().ok())
        .map(|v| v / 60_000.0)
        .unwrap_or(def)
}

fn parse_pct_attr(el: &XmlElement, attr: &str, def: f64) -> f64 {
    el.attr(attr)
        .and_then(|v| v.parse::<f64>().ok())
        .map(|v| v / 100_000.0)
        .unwrap_or(def)
}

/// Projects an `OuterShadowSpec` onto a closed base contour, returning an offset scaled shadow polygon.
pub fn project_outer_shadow_contour(
    base_points: &[PointTwip],
    shadow: &OuterShadowSpec,
) -> Option<TessellatedContour> {
    if base_points.len() < 3 {
        return None;
    }
    let rad = shadow.dir_deg.to_radians();
    let dx = (shadow.dist_twip.0 as f64) * rad.cos();
    let dy = (shadow.dist_twip.0 as f64) * rad.sin();
    let bounds = AabbTwip::from_points(base_points);
    let cx = ((bounds.min_x.0 + bounds.max_x.0) as f64) * 0.5;
    let cy = ((bounds.min_y.0 + bounds.max_y.0) as f64) * 0.5;
    let pts = base_points
        .iter()
        .map(|&p| {
            let sx = cx + ((p.x.0 as f64) - cx) * shadow.scale_x_pct + dx;
            let sy = cy + ((p.y.0 as f64) - cy) * shadow.scale_y_pct + dy;
            PointTwip::new(sx.round() as i32, sy.round() as i32)
        })
        .collect();
    let blended = blend_rgba_over_white(shadow.color);
    Some(TessellatedContour {
        points: pts,
        closed: true,
        fill_hex: Some(blended.to_hex()),
        stroke: None,
    })
}

/// Projects a `GlowEffectSpec` as concentric expanded halo contours around `base_points`.
pub fn project_glow_contours(
    base_points: &[PointTwip],
    glow: &GlowEffectSpec,
    rings: usize,
) -> Vec<TessellatedContour> {
    if base_points.len() < 3 || glow.radius_twip.0 <= 0 {
        return Vec::new();
    }
    let n = rings.clamp(1, 4);
    let bounds = AabbTwip::from_points(base_points);
    let (cx, cy) = (
        ((bounds.min_x.0 + bounds.max_x.0) as f64) * 0.5,
        ((bounds.min_y.0 + bounds.max_y.0) as f64) * 0.5,
    );
    let mut out = Vec::with_capacity(n);
    for r_idx in (1..=n).rev() {
        let frac = (r_idx as f64) / (n as f64);
        let pad = (glow.radius_twip.0 as f64) * frac;
        let alpha = ((glow.color.a as f64) * (1.0 - frac * 0.72))
            .round()
            .clamp(16.0, 255.0) as u8;
        let col = blend_rgba_over_white(RgbaColor {
            a: alpha,
            ..glow.color
        });
        let pts = base_points
            .iter()
            .map(|&p| {
                let (vx, vy) = ((p.x.0 as f64) - cx, (p.y.0 as f64) - cy);
                let len = (vx * vx + vy * vy).sqrt().max(1.0);
                PointTwip::new(
                    (p.x.0 as f64 + pad * vx / len).round() as i32,
                    (p.y.0 as f64 + pad * vy / len).round() as i32,
                )
            })
            .collect();
        out.push(TessellatedContour {
            points: pts,
            closed: true,
            fill_hex: Some(col.to_hex()),
            stroke: None,
        });
    }
    out
}

/// Projects a vertically mirrored reflection contour below `base_points` with alpha attenuation.
pub fn project_reflection_contour(
    base_points: &[PointTwip],
    refl: &ReflectionSpec,
    fill_color: RgbaColor,
) -> Option<TessellatedContour> {
    if base_points.len() < 3 {
        return None;
    }
    let bounds = AabbTwip::from_points(base_points);
    let axis_y = bounds.max_y.0 + refl.dist_twip.0.max(0);
    let pts = base_points
        .iter()
        .map(|&p| PointTwip::new(p.x.0, axis_y + (bounds.max_y.0 - p.y.0)))
        .collect();
    let avg_a = ((refl.start_alpha + refl.end_alpha) * 0.5 * 255.0)
        .round()
        .clamp(12.0, 220.0) as u8;
    let col = blend_rgba_over_white(RgbaColor {
        a: avg_a,
        ..fill_color
    });
    Some(TessellatedContour {
        points: pts,
        closed: true,
        fill_hex: Some(col.to_hex()),
        stroke: None,
    })
}

/// Alpha-composites an `RgbaColor` over an opaque white canvas.
pub fn blend_rgba_over_white(c: RgbaColor) -> RgbaColor {
    let a = (c.a as f64) / 255.0;
    let inv = 1.0 - a;
    let mix = |ch: u8| ((ch as f64) * a + 255.0 * inv).round().clamp(0.0, 255.0) as u8;
    RgbaColor::rgb(mix(c.r), mix(c.g), mix(c.b))
}
