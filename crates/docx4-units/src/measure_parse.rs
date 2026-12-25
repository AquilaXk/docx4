// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::{EighthPt, Emu, HalfPt, Line240, Pct50, Twip};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ParsedLength {
    Twips(Twip),
    Emus(Emu),
    Percent(f64),
    RelativeEm(f64),
    Auto,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RgbaColor8 {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl RgbaColor8 {
    pub const BLACK: Self = Self {
        r: 0,
        g: 0,
        b: 0,
        a: 255,
    };
    pub const WHITE: Self = Self {
        r: 255,
        g: 255,
        b: 255,
        a: 255,
    };
    pub const TRANSPARENT: Self = Self {
        r: 0,
        g: 0,
        b: 0,
        a: 0,
    };

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    pub fn to_hex6(self) -> String {
        format!("{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }

    pub fn to_css_rgba(self) -> String {
        if self.a == 255 {
            format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
        } else {
            let alpha = (self.a as f64) / 255.0;
            format!("rgba({}, {}, {}, {:.3})", self.r, self.g, self.b, alpha)
        }
    }

    pub fn apply_tint_pct(self, tint_0_to_100_000: i32) -> Self {
        let t = (tint_0_to_100_000.clamp(0, 100_000) as f64) / 100_000.0;
        let mix = |c: u8| -> u8 {
            let cf = (c as f64) / 255.0;
            let out = cf * t + (1.0 - t);
            (out * 255.0).round().clamp(0.0, 255.0) as u8
        };
        Self {
            r: mix(self.r),
            g: mix(self.g),
            b: mix(self.b),
            a: self.a,
        }
    }

    pub fn apply_shade_pct(self, shade_0_to_100_000: i32) -> Self {
        let s = (shade_0_to_100_000.clamp(0, 100_000) as f64) / 100_000.0;
        let mix = |c: u8| -> u8 { (((c as f64) * s).round().clamp(0.0, 255.0)) as u8 };
        Self {
            r: mix(self.r),
            g: mix(self.g),
            b: mix(self.b),
            a: self.a,
        }
    }

    pub fn apply_lum_mod_off(self, lum_mod_100k: Option<i32>, lum_off_100k: Option<i32>) -> Self {
        let (h, s, mut l) = rgb_to_hsl(self.r, self.g, self.b);
        if let Some(m) = lum_mod_100k {
            l *= (m as f64) / 100_000.0;
        }
        if let Some(o) = lum_off_100k {
            l += (o as f64) / 100_000.0;
        }
        let (r, g, b) = hsl_to_rgb(h, s, l.clamp(0.0, 1.0));
        Self { r, g, b, a: self.a }
    }
}

pub fn rgb_to_hsl(r: u8, g: u8, b: u8) -> (f64, f64, f64) {
    let rf = (r as f64) / 255.0;
    let gf = (g as f64) / 255.0;
    let bf = (b as f64) / 255.0;
    let max_c = rf.max(gf).max(bf);
    let min_c = rf.min(gf).min(bf);
    let l = (max_c + min_c) * 0.5;
    let delta = max_c - min_c;
    if delta <= 1e-9 {
        return (0.0, 0.0, l);
    }
    let s = if l > 0.5 {
        delta / (2.0 - max_c - min_c)
    } else {
        delta / (max_c + min_c)
    };
    let mut h = if (max_c - rf).abs() <= 1e-9 {
        (gf - bf) / delta + if gf < bf { 6.0 } else { 0.0 }
    } else if (max_c - gf).abs() <= 1e-9 {
        (bf - rf) / delta + 2.0
    } else {
        (rf - gf) / delta + 4.0
    };
    h *= 60.0;
    (h, s.clamp(0.0, 1.0), l.clamp(0.0, 1.0))
}

pub fn hsl_to_rgb(h_deg: f64, s: f64, l: f64) -> (u8, u8, u8) {
    if s <= 1e-9 {
        let v = (l * 255.0).round().clamp(0.0, 255.0) as u8;
        return (v, v, v);
    }
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;
    let hk = (h_deg.rem_euclid(360.0)) / 360.0;
    let hue_to_ch = |mut t: f64| -> u8 {
        if t < 0.0 {
            t += 1.0;
        }
        if t > 1.0 {
            t -= 1.0;
        }
        let val = if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        };
        (val * 255.0).round().clamp(0.0, 255.0) as u8
    };
    (
        hue_to_ch(hk + 1.0 / 3.0),
        hue_to_ch(hk),
        hue_to_ch(hk - 1.0 / 3.0),
    )
}

pub fn parse_universal_length_to_twip(
    raw: &str,
    default_unit_is_twip: bool,
    base_font_twip: Twip,
) -> Option<Twip> {
    match parse_universal_length(raw, default_unit_is_twip)? {
        ParsedLength::Twips(t) => Some(t),
        ParsedLength::Emus(e) => Some(Twip(
            ((e.0 + 317) / 635).clamp(i32::MIN as i64, i32::MAX as i64) as i32,
        )),
        ParsedLength::RelativeEm(em) => Some(Twip(((base_font_twip.0 as f64) * em).round() as i32)),
        ParsedLength::Percent(_) | ParsedLength::Auto => None,
    }
}

pub fn parse_universal_length(raw: &str, bare_is_twip: bool) -> Option<ParsedLength> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if s.eq_ignore_ascii_case("auto") || s.eq_ignore_ascii_case("nil") {
        return Some(ParsedLength::Auto);
    }
    let split_idx = s
        .find(|c: char| !c.is_ascii_digit() && c != '.' && c != '-' && c != '+')
        .unwrap_or(s.len());
    let num_part = s[..split_idx].trim();
    let unit_part = s[split_idx..].trim();
    let val: f64 = num_part.parse().ok()?;
    if !val.is_finite() {
        return None;
    }

    let twips_f64 = match unit_part.to_ascii_lowercase().as_str() {
        "" => {
            if bare_is_twip {
                val
            } else {
                val * 20.0
            }
        }
        "dxa" | "twip" | "twips" => val,
        "pt" => val * 20.0,
        "in" => val * 1440.0,
        "cm" => val * (1440.0 / 2.54),
        "mm" => val * (1440.0 / 25.4),
        "pc" | "pi" => val * 240.0,
        "px" => val * 15.0,
        "hps" => val * 10.0,
        "emu" => {
            let emu = val.round().clamp(i64::MIN as f64, i64::MAX as f64) as i64;
            return Some(ParsedLength::Emus(Emu(emu)));
        }
        "%" => return Some(ParsedLength::Percent(val)),
        "em" | "rem" => return Some(ParsedLength::RelativeEm(val)),
        _ => return None,
    };
    let clamped = twips_f64.round().clamp(i32::MIN as f64, i32::MAX as f64) as i32;
    Some(ParsedLength::Twips(Twip(clamped)))
}

pub fn parse_ooxml_emu_measure(raw: &str) -> Option<Emu> {
    let s = raw.trim();
    if let Ok(v) = s.parse::<i64>() {
        return Some(Emu(v));
    }
    match parse_universal_length(s, false)? {
        ParsedLength::Emus(e) => Some(e),
        ParsedLength::Twips(t) => Some(t.to_emu()),
        _ => None,
    }
}

pub fn parse_ooxml_hps_measure(raw: &str) -> Option<HalfPt> {
    let s = raw.trim();
    if let Ok(v) = s.parse::<i32>() {
        return Some(HalfPt(v));
    }
    let tw = parse_universal_length_to_twip(s, false, Twip(220))?;
    Some(HalfPt((tw.0 + 5) / 10))
}

pub fn parse_ooxml_eighth_pt(raw: &str) -> Option<EighthPt> {
    let s = raw.trim();
    if let Ok(v) = s.parse::<i32>() {
        return Some(EighthPt(v));
    }
    let tw = parse_universal_length_to_twip(s, false, Twip(220))?;
    Some(EighthPt(((tw.0 as f64) / 2.5).round() as i32))
}

pub fn parse_ooxml_pct50(raw: &str) -> Option<Pct50> {
    let s = raw.trim();
    if let Some(stripped) = s.strip_suffix('%') {
        let f: f64 = stripped.trim().parse().ok()?;
        return Some(Pct50((f * 50.0).round() as i32));
    }
    s.parse::<i32>().ok().map(Pct50)
}

pub fn parse_ooxml_line240(raw: &str) -> Option<Line240> {
    let s = raw.trim();
    if let Some(stripped) = s.strip_suffix('%') {
        let f: f64 = stripped.trim().parse().ok()?;
        return Some(Line240(((f / 100.0) * 240.0).round() as i32));
    }
    s.parse::<i32>().ok().map(Line240)
}

pub fn parse_angle_to_degrees(raw: &str, bare_is_60000ths: bool) -> Option<f64> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if let Some(v) = s.strip_suffix("deg") {
        return v.trim().parse::<f64>().ok();
    }
    if let Some(v) = s.strip_suffix("grad") {
        return v.trim().parse::<f64>().ok().map(|g| g * 0.9);
    }
    if let Some(v) = s.strip_suffix("rad") {
        return v.trim().parse::<f64>().ok().map(f64::to_degrees);
    }
    if let Some(v) = s.strip_suffix("turn") {
        return v.trim().parse::<f64>().ok().map(|t| t * 360.0);
    }
    if let Some(v) = s.strip_suffix('f') {
        return v.trim().parse::<f64>().ok().map(|fixed| fixed / 65536.0);
    }
    let val: f64 = s.parse().ok()?;
    if bare_is_60000ths {
        Some(val / 60_000.0)
    } else {
        Some(val)
    }
}

