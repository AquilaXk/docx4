use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::OpcPackage;
use docx4_xml::{XmlElement, XmlLimits};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OmmlStructuralArityAudit {
    pub math_zones_inspected: usize,
    pub fractions_checked: usize,
    pub radicals_checked: usize,
    pub nary_operators_checked: usize,
    pub scripts_checked: usize,
    pub delimiters_checked: usize,
    pub matrices_checked: usize,
    pub eq_arrays_checked: usize,
    pub functions_checked: usize,
}

pub fn validate_omml_structural_arity(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    strict_mode: bool,
    rep: &mut ValidationReport,
) -> OmmlStructuralArityAudit {
    let mut audit = OmmlStructuralArityAudit::default();

    for (part_name, payload) in &pkg.entries {
        if !part_name.starts_with("word/") || !part_name.ends_with(".xml") {
            continue;
        }
        let doc = match docx4_xml::parse_xml_bytes(payload.bytes(), xml_limits) {
            Ok(d) => d,
            Err(_) => continue,
        };
        walk_math_arity_tree(&doc.root, false, part_name, strict_mode, &mut audit, rep);
    }

    audit
}

fn walk_math_arity_tree(
    el: &XmlElement,
    in_math: bool,
    part_name: &str,
    strict_mode: bool,
    audit: &mut OmmlStructuralArityAudit,
    rep: &mut ValidationReport,
) {
    let prefix = el.prefix();
    let loc = el.local_name();
    let now_math = in_math || (prefix == "m" && matches!(loc, "oMath" | "oMathPara"));

    if prefix == "m" && loc == "oMath" {
        audit.math_zones_inspected += 1;
    }

    if now_math && prefix == "w" && matches!(loc, "p" | "tbl" | "tr" | "tc" | "sectPr") {
        rep.push(
            "OMML_ILLEGAL_WML_BLOCK_INSIDE_MATH",
            WordConformanceTier::EditRefusedCorrupt,
            Some(part_name.to_string()),
            format!(
                "illegal block <{}> nested inside Office Math expression",
                el.qname
            ),
        );
    }

    if prefix == "m" {
        match loc {
            "f" => {
                audit.fractions_checked += 1;
                require_math_slots(
                    el,
                    &["num", "den"],
                    part_name,
                    "OMML_FRAC_SLOT_MISSING",
                    rep,
                );
                check_fraction_pr(el, part_name, rep);
            }
            "rad" => {
                audit.radicals_checked += 1;
                require_math_slots(el, &["deg", "e"], part_name, "OMML_RAD_SLOT_MISSING", rep);
            }
            "nary" => {
                audit.nary_operators_checked += 1;
                require_math_slots(
                    el,
                    &["sub", "sup", "e"],
                    part_name,
                    "OMML_NARY_SLOT_MISSING",
                    rep,
                );
            }
            "sSub" => {
                audit.scripts_checked += 1;
                require_math_slots(el, &["e", "sub"], part_name, "OMML_SSUB_SLOT_MISSING", rep);
            }
            "sSup" => {
                audit.scripts_checked += 1;
                require_math_slots(el, &["e", "sup"], part_name, "OMML_SSUP_SLOT_MISSING", rep);
            }
            "sSubSup" => {
                audit.scripts_checked += 1;
                require_math_slots(
                    el,
                    &["e", "sub", "sup"],
                    part_name,
                    "OMML_SSUBSUP_SLOT_MISSING",
                    rep,
                );
            }
            "sPre" => {
                audit.scripts_checked += 1;
                require_math_slots(
                    el,
                    &["sub", "sup", "e"],
                    part_name,
                    "OMML_SPRE_SLOT_MISSING",
                    rep,
                );
            }
            "limLow" | "limUpp" => {
                audit.scripts_checked += 1;
                require_math_slots(el, &["e", "lim"], part_name, "OMML_LIM_SLOT_MISSING", rep);
            }
            "func" => {
                audit.functions_checked += 1;
                require_math_slots(
                    el,
                    &["fName", "e"],
                    part_name,
                    "OMML_FUNC_SLOT_MISSING",
                    rep,
                );
            }
            "acc" | "bar" | "box" | "borderBox" | "groupChr" | "phant" => {
                require_math_slots(el, &["e"], part_name, "OMML_UNARY_BASE_MISSING", rep);
            }
            "d" => {
                audit.delimiters_checked += 1;
                let e_count = el
                    .child_elements()
                    .filter(|c| c.local_name() == "e")
                    .count();
                if e_count == 0 {
                    rep.push(
                        "OMML_DELIM_NO_ELEMENT",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some(part_name.to_string()),
                        "<m:d> delimiter container requires at least one <m:e> element",
                    );
                }
                check_delim_pr(el, part_name, rep);
            }
            "eqArr" => {
                audit.eq_arrays_checked += 1;
                let e_count = el
                    .child_elements()
                    .filter(|c| c.local_name() == "e")
                    .count();
                if e_count == 0 {
                    rep.push(
                        "OMML_EQARR_EMPTY",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some(part_name.to_string()),
                        "<m:eqArr> equation array requires at least one <m:e> row",
                    );
                }
            }
            "m" => {
                audit.matrices_checked += 1;
                validate_matrix_arity_and_mc_count(el, part_name, strict_mode, rep);
            }
            _ => {}
        }
    }

    for c in el.child_elements() {
        walk_math_arity_tree(c, now_math, part_name, strict_mode, audit, rep);
    }
}

