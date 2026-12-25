use crate::prop_constraints::is_valid_braced_guid;
use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::OpcPackage;
use docx4_xml::{XmlElement, XmlLimits};

const VALID_DML_VERT_TYPES: &[&str] = &[
    "eaVert",
    "horz",
    "mongolianVert",
    "vert",
    "vert270",
    "wordArtVert",
    "wordArtVertRtl",
];

const VALID_DML_AUTONUM_TYPES: &[&str] = &[
    "alphaLcParenBoth",
    "alphaLcParenR",
    "alphaLcPeriod",
    "alphaUcParenBoth",
    "alphaUcParenR",
    "alphaUcPeriod",
    "arabic1Minus",
    "arabic2Minus",
    "arabicDbPeriod",
    "arabicDbPlain",
    "arabicParenBoth",
    "arabicParenR",
    "arabicPeriod",
    "arabicPlain",
    "circleNumDbPlain",
    "circleNumWdBlackPlain",
    "circleNumWdWhitePlain",
    "ea1ChsPeriod",
    "ea1ChsPlain",
    "ea1ChtPeriod",
    "ea1ChtPlain",
    "ea1JpnChsDbPeriod",
    "ea1JpnKorPeriod",
    "ea1JpnKorPlain",
    "hebrew2Minus",
    "hindiAlpha1Period",
    "hindiAlphaPeriod",
    "hindiNumParenR",
    "hindiNumPeriod",
    "romanLcParenBoth",
    "romanLcParenR",
    "romanLcPeriod",
    "romanUcParenBoth",
    "romanUcParenR",
    "romanUcPeriod",
    "thaiAlphaParenBoth",
    "thaiAlphaParenR",
    "thaiAlphaPeriod",
    "thaiNumParenBoth",
    "thaiNumParenR",
    "thaiNumPeriod",
];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DrawingMlShapeTextAudit {
    pub text_bodies_checked: usize,
    pub body_props_checked: usize,
    pub dml_paragraphs_checked: usize,
    pub dml_runs_checked: usize,
    pub dml_fields_checked: usize,
    pub auto_bullets_checked: usize,
}

pub fn validate_drawingml_shape_text_bodies(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    rep: &mut ValidationReport,
) -> DrawingMlShapeTextAudit {
    let mut audit = DrawingMlShapeTextAudit::default();

    for (part_name, payload) in &pkg.entries {
        if !part_name.ends_with(".xml") {
            continue;
        }
        let doc = match docx4_xml::parse_xml_bytes(payload.bytes(), xml_limits) {
            Ok(d) => d,
            Err(_) => continue,
        };
        walk_dml_text_bodies(&doc.root, part_name, &mut audit, rep);
    }

    audit
}

fn walk_dml_text_bodies(
    root: &XmlElement,
    part_name: &str,
    audit: &mut DrawingMlShapeTextAudit,
    rep: &mut ValidationReport,
) {
    let mut stack = vec![root];
    while let Some(el) = stack.pop() {
        let pfx = el.prefix();
        let loc = el.local_name();
        if matches!(
            (pfx, loc),
            ("a", "txBody") | ("c", "txPr") | ("dgm", "t") | ("wps", "txbx")
        ) {
            if loc != "txbx" {
                audit.text_bodies_checked += 1;
                inspect_dml_text_body(el, part_name, audit, rep);
            }
        } else if pfx == "a" && loc == "bodyPr" {
            audit.body_props_checked += 1;
            inspect_a_body_pr(el, part_name, rep);
        }
        for c in el.child_elements() {
            stack.push(c);
        }
    }
}

