// SPDX-License-Identifier: MIT OR Apache-2.0
//! DrawingML `a:theme` color transform pipeline, `w:clrSchemeMapping`, script font cascade,
//! and `a:fmtScheme` effect style helpers.

use std::collections::HashMap;

use docx4_xml::XmlElement;

use crate::{hsl_to_rgb, parse_rgb6_bytes, rgb_to_hsl, ThemeFonts, ThemePalette};

/// Single DrawingML color transformation step (`a:tint`, `a:shade`, `a:lumMod`, `a:lumOff`, etc.).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ColorTransformOp {
    Tint(f64),
    Shade(f64),
    LumMod(f64),
    LumOff(f64),
    SatMod(f64),
    SatOff(f64),
    HueMod(f64),
    HueOff(f64),
    Complement,
    Inverse,
    Grayscale,
    Gamma,
    InvGamma,
    Alpha(f64),
}

/// Resolved RGBA color produced by applying a sequence of DrawingML color transforms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedThemeRgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl ResolvedThemeRgba {
    /// Creates an opaque RGBA color from an RGB triplet.
    #[inline]
    pub const fn opaque(rgb: [u8; 3]) -> Self {
        Self {
            r: rgb[0],
            g: rgb[1],
            b: rgb[2],
            a: 255,
        }
    }

    /// Formats the RGB channels as a 6-character uppercase hexadecimal string.
    pub fn to_hex6(self) -> String {
        format!("{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }

    /// Computes WCAG 2.1 relative luminance in `[0.0, 1.0]`.
    pub fn relative_luminance(self) -> f64 {
        let lin = |c: u8| {
            let s = (c as f64) / 255.0;
            if s <= 0.03928 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * lin(self.r) + 0.7152 * lin(self.g) + 0.0722 * lin(self.b)
    }

    /// Computes WCAG contrast ratio against `other` in `[1.0, 21.0]`.
    pub fn contrast_ratio(self, other: Self) -> f64 {
        let l1 = self.relative_luminance();
        let l2 = other.relative_luminance();
        let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
        (hi + 0.05) / (lo + 0.05)
    }
}

/// Applies an ordered list of DrawingML color transforms to a base RGB triplet.
pub fn apply_color_transforms(rgb: [u8; 3], ops: &[ColorTransformOp]) -> ResolvedThemeRgba {
    let mut cur = rgb;
    let mut alpha = 255u8;
    for &op in ops {
        match op {
            ColorTransformOp::Tint(f) => cur = apply_rgb_tint(cur, f),
            ColorTransformOp::Shade(f) => cur = apply_rgb_shade(cur, f),
            ColorTransformOp::LumMod(f) => {
                cur = transform_hsl(cur, |h, s, l| (h, s, (l * f).clamp(0.0, 1.0)))
            }
            ColorTransformOp::LumOff(f) => {
                cur = transform_hsl(cur, |h, s, l| (h, s, (l + f).clamp(0.0, 1.0)))
            }
            ColorTransformOp::SatMod(f) => {
                cur = transform_hsl(cur, |h, s, l| (h, (s * f).clamp(0.0, 1.0), l))
            }
            ColorTransformOp::SatOff(f) => {
                cur = transform_hsl(cur, |h, s, l| (h, (s + f).clamp(0.0, 1.0), l))
            }
            ColorTransformOp::HueMod(f) => {
                cur = transform_hsl(cur, |h, s, l| ((h * f).rem_euclid(1.0), s, l))
            }
            ColorTransformOp::HueOff(deg) => {
                cur = transform_hsl(cur, |h, s, l| ((h + deg / 360.0).rem_euclid(1.0), s, l));
            }
            ColorTransformOp::Complement => cur = apply_complement(cur),
            ColorTransformOp::Inverse => cur = [255 - cur[0], 255 - cur[1], 255 - cur[2]],
            ColorTransformOp::Grayscale => cur = apply_grayscale(cur),
            ColorTransformOp::Gamma => cur = apply_gamma(cur, 2.2),
            ColorTransformOp::InvGamma => cur = apply_gamma(cur, 1.0 / 2.2),
            ColorTransformOp::Alpha(f) => alpha = (f.clamp(0.0, 1.0) * 255.0).round() as u8,
        }
    }
    ResolvedThemeRgba {
        r: cur[0],
        g: cur[1],
        b: cur[2],
        a: alpha,
    }
}

fn transform_hsl<F: FnOnce(f64, f64, f64) -> (f64, f64, f64)>(rgb: [u8; 3], f: F) -> [u8; 3] {
    let (h, s, l) = rgb_to_hsl(rgb);
    let (nh, ns, nl) = f(h, s, l);
    hsl_to_rgb(nh, ns, nl)
}

fn apply_rgb_tint(rgb: [u8; 3], factor: f64) -> [u8; 3] {
    let f = factor.clamp(0.0, 1.0);
    let ch = |c: u8| -> u8 {
        let v = (c as f64) * f + 255.0 * (1.0 - f);
        v.clamp(0.0, 255.0).round() as u8
    };
    [ch(rgb[0]), ch(rgb[1]), ch(rgb[2])]
}

fn apply_rgb_shade(rgb: [u8; 3], factor: f64) -> [u8; 3] {
    let f = factor.clamp(0.0, 1.0);
    let ch = |c: u8| -> u8 { ((c as f64) * f).clamp(0.0, 255.0).round() as u8 };
    [ch(rgb[0]), ch(rgb[1]), ch(rgb[2])]
}

fn apply_complement(rgb: [u8; 3]) -> [u8; 3] {
    let max_c = rgb[0].max(rgb[1]).max(rgb[2]) as u16;
    let min_c = rgb[0].min(rgb[1]).min(rgb[2]) as u16;
    let sum = max_c + min_c;
    [
        sum.saturating_sub(rgb[0] as u16) as u8,
        sum.saturating_sub(rgb[1] as u16) as u8,
        sum.saturating_sub(rgb[2] as u16) as u8,
    ]
}

fn apply_grayscale(rgb: [u8; 3]) -> [u8; 3] {
    let y = (0.299 * (rgb[0] as f64) + 0.587 * (rgb[1] as f64) + 0.114 * (rgb[2] as f64))
        .clamp(0.0, 255.0)
        .round() as u8;
    [y, y, y]
}

fn apply_gamma(rgb: [u8; 3], exp: f64) -> [u8; 3] {
    let ch = |c: u8| -> u8 {
        let norm = (c as f64) / 255.0;
        (norm.powf(exp).clamp(0.0, 1.0) * 255.0).round() as u8
    };
    [ch(rgb[0]), ch(rgb[1]), ch(rgb[2])]
}

/// Parses DrawingML child transform elements under `a:srgbClr` or `a:schemeClr`.
pub fn parse_color_transform_ops(color_el: &XmlElement) -> Vec<ColorTransformOp> {
    let mut ops = Vec::new();
    for ch in color_el.child_elements() {
        let pct = ch
            .attr("val")
            .and_then(|s| s.parse::<f64>().ok())
            .map(|v| v / 100_000.0);
        let op = match ch.local_name() {
            "tint" => pct.map(ColorTransformOp::Tint),
            "shade" => pct.map(ColorTransformOp::Shade),
            "lumMod" => pct.map(ColorTransformOp::LumMod),
            "lumOff" => pct.map(ColorTransformOp::LumOff),
            "satMod" => pct.map(ColorTransformOp::SatMod),
            "satOff" => pct.map(ColorTransformOp::SatOff),
            "hueMod" => pct.map(ColorTransformOp::HueMod),
            "hueOff" => ch
                .attr("val")
                .and_then(|s| s.parse::<f64>().ok())
                .map(|v| ColorTransformOp::HueOff(v / 60_000.0)),
            "comp" => Some(ColorTransformOp::Complement),
            "inv" => Some(ColorTransformOp::Inverse),
            "gray" => Some(ColorTransformOp::Grayscale),
            "gamma" => Some(ColorTransformOp::Gamma),
            "invGamma" => Some(ColorTransformOp::InvGamma),
            "alpha" => pct.map(ColorTransformOp::Alpha),
            _ => None,
        };
        if let Some(parsed) = op {
            ops.push(parsed);
        }
    }
    ops
}

/// Selects high-contrast foreground color (`"000000"` or `"FFFFFF"`) for `w:color="auto"` over a background fill.
pub fn resolve_auto_foreground_hex(bg_fill_hex: Option<&str>) -> &'static str {
    let Some(hex) = bg_fill_hex.and_then(parse_rgb6_bytes) else {
        return "000000";
    };
    let bg = ResolvedThemeRgba::opaque(hex);
    let dark = ResolvedThemeRgba::opaque([0, 0, 0]);
    let light = ResolvedThemeRgba::opaque([255, 255, 255]);
    if bg.contrast_ratio(light) > bg.contrast_ratio(dark) {
        "FFFFFF"
    } else {
        "000000"
    }
}

/// Logical-to-scheme color indirection table parsed from `w:clrSchemeMapping` in `settings.xml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeColorMap {
    pub mappings: HashMap<String, String>,
}

