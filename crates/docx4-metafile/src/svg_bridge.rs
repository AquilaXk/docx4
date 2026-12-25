// SPDX-License-Identifier: MIT OR Apache-2.0
//! Bidirectional OOXML `asvg:svgBlip` SVG 1.1 Tiny/Basic vector bridge (`parse_svg_to_metafile`, `emit_metafile_to_svg`).

use crate::{
    BrushSpec, ColorRgba, FillRule, LineCapStyle, LineDashStyle, LineJoinStyle, MetafileCommand,
    MetafileError, MetafileFontSpec, MetafileFormat, MetafilePicture, PathVerb, PenSpec, PointF,
    RectF,
};

pub fn parse_svg_to_metafile(svg_text: &str) -> Result<MetafilePicture, MetafileError> {
    if !svg_text.contains("<svg") {
        return Err(MetafileError::MalformedHeader("missing <svg> root element"));
    }
    let mut bounds = RectF {
        left: 0.0,
        top: 0.0,
        right: 4000.0,
        bottom: 3000.0,
    };
    let mut commands = Vec::new();
    let mut pos = 0usize;
    let bytes = svg_text.as_bytes();
    let mut rec_cnt = 0usize;

    while let Some(rel_lt) = svg_text[pos..].find('<') {
        let lt = pos + rel_lt;
        if lt + 1 >= bytes.len() {
            break;
        }
        if svg_text[lt..].starts_with("<!--") {
            if let Some(end_c) = svg_text[lt + 4..].find("-->") {
                pos = lt + 4 + end_c + 3;
                continue;
            }
            break;
        }
        let gt = match svg_text[lt..].find('>') {
            Some(g) => lt + g,
            None => break,
        };
        let tag_body = svg_text[lt + 1..gt].trim();
        pos = gt + 1;
        if tag_body.starts_with('/') || tag_body.starts_with('?') || tag_body.starts_with('!') {
            continue;
        }
        rec_cnt += 1;
        let tag_clean = tag_body.trim_end_matches('/').trim();
        let name_end = tag_clean
            .find(|c: char| c.is_whitespace())
            .unwrap_or(tag_clean.len());
        let raw_name = &tag_clean[..name_end];
        let local = raw_name.rsplit(':').next().unwrap_or(raw_name);
        let attrs = &tag_clean[name_end..];

        match local {
            "svg" => {
                if let Some(vb) = attr_val(attrs, "viewBox") {
                    let nums = parse_float_list(vb);
                    if nums.len() >= 4 && nums[2] > 0.0 && nums[3] > 0.0 {
                        bounds = RectF {
                            left: nums[0] * 20.0,
                            top: nums[1] * 20.0,
                            right: (nums[0] + nums[2]) * 20.0,
                            bottom: (nums[1] + nums[3]) * 20.0,
                        };
                    }
                } else {
                    let w = attr_val(attrs, "width")
                        .and_then(parse_svg_len_twip)
                        .unwrap_or(4000.0);
                    let h = attr_val(attrs, "height")
                        .and_then(parse_svg_len_twip)
                        .unwrap_or(3000.0);
                    bounds = RectF {
                        left: 0.0,
                        top: 0.0,
                        right: w,
                        bottom: h,
                    };
                }
            }
            "rect" => {
                let x = attr_val(attrs, "x")
                    .and_then(parse_svg_len_twip)
                    .unwrap_or(0.0);
                let y = attr_val(attrs, "y")
                    .and_then(parse_svg_len_twip)
                    .unwrap_or(0.0);
                let w = attr_val(attrs, "width")
                    .and_then(parse_svg_len_twip)
                    .unwrap_or(0.0);
                let h = attr_val(attrs, "height")
                    .and_then(parse_svg_len_twip)
                    .unwrap_or(0.0);
                let rx = attr_val(attrs, "rx")
                    .and_then(parse_svg_len_twip)
                    .unwrap_or(0.0);
                let ry = attr_val(attrs, "ry")
                    .and_then(parse_svg_len_twip)
                    .unwrap_or(rx);
                let (pen, brush) = extract_svg_style(attrs);
                if w > 0.0 && h > 0.0 {
                    commands.push(MetafileCommand::DrawRect {
                        rect: RectF {
                            left: x,
                            top: y,
                            right: x + w,
                            bottom: y + h,
                        },
                        corner_rx: rx,
                        corner_ry: ry,
                        pen,
                        brush,
                    });
                }
            }
            "circle" => {
                let cx = attr_val(attrs, "cx")
                    .and_then(parse_svg_len_twip)
                    .unwrap_or(0.0);
                let cy = attr_val(attrs, "cy")
                    .and_then(parse_svg_len_twip)
                    .unwrap_or(0.0);
                let r = attr_val(attrs, "r")
                    .and_then(parse_svg_len_twip)
                    .unwrap_or(0.0);
                let (pen, brush) = extract_svg_style(attrs);
                if r > 0.0 {
                    commands.push(MetafileCommand::DrawEllipse {
                        rect: RectF {
                            left: cx - r,
                            top: cy - r,
                            right: cx + r,
                            bottom: cy + r,
                        },
                        pen,
                        brush,
                    });
                }
            }
            "ellipse" => {
                let cx = attr_val(attrs, "cx")
                    .and_then(parse_svg_len_twip)
                    .unwrap_or(0.0);
                let cy = attr_val(attrs, "cy")
                    .and_then(parse_svg_len_twip)
                    .unwrap_or(0.0);
                let rx = attr_val(attrs, "rx")
                    .and_then(parse_svg_len_twip)
                    .unwrap_or(0.0);
                let ry = attr_val(attrs, "ry")
                    .and_then(parse_svg_len_twip)
                    .unwrap_or(0.0);
                let (pen, brush) = extract_svg_style(attrs);
                if rx > 0.0 && ry > 0.0 {
                    commands.push(MetafileCommand::DrawEllipse {
                        rect: RectF {
                            left: cx - rx,
                            top: cy - ry,
                            right: cx + rx,
                            bottom: cy + ry,
                        },
                        pen,
                        brush,
                    });
                }
            }
            "line" => {
                let x1 = attr_val(attrs, "x1")
                    .and_then(parse_svg_len_twip)
                    .unwrap_or(0.0);
                let y1 = attr_val(attrs, "y1")
                    .and_then(parse_svg_len_twip)
                    .unwrap_or(0.0);
                let x2 = attr_val(attrs, "x2")
                    .and_then(parse_svg_len_twip)
                    .unwrap_or(0.0);
                let y2 = attr_val(attrs, "y2")
                    .and_then(parse_svg_len_twip)
                    .unwrap_or(0.0);
                let (pen, _) = extract_svg_style(attrs);
                commands.push(MetafileCommand::DrawPolygon {
                    points: vec![PointF { x: x1, y: y1 }, PointF { x: x2, y: y2 }],
                    closed: false,
                    pen: pen.or_else(|| Some(PenSpec::default())),
                    brush: None,
                    fill_rule: FillRule::EvenOdd,
                });
            }
            "polygon" | "polyline" => {
                if let Some(pts_s) = attr_val(attrs, "points") {
                    let nums = parse_float_list(pts_s);
                    let mut pts = Vec::with_capacity(nums.len() / 2);
                    let mut k = 0;
                    while k + 1 < nums.len() {
                        pts.push(PointF {
                            x: nums[k] * 20.0,
                            y: nums[k + 1] * 20.0,
                        });
                        k += 2;
                    }
                    let closed = local == "polygon";
                    let (pen, brush) = extract_svg_style(attrs);
                    commands.push(MetafileCommand::DrawPolygon {
                        points: pts,
                        closed,
                        pen,
                        brush: if closed { brush } else { None },
                        fill_rule: FillRule::EvenOdd,
                    });
                }
            }
            "path" => {
                if let Some(d_str) = attr_val(attrs, "d") {
                    let verbs = parse_svg_path_d(d_str, 20.0);
                    let (pen, brush) = extract_svg_style(attrs);
                    let rule = if attr_val(attrs, "fill-rule") == Some("evenodd") {
                        FillRule::EvenOdd
                    } else {
                        FillRule::NonZeroWinding
                    };
                    if !verbs.is_empty() {
                        commands.push(MetafileCommand::DrawPath {
                            verbs,
                            pen,
                            brush,
                            fill_rule: rule,
                        });
                    }
                }
            }
            "text" if !tag_body.trim_end().ends_with('/') => {
                let x = attr_val(attrs, "x")
                    .and_then(parse_svg_len_twip)
                    .unwrap_or(0.0);
                let y = attr_val(attrs, "y")
                    .and_then(parse_svg_len_twip)
                    .unwrap_or(240.0);
                let fs = attr_val(attrs, "font-size")
                    .and_then(parse_svg_len_twip)
                    .unwrap_or(240.0);
                let (_, brush) = extract_svg_style(attrs);
                let color = match brush {
                    Some(BrushSpec::Solid(c)) => c,
                    _ => ColorRgba::BLACK,
                };
                if let Some(close_rel) = svg_text[pos..].find("</") {
                    let content = svg_text[pos..pos + close_rel].trim().to_string();
                    if !content.is_empty() {
                        commands.push(MetafileCommand::DrawText {
                            origin: PointF {
                                x,
                                y: (y - fs * 0.8).max(0.0),
                            },
                            text: content,
                            font: MetafileFontSpec {
                                size_twip: fs,
                                ..MetafileFontSpec::default()
                            },
                            color,
                            bg: None,
                        });
                    }
                }
            }
            _ => {}
        }
    }

    Ok(MetafilePicture {
        format: MetafileFormat::Emf,
        bounds_twip: bounds,
        commands,
        record_count: rec_cnt,
    })
}

