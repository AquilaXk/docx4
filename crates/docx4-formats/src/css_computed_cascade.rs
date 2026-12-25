// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::BTreeMap;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ComputedCssStyle {
    pub font_family: Option<String>,
    pub font_size_hps: Option<i32>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub underline: Option<bool>,
    pub color_hex: Option<String>,
    pub text_align: Option<String>,
    pub margin_top_twip: Option<i32>,
    pub margin_bottom_twip: Option<i32>,
}

pub fn parse_css_length_twip(raw: &str) -> Option<i32> {
    let s = raw.trim().to_ascii_lowercase();
    if let Some(v) = s.strip_suffix("pt") {
        return v
            .trim()
            .parse::<f64>()
            .ok()
            .map(|f| (f * 20.0).round() as i32);
    }
    if let Some(v) = s.strip_suffix("px") {
        return v
            .trim()
            .parse::<f64>()
            .ok()
            .map(|f| (f * 15.0).round() as i32);
    }
    if let Some(v) = s.strip_suffix("in") {
        return v
            .trim()
            .parse::<f64>()
            .ok()
            .map(|f| (f * 1440.0).round() as i32);
    }
    if let Some(v) = s.strip_suffix("cm") {
        return v
            .trim()
            .parse::<f64>()
            .ok()
            .map(|f| (f * 1440.0 / 2.54).round() as i32);
    }
    if let Some(v) = s.strip_suffix("mm") {
        return v
            .trim()
            .parse::<f64>()
            .ok()
            .map(|f| (f * 1440.0 / 25.4).round() as i32);
    }
    s.parse::<f64>().ok().map(|f| (f * 20.0).round() as i32)
}

pub fn normalize_css_color_hex(raw: &str) -> Option<String> {
    let s = raw.trim().to_ascii_lowercase();
    if let Some(h) = s.strip_prefix('#') {
        if h.len() == 6 && h.chars().all(|c| c.is_ascii_hexdigit()) {
            return Some(h.to_ascii_uppercase());
        }
        if h.len() == 3 && h.chars().all(|c| c.is_ascii_hexdigit()) {
            let mut out = String::with_capacity(6);
            for ch in h.chars() {
                out.push(ch.to_ascii_uppercase());
                out.push(ch.to_ascii_uppercase());
            }
            return Some(out);
        }
    }
    if let Some(inner) = s.strip_prefix("rgb(").and_then(|x| x.strip_suffix(')')) {
        let parts: Vec<u8> = inner
            .split(',')
            .filter_map(|p| p.trim().parse::<u8>().ok())
            .collect();
        if parts.len() == 3 {
            return Some(format!("{:02X}{:02X}{:02X}", parts[0], parts[1], parts[2]));
        }
    }
    match s.as_str() {
        "black" => Some("000000".to_string()),
        "white" => Some("FFFFFF".to_string()),
        "red" => Some("FF0000".to_string()),
        "blue" => Some("0000FF".to_string()),
        "green" => Some("008000".to_string()),
        "navy" => Some("000080".to_string()),
        "gray" | "grey" => Some("808080".to_string()),
        _ => None,
    }
}

pub fn parse_inline_css_declarations(style_attr: &str) -> ComputedCssStyle {
    let mut out = ComputedCssStyle::default();
    for decl in style_attr.split(';') {
        let (k_raw, v_raw) = match decl.split_once(':') {
            Some((k_raw, v_raw)) => (k_raw, v_raw),
            _ => {
                continue;
            }
        };
        let k = k_raw.trim().to_ascii_lowercase();
        let v = v_raw.trim();
        match k.as_str() {
            "font-family" => {
                let first = v
                    .split(',')
                    .next()
                    .unwrap_or(v)
                    .trim()
                    .trim_matches(|c| c == '\'' || c == '"');
                if !first.is_empty() {
                    out.font_family = Some(first.to_string());
                }
            }
            "font-size" => {
                if let Some(tw) = parse_css_length_twip(v) {
                    out.font_size_hps = Some((tw / 10).max(2));
                }
            }
            "font-weight" => {
                let vl = v.to_ascii_lowercase();
                out.bold =
                    Some(vl == "bold" || vl.parse::<u32>().map(|n| n >= 600).unwrap_or(false));
            }
            "font-style" => {
                let vl = v.to_ascii_lowercase();
                out.italic = Some(vl == "italic" || vl == "oblique");
            }
            "text-decoration" => {
                out.underline = Some(v.to_ascii_lowercase().contains("underline"));
            }
            "color" => {
                out.color_hex = normalize_css_color_hex(v);
            }
            "text-align" => {
                out.text_align = Some(v.to_ascii_lowercase());
            }
            "margin-top" => {
                out.margin_top_twip = parse_css_length_twip(v);
            }
            "margin-bottom" => {
                out.margin_bottom_twip = parse_css_length_twip(v);
            }
            _ => {}
        }
    }
    out
}

pub fn parse_css_stylesheet_classes(css_text: &str) -> BTreeMap<String, ComputedCssStyle> {
    let mut map = BTreeMap::new();
    for rule in css_text.split('}') {
        let (sel, body) = match rule.split_once('{') {
            Some((sel, body)) => (sel, body),
            _ => {
                continue;
            }
        };
        let parsed = parse_inline_css_declarations(body);
        for s in sel.split(',') {
            let key = s.trim().trim_start_matches('.').to_string();
            if !key.is_empty() {
                map.insert(key, parsed.clone());
            }
        }
    }
    map
}
