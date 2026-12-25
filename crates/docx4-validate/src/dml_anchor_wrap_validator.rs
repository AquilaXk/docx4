use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::OpcPackage;
use docx4_xml::{XmlElement, XmlLimits};
use std::collections::BTreeSet;

const MAX_REASONABLE_EMU: i64 = 500_000_000;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DmlAnchorWrapAudit {
    pub inline_drawings: usize,
    pub anchored_drawings: usize,
    pub wrap_polygons_checked: usize,
    pub wrap_square_count: usize,
    pub wrap_tight_through_count: usize,
    pub wrap_top_bottom_count: usize,
    pub wrap_none_count: usize,
}

pub fn validate_dml_anchors_and_wrapping(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    strict_mode: bool,
    rep: &mut ValidationReport,
) -> DmlAnchorWrapAudit {
    let mut audit = DmlAnchorWrapAudit::default();

    for (part_name, payload) in &pkg.entries {
        if !part_name.starts_with("word/") || !part_name.ends_with(".xml") {
            continue;
        }
        let doc = match docx4_xml::parse_xml_bytes(payload.bytes(), xml_limits) {
            Ok(d) => d,
            Err(_) => continue,
        };
        let mut seen_docpr_ids = BTreeSet::new();
        walk_part_drawings(
            &doc.root,
            part_name,
            strict_mode,
            &mut seen_docpr_ids,
            &mut audit,
            rep,
        );
    }

    audit
}

fn walk_part_drawings(
    root: &XmlElement,
    part_name: &str,
    strict_mode: bool,
    seen_docpr_ids: &mut BTreeSet<u32>,
    audit: &mut DmlAnchorWrapAudit,
    rep: &mut ValidationReport,
) {
    let mut stack: Vec<(&XmlElement, bool)> = vec![(root, false)];
    while let Some((el, in_fallback)) = stack.pop() {
        let now_fb = in_fallback || el.qname == "mc:Fallback";
        match el.local_name() {
            "inline" if el.prefix() == "wp" || el.qname == "wp:inline" => {
                audit.inline_drawings += 1;
                validate_wp_inline(el, part_name, now_fb, seen_docpr_ids, rep);
            }
            "anchor" if el.prefix() == "wp" || el.qname == "wp:anchor" => {
                audit.anchored_drawings += 1;
                validate_wp_anchor(
                    el,
                    part_name,
                    strict_mode,
                    now_fb,
                    seen_docpr_ids,
                    audit,
                    rep,
                );
            }
            _ => {}
        }
        for c in el.child_elements() {
            stack.push((c, now_fb));
        }
    }
}

fn validate_wp_inline(
    inline_el: &XmlElement,
    part_name: &str,
    in_fallback: bool,
    seen_docpr_ids: &mut BTreeSet<u32>,
    rep: &mut ValidationReport,
) {
    let mut has_extent = false;
    let mut has_doc_pr = false;
    let mut has_graphic = false;

    for c in inline_el.child_elements() {
        match c.local_name() {
            "extent" => {
                has_extent = true;
                validate_extent_emu(c, part_name, in_fallback, rep);
            }
            "docPr" => {
                has_doc_pr = true;
                validate_doc_pr(c, part_name, seen_docpr_ids, rep);
            }
            "graphic" => has_graphic = true,
            _ => {}
        }
    }

    if !has_extent || !has_doc_pr || !has_graphic {
        rep.push(
            "DML_INLINE_MISSING_REQUIRED_CHILD",
            WordConformanceTier::EditRefusedCorrupt,
            Some(part_name.to_string()),
            "wp:inline requires wp:extent, wp:docPr, and a:graphic",
        );
    }
}

