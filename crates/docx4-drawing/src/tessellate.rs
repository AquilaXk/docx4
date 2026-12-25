// SPDX-License-Identifier: MIT OR Apache-2.0
//! Preset geometry tessellation and polygon/polyline hit-testing.

use crate::*;
use docx4_units::{PointTwip, Twip};

/// Tessellates a `ShapeGeometry` (preset, extended preset, connector, or custom path) into local Twip contours.
pub fn tessellate_shape_geometry(
    geom: &ShapeGeometry,
    w_twip: Twip,
    h_twip: Twip,
    fill_hex: &Option<String>,
    stroke_opt: &Option<StrokeStyleSpec>,
) -> Vec<TessellatedContour> {
    let stroke_tuple = stroke_opt
        .as_ref()
        .map(|s| (s.color_hex.clone(), s.width_twip, s.dash));
    let w = w_twip.0.max(1);
    let h = h_twip.0.max(1);

    match geom {
        ShapeGeometry::Preset { kind, adjustments } => {
            let adj_lookup = |name: &str, def_val: i32| -> i32 {
                adjustments
                    .iter()
                    .find(|(k, _)| k == name)
                    .map(|(_, v)| *v)
                    .unwrap_or(def_val)
            };
            let pts = match kind {
                PresetGeomKind::Rect | PresetGeomKind::FlowChartProcess => vec![
                    PointTwip::new(0, 0),
                    PointTwip::new(w, 0),
                    PointTwip::new(w, h),
                    PointTwip::new(0, h),
                ],
                PresetGeomKind::RoundRect | PresetGeomKind::FlowChartTerminator => {
                    let def_adj = if *kind == PresetGeomKind::FlowChartTerminator {
                        50_000
                    } else {
                        16_667
                    };
                    let adj = adj_lookup("adj", def_adj).clamp(0, 50_000);
                    let r = (((w.min(h) as i64) * (adj as i64)) / 100_000) as i32;
                    tessellate_rounded_rect_points(w, h, r)
                }
                PresetGeomKind::Ellipse => tessellate_ellipse_points(w, h, 28),
                PresetGeomKind::Diamond | PresetGeomKind::FlowChartDecision => vec![
                    PointTwip::new(w / 2, 0),
                    PointTwip::new(w, h / 2),
                    PointTwip::new(w / 2, h),
                    PointTwip::new(0, h / 2),
                ],
                PresetGeomKind::Triangle => {
                    let adj = adj_lookup("adj", 50_000).clamp(0, 100_000);
                    let apex = (((w as i64) * (adj as i64)) / 100_000) as i32;
                    vec![
                        PointTwip::new(apex, 0),
                        PointTwip::new(w, h),
                        PointTwip::new(0, h),
                    ]
                }
                PresetGeomKind::RightTriangle => vec![
                    PointTwip::new(0, 0),
                    PointTwip::new(w, h),
                    PointTwip::new(0, h),
                ],
                PresetGeomKind::Parallelogram | PresetGeomKind::FlowChartData => {
                    let adj = adj_lookup("adj", 20_000).clamp(0, 45_000);
                    let dx =
                        (((w.min(h) as i64) * (adj as i64)) / 100_000).max(w as i64 / 7) as i32;
                    vec![
                        PointTwip::new(dx, 0),
                        PointTwip::new(w, 0),
                        PointTwip::new(w - dx, h),
                        PointTwip::new(0, h),
                    ]
                }
                PresetGeomKind::Hexagon => {
                    let dx = (w / 5).max(1);
                    vec![
                        PointTwip::new(dx, 0),
                        PointTwip::new(w - dx, 0),
                        PointTwip::new(w, h / 2),
                        PointTwip::new(w - dx, h),
                        PointTwip::new(dx, h),
                        PointTwip::new(0, h / 2),
                    ]
                }
                PresetGeomKind::Chevron => {
                    let adj = adj_lookup("adj", 25_000).clamp(5_000, 50_000);
                    let notch = (((w as i64) * (adj as i64)) / 100_000) as i32;
                    vec![
                        PointTwip::new(0, 0),
                        PointTwip::new(w - notch, 0),
                        PointTwip::new(w, h / 2),
                        PointTwip::new(w - notch, h),
                        PointTwip::new(0, h),
                        PointTwip::new(notch, h / 2),
                    ]
                }
                PresetGeomKind::RightArrow => {
                    let adj1 = adj_lookup("adj1", 50_000).clamp(10_000, 90_000);
                    let adj2 = adj_lookup("adj2", 50_000).clamp(10_000, 90_000);
                    let shaft_half = (((h as i64) * (adj1 as i64)) / 200_000) as i32;
                    let head_len = ((((h.min(w)) as i64) * (adj2 as i64)) / 100_000)
                        .clamp(1, (w - 1).max(1) as i64) as i32;
                    let y_top = (h / 2 - shaft_half).max(0);
                    let y_bot = (h / 2 + shaft_half).min(h);
                    let x_neck = (w - head_len).max(0);
                    vec![
                        PointTwip::new(0, y_top),
                        PointTwip::new(x_neck, y_top),
                        PointTwip::new(x_neck, 0),
                        PointTwip::new(w, h / 2),
                        PointTwip::new(x_neck, h),
                        PointTwip::new(x_neck, y_bot),
                        PointTwip::new(0, y_bot),
                    ]
                }
                PresetGeomKind::LeftArrow => {
                    let mut pts = tessellate_shape_geometry(
                        &ShapeGeometry::Preset {
                            kind: PresetGeomKind::RightArrow,
                            adjustments: adjustments.clone(),
                        },
                        w_twip,
                        h_twip,
                        fill_hex,
                        stroke_opt,
                    )
                    .remove(0)
                    .points;
                    for p in &mut pts {
                        p.x = Twip(w - p.x.0);
                    }
                    pts.reverse();
                    pts
                }
                PresetGeomKind::UpArrow => {
                    let shaft_half = (w * 26) / 100;
                    let head_len = (h * 38 / 100).min(w);
                    let x_l = w / 2 - shaft_half;
                    let x_r = w / 2 + shaft_half;
                    vec![
                        PointTwip::new(w / 2, 0),
                        PointTwip::new(w, head_len),
                        PointTwip::new(x_r, head_len),
                        PointTwip::new(x_r, h),
                        PointTwip::new(x_l, h),
                        PointTwip::new(x_l, head_len),
                        PointTwip::new(0, head_len),
                    ]
                }
                PresetGeomKind::DownArrow => {
                    let shaft_half = (w * 26) / 100;
                    let head_len = (h * 38 / 100).min(w);
                    let y_neck = (h - head_len).max(0);
                    let x_l = w / 2 - shaft_half;
                    let x_r = w / 2 + shaft_half;
                    vec![
                        PointTwip::new(x_l, 0),
                        PointTwip::new(x_r, 0),
                        PointTwip::new(x_r, y_neck),
                        PointTwip::new(w, y_neck),
                        PointTwip::new(w / 2, h),
                        PointTwip::new(0, y_neck),
                        PointTwip::new(x_l, y_neck),
                    ]
                }
                PresetGeomKind::LeftRightArrow => {
                    let shaft_half = (h * 25) / 100;
                    let head_len = (h * 55 / 100).min(w / 3).max(1);
                    let y_t = h / 2 - shaft_half;
                    let y_b = h / 2 + shaft_half;
                    vec![
                        PointTwip::new(0, h / 2),
                        PointTwip::new(head_len, 0),
                        PointTwip::new(head_len, y_t),
                        PointTwip::new(w - head_len, y_t),
                        PointTwip::new(w - head_len, 0),
                        PointTwip::new(w, h / 2),
                        PointTwip::new(w - head_len, h),
                        PointTwip::new(w - head_len, y_b),
                        PointTwip::new(head_len, y_b),
                        PointTwip::new(head_len, h),
                    ]
                }
                PresetGeomKind::UpDownArrow => {
                    let shaft_half = (w * 25) / 100;
                    let head_len = (w * 55 / 100).min(h / 3).max(1);
                    let x_l = w / 2 - shaft_half;
                    let x_r = w / 2 + shaft_half;
                    vec![
                        PointTwip::new(w / 2, 0),
                        PointTwip::new(w, head_len),
                        PointTwip::new(x_r, head_len),
                        PointTwip::new(x_r, h - head_len),
                        PointTwip::new(w, h - head_len),
                        PointTwip::new(w / 2, h),
                        PointTwip::new(0, h - head_len),
                        PointTwip::new(x_l, h - head_len),
                        PointTwip::new(x_l, head_len),
                        PointTwip::new(0, head_len),
                    ]
                }
                PresetGeomKind::NotchedRightArrow => {
                    let shaft_half = (h * 26) / 100;
                    let head_len = (h * 52 / 100).min(w / 2);
                    let notch = head_len / 2;
                    let y_t = h / 2 - shaft_half;
                    let y_b = h / 2 + shaft_half;
                    let x_n = (w - head_len).max(0);
                    vec![
                        PointTwip::new(0, y_t),
                        PointTwip::new(x_n, y_t),
                        PointTwip::new(x_n, 0),
                        PointTwip::new(w, h / 2),
                        PointTwip::new(x_n, h),
                        PointTwip::new(x_n, y_b),
                        PointTwip::new(0, y_b),
                        PointTwip::new(notch, h / 2),
                    ]
                }
                PresetGeomKind::BentArrow => {
                    let th = (w.min(h) * 24 / 100).max(20);
                    let head_len = (th * 16 / 10).min(w / 2);
                    let head_half = (th * 9 / 10).max(th / 2 + 10);
                    let cy = (head_half).min(h / 2);
                    let x_neck = (w - head_len).max(th);
                    vec![
                        PointTwip::new(0, h),
                        PointTwip::new(0, (cy - th / 2).max(0)),
                        PointTwip::new(x_neck, (cy - th / 2).max(0)),
                        PointTwip::new(x_neck, (cy - head_half).max(0)),
                        PointTwip::new(w, cy),
                        PointTwip::new(x_neck, (cy + head_half).min(h)),
                        PointTwip::new(x_neck, (cy + th / 2).min(h)),
                        PointTwip::new(th, (cy + th / 2).min(h)),
                        PointTwip::new(th, h),
                    ]
                }
                PresetGeomKind::WedgeRectCallout => {
                    let body_h = (h * 78 / 100).max(20);
                    vec![
                        PointTwip::new(0, 0),
                        PointTwip::new(w, 0),
                        PointTwip::new(w, body_h),
                        PointTwip::new((w * 42) / 100, body_h),
                        PointTwip::new((w * 20) / 100, h),
                        PointTwip::new((w * 26) / 100, body_h),
                        PointTwip::new(0, body_h),
                    ]
                }
                PresetGeomKind::Line | PresetGeomKind::StraightConnector1 => {
                    return vec![TessellatedContour {
                        points: tessellate_connector_topology(
                            ConnectorTopology::Straight,
                            w_twip.0,
                            h_twip.0,
                            adjustments,
                        ),
                        closed: false,
                        fill_hex: None,
                        stroke: stroke_tuple,
                    }];
                }
                PresetGeomKind::BentConnector3 => {
                    return vec![TessellatedContour {
                        points: tessellate_connector_topology(
                            ConnectorTopology::Bent3,
                            w_twip.0,
                            h_twip.0,
                            adjustments,
                        ),
                        closed: false,
                        fill_hex: None,
                        stroke: stroke_tuple,
                    }];
                }
                PresetGeomKind::Connector(topo) => {
                    return vec![TessellatedContour {
                        points: tessellate_connector_topology(
                            *topo,
                            w_twip.0,
                            h_twip.0,
                            adjustments,
                        ),
                        closed: false,
                        fill_hex: None,
                        stroke: stroke_tuple,
                    }];
                }
                PresetGeomKind::Extended(ext) => {
                    return tessellate_extended_preset(
                        *ext,
                        adjustments,
                        w_twip,
                        h_twip,
                        fill_hex,
                        stroke_opt,
                    );
                }
            };
            vec![TessellatedContour {
                points: pts,
                closed: true,
                fill_hex: fill_hex.clone(),
                stroke: stroke_tuple,
            }]
        }
        ShapeGeometry::Custom { paths } => {
            let mut out = Vec::new();
            for sp in paths {
                let cw = sp.coord_w.max(1);
                let ch = sp.coord_h.max(1);
                let map_pt = |px: i64, py: i64| -> PointTwip {
                    PointTwip::new(
                        (((px * (w as i64)) + cw / 2) / cw) as i32,
                        (((py * (h as i64)) + ch / 2) / ch) as i32,
                    )
                };
                let mut cur_pts: Vec<PointTwip> = Vec::new();
                let mut closed = false;
                for cmd in &sp.cmds {
                    match *cmd {
                        CustomPathCmd::MoveTo(x, y) => {
                            if cur_pts.len() >= 2 {
                                out.push(TessellatedContour {
                                    points: std::mem::take(&mut cur_pts),
                                    closed,
                                    fill_hex: if closed && sp.fill {
                                        fill_hex.clone()
                                    } else {
                                        None
                                    },
                                    stroke: if sp.stroke {
                                        stroke_tuple.clone()
                                    } else {
                                        None
                                    },
                                });
                                closed = false;
                            }
                            cur_pts.clear();
                            cur_pts.push(map_pt(x, y));
                        }
                        CustomPathCmd::LineTo(x, y) => {
                            cur_pts.push(map_pt(x, y));
                        }
                        CustomPathCmd::QuadBezTo { cx, cy, x, y } => {
                            let p0 = cur_pts.last().copied().unwrap_or(PointTwip::new(0, 0));
                            let pc = map_pt(cx, cy);
                            let p1 = map_pt(x, y);
                            for step in 1..=8 {
                                let t = (step as f64) / 8.0;
                                let inv = 1.0 - t;
                                let qx = inv * inv * (p0.x.0 as f64)
                                    + 2.0 * inv * t * (pc.x.0 as f64)
                                    + t * t * (p1.x.0 as f64);
                                let qy = inv * inv * (p0.y.0 as f64)
                                    + 2.0 * inv * t * (pc.y.0 as f64)
                                    + t * t * (p1.y.0 as f64);
                                cur_pts.push(PointTwip::new(qx.round() as i32, qy.round() as i32));
                            }
                        }
                        CustomPathCmd::CubicBezTo {
                            c1x,
                            c1y,
                            c2x,
                            c2y,
                            x,
                            y,
                        } => {
                            let p0 = cur_pts.last().copied().unwrap_or(PointTwip::new(0, 0));
                            let p1 = map_pt(c1x, c1y);
                            let p2 = map_pt(c2x, c2y);
                            let p3 = map_pt(x, y);
                            for step in 1..=10 {
                                let t = (step as f64) / 10.0;
                                let inv = 1.0 - t;
                                let bx = inv * inv * inv * (p0.x.0 as f64)
                                    + 3.0 * inv * inv * t * (p1.x.0 as f64)
                                    + 3.0 * inv * t * t * (p2.x.0 as f64)
                                    + t * t * t * (p3.x.0 as f64);
                                let by = inv * inv * inv * (p0.y.0 as f64)
                                    + 3.0 * inv * inv * t * (p1.y.0 as f64)
                                    + 3.0 * inv * t * t * (p2.y.0 as f64)
                                    + t * t * t * (p3.y.0 as f64);
                                cur_pts.push(PointTwip::new(bx.round() as i32, by.round() as i32));
                            }
                        }
                        CustomPathCmd::Close => {
                            closed = true;
                        }
                    }
                }
                if cur_pts.len() >= 2 {
                    out.push(TessellatedContour {
                        points: cur_pts,
                        closed,
                        fill_hex: if closed && sp.fill {
                            fill_hex.clone()
                        } else {
                            None
                        },
                        stroke: if sp.stroke {
                            stroke_tuple.clone()
                        } else {
                            None
                        },
                    });
                }
            }
            out
        }
    }
}

