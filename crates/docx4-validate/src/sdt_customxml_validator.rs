use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::OpcPackage;
use docx4_xml::{XmlElement, XmlLimits};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SdtStructuralLevel {
    Block,
    InlineRun,
    TableRow,
    TableCell,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SdtCustomXmlAuditSummary {
    pub total_sdts: usize,
    pub block_sdts: usize,
    pub inline_sdts: usize,
    pub row_sdts: usize,
    pub cell_sdts: usize,
    pub databound_sdts: usize,
    pub custom_xml_items: usize,
    pub store_item_ids: BTreeMap<String, String>,
}

pub fn validate_package_sdts_and_customxml(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    strict_mode: bool,
    rep: &mut ValidationReport,
) -> SdtCustomXmlAuditSummary {
    let mut summary = SdtCustomXmlAuditSummary::default();
    collect_custom_xml_datastores(pkg, xml_limits, strict_mode, &mut summary, rep);

    let mut seen_sdt_ids: BTreeSet<i64> = BTreeSet::new();
    for (part_name, payload) in &pkg.entries {
        if !is_wml_story_part(part_name) {
            continue;
        }
        let doc = match docx4_xml::parse_xml_bytes(payload.bytes(), xml_limits) {
            Ok(d) => d,
            Err(_) => continue,
        };
        walk_story_for_sdts(
            &doc.root,
            "root",
            part_name,
            &summary.store_item_ids.clone(),
            &mut seen_sdt_ids,
            strict_mode,
            &mut summary,
            rep,
        );
    }

    summary
}

fn is_wml_story_part(part_name: &str) -> bool {
    part_name == "word/document.xml"
        || part_name == "word/glossary/document.xml"
        || (part_name.starts_with("word/")
            && part_name.ends_with(".xml")
            && (part_name.contains("header")
                || part_name.contains("footer")
                || part_name.ends_with("footnotes.xml")
                || part_name.ends_with("endnotes.xml")
                || part_name.ends_with("comments.xml")))
}

fn collect_custom_xml_datastores(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    strict_mode: bool,
    summary: &mut SdtCustomXmlAuditSummary,
    rep: &mut ValidationReport,
) {
    for (part_name, payload) in &pkg.entries {
        if !part_name.starts_with("customXml/") || !part_name.ends_with(".xml") {
            continue;
        }
        if part_name.contains("itemProps") {
            let doc = match docx4_xml::parse_xml_bytes(payload.bytes(), xml_limits) {
                Ok(d) => d,
                Err(e) => {
                    rep.push(
                        "CUSTOMXML_PROPS_MALFORMED",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some(part_name.clone()),
                        format!("malformed customXml itemProps part: {:?}", e),
                    );
                    continue;
                }
            };
            if doc.root.local_name() != "datastoreItem" {
                rep.push(
                    "CUSTOMXML_PROPS_WRONG_ROOT",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.clone()),
                    format!("expected ds:datastoreItem root, got <{}>", doc.root.qname),
                );
                continue;
            }
            if let Some(item_id) = doc
                .root
                .attr("ds:itemID")
                .or_else(|| doc.root.attr_by_local("itemID"))
            {
                let norm = normalize_guid_key(item_id);
                if summary
                    .store_item_ids
                    .insert(norm, part_name.clone())
                    .is_some()
                {
                    rep.push(
                        "CUSTOMXML_DUPLICATE_ITEM_ID",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some(part_name.clone()),
                        format!("duplicate customXml ds:itemID '{}'", item_id),
                    );
                }
            } else if strict_mode {
                rep.push(
                    "CUSTOMXML_MISSING_ITEM_ID",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.clone()),
                    "ds:datastoreItem missing required ds:itemID attribute",
                );
            }
        } else {
            summary.custom_xml_items += 1;
            if let Err(e) = docx4_xml::parse_xml_bytes(payload.bytes(), xml_limits) {
                rep.push(
                    "CUSTOMXML_ITEM_MALFORMED",
                    WordConformanceTier::ContentLoss,
                    Some(part_name.clone()),
                    format!("malformed customXml payload XML: {:?}", e),
                );
            }
        }
    }
}

fn normalize_guid_key(raw: &str) -> String {
    raw.trim()
        .trim_start_matches('{')
        .trim_end_matches('}')
        .to_ascii_uppercase()
}

