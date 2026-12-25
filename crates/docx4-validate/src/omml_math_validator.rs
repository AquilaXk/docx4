use docx4_opc::OpcPackage;
use docx4_xml::{parse_xml_bytes, XmlElement, XmlLimits};

use crate::{ValidationReport, WordConformanceTier};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OmmlAuditSummary {
    pub math_paragraphs: usize,
    pub math_zones: usize,
    pub fractions: usize,
    pub radicals: usize,
    pub matrices: usize,
    pub nary_operators: usize,
}

pub fn validate_package_omml_math(
    pkg: &OpcPackage,
    limits: &XmlLimits,
    rep: &mut ValidationReport,
) -> OmmlAuditSummary {
    let mut summary = OmmlAuditSummary::default();
    for (part_name, payload) in &pkg.entries {
        if !is_story_xml_part(part_name) {
            continue;
        }
        let doc = match parse_xml_bytes(payload.bytes(), limits) {
            Ok(doc) => doc,
            _ => {
                continue;
            }
        };
        walk_for_math_zones(part_name, &doc.root, false, &mut summary, rep);
    }
    summary
}

fn is_story_xml_part(name: &str) -> bool {
    name == "word/document.xml"
        || name == "word/footnotes.xml"
        || name == "word/endnotes.xml"
        || name == "word/comments.xml"
        || (name.starts_with("word/header") && name.ends_with(".xml"))
        || (name.starts_with("word/footer") && name.ends_with(".xml"))
}

fn walk_for_math_zones(
    part_name: &str,
    el: &XmlElement,
    inside_math: bool,
    summary: &mut OmmlAuditSummary,
    rep: &mut ValidationReport,
) {
    let is_m = el.prefix() == "m";
    let loc = el.local_name();

    if is_m && loc == "oMathPara" {
        summary.math_paragraphs += 1;
        let has_omath = el
            .child_elements()
            .any(|c| c.prefix() == "m" && c.local_name() == "oMath");
        if !has_omath {
            rep.push(
                "OMML_MATHPARA_EMPTY",
                WordConformanceTier::Warning,
                Some(part_name.to_string()),
                "<m:oMathPara> contains no <m:oMath> expression child",
            );
        }
    }

    let now_inside_math = if is_m && loc == "oMath" {
        summary.math_zones += 1;
        true
    } else {
        inside_math
    };

    if is_m && now_inside_math {
        validate_omml_construct(part_name, el, summary, rep);
    } else if is_m && !inside_math && loc != "oMathPara" && loc != "mathPr" && !loc.ends_with("Pr")
    {
        rep.push(
            "OMML_STRAY_CONSTRUCT_OUTSIDE_OMATH",
            WordConformanceTier::EditRefusedCorrupt,
            Some(part_name.to_string()),
            format!("<m:{}> placed outside <m:oMath> or <m:mathPr>", loc),
        );
    }

    for ch in el.child_elements() {
        walk_for_math_zones(part_name, ch, now_inside_math, summary, rep);
    }
}

fn validate_omml_construct(
    part_name: &str,
    el: &XmlElement,
    summary: &mut OmmlAuditSummary,
    rep: &mut ValidationReport,
) {
    match el.local_name() {
        "f" => {
            summary.fractions += 1;
            require_math_children(part_name, el, "f", &["num", "den"], rep);
        }
        "rad" => {
            summary.radicals += 1;
            require_math_children(part_name, el, "rad", &["deg", "e"], rep);
        }
        "nary" => {
            summary.nary_operators += 1;
            require_math_children(part_name, el, "nary", &["sub", "sup", "e"], rep);
        }
        "sSup" => {
            require_math_children(part_name, el, "sSup", &["e", "sup"], rep);
        }
        "sSub" => {
            require_math_children(part_name, el, "sSub", &["e", "sub"], rep);
        }
        "sSubSup" => {
            require_math_children(part_name, el, "sSubSup", &["e", "sub", "sup"], rep);
        }
        "sPre" => {
            require_math_children(part_name, el, "sPre", &["sub", "sup", "e"], rep);
        }
        "func" => {
            require_math_children(part_name, el, "func", &["fName", "e"], rep);
        }
        "limLow" => {
            require_math_children(part_name, el, "limLow", &["e", "lim"], rep);
        }
        "limUpp" => {
            require_math_children(part_name, el, "limUpp", &["e", "lim"], rep);
        }
        "acc" | "bar" | "box" | "borderBox" | "groupChr" => {
            require_math_children(part_name, el, el.local_name(), &["e"], rep);
        }
        "d" => {
            let has_e = el.child_elements().any(|c| c.local_name() == "e");
            if !has_e {
                rep.push(
                    "OMML_DELIMITER_MISSING_BODY",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    "<m:d> delimiter construct requires at least one <m:e> element",
                );
            }
        }
        "eqArr" => {
            let has_e = el.child_elements().any(|c| c.local_name() == "e");
            if !has_e {
                rep.push(
                    "OMML_EQARR_EMPTY",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    "<m:eqArr> equation array requires at least one <m:e> row",
                );
            }
        }
        "m" => {
            summary.matrices += 1;
            validate_omml_matrix(part_name, el, rep);
        }
        _ => {}
    }
}

fn require_math_children(
    part_name: &str,
    el: &XmlElement,
    construct_name: &str,
    required_locals: &[&str],
    rep: &mut ValidationReport,
) {
    for &req in required_locals {
        if !el.child_elements().any(|c| c.local_name() == req) {
            rep.push(
                "OMML_MISSING_REQUIRED_ARG",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                format!(
                    "<m:{}> missing required <m:{}> argument element",
                    construct_name, req
                ),
            );
        }
    }
}

fn validate_omml_matrix(part_name: &str, m_el: &XmlElement, rep: &mut ValidationReport) {
    let rows: Vec<&XmlElement> = m_el
        .child_elements()
        .filter(|c| c.local_name() == "mr")
        .collect();
    if rows.is_empty() {
        rep.push(
            "OMML_MATRIX_NO_ROWS",
            WordConformanceTier::EditRefusedCorrupt,
            Some(part_name.to_string()),
            "<m:m> matrix contains zero <m:mr> rows",
        );
        return;
    }

    let mut expected_cols: Option<usize> = None;
    for (r_idx, row) in rows.iter().enumerate() {
        let cols = row
            .child_elements()
            .filter(|c| c.local_name() == "e")
            .count();
        if cols == 0 {
            rep.push(
                "OMML_MATRIX_EMPTY_ROW",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                format!("<m:mr> row {} in <m:m> has zero <m:e> cells", r_idx),
            );
        }
        if let Some(exp) = expected_cols {
            if cols != exp {
                rep.push(
                    "OMML_MATRIX_RAGGED_COLUMNS",
                    WordConformanceTier::Warning,
                    Some(part_name.to_string()),
                    format!(
                        "<m:m> row {} has {} cells, differing from row 0 ({} cells)",
                        r_idx, cols, exp
                    ),
                );
            }
        } else {
            expected_cols = Some(cols);
        }
    }
}