impl Default for ThemeColorMap {
    fn default() -> Self {
        let mut mappings = HashMap::new();
        for &(k, v) in &[
            ("bg1", "lt1"),
            ("tx1", "dk1"),
            ("bg2", "lt2"),
            ("tx2", "dk2"),
            ("accent1", "accent1"),
            ("accent2", "accent2"),
            ("accent3", "accent3"),
            ("accent4", "accent4"),
            ("accent5", "accent5"),
            ("accent6", "accent6"),
            ("hyperlink", "hlink"),
            ("followedHyperlink", "folHlink"),
        ] {
            mappings.insert(k.to_string(), v.to_string());
        }
        Self { mappings }
    }
}

impl ThemeColorMap {
    /// Parses a `w:clrSchemeMapping` element to override logical color slot mappings.
    pub fn from_xml_element(el: &XmlElement) -> Self {
        let mut map = Self::default();
        for &(attr_name, key) in &[
            ("w:bg1", "bg1"),
            ("w:t1", "tx1"),
            ("w:bg2", "bg2"),
            ("w:t2", "tx2"),
            ("w:accent1", "accent1"),
            ("w:accent2", "accent2"),
            ("w:accent3", "accent3"),
            ("w:accent4", "accent4"),
            ("w:accent5", "accent5"),
            ("w:accent6", "accent6"),
            ("w:hyperlink", "hyperlink"),
            ("w:followedHyperlink", "followedHyperlink"),
        ] {
            let local = attr_name.trim_start_matches("w:");
            if let Some(val) = el.attr(attr_name).or_else(|| el.attr(local)) {
                map.mappings
                    .insert(key.to_string(), canonical_scheme_slot(val).to_string());
            }
        }
        map
    }