fn infer_sdt_level(parent_local: &str) -> SdtStructuralLevel {
    match parent_local {
        "p" | "hyperlink" | "ins" | "del" | "fldSimple" => SdtStructuralLevel::InlineRun,
        "tbl" => SdtStructuralLevel::TableRow,
        "tr" => SdtStructuralLevel::TableCell,
        _ => SdtStructuralLevel::Block,
    }
}

#[allow(clippy::too_many_arguments)]
fn walk_story_for_sdts(
    el: &XmlElement,
    parent_local: &str,
    part_name: &str,
    store_items: &BTreeMap<String, String>,
    seen_ids: &mut BTreeSet<i64>,
    strict_mode: bool,
    summary: &mut SdtCustomXmlAuditSummary,
    rep: &mut ValidationReport,
) {
    if el.local_name() == "sdt" {
        summary.total_sdts += 1;
        let level = infer_sdt_level(parent_local);
        match level {
            SdtStructuralLevel::Block => summary.block_sdts += 1,
            SdtStructuralLevel::InlineRun => summary.inline_sdts += 1,
            SdtStructuralLevel::TableRow => summary.row_sdts += 1,
            SdtStructuralLevel::TableCell => summary.cell_sdts += 1,
        }
        validate_single_sdt(
            el,
            level,
            part_name,
            store_items,
            seen_ids,
            strict_mode,
            summary,
            rep,
        );
    }

    let cur_local = el.local_name();
    for child in el.child_elements() {
        let next_parent = if cur_local == "sdtContent" {
            parent_local
        } else {
            cur_local
        };
        walk_story_for_sdts(
            child,
            next_parent,
            part_name,
            store_items,
            seen_ids,
            strict_mode,
            summary,
            rep,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn validate_single_sdt(
    sdt: &XmlElement,
    level: SdtStructuralLevel,
    part_name: &str,
    store_items: &BTreeMap<String, String>,
    seen_ids: &mut BTreeSet<i64>,
    strict_mode: bool,
    summary: &mut SdtCustomXmlAuditSummary,
    rep: &mut ValidationReport,
) {
    let mut sdt_pr: Option<&XmlElement> = None;
    let mut sdt_content: Option<&XmlElement> = None;

    for c in sdt.child_elements() {
        match c.local_name() {
            "sdtPr" => sdt_pr = Some(c),
            "sdtContent" => sdt_content = Some(c),
            "sdtEndPr" => {}
            other => {
                rep.push(
                    "SDT_UNEXPECTED_CHILD",
                    WordConformanceTier::Warning,
                    Some(part_name.to_string()),
                    format!("unexpected direct child <w:{}> inside <w:sdt>", other),
                );
            }
        }
    }

    if let Some(pr) = sdt_pr {
        validate_sdt_properties(
            pr,
            part_name,
            store_items,
            seen_ids,
            strict_mode,
            summary,
            rep,
        );
    }

    match sdt_content {
        Some(content) => validate_sdt_content_level(content, level, part_name, strict_mode, rep),
        None => {
            rep.push(
                "SDT_MISSING_CONTENT",
                if strict_mode {
                    WordConformanceTier::EditRefusedCorrupt
                } else {
                    WordConformanceTier::Warning
                },
                Some(part_name.to_string()),
                "<w:sdt> has no <w:sdtContent> child",
            );
        }
    }
}

fn validate_sdt_properties(
    pr: &XmlElement,
    part_name: &str,
    store_items: &BTreeMap<String, String>,
    seen_ids: &mut BTreeSet<i64>,
    strict_mode: bool,
    summary: &mut SdtCustomXmlAuditSummary,
    rep: &mut ValidationReport,
) {
    let mut control_type_count = 0usize;
    for c in pr.child_elements() {
        match c.local_name() {
            "id" => {
                if let Some(v) = c.attr("w:val").or_else(|| c.attr_by_local("val")) {
                    match v.parse::<i64>() {
                        Ok(id_val) => {
                            if id_val == 0 || !seen_ids.insert(id_val) {
                                rep.push(
                                    "SDT_DUPLICATE_OR_ZERO_ID",
                                    WordConformanceTier::Warning,
                                    Some(part_name.to_string()),
                                    format!("duplicate or zero w:sdtPr w:id='{}'", v),
                                );
                            }
                        }
                        Err(_) => {
                            rep.push(
                                "SDT_NON_INTEGER_ID",
                                WordConformanceTier::EditRefusedCorrupt,
                                Some(part_name.to_string()),
                                format!("non-integer w:sdtPr w:id='{}'", v),
                            );
                        }
                    }
                }
            }
            "dataBinding" => {
                summary.databound_sdts += 1;
                validate_sdt_databinding(c, part_name, store_items, strict_mode, rep);
            }
            "dropDownList" | "comboBox" => {
                control_type_count += 1;
                validate_sdt_list_items(c, part_name, rep);
            }
            "date" => {
                control_type_count += 1;
                validate_sdt_date_control(c, part_name, rep);
            }
            "text"
            | "picture"
            | "richText"
            | "docPartObj"
            | "docPartList"
            | "citation"
            | "bibliography"
            | "group"
            | "equation"
            | "checkbox"
            | "repeatingSection"
            | "repeatingSectionItem" => {
                control_type_count += 1;
            }
            "lock" => {
                if let Some(lv) = c.attr("w:val").or_else(|| c.attr_by_local("val")) {
                    if !matches!(
                        lv,
                        "sdtLocked" | "contentLocked" | "unlocked" | "sdtContentLocked"
                    ) {
                        rep.push(
                            "SDT_INVALID_LOCK_MODE",
                            WordConformanceTier::EditRefusedCorrupt,
                            Some(part_name.to_string()),
                            format!("invalid w:lock val='{}'", lv),
                        );
                    }
                }
            }
            _ => {}
        }
    }

    if control_type_count > 1 {
        rep.push(
            "SDT_CONFLICTING_CONTROL_TYPES",
            WordConformanceTier::EditRefusedCorrupt,
            Some(part_name.to_string()),
            format!(
                "w:sdtPr specifies {} mutually exclusive control types",
                control_type_count
            ),
        );
    }
}

fn validate_sdt_databinding(
    db: &XmlElement,
    part_name: &str,
    store_items: &BTreeMap<String, String>,
    strict_mode: bool,
    rep: &mut ValidationReport,
) {
    let xpath = db
        .attr("w:xpath")
        .or_else(|| db.attr_by_local("xpath"))
        .unwrap_or("");
    if xpath.trim().is_empty() {
        rep.push(
            "SDT_DATABINDING_EMPTY_XPATH",
            WordConformanceTier::ContentLoss,
            Some(part_name.to_string()),
            "<w:dataBinding> missing required non-empty w:xpath attribute",
        );
    } else if !is_balanced_xpath_brackets(xpath) {
        rep.push(
            "SDT_DATABINDING_MALFORMED_XPATH",
            WordConformanceTier::ContentLoss,
            Some(part_name.to_string()),
            format!(
                "<w:dataBinding> XPath '{}' has unbalanced brackets or quotes",
                xpath
            ),
        );
    }

    if let Some(store_id) = db
        .attr("w:storeItemID")
        .or_else(|| db.attr_by_local("storeItemID"))
    {
        let norm = normalize_guid_key(store_id);
        let built_in_core_props = norm == "6C3C8BC8-F283-45AE-878A-BAB7291924A1"
            || norm == "D5CDD505-2E9C-101B-9397-08002B2CF9AE";
        if !built_in_core_props && !store_items.is_empty() && !store_items.contains_key(&norm) {
            rep.push(
                "SDT_DATABINDING_MISSING_STORE",
                if strict_mode {
                    WordConformanceTier::EditRefusedCorrupt
                } else {
                    WordConformanceTier::ContentLoss
                },
                Some(part_name.to_string()),
                format!(
                    "w:dataBinding storeItemID '{}' has no matching customXml datastoreItem",
                    store_id
                ),
            );
        }
    }
}

fn is_balanced_xpath_brackets(xpath: &str) -> bool {
    let mut sq = 0i32;
    let mut par = 0i32;
    let mut in_squote = false;
    let mut in_dquote = false;
    for ch in xpath.chars() {
        if ch == '\'' && !in_dquote {
            in_squote = !in_squote;
        } else if ch == '"' && !in_squote {
            in_dquote = !in_dquote;
        } else if !in_squote && !in_dquote {
            match ch {
                '[' => sq += 1,
                ']' => {
                    sq -= 1;
                    if sq < 0 {
                        return false;
                    }
                }
                '(' => par += 1,
                ')' => {
                    par -= 1;
                    if par < 0 {
                        return false;
                    }
                }
                _ => {}
            }
        }
    }
    sq == 0 && par == 0 && !in_squote && !in_dquote
}

fn validate_sdt_list_items(list_el: &XmlElement, part_name: &str, rep: &mut ValidationReport) {
    for item in list_el.child_elements() {
        if item.local_name() == "listItem" {
            let has_val = item
                .attr("w:value")
                .or_else(|| item.attr_by_local("value"))
                .is_some()
                || item
                    .attr("w:displayText")
                    .or_else(|| item.attr_by_local("displayText"))
                    .is_some();
            if !has_val {
                rep.push(
                    "SDT_LISTITEM_EMPTY",
                    WordConformanceTier::Warning,
                    Some(part_name.to_string()),
                    "<w:listItem> missing both w:value and w:displayText",
                );
            }
        }
    }
}

fn validate_sdt_date_control(date_el: &XmlElement, part_name: &str, rep: &mut ValidationReport) {
    if let Some(full) = date_el
        .attr("w:fullDate")
        .or_else(|| date_el.attr_by_local("fullDate"))
    {
        if full.len() < 10 || !full.as_bytes()[0..4].iter().all(|b| b.is_ascii_digit()) {
            rep.push(
                "SDT_DATE_INVALID_ISO8601",
                WordConformanceTier::Warning,
                Some(part_name.to_string()),
                format!("w:date fullDate='{}' is not valid ISO-8601", full),
            );
        }
    }
}

fn validate_sdt_content_level(
    content: &XmlElement,
    level: SdtStructuralLevel,
    part_name: &str,
    strict_mode: bool,
    rep: &mut ValidationReport,
) {
    for c in content.child_elements() {
        let loc = c.local_name();
        let legal = match level {
            SdtStructuralLevel::Block => matches!(
                loc,
                "p" | "tbl"
                    | "sdt"
                    | "customXml"
                    | "bookmarkStart"
                    | "bookmarkEnd"
                    | "commentRangeStart"
                    | "commentRangeEnd"
                    | "ins"
                    | "del"
                    | "moveFrom"
                    | "moveTo"
                    | "moveFromRangeStart"
                    | "moveFromRangeEnd"
                    | "moveToRangeStart"
                    | "moveToRangeEnd"
                    | "proofErr"
                    | "permStart"
                    | "permEnd"
                    | "altChunk"
            ),
            SdtStructuralLevel::InlineRun => matches!(
                loc,
                "r" | "sdt"
                    | "hyperlink"
                    | "fldSimple"
                    | "smartTag"
                    | "customXml"
                    | "ins"
                    | "del"
                    | "moveFrom"
                    | "moveTo"
                    | "bookmarkStart"
                    | "bookmarkEnd"
                    | "commentRangeStart"
                    | "commentRangeEnd"
                    | "proofErr"
                    | "oMath"
                    | "oMathPara"
                    | "subDoc"
                    | "bdo"
                    | "dir"
            ),
            SdtStructuralLevel::TableRow => matches!(
                loc,
                "tr" | "sdt"
                    | "customXml"
                    | "bookmarkStart"
                    | "bookmarkEnd"
                    | "ins"
                    | "del"
                    | "commentRangeStart"
                    | "commentRangeEnd"
            ),
            SdtStructuralLevel::TableCell => matches!(
                loc,
                "tc" | "sdt"
                    | "customXml"
                    | "bookmarkStart"
                    | "bookmarkEnd"
                    | "ins"
                    | "del"
                    | "commentRangeStart"
                    | "commentRangeEnd"
            ),
        };

        if !legal {
            rep.push(
                "SDT_LEVEL_CONTENT_MISMATCH",
                if strict_mode {
                    WordConformanceTier::EditRefusedCorrupt
                } else {
                    WordConformanceTier::ContentLoss
                },
                Some(part_name.to_string()),
                format!(
                    "<w:{}> is illegal inside {:?}-level <w:sdtContent>",
                    loc, level
                ),
            );
        }
    }
}