fn validate_wp_anchor(
    anchor_el: &XmlElement,
    part_name: &str,
    strict_mode: bool,
    in_fallback: bool,
    seen_docpr_ids: &mut BTreeSet<u32>,
    audit: &mut DmlAnchorWrapAudit,
    rep: &mut ValidationReport,
) {
    for req_attr in [
        "simplePos",
        "relativeHeight",
        "behindDoc",
        "locked",
        "layoutInCell",
        "allowOverlap",
    ] {
        if anchor_el.attr(req_attr).is_none() && strict_mode {
            rep.push(
                "DML_ANCHOR_MISSING_ATTR",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                format!("wp:anchor missing required attribute '{}'", req_attr),
            );
        }
    }

    if let Some(rh) = anchor_el.attr("relativeHeight") {
        if rh.parse::<u32>().is_err() {
            rep.push(
                "DML_ANCHOR_INVALID_RELHEIGHT",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                format!(
                    "wp:anchor relativeHeight='{}' is not unsigned 32-bit integer",
                    rh
                ),
            );
        }
    }

    let mut has_simple_pos = false;
    let mut has_pos_h = false;
    let mut has_pos_v = false;
    let mut has_extent = false;
    let mut wrap_count = 0usize;
    let mut has_doc_pr = false;
    let mut has_graphic = false;

    for c in anchor_el.child_elements() {
        match c.local_name() {
            "simplePos" => {
                has_simple_pos = true;
                validate_point2d_emu(c, part_name, in_fallback, rep);
            }
            "positionH" => {
                has_pos_h = true;
                validate_anchor_position_axis(c, true, part_name, rep);
            }
            "positionV" => {
                has_pos_v = true;
                validate_anchor_position_axis(c, false, part_name, rep);
            }
            "extent" => {
                has_extent = true;
                validate_extent_emu(c, part_name, in_fallback, rep);
            }
            "wrapNone" => {
                wrap_count += 1;
                audit.wrap_none_count += 1;
            }
            "wrapSquare" => {
                wrap_count += 1;
                audit.wrap_square_count += 1;
                validate_wrap_text_attr(c, part_name, true, rep);
            }
            "wrapTight" | "wrapThrough" => {
                wrap_count += 1;
                audit.wrap_tight_through_count += 1;
                validate_wrap_text_attr(c, part_name, true, rep);
                validate_wrap_polygon_container(c, part_name, audit, rep);
            }
            "wrapTopAndBottom" => {
                wrap_count += 1;
                audit.wrap_top_bottom_count += 1;
            }
            "docPr" => {
                has_doc_pr = true;
                validate_doc_pr(c, part_name, seen_docpr_ids, rep);
            }
            "graphic" => has_graphic = true,
            _ => {}
        }
    }

    if !has_simple_pos || !has_pos_h || !has_pos_v || !has_extent || !has_doc_pr || !has_graphic {
        rep.push(
            "DML_ANCHOR_MISSING_REQUIRED_CHILD",
            WordConformanceTier::EditRefusedCorrupt,
            Some(part_name.to_string()),
            "wp:anchor missing one of simplePos, positionH, positionV, extent, docPr, or graphic",
        );
    }
    if wrap_count != 1 {
        rep.push(
            "DML_ANCHOR_WRAP_CARDINALITY",
            WordConformanceTier::EditRefusedCorrupt,
            Some(part_name.to_string()),
            format!(
                "wp:anchor requires exactly 1 wrap mode child, found {}",
                wrap_count
            ),
        );
    }
}

