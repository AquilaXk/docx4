// SPDX-License-Identifier: MIT OR Apache-2.0
//! DrawingML (`w:drawing`, `wp:inline`/`wp:anchor`, `wpg:wgp`, `wps:wsp`) XML scene compiler.

use crate::smartart::convert_drawingml_a_p_to_w_p;
use crate::tessellate::{
    extract_drawingml_color_hex, extract_first_gradient_stop_hex, parse_cust_geom_paths,
    parse_emu_attr, parse_ln_element,
};
use crate::*;
use docx4_units::{AabbTwip, Emu, PointTwip, Twip};
use docx4_xml::XmlElement;

/// Compiles a `<w:drawing>` or `<mc:AlternateContent>` into a flattened `DrawingScene`.
pub fn compile_drawing_scene(el: &XmlElement) -> Option<DrawingScene> {
    parse_drawing_scene(el)
}

/// Parses a `<w:drawing>` or `<mc:AlternateContent>` into a `DrawingScene` when it contains
/// vector shapes (`wps:wsp`), hierarchical groups (`wpg:wgp`), custom paths (`a:custGeom`), or textboxes.
pub fn parse_drawing_scene(el: &XmlElement) -> Option<DrawingScene> {
    if el.qname == "mc:AlternateContent" {
        for c in el.child_elements() {
            if c.local_name() == "Choice" {
                for sub in c.child_elements() {
                    if let Some(sc) = parse_drawing_scene(sub) {
                        return Some(sc);
                    }
                }
            }
        }
        for c in el.child_elements() {
            if c.local_name() == "Fallback" {
                for sub in c.child_elements() {
                    if let Some(sc) = parse_drawing_scene(sub) {
                        return Some(sc);
                    }
                }
            }
        }
        return None;
    }
    if el.local_name() != "drawing" {
        return None;
    }
    let container = el
        .child_elements()
        .find(|c| c.local_name() == "inline" || c.local_name() == "anchor")?;

    let mut extent_w = Twip(2400);
    let mut extent_h = Twip(1440);
    for c in container.child_elements() {
        if c.local_name() == "extent" {
            if let Some(cx) = c.attr("cx").and_then(|v| v.parse::<i64>().ok()) {
                extent_w = Emu(cx).round_to_twip().max(Twip(20));
            }
            if let Some(cy) = c.attr("cy").and_then(|v| v.parse::<i64>().ok()) {
                extent_h = Emu(cy).round_to_twip().max(Twip(20));
            }
        }
    }

    let graphic = container
        .child_elements()
        .find(|c| c.local_name() == "graphic")?;
    let gdata = graphic
        .child_elements()
        .find(|c| c.local_name() == "graphicData")?;

    let mut shapes = Vec::new();
    let mut flags = BlockSummaryMask::HAS_DRAWING;
    let mut next_id: u16 = 1;

    for root_child in gdata.child_elements() {
        match root_child.local_name() {
            "wgp" | "grpSp" => {
                flags |= BlockSummaryMask::HAS_GROUP_SHAPE;
                collect_group_node(
                    root_child,
                    Affine2D::IDENTITY,
                    Some((extent_w, extent_h)),
                    1,
                    &mut next_id,
                    &mut flags,
                    &mut shapes,
                );
            }
            "wsp" | "sp" | "cxnSp" => {
                collect_single_shape(
                    root_child,
                    Affine2D::IDENTITY,
                    Some((extent_w, extent_h)),
                    0,
                    &mut next_id,
                    &mut flags,
                    &mut shapes,
                );
            }
            _ => {}
        }
    }

    if shapes.is_empty() {
        return None;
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

pub(crate) fn collect_group_node(
    grp_el: &XmlElement,
    parent_xfrm: Affine2D,
    root_extent_override: Option<(Twip, Twip)>,
    depth: u8,
    next_id: &mut u16,
    flags: &mut u32,
    out: &mut Vec<FlattenedShape>,
) {
    let mut off_x = Twip::ZERO;
    let mut off_y = Twip::ZERO;
    let mut ext_w = root_extent_override.map(|(w, _)| w).unwrap_or(Twip(2400));
    let mut ext_h = root_extent_override.map(|(_, h)| h).unwrap_or(Twip(1440));
    let mut ch_off_x = Twip::ZERO;
    let mut ch_off_y = Twip::ZERO;
    let mut ch_ext_w = ext_w;
    let mut ch_ext_h = ext_h;
    let mut rot_60k = 0i64;
    let mut flip_h = false;
    let mut flip_v = false;

    if let Some(gsp_pr) = grp_el
        .child_elements()
        .find(|c| c.local_name() == "grpSpPr")
    {
        if let Some(xf) = gsp_pr.child_elements().find(|c| c.local_name() == "xfrm") {
            rot_60k = xf
                .attr("rot")
                .and_then(|v| v.parse::<i64>().ok())
                .unwrap_or(0);
            flip_h = matches!(xf.attr("flipH"), Some("1" | "true"));
            flip_v = matches!(xf.attr("flipV"), Some("1" | "true"));
            for xc in xf.child_elements() {
                match xc.local_name() {
                    "off" if root_extent_override.is_none() => {
                        off_x = parse_emu_attr(xc, "x", off_x);
                        off_y = parse_emu_attr(xc, "y", off_y);
                    }
                    "ext" => {
                        let parsed_w = parse_emu_attr(xc, "cx", ext_w).max(Twip(20));
                        let parsed_h = parse_emu_attr(xc, "cy", ext_h).max(Twip(20));
                        if root_extent_override.is_none() {
                            ext_w = parsed_w;
                            ext_h = parsed_h;
                        }
                    }
                    "chOff" => {
                        ch_off_x = parse_emu_attr(xc, "x", Twip::ZERO);
                        ch_off_y = parse_emu_attr(xc, "y", Twip::ZERO);
                    }
                    "chExt" => {
                        ch_ext_w = parse_emu_attr(xc, "cx", ext_w).max(Twip(20));
                        ch_ext_h = parse_emu_attr(xc, "cy", ext_h).max(Twip(20));
                    }
                    _ => {}
                }
            }
        }
    }

    let local_grp_xfrm = Affine2D::from_group_box(
        off_x, off_y, ext_w, ext_h, ch_off_x, ch_off_y, ch_ext_w, ch_ext_h, rot_60k, flip_h, flip_v,
    );
    let combined_xfrm = parent_xfrm.compose(local_grp_xfrm);

    for child in grp_el.child_elements() {
        match child.local_name() {
            "wgp" | "grpSp" => {
                *flags |= BlockSummaryMask::HAS_GROUP_SHAPE;
                if depth < 32 {
                    collect_group_node(child, combined_xfrm, None, depth + 1, next_id, flags, out);
                }
            }
            "wsp" | "sp" | "cxnSp" => {
                collect_single_shape(child, combined_xfrm, None, depth, next_id, flags, out);
            }
            _ => {}
        }
    }
}

fn collect_single_shape(
    sp_el: &XmlElement,
    parent_xfrm: Affine2D,
    root_extent_override: Option<(Twip, Twip)>,
    group_depth: u8,
    next_id: &mut u16,
    flags: &mut u32,
    out: &mut Vec<FlattenedShape>,
) {
    let mut shape_id = *next_id;
    *next_id = next_id.saturating_add(1);

    let mut doc_pr_name = format!("Shape {}", shape_id);
    let mut apply_cnv_pr = |cnv: &XmlElement| {
        if let Some(parsed_id) = cnv.attr("id").and_then(|v| v.parse::<u16>().ok()) {
            if (1..=0x0FFF).contains(&parsed_id) {
                shape_id = parsed_id;
                if *next_id <= parsed_id {
                    *next_id = parsed_id.saturating_add(1);
                }
            }
        }
        if let Some(nm) = cnv.attr("name") {
            doc_pr_name = nm.to_string();
        }
    };
    for c in sp_el.child_elements() {
        if c.local_name() == "cNvPr" {
            apply_cnv_pr(c);
        } else if c.local_name() == "nvSpPr" || c.local_name() == "nvCxnSpPr" {
            for nc in c.child_elements() {
                if nc.local_name() == "cNvPr" {
                    apply_cnv_pr(nc);
                }
            }
        }
    }

    let mut off_x = Twip::ZERO;
    let mut off_y = Twip::ZERO;
    let mut ext_w = root_extent_override.map(|(w, _)| w).unwrap_or(Twip(1440));
    let mut ext_h = root_extent_override.map(|(_, h)| h).unwrap_or(Twip(720));
    let mut rot_60k = 0i64;
    let mut flip_h = false;
    let mut flip_v = false;

    let mut geom = ShapeGeometry::Preset {
        kind: if sp_el.local_name() == "cxnSp" {
            PresetGeomKind::StraightConnector1
        } else {
            PresetGeomKind::Rect
        },
        adjustments: Vec::new(),
    };
    let mut fill_hex: Option<String> = None;
    let mut explicit_no_fill = false;
    let mut stroke_opt: Option<StrokeStyleSpec> = None;
    let mut explicit_no_stroke = false;
    let mut cust_geom_el: Option<&XmlElement> = None;
    let mut effect_list: Option<EffectListSpec> = None;

    if let Some(sp_pr) = sp_el.child_elements().find(|c| c.local_name() == "spPr") {
        for sc in sp_pr.child_elements() {
            match sc.local_name() {
                "xfrm" => {
                    rot_60k = sc
                        .attr("rot")
                        .and_then(|v| v.parse::<i64>().ok())
                        .unwrap_or(0);
                    flip_h = matches!(sc.attr("flipH"), Some("1" | "true"));
                    flip_v = matches!(sc.attr("flipV"), Some("1" | "true"));
                    for xc in sc.child_elements() {
                        match xc.local_name() {
                            "off" if root_extent_override.is_none() => {
                                off_x = parse_emu_attr(xc, "x", off_x);
                                off_y = parse_emu_attr(xc, "y", off_y);
                            }
                            "ext" => {
                                let pw = parse_emu_attr(xc, "cx", ext_w).max(Twip(0));
                                let ph = parse_emu_attr(xc, "cy", ext_h).max(Twip(0));
                                if root_extent_override.is_none() {
                                    ext_w = pw;
                                    ext_h = ph;
                                } else {
                                    if pw == Twip(0) {
                                        ext_w = Twip(0);
                                    }
                                    if ph == Twip(0) {
                                        ext_h = Twip(0);
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                }
                "prstGeom" => {
                    let kind = PresetGeomKind::from_prst_str(sc.attr("prst").unwrap_or("rect"));
                    let mut adjustments = Vec::new();
                    if let Some(av) = sc.child_elements().find(|a| a.local_name() == "avLst") {
                        for gd in av.child_elements() {
                            if gd.local_name() == "gd" {
                                if let (Some(nm), Some(fmla)) = (gd.attr("name"), gd.attr("fmla")) {
                                    let val = fmla
                                        .trim()
                                        .strip_prefix("val")
                                        .unwrap_or(fmla)
                                        .trim()
                                        .parse::<i32>()
                                        .unwrap_or(25_000);
                                    adjustments.push((nm.to_string(), val));
                                }
                            }
                        }
                    }
                    if kind.is_arrow_shape() {
                        *flags |= BlockSummaryMask::HAS_VECTOR_ARROW;
                    }
                    geom = ShapeGeometry::Preset { kind, adjustments };
                }
                "custGeom" => {
                    *flags |= BlockSummaryMask::HAS_CUSTOM_GEOM;
                    cust_geom_el = Some(sc);
                    geom = ShapeGeometry::Custom {
                        paths: parse_cust_geom_paths(sc, ext_w.max(Twip(1)), ext_h.max(Twip(1))),
                    };
                }
                "noFill" => explicit_no_fill = true,
                "solidFill" => {
                    if let Some(col) = extract_drawingml_color_hex(sc) {
                        fill_hex = Some(col);
                    }
                }
                "gradFill" if fill_hex.is_none() => {
                    if let Some(grad) = GradientFill::parse_xml(sc) {
                        fill_hex = Some(grad.representative_hex());
                    } else if let Some(col) = extract_first_gradient_stop_hex(sc) {
                        fill_hex = Some(col);
                    }
                }
                "pattFill" if fill_hex.is_none() => {
                    fill_hex = Some(PatternFill::parse_xml(sc).blended_average_color().to_hex());
                }
                "effectLst" => {
                    effect_list = Some(parse_effect_list_xml(sc));
                }
                "ln" => {
                    let (st, no_ln) = parse_ln_element(sc);
                    if no_ln {
                        explicit_no_stroke = true;
                    } else {
                        if st.head_end.kind != ArrowHeadKind::None
                            || st.tail_end.kind != ArrowHeadKind::None
                        {
                            *flags |= BlockSummaryMask::HAS_VECTOR_ARROW;
                        }
                        stroke_opt = Some(st);
                    }
                }
                _ => {}
            }
        }
    }

    let mut style_font_color_hex: Option<String> = None;
    if let Some(st_el) = sp_el.child_elements().find(|c| c.local_name() == "style") {
        for r in st_el.child_elements() {
            if r.local_name() == "fillRef" && fill_hex.is_none() && !explicit_no_fill {
                if r.attr("idx").unwrap_or("0") != "0" {
                    fill_hex =
                        extract_drawingml_color_hex(r).or_else(|| Some("DCE6F2".to_string()));
                }
            } else if r.local_name() == "lnRef" && stroke_opt.is_none() && !explicit_no_stroke {
                if r.attr("idx").unwrap_or("0") != "0" {
                    let col =
                        extract_drawingml_color_hex(r).unwrap_or_else(|| "2F5597".to_string());
                    stroke_opt = Some(StrokeStyleSpec {
                        color_hex: col,
                        ..StrokeStyleSpec::default()
                    });
                }
            } else if r.local_name() == "fontRef" {
                style_font_color_hex = extract_drawingml_color_hex(r);
            }
        }
    }

    let is_open_geom = matches!(
        &geom,
        ShapeGeometry::Preset { kind, .. } if kind.is_open_connector()
    );
    if is_open_geom {
        fill_hex = None;
        if stroke_opt.is_none() && !explicit_no_stroke {
            stroke_opt = Some(StrokeStyleSpec::default());
        }
    } else if fill_hex.is_none() && !explicit_no_fill && stroke_opt.is_none() && !explicit_no_stroke
    {
        fill_hex = Some("EEF2F6".to_string());
        stroke_opt = Some(StrokeStyleSpec::default());
    }

    let mut textbox: Option<TextboxPayload> = None;
    let mut body_insets = TextboxPayload::default();
    let apply_body_pr = |bpr: &XmlElement, dst: &mut TextboxPayload| {
        dst.inset_left = parse_emu_attr(bpr, "lIns", Twip(144));
        dst.inset_top = parse_emu_attr(bpr, "tIns", Twip(72));
        dst.inset_right = parse_emu_attr(bpr, "rIns", Twip(144));
        dst.inset_bottom = parse_emu_attr(bpr, "bIns", Twip(72));
        dst.wrap_text = bpr.attr("wrap") != Some("none");
        dst.v_anchor = match bpr.attr("anchor") {
            Some("ctr") => TextboxVAnchor::Middle,
            Some("b") => TextboxVAnchor::Bottom,
            _ => TextboxVAnchor::Top,
        };
    };
    if let Some(bpr) = sp_el.child_elements().find(|c| c.local_name() == "bodyPr") {
        apply_body_pr(bpr, &mut body_insets);
    }
    if let Some(txbx_el) = sp_el.child_elements().find(|c| c.local_name() == "txbx") {
        if let Some(content) = txbx_el
            .child_elements()
            .find(|c| c.local_name() == "txbxContent")
        {
            let paras: Vec<XmlElement> = content
                .child_elements()
                .filter(|c| c.local_name() == "p" || c.local_name() == "tbl")
                .cloned()
                .collect();
            if !paras.is_empty() {
                *flags |= BlockSummaryMask::HAS_TEXTBOX;
                body_insets.paragraph_elements = paras;
                textbox = Some(body_insets);
            }
        }
    } else if let Some(tx_body) = sp_el.child_elements().find(|c| c.local_name() == "txBody") {
        if let Some(bpr) = tx_body
            .child_elements()
            .find(|c| c.local_name() == "bodyPr")
        {
            apply_body_pr(bpr, &mut body_insets);
        }
        let max_hps_fit = ((ext_h.0 * 55) / 100).clamp(14, 48);
        let mut synth_paras = Vec::new();
        for ap in tx_body.child_elements() {
            if ap.local_name() == "p" {
                if let Some(wp) =
                    convert_drawingml_a_p_to_w_p(ap, style_font_color_hex.as_deref(), max_hps_fit)
                {
                    synth_paras.push(wp);
                }
            }
        }
        if !synth_paras.is_empty() {
            *flags |= BlockSummaryMask::HAS_TEXTBOX;
            body_insets.paragraph_elements = synth_paras;
            textbox = Some(body_insets);
        }
    }

    let local_translate = Affine2D::translate(off_x, off_y);
    let shape_xfrm = if rot_60k != 0 || flip_h || flip_v {
        let cx = Twip(off_x.0 + ext_w.0 / 2);
        let cy = Twip(off_y.0 + ext_h.0 / 2);
        parent_xfrm.compose(
            Affine2D::around_center(cx, cy, rot_60k, flip_h, flip_v).compose(local_translate),
        )
    } else {
        parent_xfrm.compose(local_translate)
    };

    let raw_contours = if let Some(cg_el) = cust_geom_el {
        if cust_geom_needs_formula_vm(cg_el) {
            evaluate_cust_geom_with_vm(
                cg_el,
                ext_w.max(Twip(1)),
                ext_h.max(Twip(1)),
                &fill_hex,
                &stroke_opt,
            )
        } else {
            tessellate_shape_geometry(&geom, ext_w, ext_h, &fill_hex, &stroke_opt)
        }
    } else {
        tessellate_shape_geometry(&geom, ext_w, ext_h, &fill_hex, &stroke_opt)
    };
    let mut contours = Vec::with_capacity(raw_contours.len() + 1);
    let mut arrowhead_polygons: Vec<(Vec<PointTwip>, String)> = Vec::new();
    let mut open_arrow_strokes: Vec<(Vec<PointTwip>, String, Twip)> = Vec::new();
    let mut bounds = AabbTwip::EMPTY;

    for mut rc in raw_contours {
        for pt in &mut rc.points {
            *pt = shape_xfrm.apply(*pt);
            bounds.expand_point(*pt);
        }
        if rc.closed {
            if let Some(sh) = effect_list.as_ref().and_then(|e| e.outer_shadow.as_ref()) {
                if let Some(shadow_c) = project_outer_shadow_contour(&rc.points, sh) {
                    for p in &shadow_c.points {
                        bounds.expand_point(*p);
                    }
                    contours.push(shadow_c);
                }
            }
        }
        if !rc.closed && rc.points.len() >= 2 {
            if let Some(st) = &stroke_opt {
                apply_line_ends_and_trim(
                    &mut rc.points,
                    st.width_twip,
                    &st.color_hex,
                    st.head_end,
                    st.tail_end,
                    &mut arrowhead_polygons,
                    &mut open_arrow_strokes,
                    &mut bounds,
                );
            }
        }
        contours.push(rc);
    }

    let textbox_rect = if textbox.is_some() {
        let tb = if let Some(tx_xf) = sp_el.child_elements().find(|c| c.local_name() == "txXfrm") {
            let mut tx_ox = off_x;
            let mut tx_oy = off_y;
            let mut tx_w = ext_w;
            let mut tx_h = ext_h;
            for xc in tx_xf.child_elements() {
                if xc.local_name() == "off" {
                    tx_ox = parse_emu_attr(xc, "x", tx_ox);
                    tx_oy = parse_emu_attr(xc, "y", tx_oy);
                } else if xc.local_name() == "ext" {
                    tx_w = parse_emu_attr(xc, "cx", tx_w).max(Twip(20));
                    tx_h = parse_emu_attr(xc, "cy", tx_h).max(Twip(20));
                }
            }
            let c0 = parent_xfrm.apply(PointTwip::new(tx_ox.0, tx_oy.0));
            let c1 = parent_xfrm.apply(PointTwip::new(tx_ox.0 + tx_w.0, tx_oy.0));
            let c2 = parent_xfrm.apply(PointTwip::new(tx_ox.0 + tx_w.0, tx_oy.0 + tx_h.0));
            let c3 = parent_xfrm.apply(PointTwip::new(tx_ox.0, tx_oy.0 + tx_h.0));
            AabbTwip::from_points(&[c0, c1, c2, c3])
        } else {
            let c0 = shape_xfrm.apply(PointTwip::new(0, 0));
            let c1 = shape_xfrm.apply(PointTwip::new(ext_w.0, 0));
            let c2 = shape_xfrm.apply(PointTwip::new(ext_w.0, ext_h.0));
            let c3 = shape_xfrm.apply(PointTwip::new(0, ext_h.0));
            AabbTwip::from_points(&[c0, c1, c2, c3])
        };
        bounds.expand_point(PointTwip {
            x: tb.min_x,
            y: tb.min_y,
        });
        bounds.expand_point(PointTwip {
            x: tb.max_x,
            y: tb.max_y,
        });
        Some(tb)
    } else {
        None
    };

    if bounds.min_x.0 > bounds.max_x.0 {
        let p0 = shape_xfrm.apply(PointTwip::new(0, 0));
        let p1 = shape_xfrm.apply(PointTwip::new(ext_w.0, ext_h.0));
        bounds = AabbTwip::from_points(&[p0, p1]);
    }

    out.push(FlattenedShape {
        shape_id,
        doc_pr_name,
        group_depth,
        bounds,
        grid_mask64: 0,
        contours,
        arrowhead_polygons,
        open_arrow_strokes,
        textbox_rect,
        textbox,
    });
}

fn cust_geom_needs_formula_vm(cust_el: &XmlElement) -> bool {
    for c in cust_el.child_elements() {
        if (c.local_name() == "gdLst" || c.local_name() == "avLst")
            && c.child_elements().next().is_some()
        {
            return true;
        }
        if c.local_name() == "pathLst" {
            for p in c.child_elements() {
                if p.child_elements().any(|cmd| cmd.local_name() == "arcTo") {
                    return true;
                }
            }
        }
    }
    false
}
