use crate::part_graph::{base_dir_for_part, rels_path_for_part};
use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::{OpcPackage, RelStore};
use docx4_xml::{XmlElement, XmlLimits};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SectionChainAudit {
    pub total_sections: usize,
    pub inline_paragraph_sections: usize,
    pub has_trailing_body_sect_pr: bool,
    pub header_references_checked: usize,
    pub footer_references_checked: usize,
    pub multi_column_sections: usize,
    pub landscape_sections: usize,
    pub line_numbered_sections: usize,
}

const MAX_WORD_PAGE_DIM_TWIPS: i64 = 31_680;
const MIN_WORD_PAGE_DIM_TWIPS: i64 = 144;
const MAX_WORD_COLUMNS: i64 = 45;

pub fn audit_package_sections_and_headers(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    strict_mode: bool,
    rep: &mut ValidationReport,
) -> SectionChainAudit {
    let mut audit = SectionChainAudit::default();
    let doc_bytes = match pkg.part_bytes("word/document.xml") {
        Some(b) => b,
        None => return audit,
    };
    let doc = match docx4_xml::parse_xml_bytes(doc_bytes, xml_limits) {
        Ok(d) => d,
        Err(_) => return audit,
    };
    let body = match doc.root.child_elements().find(|c| c.local_name() == "body") {
        Some(b) => b,
        None => {
            rep.push(
                "SECT_MISSING_BODY",
                WordConformanceTier::OpenRefusedFatal,
                Some("word/document.xml".to_string()),
                "<w:document> has no <w:body> child",
            );
            return audit;
        }
    };

    let rels_name = rels_path_for_part("word/document.xml");
    let doc_rels = pkg.rels.get(&rels_name);
    let base_dir = base_dir_for_part("word/document.xml");

    let body_children: Vec<&XmlElement> = body.child_elements().collect();
    for (idx, child) in body_children.iter().enumerate() {
        let loc = child.local_name();
        if loc == "sectPr" {
            if idx + 1 == body_children.len() {
                audit.has_trailing_body_sect_pr = true;
            } else {
                rep.push(
                    "SECT_MISPLACED_BODY_SECTPR",
                    if strict_mode {
                        WordConformanceTier::EditRefusedCorrupt
                    } else {
                        WordConformanceTier::Warning
                    },
                    Some("word/document.xml".to_string()),
                    "direct <w:sectPr> child of <w:body> appears before final child position",
                );
            }
            audit.total_sections += 1;
            validate_single_sect_pr(
                child,
                "word/document.xml",
                pkg,
                doc_rels,
                &base_dir,
                strict_mode,
                &mut audit,
                rep,
            );
        } else if loc == "p" {
            if let Some(ppr) = child.child_elements().find(|c| c.local_name() == "pPr") {
                if let Some(spr) = ppr.child_elements().find(|c| c.local_name() == "sectPr") {
                    audit.total_sections += 1;
                    audit.inline_paragraph_sections += 1;
                    validate_single_sect_pr(
                        spr,
                        "word/document.xml",
                        pkg,
                        doc_rels,
                        &base_dir,
                        strict_mode,
                        &mut audit,
                        rep,
                    );
                }
            }
        }
        check_forbidden_nested_sect_pr_in_tables_or_sdts(child, strict_mode, rep);
    }

    audit_header_footer_story_contents(pkg, xml_limits, strict_mode, rep);
    audit
}