fn attr_val<'a>(attrs: &'a str, key: &str) -> Option<&'a str> {
    let mut search_from = 0usize;
    while let Some(rel) = attrs[search_from..].find(key) {
        let idx = search_from + rel;
        let prev_ok = idx == 0 || attrs.as_bytes()[idx - 1].is_ascii_whitespace();
        let after = &attrs[idx + key.len()..].trim_start();
        if prev_ok && after.starts_with('=') {
            let val_s = after[1..].trim_start();
            if let Some(q) = val_s.chars().next() {
                if q == '"' || q == '\'' {
                    if let Some(end_q) = val_s[1..].find(q) {
                        return Some(&val_s[1..1 + end_q]);
                    }
                }
            }
        }
        search_from = idx + key.len();
    }
    None
}

fn parse_svg_len_twip(s: &str) -> Option<f32> {
    let st = s.trim();
    if let Some(v) = st.strip_suffix("pt") {
        v.trim().parse::<f32>().ok().map(|x| x * 20.0)
    } else if let Some(v) = st.strip_suffix("px") {
        v.trim().parse::<f32>().ok().map(|x| x * 20.0)
    } else if let Some(v) = st.strip_suffix("in") {
        v.trim().parse::<f32>().ok().map(|x| x * 1440.0)
    } else if let Some(v) = st.strip_suffix("mm") {
        v.trim().parse::<f32>().ok().map(|x| x * (1440.0 / 25.4))
    } else {
        st.parse::<f32>().ok().map(|x| x * 20.0)
    }
}