pub(crate) fn tessellate_rounded_rect_points(w: i32, h: i32, radius: i32) -> Vec<PointTwip> {
    let r = radius.clamp(0, w.min(h) / 2);
    if r <= 8 {
        return vec![
            PointTwip::new(0, 0),
            PointTwip::new(w, 0),
            PointTwip::new(w, h),
            PointTwip::new(0, h),
        ];
    }
    let mut pts = Vec::with_capacity(20);
    let corners = [
        (w - r, r, 270i64, 360i64),
        (w - r, h - r, 0, 90),
        (r, h - r, 90, 180),
        (r, r, 180, 270),
    ];
    for &(cx, cy, a0, a1) in &corners {
        for s in 0..=4 {
            let deg = a0 + ((a1 - a0) * s) / 4;
            let (sin_q16, cos_q16) = sin_cos_ooxml_60k_q16(deg * 60_000);
            let px = cx + (((r as i64) * cos_q16 + 32_768) >> 16) as i32;
            let py = cy + (((r as i64) * sin_q16 + 32_768) >> 16) as i32;
            pts.push(PointTwip::new(px, py));
        }
    }
    pts
}

fn tessellate_ellipse_points(w: i32, h: i32, steps: usize) -> Vec<PointTwip> {
    let cx = w / 2;
    let cy = h / 2;
    let rx = (w - cx).max(1) as i64;
    let ry = (h - cy).max(1) as i64;
    let mut pts = Vec::with_capacity(steps);
    for i in 0..steps {
        let angle_60k = ((i as i64) * 360 * 60_000) / (steps as i64);
        let (sin_q16, cos_q16) = sin_cos_ooxml_60k_q16(angle_60k);
        let px = cx + (((rx * cos_q16) + 32_768) >> 16) as i32;
        let py = cy + (((ry * sin_q16) + 32_768) >> 16) as i32;
        pts.push(PointTwip::new(px, py));
    }
    pts
}

