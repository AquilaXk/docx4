use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::OpcPackage;
use docx4_xml::{XmlElement, XmlLimits};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TransitionalFsmAudit {
    pub elements_transitioned: usize,
    pub property_blocks_ordered: usize,
    pub table_rows_fsm_checked: usize,
    pub sequence_order_anomalies: usize,
    pub cardinality_violations: usize,
}

pub fn validate_transitional_wml_automaton(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    enforce_sequence_warnings: bool,
    rep: &mut ValidationReport,
) -> TransitionalFsmAudit {
    let mut audit = TransitionalFsmAudit::default();

    for (part_name, payload) in &pkg.entries {
        if !part_name.starts_with("word/") || !part_name.ends_with(".xml") {
            continue;
        }
        let doc = match docx4_xml::parse_xml_bytes(payload.bytes(), xml_limits) {
            Ok(d) => d,
            Err(_) => continue,
        };
        run_wml_automaton_on_tree(
            &doc.root,
            part_name,
            enforce_sequence_warnings,
            &mut audit,
            rep,
        );
    }

    audit
}

fn run_wml_automaton_on_tree(
    root: &XmlElement,
    part_name: &str,
    enforce_seq: bool,
    audit: &mut TransitionalFsmAudit,
    rep: &mut ValidationReport,
) {
    let mut stack = vec![root];
    while let Some(el) = stack.pop() {
        audit.elements_transitioned += 1;
        let prefix = if el.prefix().is_empty() {
            "w"
        } else {
            el.prefix()
        };
        if prefix == "w" {
            match el.local_name() {
                "p" => check_paragraph_fsm(el, part_name, enforce_seq, audit, rep),
                "r" => check_run_fsm(el, part_name, enforce_seq, audit, rep),
                "tbl" => check_table_fsm(el, part_name, enforce_seq, audit, rep),
                "tr" => {
                    audit.table_rows_fsm_checked += 1;
                    check_table_row_fsm(el, part_name, enforce_seq, audit, rep);
                }
                "tc" => check_table_cell_fsm(el, part_name, enforce_seq, audit, rep),
                "style" => check_style_def_fsm(el, part_name, enforce_seq, audit, rep),
                "lvl" => check_numbering_lvl_fsm(el, part_name, audit, rep),
                _ => {}
            }
        }
        for c in el.child_elements() {
            stack.push(c);
        }
    }
}

fn check_paragraph_fsm(
    p_el: &XmlElement,
    part_name: &str,
    enforce_seq: bool,
    audit: &mut TransitionalFsmAudit,
    rep: &mut ValidationReport,
) {
    let mut ppr_count = 0usize;
    let mut seen_content = false;
    for c in p_el.child_elements() {
        if c.local_name() == "pPr"
            && (if c.prefix().is_empty() {
                "w"
            } else {
                c.prefix()
            }) == "w"
        {
            ppr_count += 1;
            audit.property_blocks_ordered += 1;
            if seen_content {
                audit.sequence_order_anomalies += 1;
                if enforce_seq {
                    rep.push(
                        "FSM_PPR_AFTER_CONTENT",
                        WordConformanceTier::Warning,
                        Some(part_name.to_string()),
                        "<w:pPr> must precede paragraph run/inline content",
                    );
                }
            }
            check_ppr_internal_fsm(c, part_name, enforce_seq, audit, rep);
        } else {
            seen_content = true;
        }
    }
    if ppr_count > 1 {
        audit.cardinality_violations += 1;
        rep.push(
            "FSM_DUPLICATE_PPR",
            WordConformanceTier::Warning,
            Some(part_name.to_string()),
            format!("<w:p> contains {} <w:pPr> blocks (max 1)", ppr_count),
        );
    }
}

fn check_ppr_internal_fsm(
    ppr: &XmlElement,
    part_name: &str,
    enforce_seq: bool,
    audit: &mut TransitionalFsmAudit,
    rep: &mut ValidationReport,
) {
    let children: Vec<&XmlElement> = ppr.child_elements().collect();
    for (idx, c) in children.iter().enumerate() {
        let loc = c.local_name();
        if loc == "pPrChange" && idx + 1 != children.len() {
            audit.sequence_order_anomalies += 1;
            if enforce_seq {
                rep.push(
                    "FSM_PPRCHANGE_NOT_LAST",
                    WordConformanceTier::Warning,
                    Some(part_name.to_string()),
                    "<w:pPrChange> must be the final child of <w:pPr>",
                );
            }
        }
        if loc == "sectPr" && idx + 1 != children.len() {
            let next_is_change =
                idx + 2 == children.len() && children[idx + 1].local_name() == "pPrChange";
            if !next_is_change {
                audit.sequence_order_anomalies += 1;
                if enforce_seq {
                    rep.push(
                        "FSM_PPR_SECTPR_ORDER",
                        WordConformanceTier::Warning,
                        Some(part_name.to_string()),
                        "<w:sectPr> inside <w:pPr> must trail other paragraph properties",
                    );
                }
            }
        }
    }
}