fn parse_float_list(s: &str) -> Vec<f32> {
    s.split(|c: char| c.is_whitespace() || c == ',')
        .filter(|t| !t.is_empty())
        .filter_map(|t| t.parse::<f32>().ok())
        .collect()
}

fn parse_svg_color(s: &str) -> Option<ColorRgba> {
    let t = s.trim();
    if t.eq_ignore_ascii_case("none") || t.eq_ignore_ascii_case("transparent") {
        return None;
    }
    if let Some(hex) = t.strip_prefix('#') {
        if hex.len() == 6 {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            return Some(ColorRgba { r, g, b, a: 255 });
        } else if hex.len() == 3 {
            let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
            let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
            let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
            return Some(ColorRgba { r, g, b, a: 255 });
        }
    }
    match t.to_ascii_lowercase().as_str() {
        "black" => Some(ColorRgba::BLACK),
        "white" => Some(ColorRgba::WHITE),
        "red" => Some(ColorRgba {
            r: 220,
            g: 38,
            b: 38,
            a: 255,
        }),
        "green" => Some(ColorRgba {
            r: 22,
            g: 163,
            b: 74,
            a: 255,
        }),
        "blue" => Some(ColorRgba {
            r: 37,
            g: 99,
            b: 235,
            a: 255,
        }),
        "gray" | "grey" => Some(ColorRgba {
            r: 128,
            g: 128,
            b: 128,
            a: 255,
        }),
        "yellow" => Some(ColorRgba {
            r: 250,
            g: 204,
            b: 21,
            a: 255,
        }),
        "orange" => Some(ColorRgba {
            r: 249,
            g: 115,
            b: 22,
            a: 255,
        }),
        "navy" => Some(ColorRgba {
            r: 30,
            g: 58,
            b: 138,
            a: 255,
        }),
        _ => Some(ColorRgba::BLACK),
    }
}