pub fn degrees_to_ooxml_60000ths(deg: f64) -> i64 {
    (deg * 60_000.0).round() as i64
}

pub fn parse_color_spec(raw: &str) -> Option<RgbaColor8> {
    let s = raw.trim();
    if s.is_empty() || s.eq_ignore_ascii_case("auto") || s.eq_ignore_ascii_case("none") {
        return None;
    }
    if s.eq_ignore_ascii_case("transparent") {
        return Some(RgbaColor8::TRANSPARENT);
    }
    let hex_cand = s.strip_prefix('#').unwrap_or(s);
    if hex_cand.len() == 6 && hex_cand.bytes().all(|b| b.is_ascii_hexdigit()) {
        let r = u8::from_str_radix(&hex_cand[0..2], 16).ok()?;
        let g = u8::from_str_radix(&hex_cand[2..4], 16).ok()?;
        let b = u8::from_str_radix(&hex_cand[4..6], 16).ok()?;
        return Some(RgbaColor8::rgb(r, g, b));
    }
    if hex_cand.len() == 3 && hex_cand.bytes().all(|b| b.is_ascii_hexdigit()) {
        let nib = |idx: usize| -> Option<u8> {
            let v = u8::from_str_radix(&hex_cand[idx..idx + 1], 16).ok()?;
            Some((v << 4) | v)
        };
        return Some(RgbaColor8::rgb(nib(0)?, nib(1)?, nib(2)?));
    }
    if hex_cand.len() == 8 && hex_cand.bytes().all(|b| b.is_ascii_hexdigit()) {
        let r = u8::from_str_radix(&hex_cand[0..2], 16).ok()?;
        let g = u8::from_str_radix(&hex_cand[2..4], 16).ok()?;
        let b = u8::from_str_radix(&hex_cand[4..6], 16).ok()?;
        let a = u8::from_str_radix(&hex_cand[6..8], 16).ok()?;
        return Some(RgbaColor8 { r, g, b, a });
    }
    let lower = s.to_ascii_lowercase();
    if let Some(inner) = lower.strip_prefix("rgb(").and_then(|x| x.strip_suffix(')')) {
        let parts: Vec<&str> = inner.split(',').collect();
        if parts.len() == 3 {
            let r = parse_rgb_channel(parts[0])?;
            let g = parse_rgb_channel(parts[1])?;
            let b = parse_rgb_channel(parts[2])?;
            return Some(RgbaColor8::rgb(r, g, b));
        }
    }
    if let Some(inner) = lower
        .strip_prefix("rgba(")
        .and_then(|x| x.strip_suffix(')'))
    {
        let parts: Vec<&str> = inner.split(',').collect();
        if parts.len() == 4 {
            let r = parse_rgb_channel(parts[0])?;
            let g = parse_rgb_channel(parts[1])?;
            let b = parse_rgb_channel(parts[2])?;
            let af: f64 = parts[3].trim().parse().ok()?;
            let a = (af.clamp(0.0, 1.0) * 255.0).round() as u8;
            return Some(RgbaColor8 { r, g, b, a });
        }
    }
    lookup_named_css_vml_color(&lower)
}