fn validate_extent_emu(
    ext_el: &XmlElement,
    part_name: &str,
    in_fallback: bool,
    rep: &mut ValidationReport,
) {
    let tier = if in_fallback {
        WordConformanceTier::Warning
    } else {
        WordConformanceTier::EditRefusedCorrupt
    };
    for axis in ["cx", "cy"] {
        match ext_el.attr(axis) {
            Some(v) => match v.parse::<i64>() {
                Ok(n) if n < 0 => {
                    rep.push(
                        "DML_NEGATIVE_EXTENT",
                        tier,
                        Some(part_name.to_string()),
                        format!("wp:extent {}={} cannot be negative", axis, n),
                    );
                }
                Ok(n) if n > MAX_REASONABLE_EMU => {
                    rep.push(
                        "DML_EXTENT_OVERFLOW_EMU",
                        WordConformanceTier::Warning,
                        Some(part_name.to_string()),
                        format!(
                            "wp:extent {}={} exceeds reasonable 500M EMU canvas bound",
                            axis, n
                        ),
                    );
                }
                Ok(_) => {}
                Err(_) => {
                    if !v.contains('.') {
                        rep.push(
                            "DML_EXTENT_NON_INTEGER",
                            tier,
                            Some(part_name.to_string()),
                            format!("wp:extent {}='{}' is not valid integer EMU", axis, v),
                        );
                    }
                }
            },
            None => {
                rep.push(
                    "DML_EXTENT_MISSING_AXIS",
                    tier,
                    Some(part_name.to_string()),
                    format!("wp:extent missing '{}' attribute", axis),
                );
            }
        }
    }
}

fn validate_point2d_emu(
    pt_el: &XmlElement,
    part_name: &str,
    in_fallback: bool,
    rep: &mut ValidationReport,
) {
    let tier = if in_fallback {
        WordConformanceTier::Warning
    } else {
        WordConformanceTier::EditRefusedCorrupt
    };
    for axis in ["x", "y"] {
        if let Some(v) = pt_el.attr(axis) {
            if !v.contains('.') && v.parse::<i64>().is_err() {
                rep.push(
                    "DML_POINT_NON_INTEGER",
                    tier,
                    Some(part_name.to_string()),
                    format!("{} {}='{}' is not integer EMU", pt_el.qname, axis, v),
                );
            }
        }
    }
}

fn validate_anchor_position_axis(
    pos_el: &XmlElement,
    is_horizontal: bool,
    part_name: &str,
    rep: &mut ValidationReport,
) {
    let rel_from = match pos_el.attr("relativeFrom") {
        Some(v) => v,
        None => {
            rep.push(
                "DML_POS_MISSING_RELFROM",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                format!("{} missing required relativeFrom attribute", pos_el.qname),
            );
            return;
        }
    };

    let valid_rel = if is_horizontal {
        matches!(
            rel_from,
            "character"
                | "column"
                | "insideMargin"
                | "leftMargin"
                | "margin"
                | "outsideMargin"
                | "page"
                | "rightMargin"
        )
    } else {
        matches!(
            rel_from,
            "bottomMargin"
                | "insideMargin"
                | "line"
                | "margin"
                | "outsideMargin"
                | "page"
                | "paragraph"
                | "topMargin"
        )
    };
    if !valid_rel {
        rep.push(
            "DML_POS_INVALID_RELFROM",
            WordConformanceTier::EditRefusedCorrupt,
            Some(part_name.to_string()),
            format!("invalid {} relativeFrom='{}'", pos_el.qname, rel_from),
        );
    }

    let specifiers = pos_el
        .child_elements()
        .filter(|c| {
            matches!(
                c.local_name(),
                "align" | "posOffset" | "pctPosHOffset" | "pctPosVOffset"
            )
        })
        .count();
    if specifiers != 1 {
        rep.push(
            "DML_POS_SPECIFIER_CARDINALITY",
            WordConformanceTier::EditRefusedCorrupt,
            Some(part_name.to_string()),
            format!(
                "{} must have exactly 1 align or posOffset child, found {}",
                pos_el.qname, specifiers
            ),
        );
    }

    for c in pos_el.child_elements() {
        if c.local_name() == "align" {
            let txt = c.text_concat();
            let trimmed = txt.trim();
            let ok = if is_horizontal {
                matches!(trimmed, "left" | "right" | "center" | "inside" | "outside")
            } else {
                matches!(trimmed, "top" | "bottom" | "center" | "inside" | "outside")
            };
            if !ok {
                rep.push(
                    "DML_POS_INVALID_ALIGN",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    format!("invalid {} wp:align value '{}'", pos_el.qname, trimmed),
                );
            }
        } else if c.local_name() == "posOffset" {
            let txt = c.text_concat();
            let trimmed = txt.trim();
            if trimmed.parse::<i64>().is_err() {
                rep.push(
                    "DML_POS_NON_INTEGER_OFFSET",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    format!("non-integer wp:posOffset '{}'", trimmed),
                );
            }
        }
    }
}