fn inspect_dml_text_body(
    tx_body: &XmlElement,
    part_name: &str,
    audit: &mut DrawingMlShapeTextAudit,
    rep: &mut ValidationReport,
) {
    let mut has_body_pr = false;
    let mut p_count = 0usize;

    for c in tx_body.child_elements() {
        match c.local_name() {
            "bodyPr" => {
                has_body_pr = true;
                audit.body_props_checked += 1;
                inspect_a_body_pr(c, part_name, rep);
            }
            "lstStyle" => {
                inspect_a_lst_style(c, part_name, audit, rep);
            }
            "p" => {
                p_count += 1;
                audit.dml_paragraphs_checked += 1;
                inspect_a_paragraph(c, part_name, audit, rep);
            }
            _ => {}
        }
    }

    if !has_body_pr || p_count == 0 {
        rep.push(
            "DML_TXBODY_INCOMPLETE",
            WordConformanceTier::EditRefusedCorrupt,
            Some(part_name.to_string()),
            format!(
                "<{}> requires <a:bodyPr> and at least one <a:p>",
                tx_body.qname
            ),
        );
    }
}

fn inspect_a_body_pr(bp: &XmlElement, part_name: &str, rep: &mut ValidationReport) {
    if let Some(vert) = bp.attr("vert") {
        if VALID_DML_VERT_TYPES.binary_search(&vert).is_err() {
            rep.push(
                "DML_BODYPR_INVALID_VERT",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                format!("invalid a:bodyPr vert='{}'", vert),
            );
        }
    }
    if let Some(wrap) = bp.attr("wrap") {
        if !matches!(wrap, "none" | "square") {
            rep.push(
                "DML_BODYPR_INVALID_WRAP",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                format!("invalid a:bodyPr wrap='{}'", wrap),
            );
        }
    }
    if let Some(nc_raw) = bp.attr("numCol") {
        match nc_raw.parse::<i32>() {
            Ok(nc) if (1..=16).contains(&nc) => {}
            _ => {
                rep.push(
                    "DML_BODYPR_NUMCOL_RANGE",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    format!("a:bodyPr numCol='{}' outside [1..16]", nc_raw),
                );
            }
        }
    }

    let mut autofit_modes = 0usize;
    for c in bp.child_elements() {
        match c.local_name() {
            "noAutofit" | "spAutoFit" => autofit_modes += 1,
            "normAutofit" => {
                autofit_modes += 1;
                if let Some(fs_raw) = c.attr("fontScale") {
                    let t = fs_raw.strip_suffix('%').unwrap_or(fs_raw);
                    if let Ok(v) = t.parse::<f64>() {
                        if v <= 0.0 {
                            rep.push(
                                "DML_NORMAUTOFIT_NON_POS_SCALE",
                                WordConformanceTier::EditRefusedCorrupt,
                                Some(part_name.to_string()),
                                format!("a:normAutofit fontScale='{}' must be positive", fs_raw),
                            );
                        }
                    }
                }
            }
            _ => {}
        }
    }
    if autofit_modes > 1 {
        rep.push(
            "DML_BODYPR_CONFLICTING_AUTOFIT",
            WordConformanceTier::EditRefusedCorrupt,
            Some(part_name.to_string()),
            "a:bodyPr specifies multiple mutually exclusive autofit children",
        );
    }
}

fn inspect_a_lst_style(
    lst: &XmlElement,
    part_name: &str,
    audit: &mut DrawingMlShapeTextAudit,
    rep: &mut ValidationReport,
) {
    for c in lst.child_elements() {
        inspect_a_ppr(c, part_name, audit, rep);
    }
}

fn inspect_a_paragraph(
    p_el: &XmlElement,
    part_name: &str,
    audit: &mut DrawingMlShapeTextAudit,
    rep: &mut ValidationReport,
) {
    for c in p_el.child_elements() {
        match c.local_name() {
            "pPr" => inspect_a_ppr(c, part_name, audit, rep),
            "r" => {
                audit.dml_runs_checked += 1;
                for rc in c.child_elements() {
                    if rc.local_name() == "rPr" {
                        inspect_a_rpr(rc, part_name, rep);
                    }
                }
            }
            "br" | "endParaRPr" => {
                if c.local_name() == "endParaRPr" {
                    inspect_a_rpr(c, part_name, rep);
                }
            }
            "fld" => {
                audit.dml_fields_checked += 1;
                match c.attr("id") {
                    Some(g) if is_valid_braced_guid(g) => {}
                    Some(g) => {
                        rep.push(
                            "DML_FLD_INVALID_GUID",
                            WordConformanceTier::EditRefusedCorrupt,
                            Some(part_name.to_string()),
                            format!("a:fld id='{}' must be braced GUID", g),
                        );
                    }
                    None => {
                        rep.push(
                            "DML_FLD_MISSING_ID",
                            WordConformanceTier::EditRefusedCorrupt,
                            Some(part_name.to_string()),
                            "<a:fld> missing required id GUID attribute",
                        );
                    }
                }
            }
            _ => {}
        }
    }
}