fn require_math_slots(
    el: &XmlElement,
    required_locals: &[&str],
    part_name: &str,
    code: &'static str,
    rep: &mut ValidationReport,
) {
    for &req in required_locals {
        let count = el
            .child_elements()
            .filter(|c| c.local_name() == req)
            .count();
        if count != 1 {
            rep.push(
                code,
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                format!(
                    "<{}> requires exactly 1 <m:{}> child, found {}",
                    el.qname, req, count
                ),
            );
        }
    }
}

fn check_fraction_pr(f_el: &XmlElement, part_name: &str, rep: &mut ValidationReport) {
    if let Some(fpr) = f_el.child_elements().find(|c| c.local_name() == "fPr") {
        if let Some(tp) = fpr.child_elements().find(|c| c.local_name() == "type") {
            if let Some(v) = tp.attr("m:val").or_else(|| tp.attr_by_local("val")) {
                if !matches!(v, "bar" | "skw" | "lin" | "noBar") {
                    rep.push(
                        "OMML_INVALID_FRAC_TYPE",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some(part_name.to_string()),
                        format!("invalid m:fPr m:type val='{}'", v),
                    );
                }
            }
        }
    }
}

fn check_delim_pr(d_el: &XmlElement, part_name: &str, rep: &mut ValidationReport) {
    if let Some(dpr) = d_el.child_elements().find(|c| c.local_name() == "dPr") {
        for chr_tag in ["begChr", "sepChr", "endChr"] {
            if let Some(ce) = dpr.child_elements().find(|c| c.local_name() == chr_tag) {
                if let Some(v) = ce.attr("m:val").or_else(|| ce.attr_by_local("val")) {
                    if v.chars().count() > 1 {
                        rep.push(
                            "OMML_DELIM_MULTI_CHAR_ATTR",
                            WordConformanceTier::Warning,
                            Some(part_name.to_string()),
                            format!(
                                "<m:{}> m:val='{}' exceeds single ST_Char codepoint",
                                chr_tag, v
                            ),
                        );
                    }
                }
            }
        }
    }
}

fn validate_matrix_arity_and_mc_count(
    m_el: &XmlElement,
    part_name: &str,
    strict_mode: bool,
    rep: &mut ValidationReport,
) {
    let mut declared_cols = 0usize;
    if let Some(mpr) = m_el.child_elements().find(|c| c.local_name() == "mPr") {
        if let Some(mcs) = mpr.child_elements().find(|c| c.local_name() == "mcs") {
            for mc in mcs.child_elements().filter(|c| c.local_name() == "mc") {
                let cnt = mc
                    .child_elements()
                    .find(|c| c.local_name() == "mcPr")
                    .and_then(|pr| pr.child_elements().find(|x| x.local_name() == "count"))
                    .and_then(|ce| ce.attr("m:val").or_else(|| ce.attr_by_local("val")))
                    .and_then(|s| s.parse::<usize>().ok())
                    .unwrap_or(1);
                declared_cols += cnt;
            }
        }
    }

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

    let first_cols = rows[0]
        .child_elements()
        .filter(|c| c.local_name() == "e")
        .count();
    if declared_cols > 0 && first_cols != declared_cols && strict_mode {
        rep.push(
            "OMML_MATRIX_MCS_COL_MISMATCH",
            WordConformanceTier::Warning,
            Some(part_name.to_string()),
            format!(
                "m:mcs column sum {} != m:mr cell count {}",
                declared_cols, first_cols
            ),
        );
    }
}