fn check_forbidden_nested_sect_pr_in_tables_or_sdts(
    body_child: &XmlElement,
    strict_mode: bool,
    rep: &mut ValidationReport,
) {
    if body_child.local_name() != "tbl" {
        return;
    }
    let mut stack = vec![body_child];
    while let Some(el) = stack.pop() {
        if el.local_name() == "sectPr" {
            rep.push(
                "SECT_INSIDE_TABLE_CELL",
                if strict_mode {
                    WordConformanceTier::EditRefusedCorrupt
                } else {
                    WordConformanceTier::ContentLoss
                },
                Some("word/document.xml".to_string()),
                "<w:sectPr> nested inside <w:tbl> cell paragraph causes ECMA-376 section loss",
            );
        }
        for c in el.child_elements() {
            stack.push(c);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn validate_single_sect_pr(
    sect_pr: &XmlElement,
    part_name: &str,
    pkg: &OpcPackage,
    doc_rels: Option<&RelStore>,
    base_dir: &str,
    strict_mode: bool,
    audit: &mut SectionChainAudit,
    rep: &mut ValidationReport,
) {
    let mut seen_hdr_slots = BTreeSet::new();
    let mut seen_ftr_slots = BTreeSet::new();
    let mut page_w: Option<i64> = None;
    let mut page_h: Option<i64> = None;
    let mut mar_left: i64 = 0;
    let mut mar_right: i64 = 0;
    let mut mar_top: i64 = 0;
    let mut mar_bottom: i64 = 0;

    for child in sect_pr.child_elements() {
        match child.local_name() {
            "headerReference" => {
                audit.header_references_checked += 1;
                validate_hdr_ftr_ref(
                    child,
                    true,
                    part_name,
                    pkg,
                    doc_rels,
                    base_dir,
                    &mut seen_hdr_slots,
                    strict_mode,
                    rep,
                );
            }
            "footerReference" => {
                audit.footer_references_checked += 1;
                validate_hdr_ftr_ref(
                    child,
                    false,
                    part_name,
                    pkg,
                    doc_rels,
                    base_dir,
                    &mut seen_ftr_slots,
                    strict_mode,
                    rep,
                );
            }
            "pgSz" => {
                if let Some(orient) = child
                    .attr("w:orient")
                    .or_else(|| child.attr_by_local("orient"))
                {
                    if orient == "landscape" {
                        audit.landscape_sections += 1;
                    } else if orient != "portrait" {
                        rep.push(
                            "SECT_INVALID_ORIENT",
                            WordConformanceTier::EditRefusedCorrupt,
                            Some(part_name.to_string()),
                            format!("invalid w:pgSz orient='{}'", orient),
                        );
                    }
                }
                page_w = parse_twip_attr(child, "w");
                page_h = parse_twip_attr(child, "h");
                if let Some(w) = page_w {
                    if !(MIN_WORD_PAGE_DIM_TWIPS..=MAX_WORD_PAGE_DIM_TWIPS).contains(&w) {
                        rep.push(
                            "SECT_PGSZ_WIDTH_OUT_OF_RANGE",
                            WordConformanceTier::Warning,
                            Some(part_name.to_string()),
                            format!(
                                "page width {} twips outside ECMA-376 [144..31680] twip bounds",
                                w
                            ),
                        );
                    }
                }
                if let Some(h) = page_h {
                    if !(MIN_WORD_PAGE_DIM_TWIPS..=MAX_WORD_PAGE_DIM_TWIPS).contains(&h) {
                        rep.push(
                            "SECT_PGSZ_HEIGHT_OUT_OF_RANGE",
                            WordConformanceTier::Warning,
                            Some(part_name.to_string()),
                            format!(
                                "page height {} twips outside ECMA-376 [144..31680] twip bounds",
                                h
                            ),
                        );
                    }
                }
            }
            "pgMar" => {
                mar_left = parse_twip_attr(child, "left")
                    .or_else(|| parse_twip_attr(child, "start"))
                    .unwrap_or(0);
                mar_right = parse_twip_attr(child, "right")
                    .or_else(|| parse_twip_attr(child, "end"))
                    .unwrap_or(0);
                mar_top = parse_twip_attr(child, "top").unwrap_or(0).abs();
                mar_bottom = parse_twip_attr(child, "bottom").unwrap_or(0).abs();
                if mar_left < 0 || mar_right < 0 {
                    rep.push(
                        "SECT_NEGATIVE_HORIZONTAL_MARGIN",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some(part_name.to_string()),
                        format!("negative left/right margin ({}, {})", mar_left, mar_right),
                    );
                }
            }
            "cols" => {
                validate_columns_element(
                    child,
                    part_name,
                    page_w,
                    mar_left + mar_right,
                    audit,
                    rep,
                );
            }
            "lnNumType" => {
                audit.line_numbered_sections += 1;
                if let Some(cb) = parse_twip_attr(child, "countBy") {
                    if cb <= 0 || cb > 100 {
                        rep.push(
                            "SECT_LINENUM_COUNTBY_RANGE",
                            WordConformanceTier::Warning,
                            Some(part_name.to_string()),
                            format!("w:lnNumType countBy={} outside [1..100]", cb),
                        );
                    }
                }
            }
            "type" => {
                if let Some(val) = child.attr("w:val").or_else(|| child.attr_by_local("val")) {
                    if !matches!(
                        val,
                        "nextPage" | "nextColumn" | "continuous" | "evenPage" | "oddPage"
                    ) {
                        rep.push(
                            "SECT_UNKNOWN_BREAK_TYPE",
                            WordConformanceTier::EditRefusedCorrupt,
                            Some(part_name.to_string()),
                            format!("unknown w:sectPr w:type val='{}'", val),
                        );
                    }
                }
            }
            "pgNumType" => {
                if let Some(start) = parse_twip_attr(child, "start") {
                    if start < 0 {
                        rep.push(
                            "SECT_NEGATIVE_PGNUM_START",
                            WordConformanceTier::Warning,
                            Some(part_name.to_string()),
                            format!("negative w:pgNumType w:start={}", start),
                        );
                    }
                }
            }
            _ => {}
        }
    }

    if let Some(pw) = page_w {
        if mar_left + mar_right >= pw {
            rep.push(
                "SECT_MARGINS_EXCEED_PAGE_WIDTH",
                WordConformanceTier::ContentLoss,
                Some(part_name.to_string()),
                format!(
                    "horizontal margins ({} + {}) leave zero text width on {} twip page",
                    mar_left, mar_right, pw
                ),
            );
        }
    }
    if let Some(ph) = page_h {
        if mar_top + mar_bottom >= ph {
            rep.push(
                "SECT_MARGINS_EXCEED_PAGE_HEIGHT",
                WordConformanceTier::ContentLoss,
                Some(part_name.to_string()),
                format!(
                    "vertical margins ({} + {}) leave zero body height on {} twip page",
                    mar_top, mar_bottom, ph
                ),
            );
        }
    }
}

fn parse_twip_attr(el: &XmlElement, local_key: &str) -> Option<i64> {
    let qualified = format!("w:{}", local_key);
    let raw = el
        .attr(&qualified)
        .or_else(|| el.attr_by_local(local_key))?;
    let trimmed = raw.strip_suffix("pt").unwrap_or(raw);
    if raw.ends_with("pt") {
        trimmed
            .parse::<f64>()
            .ok()
            .map(|pt| (pt * 20.0).round() as i64)
    } else {
        raw.parse::<i64>().ok()
    }
}

fn validate_columns_element(
    cols_el: &XmlElement,
    part_name: &str,
    page_w: Option<i64>,
    horiz_margins: i64,
    audit: &mut SectionChainAudit,
    rep: &mut ValidationReport,
) {
    let num = parse_twip_attr(cols_el, "num").unwrap_or(1);
    if num > 1 {
        audit.multi_column_sections += 1;
    }
    if !(1..=MAX_WORD_COLUMNS).contains(&num) {
        rep.push(
            "SECT_COLS_COUNT_OUT_OF_RANGE",
            WordConformanceTier::EditRefusedCorrupt,
            Some(part_name.to_string()),
            format!("column count {} outside ECMA-376 [1..45] bounds", num),
        );
    }
    let equal_width = cols_el
        .attr("w:equalWidth")
        .or_else(|| cols_el.attr_by_local("equalWidth"))
        .map(|v| !matches!(v, "0" | "false" | "off"))
        .unwrap_or(true);

    let col_children: Vec<&XmlElement> = cols_el
        .child_elements()
        .filter(|c| c.local_name() == "col")
        .collect();

    if !equal_width && !col_children.is_empty() {
        let mut total_col_w = 0i64;
        for c in &col_children {
            let cw = parse_twip_attr(c, "w").unwrap_or(0);
            let sp = parse_twip_attr(c, "space").unwrap_or(0);
            if cw < 72 {
                rep.push(
                    "SECT_COL_TOO_NARROW",
                    WordConformanceTier::Warning,
                    Some(part_name.to_string()),
                    format!(
                        "unequal column width {} twips narrower than 3.6pt minimum",
                        cw
                    ),
                );
            }
            total_col_w += cw + sp.max(0);
        }
        if let Some(pw) = page_w {
            let avail = pw - horiz_margins;
            if avail > 0 && total_col_w > avail + 1440 {
                rep.push(
                    "SECT_COLS_OVERFLOW_BODY_WIDTH",
                    WordConformanceTier::Warning,
                    Some(part_name.to_string()),
                    format!(
                        "explicit column widths {} exceed body width {}",
                        total_col_w, avail
                    ),
                );
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn validate_hdr_ftr_ref(
    el: &XmlElement,
    is_header: bool,
    part_name: &str,
    pkg: &OpcPackage,
    doc_rels: Option<&RelStore>,
    base_dir: &str,
    seen_slots: &mut BTreeSet<String>,
    strict_mode: bool,
    rep: &mut ValidationReport,
) {
    let slot = el
        .attr("w:type")
        .or_else(|| el.attr_by_local("type"))
        .unwrap_or("default");
    if !matches!(slot, "default" | "first" | "even") {
        rep.push(
            "SECT_INVALID_HDRFTR_SLOT",
            WordConformanceTier::EditRefusedCorrupt,
            Some(part_name.to_string()),
            format!("invalid header/footer type='{}'", slot),
        );
    }
    if !seen_slots.insert(slot.to_string()) {
        rep.push(
            "SECT_DUPLICATE_HDRFTR_SLOT",
            if strict_mode {
                WordConformanceTier::EditRefusedCorrupt
            } else {
                WordConformanceTier::Warning
            },
            Some(part_name.to_string()),
            format!(
                "duplicate {}Reference for slot '{}' within single sectPr",
                if is_header { "header" } else { "footer" },
                slot
            ),
        );
    }

    let rid = match el.attr("r:id").or_else(|| el.attr_by_local("id")) {
        Some(r) if !r.is_empty() => r,
        _ => {
            rep.push(
                "SECT_HDRFTR_MISSING_RID",
                WordConformanceTier::OpenRefusedFatal,
                Some(part_name.to_string()),
                "headerReference/footerReference missing r:id",
            );
            return;
        }
    };

    let rels = match doc_rels {
        Some(r) => r,
        None => return,
    };
    let rel = match rels.by_id.get(&docx4_opc::RelId(rid.to_string())) {
        Some(r) => r,
        None => return,
    };
    let expected_tail = if is_header { "/header" } else { "/footer" };
    if !rel.rel_type.ends_with(expected_tail) {
        rep.push(
            "SECT_HDRFTR_WRONG_RELTYPE",
            WordConformanceTier::EditRefusedCorrupt,
            Some(part_name.to_string()),
            format!(
                "relationship '{}' has type '{}' instead of *{}",
                rid, rel.rel_type, expected_tail
            ),
        );
    }
    if let Some(target_part) = rels.resolve_target_for_id(base_dir, rid) {
        if !pkg.entries.contains_key(&target_part) {
            rep.push(
                "SECT_HDRFTR_DANGLING_PART",
                WordConformanceTier::OpenRefusedFatal,
                Some(part_name.to_string()),
                format!(
                    "referenced header/footer part '{}' does not exist",
                    target_part
                ),
            );
        }
    }
}

fn audit_header_footer_story_contents(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    strict_mode: bool,
    rep: &mut ValidationReport,
) {
    for (part_name, payload) in &pkg.entries {
        let lower = part_name.to_ascii_lowercase();
        if !lower.ends_with(".xml") || (!lower.contains("/header") && !lower.contains("/footer")) {
            continue;
        }
        let doc = match docx4_xml::parse_xml_bytes(payload.bytes(), xml_limits) {
            Ok(d) => d,
            Err(_) => continue,
        };
        let root_loc = doc.root.local_name();
        if root_loc != "hdr" && root_loc != "ftr" {
            continue;
        }
        let mut stack = vec![&doc.root];
        while let Some(el) = stack.pop() {
            match el.local_name() {
                "sectPr" => {
                    rep.push(
                        "HDRFTR_FORBIDDEN_SECTPR",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some(part_name.clone()),
                        "header/footer story cannot contain <w:sectPr>",
                    );
                }
                "footnoteReference" | "endnoteReference" => {
                    rep.push(
                        "HDRFTR_FORBIDDEN_NOTE_REF",
                        if strict_mode {
                            WordConformanceTier::EditRefusedCorrupt
                        } else {
                            WordConformanceTier::ContentLoss
                        },
                        Some(part_name.clone()),
                        "header/footer story cannot contain footnoteReference or endnoteReference",
                    );
                }
                _ => {}
            }
            for c in el.child_elements() {
                stack.push(c);
            }
        }
    }
}