pub(crate) fn parse_cust_geom_paths(
    cust_el: &XmlElement,
    def_w: Twip,
    def_h: Twip,
) -> Vec<CustomSubPath> {
    let mut out = Vec::new();
    let path_lst = match cust_el
        .child_elements()
        .find(|c| c.local_name() == "pathLst")
    {
        Some(v) => v,
        None => {
            return out;
        }
    };

    for p_el in path_lst.child_elements() {
        if p_el.local_name() != "path" {
            continue;
        }
        let coord_w = p_el
            .attr("w")
            .and_then(|v| v.parse::<i64>().ok())
            .unwrap_or_else(|| def_w.to_emu().0.max(1));
        let coord_h = p_el
            .attr("h")
            .and_then(|v| v.parse::<i64>().ok())
            .unwrap_or_else(|| def_h.to_emu().0.max(1));
        let stroke = p_el.attr("stroke") != Some("0") && p_el.attr("stroke") != Some("false");
        let fill = p_el.attr("fill") != Some("none");

        let mut cmds = Vec::new();
        for cmd_el in p_el.child_elements() {
            match cmd_el.local_name() {
                "moveTo" => {
                    if let Some((x, y)) = parse_first_pt(cmd_el) {
                        cmds.push(CustomPathCmd::MoveTo(x, y));
                    }
                }
                "lnTo" => {
                    if let Some((x, y)) = parse_first_pt(cmd_el) {
                        cmds.push(CustomPathCmd::LineTo(x, y));
                    }
                }
                "quadBezTo" => {
                    let pts = parse_all_pts(cmd_el);
                    if pts.len() >= 2 {
                        cmds.push(CustomPathCmd::QuadBezTo {
                            cx: pts[0].0,
                            cy: pts[0].1,
                            x: pts[1].0,
                            y: pts[1].1,
                        });
                    }
                }
                "cubicBezTo" => {
                    let pts = parse_all_pts(cmd_el);
                    if pts.len() >= 3 {
                        cmds.push(CustomPathCmd::CubicBezTo {
                            c1x: pts[0].0,
                            c1y: pts[0].1,
                            c2x: pts[1].0,
                            c2y: pts[1].1,
                            x: pts[2].0,
                            y: pts[2].1,
                        });
                    }
                }
                "close" => cmds.push(CustomPathCmd::Close),
                _ => {}
            }
        }
        if !cmds.is_empty() {
            out.push(CustomSubPath {
                coord_w,
                coord_h,
                stroke,
                fill,
                cmds,
            });
        }
    }
    out
}

