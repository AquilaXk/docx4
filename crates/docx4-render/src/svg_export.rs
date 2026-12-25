// SPDX-License-Identifier: MIT OR Apache-2.0
//! Pure-Rust SVG 1.1 vector exporter for laid-out `PageDisplayList` pages.

use std::fmt::Write as _;

use docx4_layout::{DrawCmd, PageDisplayList};
use docx4_units::Twip;

use crate::RgbaPixmap;

#[inline]
fn twip_to_pt(t: Twip) -> f64 {
    (t.0 as f64) / 20.0
}

fn escape_svg_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c if (c as u32) < 0x20 && c != '\t' && c != '\n' && c != '\r' => {}
            c => out.push(c),
        }
    }
    out
}

fn normalize_svg_color(hex: &str) -> (String, Option<f64>) {
    let trimmed = hex.trim().trim_start_matches('#');
    if trimmed.len() == 8 {
        let rgb = &trimmed[..6];
        let alpha = u8::from_str_radix(&trimmed[6..8], 16).unwrap_or(255);
        if alpha < 255 {
            return (format!("#{}", rgb), Some((alpha as f64) / 255.0));
        }
        return (format!("#{}", rgb), None);
    }
    if trimmed.len() == 6 {
        return (format!("#{}", trimmed), None);
    }
    ("#000000".to_string(), None)
}