fn extract_svg_style(attrs: &str) -> (Option<PenSpec>, Option<BrushSpec>) {
    let fill_raw = attr_val(attrs, "fill");
    let stroke_raw = attr_val(attrs, "stroke");
    let sw = attr_val(attrs, "stroke-width")
        .and_then(parse_svg_len_twip)
        .unwrap_or(20.0);

    let brush = match fill_raw {
        Some(f) => parse_svg_color(f).map(BrushSpec::Solid),
        None => Some(BrushSpec::Solid(ColorRgba::BLACK)),
    };
    let pen = stroke_raw.and_then(parse_svg_color).map(|c| PenSpec {
        style: LineDashStyle::Solid,
        width_twip: sw.max(5.0),
        color: c,
        cap: LineCapStyle::Round,
        join: LineJoinStyle::Round,
    });
    (pen, brush)
}

pub fn parse_svg_path_d(d: &str, scale: f32) -> Vec<PathVerb> {
    let mut tokens = Vec::new();
    let chars: Vec<char> = d.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        if c.is_ascii_alphabetic() {
            tokens.push(c.to_string());
            i += 1;
        } else if c == '-' || c == '+' || c == '.' || c.is_ascii_digit() {
            let start = i;
            if chars[i] == '-' || chars[i] == '+' {
                i += 1;
            }
            let mut seen_dot = false;
            while i < chars.len() {
                if chars[i].is_ascii_digit() {
                    i += 1;
                } else if chars[i] == '.' && !seen_dot {
                    seen_dot = true;
                    i += 1;
                } else if (chars[i] == 'e' || chars[i] == 'E') && i + 1 < chars.len() {
                    i += 1;
                    if chars[i] == '-' || chars[i] == '+' {
                        i += 1;
                    }
                } else {
                    break;
                }
            }
            let s: String = chars[start..i].iter().collect();
            tokens.push(s);
        } else {
            i += 1;
        }
    }

    let mut verbs = Vec::new();
    let mut cur = PointF { x: 0.0, y: 0.0 };
    let mut sub_start = cur;
    let mut cmd = 'M';
    let mut ti = 0usize;

    let next_f = |idx: &mut usize, toks: &[String]| -> Option<f32> {
        if *idx < toks.len()
            && !toks[*idx]
                .chars()
                .next()
                .unwrap_or(' ')
                .is_ascii_alphabetic()
        {
            let v = toks[*idx].parse::<f32>().ok()?;
            *idx += 1;
            Some(v)
        } else {
            None
        }
    };

    while ti < tokens.len() {
        let fc = tokens[ti].chars().next().unwrap_or(' ');
        if fc.is_ascii_alphabetic() {
            cmd = fc;
            ti += 1;
        }
        match cmd {
            'M' | 'm' => {
                if let (Some(x), Some(y)) = (next_f(&mut ti, &tokens), next_f(&mut ti, &tokens)) {
                    let pt = if cmd == 'm' {
                        PointF {
                            x: cur.x + x * scale,
                            y: cur.y + y * scale,
                        }
                    } else {
                        PointF {
                            x: x * scale,
                            y: y * scale,
                        }
                    };
                    cur = pt;
                    sub_start = pt;
                    verbs.push(PathVerb::MoveTo(pt));
                    cmd = if cmd == 'm' { 'l' } else { 'L' };
                } else {
                    break;
                }
            }
            'L' | 'l' => {
                if let (Some(x), Some(y)) = (next_f(&mut ti, &tokens), next_f(&mut ti, &tokens)) {
                    let pt = if cmd == 'l' {
                        PointF {
                            x: cur.x + x * scale,
                            y: cur.y + y * scale,
                        }
                    } else {
                        PointF {
                            x: x * scale,
                            y: y * scale,
                        }
                    };
                    cur = pt;
                    verbs.push(PathVerb::LineTo(pt));
                } else {
                    break;
                }
            }
            'H' | 'h' => {
                if let Some(x) = next_f(&mut ti, &tokens) {
                    let nx = if cmd == 'h' {
                        cur.x + x * scale
                    } else {
                        x * scale
                    };
                    cur.x = nx;
                    verbs.push(PathVerb::LineTo(cur));
                } else {
                    break;
                }
            }
            'V' | 'v' => {
                if let Some(y) = next_f(&mut ti, &tokens) {
                    let ny = if cmd == 'v' {
                        cur.y + y * scale
                    } else {
                        y * scale
                    };
                    cur.y = ny;
                    verbs.push(PathVerb::LineTo(cur));
                } else {
                    break;
                }
            }
            'C' | 'c' => {
                if let (Some(x1), Some(y1), Some(x2), Some(y2), Some(x), Some(y)) = (
                    next_f(&mut ti, &tokens),
                    next_f(&mut ti, &tokens),
                    next_f(&mut ti, &tokens),
                    next_f(&mut ti, &tokens),
                    next_f(&mut ti, &tokens),
                    next_f(&mut ti, &tokens),
                ) {
                    let (p1, p2, p3) = if cmd == 'c' {
                        (
                            PointF {
                                x: cur.x + x1 * scale,
                                y: cur.y + y1 * scale,
                            },
                            PointF {
                                x: cur.x + x2 * scale,
                                y: cur.y + y2 * scale,
                            },
                            PointF {
                                x: cur.x + x * scale,
                                y: cur.y + y * scale,
                            },
                        )
                    } else {
                        (
                            PointF {
                                x: x1 * scale,
                                y: y1 * scale,
                            },
                            PointF {
                                x: x2 * scale,
                                y: y2 * scale,
                            },
                            PointF {
                                x: x * scale,
                                y: y * scale,
                            },
                        )
                    };
                    cur = p3;
                    verbs.push(PathVerb::CubicTo(p1, p2, p3));
                } else {
                    break;
                }
            }
            'Q' | 'q' => {
                if let (Some(qx), Some(qy), Some(x), Some(y)) = (
                    next_f(&mut ti, &tokens),
                    next_f(&mut ti, &tokens),
                    next_f(&mut ti, &tokens),
                    next_f(&mut ti, &tokens),
                ) {
                    let qp = if cmd == 'q' {
                        PointF {
                            x: cur.x + qx * scale,
                            y: cur.y + qy * scale,
                        }
                    } else {
                        PointF {
                            x: qx * scale,
                            y: qy * scale,
                        }
                    };
                    let ep = if cmd == 'q' {
                        PointF {
                            x: cur.x + x * scale,
                            y: cur.y + y * scale,
                        }
                    } else {
                        PointF {
                            x: x * scale,
                            y: y * scale,
                        }
                    };
                    let c1 = PointF {
                        x: cur.x + (2.0 / 3.0) * (qp.x - cur.x),
                        y: cur.y + (2.0 / 3.0) * (qp.y - cur.y),
                    };
                    let c2 = PointF {
                        x: ep.x + (2.0 / 3.0) * (qp.x - ep.x),
                        y: ep.y + (2.0 / 3.0) * (qp.y - ep.y),
                    };
                    cur = ep;
                    verbs.push(PathVerb::CubicTo(c1, c2, ep));
                } else {
                    break;
                }
            }
            'Z' | 'z' => {
                cur = sub_start;
                verbs.push(PathVerb::Close);
            }
            _ => {
                let _ = next_f(&mut ti, &tokens);
            }
        }
    }
    verbs
}