fn parse_first_pt(el: &XmlElement) -> Option<(i64, i64)> {
    parse_all_pts(el).into_iter().next()
}

fn parse_all_pts(el: &XmlElement) -> Vec<(i64, i64)> {
    let mut pts = Vec::new();
    for c in el.child_elements() {
        if c.local_name() == "pt" {
            let x = c.attr("x").and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
            let y = c.attr("y").and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
            pts.push((x, y));
        }
    }
    pts
}

pub(crate) fn parse_ln_element(ln_el: &XmlElement) -> (StrokeStyleSpec, bool) {
    let mut spec = StrokeStyleSpec::default();
    if let Some(w_emu) = ln_el.attr("w").and_then(|v| v.parse::<i64>().ok()) {
        spec.width_twip = Emu(w_emu).round_to_twip().max(Twip(10));
    }
    let mut no_fill = false;
    for lc in ln_el.child_elements() {
        match lc.local_name() {
            "noFill" => no_fill = true,
            "solidFill" => {
                if let Some(col) = extract_drawingml_color_hex(lc) {
                    spec.color_hex = col;
                }
            }
            "prstDash" => {
                if let Some(v) = lc.attr("val") {
                    spec.dash = DashPatternBits::from_ooxml_prst(v);
                }
            }
            "headEnd" => {
                spec.head_end = ArrowEndSpec {
                    kind: ArrowHeadKind::from_ooxml(lc.attr("type").unwrap_or("none")),
                    width_size: ArrowEndSize::from_ooxml(lc.attr("w")),
                    len_size: ArrowEndSize::from_ooxml(lc.attr("len")),
                };
            }
            "tailEnd" => {
                spec.tail_end = ArrowEndSpec {
                    kind: ArrowHeadKind::from_ooxml(lc.attr("type").unwrap_or("none")),
                    width_size: ArrowEndSize::from_ooxml(lc.attr("w")),
                    len_size: ArrowEndSize::from_ooxml(lc.attr("len")),
                };
            }
            _ => {}
        }
    }
    (spec, no_fill)
}

