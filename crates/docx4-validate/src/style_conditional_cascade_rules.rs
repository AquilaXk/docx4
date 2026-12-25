use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::OpcPackage;
use docx4_xml::{XmlElement, XmlLimits};
use std::collections::{BTreeMap, BTreeSet};

const VALID_TBL_STYLE_CONDITIONS: &[&str] = &[
    "band1Horz",
    "band1Vert",
    "band2Horz",
    "band2Vert",
    "firstCol",
    "firstRow",
    "lastCol",
    "lastRow",
    "neCell",
    "nwCell",
    "seCell",
    "swCell",
    "wholeTable",
];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StyleConditionalCascadeAudit {
    pub has_doc_defaults: bool,
    pub latent_style_exceptions: usize,
    pub declared_latent_count: Option<usize>,
    pub default_styles_by_type: BTreeMap<String, Vec<String>>,
    pub linked_style_pairs_checked: usize,
    pub table_style_conditions_checked: usize,
    pub max_inheritance_chain_depth: usize,
}

pub fn validate_style_conditional_cascade(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    strict_mode: bool,
    rep: &mut ValidationReport,
) -> StyleConditionalCascadeAudit {
    let mut audit = StyleConditionalCascadeAudit::default();
    let raw = match pkg.part_bytes("word/styles.xml") {
        Some(b) => b,
        None => return audit,
    };
    let doc = match docx4_xml::parse_xml_bytes(raw, xml_limits) {
        Ok(d) => d,
        Err(_) => return audit,
    };
    if doc.root.local_name() != "styles" {
        return audit;
    }

    let mut style_types: BTreeMap<String, String> = BTreeMap::new();
    let mut link_targets: BTreeMap<String, String> = BTreeMap::new();
    let mut next_targets: BTreeMap<String, String> = BTreeMap::new();
    let mut based_on_map: BTreeMap<String, String> = BTreeMap::new();
    let mut doc_defaults_cnt = 0usize;

    for c in doc.root.child_elements() {
        match c.local_name() {
            "docDefaults" => {
                doc_defaults_cnt += 1;
                audit.has_doc_defaults = true;
                inspect_doc_defaults(c, rep);
            }
            "latentStyles" => {
                inspect_latent_styles(c, &mut audit, rep);
            }
            "style" => {
                inspect_style_entry(
                    c,
                    &mut style_types,
                    &mut link_targets,
                    &mut next_targets,
                    &mut based_on_map,
                    &mut audit,
                    rep,
                );
            }
            _ => {}
        }
    }

    if doc_defaults_cnt > 1 {
        rep.push(
            "STYLE_DUPLICATE_DOCDEFAULTS",
            WordConformanceTier::EditRefusedCorrupt,
            Some("word/styles.xml".to_string()),
            "word/styles.xml contains multiple <w:docDefaults> blocks",
        );
    }

    for (stype, defaults) in &audit.default_styles_by_type {
        if defaults.len() > 1 && strict_mode {
            rep.push(
                "STYLE_MULTIPLE_DEFAULTS_FOR_TYPE",
                WordConformanceTier::Warning,
                Some("word/styles.xml".to_string()),
                format!(
                    "multiple default styles declared for w:type='{}': {:?}",
                    stype, defaults
                ),
            );
        }
    }

    verify_linked_style_reciprocity(&style_types, &link_targets, strict_mode, &mut audit, rep);
    verify_next_style_targets(&style_types, &next_targets, strict_mode, rep);
    compute_max_cascade_depth(&based_on_map, &mut audit, rep);

    audit
}

fn inspect_doc_defaults(dd: &XmlElement, rep: &mut ValidationReport) {
    let rpr_cnt = dd
        .child_elements()
        .filter(|c| c.local_name() == "rPrDefault")
        .count();
    let ppr_cnt = dd
        .child_elements()
        .filter(|c| c.local_name() == "pPrDefault")
        .count();
    if rpr_cnt > 1 || ppr_cnt > 1 {
        rep.push(
            "STYLE_DOCDEFAULTS_DUP_SUBBLOCK",
            WordConformanceTier::EditRefusedCorrupt,
            Some("word/styles.xml".to_string()),
            "<w:docDefaults> contains duplicate rPrDefault or pPrDefault",
        );
    }
}