fn check_run_fsm(
    r_el: &XmlElement,
    part_name: &str,
    enforce_seq: bool,
    audit: &mut TransitionalFsmAudit,
    rep: &mut ValidationReport,
) {
    let mut rpr_count = 0usize;
    let mut seen_run_leaf = false;
    for c in r_el.child_elements() {
        if c.local_name() == "rPr"
            && (if c.prefix().is_empty() {
                "w"
            } else {
                c.prefix()
            }) == "w"
        {
            rpr_count += 1;
            audit.property_blocks_ordered += 1;
            if seen_run_leaf {
                audit.sequence_order_anomalies += 1;
                if enforce_seq {
                    rep.push(
                        "FSM_RPR_AFTER_LEAF",
                        WordConformanceTier::Warning,
                        Some(part_name.to_string()),
                        "<w:rPr> must appear as the first child of <w:r>",
                    );
                }
            }
        } else {
            seen_run_leaf = true;
            if matches!(c.local_name(), "p" | "tbl" | "tr" | "tc" | "body") {
                audit.cardinality_violations += 1;
                rep.push(
                    "FSM_BLOCK_INSIDE_RUN",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    format!("block element <{}> directly nested inside <w:r>", c.qname),
                );
            }
        }
    }
    if rpr_count > 1 {
        audit.cardinality_violations += 1;
        rep.push(
            "FSM_DUPLICATE_RPR",
            WordConformanceTier::Warning,
            Some(part_name.to_string()),
            format!("<w:r> contains {} <w:rPr> blocks (max 1)", rpr_count),
        );
    }
}

fn check_table_fsm(
    tbl_el: &XmlElement,
    part_name: &str,
    enforce_seq: bool,
    audit: &mut TransitionalFsmAudit,
    rep: &mut ValidationReport,
) {
    let mut phase = 0u8;
    let mut tbl_pr_count = 0usize;
    let mut tbl_grid_count = 0usize;

    for c in tbl_el.child_elements() {
        match c.local_name() {
            "tblPr" => {
                tbl_pr_count += 1;
                audit.property_blocks_ordered += 1;
                if phase > 0 {
                    audit.sequence_order_anomalies += 1;
                    if enforce_seq {
                        rep.push(
                            "FSM_TBLPR_OUT_OF_ORDER",
                            WordConformanceTier::Warning,
                            Some(part_name.to_string()),
                            "<w:tblPr> appears after <w:tblGrid> or <w:tr>",
                        );
                    }
                }
            }
            "tblGrid" => {
                tbl_grid_count += 1;
                if phase > 1 {
                    audit.sequence_order_anomalies += 1;
                    if enforce_seq {
                        rep.push(
                            "FSM_TBLGRID_AFTER_ROWS",
                            WordConformanceTier::Warning,
                            Some(part_name.to_string()),
                            "<w:tblGrid> appears after table row content",
                        );
                    }
                }
                phase = 1;
            }
            "tr" | "sdt" | "customXml" | "ins" | "del" => {
                phase = 2;
            }
            _ => {}
        }
    }

    if tbl_pr_count == 0 {
        audit.cardinality_violations += 1;
        if enforce_seq {
            rep.push(
                "FSM_TBL_MISSING_TBLPR",
                WordConformanceTier::Warning,
                Some(part_name.to_string()),
                "<w:tbl> missing required <w:tblPr>",
            );
        }
    } else if tbl_pr_count > 1 {
        audit.cardinality_violations += 1;
        rep.push(
            "FSM_TBL_DUPLICATE_TBLPR",
            WordConformanceTier::EditRefusedCorrupt,
            Some(part_name.to_string()),
            "<w:tbl> contains multiple <w:tblPr> children",
        );
    }

    if tbl_grid_count > 1 {
        audit.cardinality_violations += 1;
        rep.push(
            "FSM_TBL_DUPLICATE_TBLGRID",
            WordConformanceTier::EditRefusedCorrupt,
            Some(part_name.to_string()),
            "<w:tbl> contains multiple <w:tblGrid> children",
        );
    }
}