pub(crate) fn extract_drawingml_color_hex(fill_el: &XmlElement) -> Option<String> {
    parse_color_with_transforms(fill_el).map(RgbaColor::to_hex)
}

pub(crate) fn extract_first_gradient_stop_hex(grad_el: &XmlElement) -> Option<String> {
    for c in grad_el.child_elements() {
        if c.local_name() == "gsLst" {
            for gs in c.child_elements() {
                if gs.local_name() == "gs" {
                    if let Some(col) = extract_drawingml_color_hex(gs) {
                        return Some(col);
                    }
                }
            }
        }
    }
    None
}

pub(crate) fn parse_emu_attr(el: &XmlElement, attr: &str, default_val: Twip) -> Twip {
    el.attr(attr)
        .and_then(|v| v.parse::<i64>().ok())
        .map(|e| Emu(e).round_to_twip())
        .unwrap_or(default_val)
}

/// Exact integer non-zero winding number test in 2D Twip coordinates (`i64` cross-product, zero overflow).
pub fn point_in_polygon_nonzero(pt: PointTwip, poly: &[PointTwip]) -> bool {
    if poly.len() < 3 {
        return false;
    }
    let px = pt.x.0 as i64;
    let py = pt.y.0 as i64;
    let mut winding = 0i32;

    for i in 0..poly.len() {
        let a = poly[i];
        let b = poly[(i + 1) % poly.len()];
        let ax = a.x.0 as i64;
        let ay = a.y.0 as i64;
        let bx = b.x.0 as i64;
        let by = b.y.0 as i64;

        if ay <= py {
            if by > py {
                let is_left = (bx - ax) * (py - ay) - (px - ax) * (by - ay);
                if is_left > 0 {
                    winding += 1;
                }
            }
        } else if by <= py {
            let is_left = (bx - ax) * (py - ay) - (px - ax) * (by - ay);
            if is_left < 0 {
                winding -= 1;
            }
        }
    }
    winding != 0
}