fn inspect_latent_styles(
    ls: &XmlElement,
    audit: &mut StyleConditionalCascadeAudit,
    rep: &mut ValidationReport,
) {
    if let Some(cnt) = ls
        .attr("w:count")
        .or_else(|| ls.attr_by_local("count"))
        .and_then(|s| s.parse::<usize>().ok())
    {
        audit.declared_latent_count = Some(cnt);
    }

    if let Some(prio_raw) = ls
        .attr("w:defUIPriority")
        .or_else(|| ls.attr_by_local("defUIPriority"))
    {
        if prio_raw
            .parse::<i32>()
            .map(|p| !(0..=99).contains(&p))
            .unwrap_or(true)
        {
            rep.push(
                "STYLE_LATENT_PRIORITY_RANGE",
                WordConformanceTier::Warning,
                Some("word/styles.xml".to_string()),
                format!(
                    "w:latentStyles defUIPriority='{}' outside [0..99]",
                    prio_raw
                ),
            );
        }
    }

    let mut seen_names = BTreeSet::new();
    for exc in ls
        .child_elements()
        .filter(|c| c.local_name() == "lsdException")
    {
        audit.latent_style_exceptions += 1;
        match exc.attr("w:name").or_else(|| exc.attr_by_local("name")) {
            Some(nm) if !nm.is_empty() => {
                if !seen_names.insert(nm.to_ascii_lowercase()) {
                    rep.push(
                        "STYLE_LATENT_DUPLICATE_EXCEPTION",
                        WordConformanceTier::Warning,
                        Some("word/styles.xml".to_string()),
                        format!("duplicate w:lsdException name='{}'", nm),
                    );
                }
            }
            _ => {
                rep.push(
                    "STYLE_LATENT_MISSING_NAME",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some("word/styles.xml".to_string()),
                    "<w:lsdException> missing required w:name",
                );
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn inspect_style_entry(
    st: &XmlElement,
    style_types: &mut BTreeMap<String, String>,
    link_targets: &mut BTreeMap<String, String>,
    next_targets: &mut BTreeMap<String, String>,
    based_on_map: &mut BTreeMap<String, String>,
    audit: &mut StyleConditionalCascadeAudit,
    rep: &mut ValidationReport,
) {
    let sid = match st.attr("w:styleId").or_else(|| st.attr_by_local("styleId")) {
        Some(s) if !s.is_empty() => s.to_string(),
        _ => return,
    };
    let stype = st
        .attr("w:type")
        .or_else(|| st.attr_by_local("type"))
        .unwrap_or("paragraph")
        .to_string();

    let is_def = st
        .attr("w:default")
        .or_else(|| st.attr_by_local("default"))
        .map(|v| matches!(v, "1" | "true" | "on"))
        .unwrap_or(false);
    if is_def {
        audit
            .default_styles_by_type
            .entry(stype.clone())
            .or_default()
            .push(sid.clone());
    }

    style_types.insert(sid.clone(), stype.clone());

    let mut seen_tbl_conds = BTreeSet::new();
    for c in st.child_elements() {
        match c.local_name() {
            "basedOn" => {
                if let Some(v) = c.attr("w:val").or_else(|| c.attr_by_local("val")) {
                    based_on_map.insert(sid.clone(), v.to_string());
                }
            }
            "link" => {
                if let Some(v) = c.attr("w:val").or_else(|| c.attr_by_local("val")) {
                    link_targets.insert(sid.clone(), v.to_string());
                }
            }
            "next" => {
                if let Some(v) = c.attr("w:val").or_else(|| c.attr_by_local("val")) {
                    next_targets.insert(sid.clone(), v.to_string());
                }
            }
            "uiPriority" => {
                if let Some(raw) = c.attr("w:val").or_else(|| c.attr_by_local("val")) {
                    if raw
                        .parse::<i32>()
                        .map(|p| !(0..=99).contains(&p))
                        .unwrap_or(true)
                    {
                        rep.push(
                            "STYLE_UIPRIORITY_OUT_OF_RANGE",
                            WordConformanceTier::Warning,
                            Some("word/styles.xml".to_string()),
                            format!("style '{}' w:uiPriority='{}' outside [0..99]", sid, raw),
                        );
                    }
                }
            }
            "tblStylePr" => {
                audit.table_style_conditions_checked += 1;
                if stype != "table" {
                    rep.push(
                        "STYLE_TBLSTYLEPR_ON_NON_TABLE_STYLE",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some("word/styles.xml".to_string()),
                        format!("non-table style '{}' contains <w:tblStylePr>", sid),
                    );
                }
                if let Some(cond) = c.attr("w:type").or_else(|| c.attr_by_local("type")) {
                    if VALID_TBL_STYLE_CONDITIONS.binary_search(&cond).is_err() {
                        rep.push(
                            "STYLE_INVALID_TBLSTYLEPR_CONDITION",
                            WordConformanceTier::EditRefusedCorrupt,
                            Some("word/styles.xml".to_string()),
                            format!("invalid w:tblStylePr w:type='{}' on style '{}'", cond, sid),
                        );
                    } else if !seen_tbl_conds.insert(cond.to_string()) {
                        rep.push(
                            "STYLE_DUPLICATE_TBLSTYLEPR_CONDITION",
                            WordConformanceTier::Warning,
                            Some("word/styles.xml".to_string()),
                            format!(
                                "duplicate w:tblStylePr condition '{}' on style '{}'",
                                cond, sid
                            ),
                        );
                    }
                }
            }
            "tblPr" => {
                for sub in c.child_elements() {
                    if matches!(
                        sub.local_name(),
                        "tblStyleRowBandSize" | "tblStyleColBandSize"
                    ) {
                        if let Some(raw) = sub.attr("w:val").or_else(|| sub.attr_by_local("val")) {
                            if raw
                                .parse::<i32>()
                                .map(|b| !(1..=64).contains(&b))
                                .unwrap_or(true)
                            {
                                rep.push(
                                    "STYLE_BAND_SIZE_OUT_OF_RANGE",
                                    WordConformanceTier::Warning,
                                    Some("word/styles.xml".to_string()),
                                    format!("{} val='{}' outside [1..64]", sub.local_name(), raw),
                                );
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

fn verify_linked_style_reciprocity(
    style_types: &BTreeMap<String, String>,
    link_targets: &BTreeMap<String, String>,
    strict_mode: bool,
    audit: &mut StyleConditionalCascadeAudit,
    rep: &mut ValidationReport,
) {
    for (src_id, dst_id) in link_targets {
        audit.linked_style_pairs_checked += 1;
        let src_type = style_types.get(src_id).map(|s| s.as_str()).unwrap_or("");
        let dst_type = match style_types.get(dst_id) {
            Some(t) => t.as_str(),
            None => {
                rep.push(
                    "STYLE_LINK_TARGET_MISSING",
                    WordConformanceTier::Warning,
                    Some("word/styles.xml".to_string()),
                    format!(
                        "style '{}' w:link targets missing styleId '{}'",
                        src_id, dst_id
                    ),
                );
                continue;
            }
        };

        let valid_pair = (src_type == "paragraph" && dst_type == "character")
            || (src_type == "character" && dst_type == "paragraph");
        if !valid_pair {
            rep.push(
                "STYLE_LINK_INVALID_TYPE_PAIR",
                WordConformanceTier::Warning,
                Some("word/styles.xml".to_string()),
                format!(
                    "w:link between '{}' ({}) and '{}' ({}) must pair paragraph <-> character",
                    src_id, src_type, dst_id, dst_type
                ),
            );
        } else if strict_mode
            && link_targets.get(dst_id).map(|s| s.as_str()) != Some(src_id.as_str())
        {
            rep.push(
                "STYLE_LINK_ASYMMETRIC",
                WordConformanceTier::Warning,
                Some("word/styles.xml".to_string()),
                format!(
                    "style '{}' links to '{}' without reciprocal w:link back",
                    src_id, dst_id
                ),
            );
        }
    }
}

fn verify_next_style_targets(
    style_types: &BTreeMap<String, String>,
    next_targets: &BTreeMap<String, String>,
    strict_mode: bool,
    rep: &mut ValidationReport,
) {
    for (src_id, nxt_id) in next_targets {
        match style_types.get(nxt_id) {
            Some(t) => {
                if t != "paragraph" {
                    rep.push(
                        "STYLE_NEXT_NON_PARAGRAPH_TARGET",
                        WordConformanceTier::Warning,
                        Some("word/styles.xml".to_string()),
                        format!(
                            "style '{}' w:next targets non-paragraph style '{}' ({})",
                            src_id, nxt_id, t
                        ),
                    );
                }
            }
            None if strict_mode => {
                rep.push(
                    "STYLE_NEXT_MISSING_TARGET",
                    WordConformanceTier::Warning,
                    Some("word/styles.xml".to_string()),
                    format!(
                        "style '{}' w:next targets undefined style '{}'",
                        src_id, nxt_id
                    ),
                );
            }
            None => {}
        }
    }
}

fn compute_max_cascade_depth(
    based_on_map: &BTreeMap<String, String>,
    audit: &mut StyleConditionalCascadeAudit,
    rep: &mut ValidationReport,
) {
    for start in based_on_map.keys() {
        let mut seen = BTreeSet::new();
        let mut cur = start.as_str();
        let mut depth = 0usize;
        while let Some(par) = based_on_map.get(cur) {
            if !seen.insert(cur) {
                break;
            }
            depth += 1;
            cur = par.as_str();
        }
        if depth > audit.max_inheritance_chain_depth {
            audit.max_inheritance_chain_depth = depth;
        }
        if depth > 32 {
            rep.push(
                "STYLE_EXCESSIVE_INHERITANCE_DEPTH",
                WordConformanceTier::Warning,
                Some("word/styles.xml".to_string()),
                format!(
                    "style '{}' inheritance depth {} exceeds 32 levels",
                    start, depth
                ),
            );
        }
    }
}