const B64_ALPHA: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0];
        let b1 = if chunk.len() > 1 { chunk[1] } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] } else { 0 };
        out.push(B64_ALPHA[(b0 >> 2) as usize] as char);
        out.push(B64_ALPHA[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
        if chunk.len() > 1 {
            out.push(B64_ALPHA[(((b1 & 0x0F) << 2) | (b2 >> 6)) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(B64_ALPHA[(b2 & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

/// Serializes a single laid-out `PageDisplayList` to a self-contained SVG 1.1 document
/// in exact point (`pt`) coordinates.
pub fn render_page_to_svg(page: &PageDisplayList) -> String {
    let w_pt = twip_to_pt(page.width_twip).max(1.0);
    let h_pt = twip_to_pt(page.height_twip).max(1.0);
    let mut svg = String::with_capacity(4096);
    let _ = writeln!(svg, r##"<?xml version="1.0" encoding="UTF-8"?>"##);
    let _ = writeln!(
        svg,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{w:.2}pt" height="{h:.2}pt" viewBox="0 0 {w:.2} {h:.2}">"##,
        w = w_pt,
        h = h_pt
    );
    let _ = writeln!(
        svg,
        r##"  <rect x="0" y="0" width="{w:.2}" height="{h:.2}" fill="#FFFFFF"/>"##,
        w = w_pt,
        h = h_pt
    );

    for cmd in &page.commands {
        match cmd {
            DrawCmd::FillRect {
                x,
                y,
                w,
                h,
                rgba_hex,
            } => {
                let (color, opacity) = normalize_svg_color(rgba_hex);
                let op_attr = opacity
                    .map(|o| format!(" fill-opacity=\"{:.3}\"", o))
                    .unwrap_or_default();
                let _ = writeln!(
                    svg,
                    "  <rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" fill=\"{}\"{}/>",
                    twip_to_pt(*x),
                    twip_to_pt(*y),
                    twip_to_pt(*w).max(0.0),
                    twip_to_pt(*h).max(0.0),
                    color,
                    op_attr
                );
            }
            DrawCmd::StrokeRect {
                x,
                y,
                w,
                h,
                stroke_twip,
                rgba_hex,
            } => {
                let (color, opacity) = normalize_svg_color(rgba_hex);
                let op_attr = opacity
                    .map(|o| format!(" stroke-opacity=\"{:.3}\"", o))
                    .unwrap_or_default();
                let _ = writeln!(
                    svg,
                    "  <rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" fill=\"none\" stroke=\"{}\" stroke-width=\"{:.2}\"{}/>",
                    twip_to_pt(*x),
                    twip_to_pt(*y),
                    twip_to_pt(*w).max(0.0),
                    twip_to_pt(*h).max(0.0),
                    color,
                    twip_to_pt(*stroke_twip).max(0.25),
                    op_attr
                );
            }
            DrawCmd::FillRoundedRect {
                x,
                y,
                w,
                h,
                radius_twip,
                fill_hex,
                stroke_hex,
                stroke_twip,
            } => {
                let r = twip_to_pt(*radius_twip).max(0.0);
                let fill_attr = match fill_hex {
                    Some(fh) => {
                        let (c, op) = normalize_svg_color(fh);
                        match op {
                            Some(o) => format!("fill=\"{}\" fill-opacity=\"{:.3}\"", c, o),
                            None => format!("fill=\"{}\"", c),
                        }
                    }
                    None => "fill=\"none\"".to_string(),
                };
                let stroke_attr = match stroke_hex {
                    Some(sh) => {
                        let (c, op) = normalize_svg_color(sh);
                        let sw = twip_to_pt(*stroke_twip).max(0.25);
                        match op {
                            Some(o) => format!(
                                " stroke=\"{}\" stroke-width=\"{:.2}\" stroke-opacity=\"{:.3}\"",
                                c, sw, o
                            ),
                            None => format!(" stroke=\"{}\" stroke-width=\"{:.2}\"", c, sw),
                        }
                    }
                    None => String::new(),
                };
                let _ = writeln!(
                    svg,
                    "  <rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" rx=\"{:.2}\" ry=\"{:.2}\" {}{}/>",
                    twip_to_pt(*x),
                    twip_to_pt(*y),
                    twip_to_pt(*w).max(0.0),
                    twip_to_pt(*h).max(0.0),
                    r,
                    r,
                    fill_attr,
                    stroke_attr
                );
            }
            DrawCmd::DrawLine {
                x0,
                y0,
                x1,
                y1,
                stroke_twip,
                rgba_hex,
            } => {
                let (color, opacity) = normalize_svg_color(rgba_hex);
                let op_attr = opacity
                    .map(|o| format!(" stroke-opacity=\"{:.3}\"", o))
                    .unwrap_or_default();
                let _ = writeln!(
                    svg,
                    "  <line x1=\"{:.2}\" y1=\"{:.2}\" x2=\"{:.2}\" y2=\"{:.2}\" stroke=\"{}\" stroke-width=\"{:.2}\"{}/>",
                    twip_to_pt(*x0),
                    twip_to_pt(*y0),
                    twip_to_pt(*x1),
                    twip_to_pt(*y1),
                    color,
                    twip_to_pt(*stroke_twip).max(0.25),
                    op_attr
                );
            }
            DrawCmd::DrawGlyphCluster {
                font_family,
                size_hps,
                bold,
                italic,
                color_hex,
                x,
                baseline_y,
                text,
            } => {
                if text.is_empty() {
                    continue;
                }
                let (color, opacity) = normalize_svg_color(color_hex);
                let op_attr = opacity
                    .map(|o| format!(" fill-opacity=\"{:.3}\"", o))
                    .unwrap_or_default();
                let size_pt = (size_hps.0 as f64) / 2.0;
                let weight = if *bold { " font-weight=\"bold\"" } else { "" };
                let style = if *italic {
                    " font-style=\"italic\""
                } else {
                    ""
                };
                let _ = writeln!(
                    svg,
                    "  <text x=\"{:.2}\" y=\"{:.2}\" font-family=\"{}, sans-serif\" font-size=\"{:.2}\"{}{} fill=\"{}\"{} xml:space=\"preserve\">{}</text>",
                    twip_to_pt(*x),
                    twip_to_pt(*baseline_y),
                    escape_svg_text(font_family),
                    size_pt.max(1.0),
                    weight,
                    style,
                    color,
                    op_attr,
                    escape_svg_text(text)
                );
            }
            DrawCmd::FillPolygon { points, fill_hex } => {
                if points.len() < 3 {
                    continue;
                }
                let (color, opacity) = normalize_svg_color(fill_hex);
                let op_attr = opacity
                    .map(|o| format!(" fill-opacity=\"{:.3}\"", o))
                    .unwrap_or_default();
                let mut pts = String::new();
                for (i, pt) in points.iter().enumerate() {
                    if i > 0 {
                        pts.push(' ');
                    }
                    let _ = write!(pts, "{:.2},{:.2}", twip_to_pt(pt.x), twip_to_pt(pt.y));
                }
                let _ = writeln!(
                    svg,
                    "  <polygon points=\"{}\" fill=\"{}\"{}/>",
                    pts, color, op_attr
                );
            }
            DrawCmd::StrokePolyline {
                points,
                closed,
                stroke_twip,
                dash,
                rgba_hex,
            } => {
                if points.len() < 2 {
                    continue;
                }
                let (color, opacity) = normalize_svg_color(rgba_hex);
                let op_attr = opacity
                    .map(|o| format!(" stroke-opacity=\"{:.3}\"", o))
                    .unwrap_or_default();
                let dash_attr = if dash.0 != 0 && dash.0 != u16::MAX {
                    " stroke-dasharray=\"4,2\""
                } else {
                    ""
                };
                let mut pts = String::new();
                for (i, pt) in points.iter().enumerate() {
                    if i > 0 {
                        pts.push(' ');
                    }
                    let _ = write!(pts, "{:.2},{:.2}", twip_to_pt(pt.x), twip_to_pt(pt.y));
                }
                let tag = if *closed { "polygon" } else { "polyline" };
                let _ = writeln!(
                    svg,
                    "  <{} points=\"{}\" fill=\"none\" stroke=\"{}\" stroke-width=\"{:.2}\"{}{}/>",
                    tag,
                    pts,
                    color,
                    twip_to_pt(*stroke_twip).max(0.25),
                    dash_attr,
                    op_attr
                );
            }
            DrawCmd::DrawImage { x, y, w, h, image } => {
                let pix = RgbaPixmap {
                    width: image.width,
                    height: image.height,
                    pixels: image.rgba.clone(),
                };
                if let Ok(png) = pix.encode_png() {
                    let b64 = base64_encode(&png);
                    let _ = writeln!(
                        svg,
                        "  <image x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" href=\"data:image/png;base64,{}\"/>",
                        twip_to_pt(*x),
                        twip_to_pt(*y),
                        twip_to_pt(*w).max(1.0),
                        twip_to_pt(*h).max(1.0),
                        b64
                    );
                }
            }
        }
    }

    svg.push_str("</svg>\n");
    svg
}

#[cfg(test)]
mod tests {
    use super::*;
    use docx4_units::{HalfPt, PointTwip};

    #[test]
    fn svg_export_emits_valid_document_for_primitives_and_text() {
        let mut page = PageDisplayList {
            page_index: 0,
            width_twip: Twip(11906),
            height_twip: Twip(16838),
            commands: Vec::new(),
            placed_lines: Vec::new(),
            placed_shapes: Vec::new(),
            placed_charts: Vec::new(),
            placed_math_boxes: Vec::new(),
        };
        page.commands.push(DrawCmd::FillRect {
            x: Twip(1440),
            y: Twip(1440),
            w: Twip(4000),
            h: Twip(600),
            rgba_hex: "1F4E79".to_string(),
        });
        page.commands.push(DrawCmd::DrawGlyphCluster {
            font_family: "Carlito".to_string(),
            size_hps: HalfPt(24),
            bold: true,
            italic: false,
            color_hex: "FFFFFF".to_string(),
            x: Twip(1500),
            baseline_y: Twip(1800),
            text: "SVG & <Vector>".to_string(),
        });
        page.commands.push(DrawCmd::FillPolygon {
            points: vec![
                PointTwip::new(1440, 2400),
                PointTwip::new(2440, 2400),
                PointTwip::new(1940, 3000),
            ],
            fill_hex: "2563EB".to_string(),
        });
        let svg = render_page_to_svg(&page);
        assert!(svg.starts_with("<?xml version=\"1.0\""));
        assert!(svg.contains("<svg xmlns=\"http://www.w3.org/2000/svg\""));
        assert!(svg.contains("SVG &amp; &lt;Vector&gt;"));
        assert!(svg.contains("<polygon points="));
        assert!(svg.ends_with("</svg>\n"));
    }
}
