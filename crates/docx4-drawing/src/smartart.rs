// SPDX-License-Identifier: MIT OR Apache-2.0
//! SmartArt (`dsp:drawing` and `dgm:dataModel`) layout and plain-text extraction.

use crate::scene_parser::collect_group_node;
use crate::tessellate::{extract_drawingml_color_hex, tessellate_rounded_rect_points};
use crate::*;
use docx4_units::{AabbTwip, PointTwip, Twip};
use docx4_xml::XmlElement;

pub fn parse_smartart_dsp_drawing(
    root: &XmlElement,
    extent_w: Twip,
    extent_h: Twip,
) -> Option<DrawingScene> {
    let tree = if root.local_name() == "spTree" {
        root
    } else {
        root.child_elements()
            .find(|c| c.local_name() == "spTree")
            .unwrap_or(root)
    };

    let mut shapes = Vec::new();
    let mut flags = BlockSummaryMask::HAS_DRAWING | BlockSummaryMask::HAS_SMARTART;
    let mut next_id: u16 = 1;
    collect_group_node(
        tree,
        Affine2D::IDENTITY,
        None,
        0,
        &mut next_id,
        &mut flags,
        &mut shapes,
    );
    if shapes.is_empty() {
        return None;
    }

    let mut raw_dom = AabbTwip::EMPTY;
    for s in &shapes {
        raw_dom.expand_point(PointTwip {
            x: s.bounds.min_x,
            y: s.bounds.min_y,
        });
        raw_dom.expand_point(PointTwip {
            x: s.bounds.max_x,
            y: s.bounds.max_y,
        });
    }

    let target_w = extent_w.0.max(200);
    let target_h = extent_h.0.max(200);
    let raw_max_x = raw_dom.max_x.0.max(1);
    let raw_max_y = raw_dom.max_y.0.max(1);
    if raw_max_x > (target_w * 115) / 100 || raw_max_y > (target_h * 115) / 100 {
        let sx = (target_w as f64) / (raw_max_x as f64);
        let sy = (target_h as f64) / (raw_max_y as f64);
        let scale = sx.min(sy).clamp(0.05, 1.0);
        let scale_pt = |pt: PointTwip| -> PointTwip {
            PointTwip::new(
                ((pt.x.0 as f64) * scale).round() as i32,
                ((pt.y.0 as f64) * scale).round() as i32,
            )
        };
        for sh in &mut shapes {
            let mut nb = AabbTwip::EMPTY;
            for c in &mut sh.contours {
                for p in &mut c.points {
                    *p = scale_pt(*p);
                    nb.expand_point(*p);
                }
            }
            for (poly, _) in &mut sh.arrowhead_polygons {
                for p in poly {
                    *p = scale_pt(*p);
                    nb.expand_point(*p);
                }
            }
            for (pts, _, _) in &mut sh.open_arrow_strokes {
                for p in pts {
                    *p = scale_pt(*p);
                    nb.expand_point(*p);
                }
            }
            if let Some(tb) = &mut sh.textbox_rect {
                let p0 = scale_pt(PointTwip {
                    x: tb.min_x,
                    y: tb.min_y,
                });
                let p1 = scale_pt(PointTwip {
                    x: tb.max_x,
                    y: tb.max_y,
                });
                *tb = AabbTwip::from_points(&[p0, p1]);
                nb.expand_point(p0);
                nb.expand_point(p1);
            }
            if nb.min_x.0 <= nb.max_x.0 {
                sh.bounds = nb;
            }
        }
    }

    let mut domain = AabbTwip::from_xywh(Twip::ZERO, Twip::ZERO, extent_w, extent_h);
    for s in &shapes {
        domain.expand_point(PointTwip {
            x: s.bounds.min_x,
            y: s.bounds.min_y,
        });
        domain.expand_point(PointTwip {
            x: s.bounds.max_x,
            y: s.bounds.max_y,
        });
    }
    let padded_domain = domain.inflate(Twip(40));
    for s in &mut shapes {
        s.grid_mask64 = s.bounds.inflate(Twip(90)).occupancy_mask_8x8(padded_domain);
    }

    Some(DrawingScene {
        extent_width: extent_w,
        extent_height: extent_h,
        domain_bounds: padded_domain,
        summary_flags: flags,
        shapes,
    })
}