fn inspect_a_ppr(
    ppr: &XmlElement,
    part_name: &str,
    audit: &mut DrawingMlShapeTextAudit,
    rep: &mut ValidationReport,
) {
    if let Some(lvl_raw) = ppr.attr("lvl") {
        match lvl_raw.parse::<i32>() {
            Ok(l) if (0..=8).contains(&l) => {}
            _ => {
                rep.push(
                    "DML_PPR_LVL_OUT_OF_RANGE",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    format!("a:pPr lvl='{}' outside [0..8]", lvl_raw),
                );
            }
        }
    }
    if let Some(algn) = ppr.attr("algn") {
        if !matches!(
            algn,
            "l" | "ctr" | "r" | "just" | "justLow" | "dist" | "thaiDist"
        ) {
            rep.push(
                "DML_PPR_INVALID_ALIGN",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                format!("invalid a:pPr algn='{}'", algn),
            );
        }
    }

    for c in ppr.child_elements() {
        if c.local_name() == "buAutoNum" {
            audit.auto_bullets_checked += 1;
            if let Some(tp) = c.attr("type") {
                if VALID_DML_AUTONUM_TYPES.binary_search(&tp).is_err() {
                    rep.push(
                        "DML_BUAUTONUM_INVALID_TYPE",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some(part_name.to_string()),
                        format!("unknown a:buAutoNum type='{}'", tp),
                    );
                }
            }
            if let Some(st_raw) = c.attr("startAt") {
                match st_raw.parse::<i32>() {
                    Ok(s) if (1..=32_767).contains(&s) => {}
                    _ => {
                        rep.push(
                            "DML_BUAUTONUM_STARTAT_RANGE",
                            WordConformanceTier::EditRefusedCorrupt,
                            Some(part_name.to_string()),
                            format!("a:buAutoNum startAt='{}' outside [1..32767]", st_raw),
                        );
                    }
                }
            }
        } else if c.local_name() == "buChar" && c.attr("char").map(|s| s.is_empty()).unwrap_or(true)
        {
            rep.push(
                "DML_BUCHAR_EMPTY",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                "<a:buChar> requires non-empty char attribute",
            );
        }
    }
}

fn inspect_a_rpr(rpr: &XmlElement, part_name: &str, rep: &mut ValidationReport) {
    if let Some(sz_raw) = rpr.attr("sz") {
        match sz_raw.parse::<i64>() {
            Ok(sz) if (100..=400_000).contains(&sz) => {}
            _ => {
                rep.push(
                    "DML_RPR_FONTSIZE_RANGE",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    format!(
                        "a:rPr sz='{}' outside [100..400000] hundredths of a point",
                        sz_raw
                    ),
                );
            }
        }
    }
    if let Some(cap) = rpr.attr("cap") {
        if !matches!(cap, "none" | "small" | "all") {
            rep.push(
                "DML_RPR_INVALID_CAP",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                format!("invalid a:rPr cap='{}'", cap),
            );
        }
    }
    if let Some(st) = rpr.attr("strike") {
        if !matches!(st, "noStrike" | "sngStrike" | "dblStrike") {
            rep.push(
                "DML_RPR_INVALID_STRIKE",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                format!("invalid a:rPr strike='{}'", st),
            );
        }
    }
}