pub fn emit_metafile_to_svg(pic: &MetafilePicture) -> String {
    let w = (pic.bounds_twip.width() / 20.0).max(1.0);
    let h = (pic.bounds_twip.height() / 20.0).max(1.0);
    let ox = pic.bounds_twip.left;
    let oy = pic.bounds_twip.top;

    let mut svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {:.2} {:.2}\" width=\"{:.2}pt\" height=\"{:.2}pt\">\n",
        w, h, w, h
    );
    for cmd in &pic.commands {
        match cmd {
            MetafileCommand::DrawRect {
                rect,
                corner_rx,
                corner_ry,
                pen,
                brush,
            } => {
                svg.push_str(&format!(
                    "  <rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" rx=\"{:.2}\" ry=\"{:.2}\" {}/>\n",
                    (rect.left - ox) / 20.0,
                    (rect.top - oy) / 20.0,
                    rect.width() / 20.0,
                    rect.height() / 20.0,
                    corner_rx / 20.0,
                    corner_ry / 20.0,
                    svg_style_attrs(pen.as_ref(), brush.as_ref())
                ));
            }
            MetafileCommand::DrawEllipse { rect, pen, brush } => {
                let cx = ((rect.left + rect.right) * 0.5 - ox) / 20.0;
                let cy = ((rect.top + rect.bottom) * 0.5 - oy) / 20.0;
                svg.push_str(&format!(
                    "  <ellipse cx=\"{:.2}\" cy=\"{:.2}\" rx=\"{:.2}\" ry=\"{:.2}\" {}/>\n",
                    cx,
                    cy,
                    rect.width() / 40.0,
                    rect.height() / 40.0,
                    svg_style_attrs(pen.as_ref(), brush.as_ref())
                ));
            }
            MetafileCommand::DrawPolygon {
                points,
                closed,
                pen,
                brush,
                ..
            } if !points.is_empty() => {
                let tag = if *closed { "polygon" } else { "polyline" };
                let pts_s: Vec<String> = points
                    .iter()
                    .map(|p| format!("{:.2},{:.2}", (p.x - ox) / 20.0, (p.y - oy) / 20.0))
                    .collect();
                let eff_b = if *closed { brush.as_ref() } else { None };
                svg.push_str(&format!(
                    "  <{} points=\"{}\" {}/>\n",
                    tag,
                    pts_s.join(" "),
                    svg_style_attrs(pen.as_ref(), eff_b)
                ));
            }
            MetafileCommand::DrawPath {
                verbs, pen, brush, ..
            } if !verbs.is_empty() => {
                let mut d = String::new();
                for v in verbs {
                    match *v {
                        PathVerb::MoveTo(p) => d.push_str(&format!(
                            "M{:.2} {:.2} ",
                            (p.x - ox) / 20.0,
                            (p.y - oy) / 20.0
                        )),
                        PathVerb::LineTo(p) => d.push_str(&format!(
                            "L{:.2} {:.2} ",
                            (p.x - ox) / 20.0,
                            (p.y - oy) / 20.0
                        )),
                        PathVerb::CubicTo(a, b, c) => d.push_str(&format!(
                            "C{:.2} {:.2} {:.2} {:.2} {:.2} {:.2} ",
                            (a.x - ox) / 20.0,
                            (a.y - oy) / 20.0,
                            (b.x - ox) / 20.0,
                            (b.y - oy) / 20.0,
                            (c.x - ox) / 20.0,
                            (c.y - oy) / 20.0
                        )),
                        PathVerb::Close => d.push_str("Z "),
                    }
                }
                svg.push_str(&format!(
                    "  <path d=\"{}\" {}/>\n",
                    d.trim(),
                    svg_style_attrs(pen.as_ref(), brush.as_ref())
                ));
            }
            _ => {}
        }
    }
    svg.push_str("</svg>\n");
    svg
}

fn svg_style_attrs(pen: Option<&PenSpec>, brush: Option<&BrushSpec>) -> String {
    let fill = match brush {
        Some(BrushSpec::Solid(c)) => format!("#{:02X}{:02X}{:02X}", c.r, c.g, c.b),
        Some(BrushSpec::Hatch { fg, .. }) => format!("#{:02X}{:02X}{:02X}", fg.r, fg.g, fg.b),
        Some(BrushSpec::LinearGradient { c0, .. }) => {
            format!("#{:02X}{:02X}{:02X}", c0.r, c0.g, c0.b)
        }
        _ => "none".to_string(),
    };
    let (stroke, sw) = match pen {
        Some(p) if p.style != LineDashStyle::Null => (
            format!("#{:02X}{:02X}{:02X}", p.color.r, p.color.g, p.color.b),
            (p.width_twip / 20.0).max(0.5),
        ),
        _ => ("none".to_string(), 0.0),
    };
    format!(
        "fill=\"{}\" stroke=\"{}\" stroke-width=\"{:.2}\"",
        fill, stroke, sw
    )
}