pub fn parse_smartart_dgm_data_model(
    root: &XmlElement,
    extent_w: Twip,
    extent_h: Twip,
) -> (Option<String>, Option<DrawingScene>) {
    let mut dsp_rel_id: Option<String> = None;
    let mut stack = vec![root];
    while let Some(el) = stack.pop() {
        if el.local_name() == "dataModelExt" {
            if let Some(rid) = el.attr("relId").or_else(|| el.attr("r:id")) {
                if !rid.is_empty() {
                    dsp_rel_id = Some(rid.to_string());
                }
            }
        }
        for c in el.child_elements() {
            stack.push(c);
        }
    }

    let tree_roots = parse_smartart_tree_from_data_model(root);
    if !tree_roots.is_empty() {
        let layout_kind = detect_smartart_layout_kind(root, &tree_roots);
        if layout_kind != SmartArtLayoutKind::ChevronProcess
            || tree_roots.iter().any(|r| !r.children.is_empty())
        {
            let model = SmartArtDiagramModel {
                layout: layout_kind,
                roots: tree_roots,
            };
            return (
                dsp_rel_id,
                compile_smartart_diagram(&model, extent_w, extent_h),
            );
        }
    }

    let mut node_labels: Vec<String> = Vec::new();
    if let Some(pt_lst) = root.child_elements().find(|c| c.local_name() == "ptLst") {
        for pt in pt_lst.child_elements() {
            if pt.local_name() != "pt" {
                continue;
            }
            let pt_type = pt.attr("type").unwrap_or("node");
            if matches!(pt_type, "doc" | "parTrans" | "sibTrans" | "pres") {
                continue;
            }
            if let Some(t_el) = pt.child_elements().find(|c| c.local_name() == "t") {
                let txt = extract_smartart_plain_tokens(t_el);
                if !txt.trim().is_empty() {
                    node_labels.push(txt.trim().to_string());
                }
            }
        }
    }

    if node_labels.is_empty() {
        return (dsp_rel_id, None);
    }

    let n = node_labels.len();
    let w = extent_w.0.max(1800);
    let h = extent_h.0.max(720);
    let arrow_slots = n.saturating_sub(1) as i32;
    let arrow_w = if arrow_slots > 0 {
        (w / ((n as i32) * 4)).clamp(140, 420)
    } else {
        0
    };
    let gap = if arrow_slots > 0 { 70 } else { 0 };
    let total_arrows_w = arrow_slots * (arrow_w + gap * 2);
    let box_w = ((w - total_arrows_w - 80) / (n as i32)).max(360);
    let box_h = ((h * 68) / 100).clamp(360, h - 80);
    let box_y = (h - box_h) / 2;

    let mut shapes = Vec::with_capacity(n * 2);
    let mut flags = BlockSummaryMask::HAS_DRAWING
        | BlockSummaryMask::HAS_SMARTART
        | BlockSummaryMask::HAS_TEXTBOX;
    if arrow_slots > 0 {
        flags |= BlockSummaryMask::HAS_VECTOR_ARROW;
    }

    let palette = ["2F5597", "2E75B6", "548235", "C55A11", "BF9000", "70AD47"];
    let mut cur_x = 40i32;

    for (i, label) in node_labels.iter().enumerate() {
        let col = palette[i % palette.len()];
        let pts = tessellate_rounded_rect_points(box_w, box_h, (box_h / 6).min(140))
            .into_iter()
            .map(|p| PointTwip::new(p.x.0 + cur_x, p.y.0 + box_y))
            .collect::<Vec<_>>();
        let bounds = AabbTwip::from_xywh(Twip(cur_x), Twip(box_y), Twip(box_w), Twip(box_h));

        let mut wp = XmlElement::new("w:p");
        let mut ppr = XmlElement::new("w:pPr");
        let mut jc = XmlElement::new("w:jc");
        jc.set_attr("w:val", "center");
        ppr.children.push(XmlNode::Element(jc));
        wp.children.push(XmlNode::Element(ppr));

        let mut wr = XmlElement::new("w:r");
        let mut rpr = XmlElement::new("w:rPr");
        rpr.children.push(XmlNode::Element(XmlElement::new("w:b")));
        let mut col_el = XmlElement::new("w:color");
        col_el.set_attr("w:val", "FFFFFF");
        rpr.children.push(XmlNode::Element(col_el));
        let mut sz_el = XmlElement::new("w:sz");
        let hps = ((box_h / 30).clamp(16, 24)).to_string();
        sz_el.set_attr("w:val", hps);
        rpr.children.push(XmlNode::Element(sz_el));
        wr.children.push(XmlNode::Element(rpr));

        let mut wt = XmlElement::new("w:t");
        wt.children.push(XmlNode::Text(label.clone()));
        wr.children.push(XmlNode::Element(wt));
        wp.children.push(XmlNode::Element(wr));

        shapes.push(FlattenedShape {
            shape_id: (i as u16) * 2 + 1,
            doc_pr_name: format!("SmartArtNode{}", i + 1),
            group_depth: 0,
            bounds,
            grid_mask64: 0,
            contours: vec![TessellatedContour {
                points: pts,
                closed: true,
                fill_hex: Some(col.to_string()),
                stroke: None,
            }],
            arrowhead_polygons: Vec::new(),
            open_arrow_strokes: Vec::new(),
            textbox_rect: Some(bounds),
            textbox: Some(TextboxPayload {
                inset_left: Twip(80),
                inset_top: Twip(48),
                inset_right: Twip(80),
                inset_bottom: Twip(48),
                v_anchor: TextboxVAnchor::Middle,
                wrap_text: true,
                paragraph_elements: vec![wp],
            }),
        });

        cur_x += box_w;
        if i + 1 < n {
            cur_x += gap;
            let ah = (box_h * 38 / 100).max(160);
            let ay = box_y + (box_h - ah) / 2;
            let mut arrow_contours = tessellate_shape_geometry(
                &ShapeGeometry::Preset {
                    kind: PresetGeomKind::RightArrow,
                    adjustments: Vec::new(),
                },
                Twip(arrow_w),
                Twip(ah),
                &Some("9DC3E6".to_string()),
                &None,
            );
            for c in &mut arrow_contours {
                for p in &mut c.points {
                    p.x.0 += cur_x;
                    p.y.0 += ay;
                }
            }
            let ab = AabbTwip::from_xywh(Twip(cur_x), Twip(ay), Twip(arrow_w), Twip(ah));
            shapes.push(FlattenedShape {
                shape_id: (i as u16) * 2 + 2,
                doc_pr_name: format!("SmartArtArrow{}", i + 1),
                group_depth: 0,
                bounds: ab,
                grid_mask64: 0,
                contours: arrow_contours,
                arrowhead_polygons: Vec::new(),
                open_arrow_strokes: Vec::new(),
                textbox_rect: None,
                textbox: None,
            });
            cur_x += arrow_w + gap;
        }
    }

    let domain = AabbTwip::from_xywh(Twip::ZERO, Twip::ZERO, Twip(w), Twip(h)).inflate(Twip(40));
    for s in &mut shapes {
        s.grid_mask64 = s.bounds.inflate(Twip(90)).occupancy_mask_8x8(domain);
    }

    (
        dsp_rel_id,
        Some(DrawingScene {
            extent_width: Twip(w),
            extent_height: Twip(h),
            domain_bounds: domain,
            summary_flags: flags,
            shapes,
        }),
    )
}