fn check_table_row_fsm(
    tr_el: &XmlElement,
    part_name: &str,
    enforce_seq: bool,
    audit: &mut TransitionalFsmAudit,
    rep: &mut ValidationReport,
) {
    let mut seen_cell = false;
    let mut tr_pr_count = 0usize;
    let mut tbl_pr_ex_count = 0usize;
    for c in tr_el.child_elements() {
        match c.local_name() {
            "tblPrEx" => {
                tbl_pr_ex_count += 1;
                if seen_cell && enforce_seq {
                    audit.sequence_order_anomalies += 1;
                    rep.push(
                        "FSM_TBLPREX_AFTER_TC",
                        WordConformanceTier::Warning,
                        Some(part_name.to_string()),
                        "<w:tblPrEx> appears after <w:tc>",
                    );
                }
            }
            "trPr" => {
                tr_pr_count += 1;
                if seen_cell && enforce_seq {
                    audit.sequence_order_anomalies += 1;
                    rep.push(
                        "FSM_TRPR_AFTER_TC",
                        WordConformanceTier::Warning,
                        Some(part_name.to_string()),
                        "<w:trPr> appears after <w:tc>",
                    );
                }
            }
            "tc" | "sdt" | "customXml" => seen_cell = true,
            _ => {}
        }
    }
    if tr_pr_count > 1 || tbl_pr_ex_count > 1 {
        audit.cardinality_violations += 1;
        rep.push(
            "FSM_TR_DUPLICATE_PROPS",
            WordConformanceTier::Warning,
            Some(part_name.to_string()),
            "<w:tr> contains duplicate <w:trPr> or <w:tblPrEx>",
        );
    }
}

fn check_table_cell_fsm(
    tc_el: &XmlElement,
    part_name: &str,
    enforce_seq: bool,
    audit: &mut TransitionalFsmAudit,
    rep: &mut ValidationReport,
) {
    let mut seen_block = false;
    let mut tc_pr_count = 0usize;
    for c in tc_el.child_elements() {
        if c.local_name() == "tcPr" {
            tc_pr_count += 1;
            if seen_block && enforce_seq {
                audit.sequence_order_anomalies += 1;
                rep.push(
                    "FSM_TCPR_AFTER_BLOCK",
                    WordConformanceTier::Warning,
                    Some(part_name.to_string()),
                    "<w:tcPr> appears after cell block content",
                );
            }
        } else {
            seen_block = true;
        }
    }
    if tc_pr_count > 1 {
        audit.cardinality_violations += 1;
        rep.push(
            "FSM_TC_DUPLICATE_TCPR",
            WordConformanceTier::Warning,
            Some(part_name.to_string()),
            "<w:tc> contains multiple <w:tcPr> children",
        );
    }
}

fn check_style_def_fsm(
    st_el: &XmlElement,
    part_name: &str,
    enforce_seq: bool,
    audit: &mut TransitionalFsmAudit,
    rep: &mut ValidationReport,
) {
    let mut name_cnt = 0usize;
    let mut based_on_cnt = 0usize;
    for c in st_el.child_elements() {
        match c.local_name() {
            "name" => name_cnt += 1,
            "basedOn" => based_on_cnt += 1,
            "tblStylePr"
                if c.attr("w:type")
                    .or_else(|| c.attr_by_local("type"))
                    .is_none() =>
            {
                audit.cardinality_violations += 1;
                rep.push(
                    "FSM_TBLSTYLEPR_MISSING_TYPE",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    "<w:tblStylePr> missing required w:type condition attribute",
                );
            }
            _ => {}
        }
    }
    if (name_cnt > 1 || based_on_cnt > 1) && enforce_seq {
        audit.cardinality_violations += 1;
        rep.push(
            "FSM_STYLE_DUPLICATE_SCALAR_PROP",
            WordConformanceTier::Warning,
            Some(part_name.to_string()),
            "<w:style> defines multiple <w:name> or <w:basedOn> elements",
        );
    }
}

fn check_numbering_lvl_fsm(
    lvl_el: &XmlElement,
    part_name: &str,
    audit: &mut TransitionalFsmAudit,
    rep: &mut ValidationReport,
) {
    if let Some(raw) = lvl_el
        .attr("w:ilvl")
        .or_else(|| lvl_el.attr_by_local("ilvl"))
    {
        match raw.parse::<i32>() {
            Ok(v) if (0..=8).contains(&v) => {}
            _ => {
                audit.cardinality_violations += 1;
                rep.push(
                    "FSM_LVL_ILVL_RANGE",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    format!("<w:lvl> w:ilvl='{}' outside [0..8]", raw),
                );
            }
        }
    }
}