    /// Resolves a logical color slot name through the color map against `palette`.
    pub fn resolve_mapped_rgb(
        &self,
        logical_slot: &str,
        palette: &ThemePalette,
    ) -> Option<[u8; 3]> {
        let mapped = self
            .mappings
            .get(logical_slot)
            .map(String::as_str)
            .unwrap_or(logical_slot);
        palette
            .colors
            .get(mapped)
            .or_else(|| palette.colors.get(logical_slot))
            .copied()
    }
}

fn canonical_scheme_slot(raw: &str) -> &str {
    match raw {
        "dark1" => "dk1",
        "light1" => "lt1",
        "dark2" => "dk2",
        "light2" => "lt2",
        "hyperlink" => "hlink",
        "followedHyperlink" => "folHlink",
        other => other,
    }
}

/// Script-aware major/minor theme font resolver extracted from `a:fontScheme`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ThemeFontCascade {
    pub major_latin: String,
    pub major_ea: String,
    pub major_cs: String,
    pub minor_latin: String,
    pub minor_ea: String,
    pub minor_cs: String,
    pub major_scripts: HashMap<String, String>,
    pub minor_scripts: HashMap<String, String>,
}

impl ThemeFontCascade {
    /// Initializes from legacy `ThemeFonts` defaults.
    pub fn from_theme_fonts(tf: &ThemeFonts) -> Self {
        Self {
            major_latin: tf.major_latin.clone(),
            major_ea: tf.major_east_asia.clone(),
            major_cs: tf.major_latin.clone(),
            minor_latin: tf.minor_latin.clone(),
            minor_ea: tf.minor_east_asia.clone(),
            minor_cs: tf.minor_latin.clone(),
            major_scripts: HashMap::new(),
            minor_scripts: HashMap::new(),
        }
    }