pub fn min_dist_to_polyline(pt: PointTwip, pts: &[PointTwip], closed: bool) -> i32 {
    if pts.is_empty() {
        return i32::MAX;
    }
    if pts.len() == 1 {
        let dx = (pt.x.0 - pts[0].x.0) as f64;
        let dy = (pt.y.0 - pts[0].y.0) as f64;
        return (dx * dx + dy * dy).sqrt().round() as i32;
    }
    let mut best_sq = f64::MAX;
    let seg_count = if closed { pts.len() } else { pts.len() - 1 };
    for i in 0..seg_count {
        let a = pts[i];
        let b = pts[(i + 1) % pts.len()];
        let vx = (b.x.0 - a.x.0) as f64;
        let vy = (b.y.0 - a.y.0) as f64;
        let wx = (pt.x.0 - a.x.0) as f64;
        let wy = (pt.y.0 - a.y.0) as f64;
        let len_sq = vx * vx + vy * vy;
        let t = if len_sq <= 1e-6 {
            0.0
        } else {
            ((wx * vx + wy * vy) / len_sq).clamp(0.0, 1.0)
        };
        let dx = wx - t * vx;
        let dy = wy - t * vy;
        let d_sq = dx * dx + dy * dy;
        if d_sq < best_sq {
            best_sq = d_sq;
        }
    }
    best_sq.sqrt().round() as i32
}