fn validate_wrap_text_attr(
    wrap_el: &XmlElement,
    part_name: &str,
    required: bool,
    rep: &mut ValidationReport,
) {
    match wrap_el.attr("wrapText") {
        Some(wt) => {
            if !matches!(wt, "bothSides" | "left" | "right" | "largest") {
                rep.push(
                    "DML_INVALID_WRAPTEXT_MODE",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    format!("invalid {} wrapText='{}'", wrap_el.qname, wt),
                );
            }
        }
        None if required => {
            rep.push(
                "DML_MISSING_WRAPTEXT_ATTR",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                format!("{} missing required wrapText attribute", wrap_el.qname),
            );
        }
        None => {}
    }
}

fn validate_wrap_polygon_container(
    wrap_el: &XmlElement,
    part_name: &str,
    audit: &mut DmlAnchorWrapAudit,
    rep: &mut ValidationReport,
) {
    let poly = match wrap_el
        .child_elements()
        .find(|c| c.local_name() == "wrapPolygon")
    {
        Some(p) => p,
        None => {
            rep.push(
                "DML_WRAP_MISSING_POLYGON",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                format!("{} requires a <wp:wrapPolygon> child", wrap_el.qname),
            );
            return;
        }
    };
    audit.wrap_polygons_checked += 1;

    let mut start_pt: Option<(i64, i64)> = None;
    let mut line_pts: Vec<(i64, i64)> = Vec::new();
    for c in poly.child_elements() {
        match c.local_name() {
            "start" => start_pt = parse_xy_pair(c),
            "lineTo" => {
                if let Some(p) = parse_xy_pair(c) {
                    line_pts.push(p);
                }
            }
            _ => {}
        }
    }

    if start_pt.is_none() || line_pts.len() < 2 {
        rep.push(
            "DML_WRAPPOLYGON_TOO_FEW_VERTICES",
            WordConformanceTier::EditRefusedCorrupt,
            Some(part_name.to_string()),
            "wp:wrapPolygon requires <wp:start> and at least two <wp:lineTo> vertices",
        );
        return;
    }

    if let (Some(first), Some(last)) = (start_pt, line_pts.last().copied()) {
        if (first.0 - last.0).abs() > 2 || (first.1 - last.1).abs() > 2 {
            rep.push(
                "DML_WRAPPOLYGON_UNCLOSED",
                WordConformanceTier::Warning,
                Some(part_name.to_string()),
                format!(
                    "wp:wrapPolygon start {:?} does not close at final lineTo {:?}",
                    first, last
                ),
            );
        }
    }
}

fn parse_xy_pair(el: &XmlElement) -> Option<(i64, i64)> {
    let x = el.attr("x")?.parse::<i64>().ok()?;
    let y = el.attr("y")?.parse::<i64>().ok()?;
    Some((x, y))
}

fn validate_doc_pr(
    doc_pr: &XmlElement,
    part_name: &str,
    seen_ids: &mut BTreeSet<u32>,
    rep: &mut ValidationReport,
) {
    match doc_pr.attr("id") {
        Some(raw) => match raw.parse::<u32>() {
            Ok(0) => {
                rep.push(
                    "DML_DOCPR_ZERO_ID",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    "wp:docPr id='0' violates ECMA-376 ST_DrawingElementId >= 1",
                );
            }
            Ok(id) => {
                let _ = seen_ids.insert(id);
            }
            Err(_) => {
                rep.push(
                    "DML_DOCPR_NON_UINT_ID",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    format!("wp:docPr id='{}' must be positive 32-bit integer", raw),
                );
            }
        },
        None => {
            rep.push(
                "DML_DOCPR_MISSING_ID",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                "wp:docPr missing required id attribute",
            );
        }
    }
}