fn parse_rgb_channel(tok: &str) -> Option<u8> {
    let t = tok.trim();
    if let Some(p) = t.strip_suffix('%') {
        let f: f64 = p.trim().parse().ok()?;
        return Some(((f.clamp(0.0, 100.0) / 100.0) * 255.0).round() as u8);
    }
    let v: i32 = t.parse().ok()?;
    Some(v.clamp(0, 255) as u8)
}

pub fn lookup_named_css_vml_color(name: &str) -> Option<RgbaColor8> {
    let (r, g, b) = match name {
        "black" => (0, 0, 0),
        "white" => (255, 255, 255),
        "red" => (255, 0, 0),
        "green" => (0, 128, 0),
        "lime" => (0, 255, 0),
        "blue" => (0, 0, 255),
        "navy" => (0, 0, 128),
        "teal" => (0, 128, 128),
        "aqua" | "cyan" => (0, 255, 255),
        "yellow" => (255, 255, 0),
        "olive" => (128, 128, 0),
        "maroon" => (128, 0, 0),
        "purple" => (128, 0, 128),
        "fuchsia" | "magenta" => (255, 0, 255),
        "silver" | "lightgray" | "lightgrey" => (192, 192, 192),
        "gray" | "grey" => (128, 128, 128),
        "darkgray" | "darkgrey" => (169, 169, 169),
        "orange" => (255, 165, 0),
        "darkred" => (139, 0, 0),
        "darkblue" => (0, 0, 139),
        "darkgreen" => (0, 100, 0),
        "gold" => (255, 215, 0),
        "brown" => (165, 42, 42),
        _ => return None,
    };
    Some(RgbaColor8::rgb(r, g, b))
}

pub fn format_twip_as_pt(twip: Twip) -> String {
    if twip.0 % 20 == 0 {
        format!("{}pt", twip.0 / 20)
    } else {
        format!("{:.2}pt", (twip.0 as f64) / 20.0)
    }
}

pub fn format_twip_as_mm(twip: Twip) -> String {
    let mm = (twip.0 as f64) * 25.4 / 1440.0;
    format!("{:.2}mm", mm)
}