    /// Parses full script-specific fonts (`Hang`, `Jpan`, `Hans`, `Hant`, `Arab`, `Hebr`, etc.) from `a:theme`.
    pub fn parse_theme_root(root: &XmlElement, fallback: &ThemeFonts) -> Self {
        let mut cascade = Self::from_theme_fonts(fallback);
        let mut stack = vec![root];
        while let Some(el) = stack.pop() {
            if el.local_name() == "fontScheme" {
                for ch in el.child_elements() {
                    if ch.local_name() == "majorFont" {
                        parse_font_collection(
                            ch,
                            &mut cascade.major_latin,
                            &mut cascade.major_ea,
                            &mut cascade.major_cs,
                            &mut cascade.major_scripts,
                        );
                    } else if ch.local_name() == "minorFont" {
                        parse_font_collection(
                            ch,
                            &mut cascade.minor_latin,
                            &mut cascade.minor_ea,
                            &mut cascade.minor_cs,
                            &mut cascade.minor_scripts,
                        );
                    }
                }
                return cascade;
            }
            for ch in el.child_elements() {
                stack.push(ch);
            }
        }
        cascade
    }

    /// Resolves a font family for a given ISO-15924 script tag (`"Hang"`, `"Jpan"`, `"Arab"`, `"Latn"`, etc.).
    pub fn resolve_for_script(&self, is_major: bool, script_tag: &str) -> &str {
        let scripts = if is_major {
            &self.major_scripts
        } else {
            &self.minor_scripts
        };
        if let Some(exact) = scripts.get(script_tag) {
            return exact.as_str();
        }
        match script_tag {
            "Hang" | "Jpan" | "Hans" | "Hant" => {
                if is_major {
                    &self.major_ea
                } else {
                    &self.minor_ea
                }
            }
            "Arab" | "Hebr" | "Deva" | "Thai" => {
                if is_major {
                    &self.major_cs
                } else {
                    &self.minor_cs
                }
            }
            _ => {
                if is_major {
                    &self.major_latin
                } else {
                    &self.minor_latin
                }
            }
        }
    }
}

fn parse_font_collection(
    group: &XmlElement,
    latin: &mut String,
    ea: &mut String,
    cs: &mut String,
    scripts: &mut HashMap<String, String>,
) {
    for ch in group.child_elements() {
        let Some(tf) = ch.attr("typeface").filter(|s| !s.is_empty()) else {
            continue;
        };
        match ch.local_name() {
            "latin" => *latin = tf.to_string(),
            "ea" => *ea = tf.to_string(),
            "cs" => *cs = tf.to_string(),
            "font" => {
                if let Some(sc) = ch.attr("script").filter(|s| !s.is_empty()) {
                    scripts.insert(sc.to_string(), tf.to_string());
                }
            }
            _ => {}
        }
    }
}

/// Effect primitive summarized from DrawingML `a:effectLst` inside `a:fmtScheme`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ThemeEffectPrimitive {
    OuterShadow {
        blur_rad_emu: i64,
        dist_emu: i64,
        dir_60000th_deg: i32,
        color_hex: String,
    },
    InnerShadow {
        blur_rad_emu: i64,
        dist_emu: i64,
        color_hex: String,
    },
    Glow {
        rad_emu: i64,
        color_hex: String,
    },
    SoftEdge {
        rad_emu: i64,
    },
    Reflection {
        blur_rad_emu: i64,
        dist_emu: i64,
    },
}

/// Style slot within `a:fmtScheme/a:effectStyleLst`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ThemeEffectStyle {
    pub effects: Vec<ThemeEffectPrimitive>,
}

/// Line style summary within `a:fmtScheme/a:lnStyleLst`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeLineStyle {
    pub width_emu: i64,
    pub dash_preset: String,
    pub cap: String,
}

/// Parsed DrawingML `a:fmtScheme` supporting indexed fill, line, and effect style cascades.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ThemeFormatScheme {
    pub name: String,
    pub line_styles: Vec<ThemeLineStyle>,
    pub effect_styles: Vec<ThemeEffectStyle>,
}

impl ThemeFormatScheme {
    /// Parses `a:fmtScheme` from a theme XML root, resolving effect colors against `palette`.
    pub fn parse_theme_root(root: &XmlElement, palette: &ThemePalette) -> Self {
        let mut scheme = Self::default();
        let mut stack = vec![root];
        while let Some(el) = stack.pop() {
            if el.local_name() == "fmtScheme" {
                scheme.name = el.attr("name").unwrap_or("").to_string();
                for ch in el.child_elements() {
                    if ch.local_name() == "lnStyleLst" {
                        scheme.line_styles = parse_line_style_list(ch);
                    } else if ch.local_name() == "effectStyleLst" {
                        scheme.effect_styles = parse_effect_style_list(ch, palette);
                    }
                }
                return scheme;
            }
            for ch in el.child_elements() {
                stack.push(ch);
            }
        }
        scheme
    }