pub fn extract_smartart_plain_tokens(el: &XmlElement) -> String {
    let mut parts: Vec<String> = Vec::new();
    collect_drawingml_t_nodes(el, &mut parts);
    parts.join(" ")
}

fn collect_drawingml_t_nodes(el: &XmlElement, out: &mut Vec<String>) {
    if el.local_name() == "t" && el.child_elements().next().is_none() {
        let s = el.text_concat();
        if !s.trim().is_empty() {
            out.push(s.trim().to_string());
        }
        return;
    }
    for c in el.child_elements() {
        collect_drawingml_t_nodes(c, out);
    }
}

pub(crate) fn convert_drawingml_a_p_to_w_p(
    ap: &XmlElement,
    default_color_hex: Option<&str>,
    max_hps_fit: i32,
) -> Option<XmlElement> {
    let mut wp = XmlElement::new("w:p");
    let mut ppr = XmlElement::new("w:pPr");
    let mut jc_val = "left";
    if let Some(appr) = ap.child_elements().find(|c| c.local_name() == "pPr") {
        jc_val = match appr.attr("algn") {
            Some("ctr") => "center",
            Some("r") => "right",
            Some("just") => "both",
            _ => "left",
        };
    }
    let mut jc = XmlElement::new("w:jc");
    jc.set_attr("w:val", jc_val);
    ppr.children.push(XmlNode::Element(jc));
    let mut sp = XmlElement::new("w:spacing");
    sp.set_attr("w:after", "0");
    ppr.children.push(XmlNode::Element(sp));
    wp.children.push(XmlNode::Element(ppr));

    let mut emitted_any = false;
    for child in ap.child_elements() {
        match child.local_name() {
            "r" | "fld" => {
                let txt = child
                    .child_elements()
                    .find(|x| x.local_name() == "t")
                    .map(|x| x.text_concat())
                    .unwrap_or_default();
                if txt.is_empty() {
                    continue;
                }
                let mut wr = XmlElement::new("w:r");
                let mut rpr = XmlElement::new("w:rPr");
                let mut run_col = default_color_hex.map(str::to_string);
                let mut hps = 20i32.min(max_hps_fit);
                if let Some(arpr) = child.child_elements().find(|x| x.local_name() == "rPr") {
                    if matches!(arpr.attr("b"), Some("1" | "true")) {
                        rpr.children.push(XmlNode::Element(XmlElement::new("w:b")));
                    }
                    if matches!(arpr.attr("i"), Some("1" | "true")) {
                        rpr.children.push(XmlNode::Element(XmlElement::new("w:i")));
                    }
                    if let Some(sz_100) = arpr.attr("sz").and_then(|v| v.parse::<i32>().ok()) {
                        hps = ((sz_100 + 25) / 50).clamp(12, max_hps_fit);
                    }
                    if let Some(sf) = arpr
                        .child_elements()
                        .find(|x| x.local_name() == "solidFill")
                    {
                        if let Some(c) = extract_drawingml_color_hex(sf) {
                            run_col = Some(c);
                        }
                    }
                }
                let mut sz_el = XmlElement::new("w:sz");
                sz_el.set_attr("w:val", hps.to_string());
                rpr.children.push(XmlNode::Element(sz_el));
                if let Some(chx) = run_col {
                    let mut col_el = XmlElement::new("w:color");
                    col_el.set_attr("w:val", chx);
                    rpr.children.push(XmlNode::Element(col_el));
                }
                wr.children.push(XmlNode::Element(rpr));
                let mut wt = XmlElement::new("w:t");
                wt.children.push(XmlNode::Text(txt));
                wr.children.push(XmlNode::Element(wt));
                wp.children.push(XmlNode::Element(wr));
                emitted_any = true;
            }
            "br" => {
                let mut wr = XmlElement::new("w:r");
                wr.children.push(XmlNode::Element(XmlElement::new("w:br")));
                wp.children.push(XmlNode::Element(wr));
                emitted_any = true;
            }
            _ => {}
        }
    }

    if emitted_any {
        Some(wp)
    } else {
        None
    }
}