    /// Looks up a 1-based DrawingML `effectRef/@idx` style (`idx == 0` means no effect).
    pub fn effect_style_by_idx(&self, idx_1based: usize) -> Option<&ThemeEffectStyle> {
        if idx_1based == 0 {
            return None;
        }
        self.effect_styles.get(idx_1based - 1)
    }

    /// Looks up a 1-based DrawingML `lnRef/@idx` line style.
    pub fn line_style_by_idx(&self, idx_1based: usize) -> Option<&ThemeLineStyle> {
        if idx_1based == 0 {
            return None;
        }
        self.line_styles.get(idx_1based - 1)
    }
}

fn parse_line_style_list(lst: &XmlElement) -> Vec<ThemeLineStyle> {
    let mut out = Vec::new();
    for ln in lst.child_elements() {
        if ln.local_name() != "ln" {
            continue;
        }
        let width_emu = ln
            .attr("w")
            .and_then(|s| s.parse::<i64>().ok())
            .unwrap_or(12700);
        let cap = ln.attr("cap").unwrap_or("flat").to_string();
        let dash_preset = ln
            .child_elements()
            .find(|c| c.local_name() == "prstDash")
            .and_then(|c| c.attr("val"))
            .unwrap_or("solid")
            .to_string();
        out.push(ThemeLineStyle {
            width_emu,
            dash_preset,
            cap,
        });
    }
    out
}

fn parse_effect_style_list(lst: &XmlElement, palette: &ThemePalette) -> Vec<ThemeEffectStyle> {
    let mut out = Vec::new();
    for es in lst.child_elements() {
        if es.local_name() != "effectStyle" {
            continue;
        }
        let mut effects = Vec::new();
        for ch in es.child_elements() {
            if ch.local_name() == "effectLst" {
                for ef in ch.child_elements() {
                    if let Some(prim) = parse_effect_primitive(ef, palette) {
                        effects.push(prim);
                    }
                }
            }
        }
        out.push(ThemeEffectStyle { effects });
    }
    out
}

fn parse_effect_primitive(el: &XmlElement, palette: &ThemePalette) -> Option<ThemeEffectPrimitive> {
    let i64_attr = |k: &str| el.attr(k).and_then(|s| s.parse::<i64>().ok()).unwrap_or(0);
    let i32_attr = |k: &str| el.attr(k).and_then(|s| s.parse::<i32>().ok()).unwrap_or(0);
    match el.local_name() {
        "outerShdw" => Some(ThemeEffectPrimitive::OuterShadow {
            blur_rad_emu: i64_attr("blurRad"),
            dist_emu: i64_attr("dist"),
            dir_60000th_deg: i32_attr("dir"),
            color_hex: resolve_effect_color(el, palette),
        }),
        "innerShdw" => Some(ThemeEffectPrimitive::InnerShadow {
            blur_rad_emu: i64_attr("blurRad"),
            dist_emu: i64_attr("dist"),
            color_hex: resolve_effect_color(el, palette),
        }),
        "glow" => Some(ThemeEffectPrimitive::Glow {
            rad_emu: i64_attr("rad"),
            color_hex: resolve_effect_color(el, palette),
        }),
        "softEdge" => Some(ThemeEffectPrimitive::SoftEdge {
            rad_emu: i64_attr("rad"),
        }),
        "reflection" => Some(ThemeEffectPrimitive::Reflection {
            blur_rad_emu: i64_attr("blurRad"),
            dist_emu: i64_attr("dist"),
        }),
        _ => None,
    }
}

fn resolve_effect_color(el: &XmlElement, palette: &ThemePalette) -> String {
    for c in el.child_elements() {
        let base_rgb = match c.local_name() {
            "srgbClr" => c.attr("val").and_then(parse_rgb6_bytes),
            "schemeClr" => c
                .attr("val")
                .and_then(|k| palette.colors.get(canonical_scheme_slot(k)).copied()),
            _ => None,
        };
        if let Some(rgb) = base_rgb {
            let ops = parse_color_transform_ops(c);
            return apply_color_transforms(rgb, &ops).to_hex6();
        }
    }
    "000000".to_string()
}
