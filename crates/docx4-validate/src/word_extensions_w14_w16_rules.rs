use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::OpcPackage;
use docx4_xml::{XmlElement, XmlLimits};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WordExtensionsAudit {
    pub w14_para_ids_checked: usize,
    pub w14_text_ids_checked: usize,
    pub duplicate_para_ids: usize,
    pub out_of_range_para_ids: usize,
    pub w14_checkboxes_checked: usize,
    pub w15_appearances_checked: usize,
    pub wp14_relative_sizes_checked: usize,
    pub wordprocessing_canvases_checked: usize,
}

pub fn validate_word_w14_to_w16_extensions(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    strict_mode: bool,
    rep: &mut ValidationReport,
) -> WordExtensionsAudit {
    let mut audit = WordExtensionsAudit::default();

    for (part_name, payload) in &pkg.entries {
        if !part_name.starts_with("word/") || !part_name.ends_with(".xml") {
            continue;
        }
        let doc = match docx4_xml::parse_xml_bytes(payload.bytes(), xml_limits) {
            Ok(d) => d,
            Err(_) => continue,
        };
        let mut seen_story_para_ids = BTreeSet::new();
        walk_w14_w16_extensions(
            &doc.root,
            part_name,
            &mut seen_story_para_ids,
            strict_mode,
            &mut audit,
            rep,
        );
    }

    audit
}

fn walk_w14_w16_extensions(
    root: &XmlElement,
    part_name: &str,
    seen_para_ids: &mut BTreeSet<u32>,
    strict_mode: bool,
    audit: &mut WordExtensionsAudit,
    rep: &mut ValidationReport,
) {
    let mut stack = vec![root];
    while let Some(el) = stack.pop() {
        if let Some(pid_raw) = el.attr("w14:paraId") {
            audit.w14_para_ids_checked += 1;
            match parse_w14_hex_id(pid_raw) {
                Some(v) if v > 0 && v < 0x8000_0000 => {
                    if !seen_para_ids.insert(v) && strict_mode {
                        audit.duplicate_para_ids += 1;
                        rep.push(
                            "W14_DUPLICATE_PARA_ID",
                            WordConformanceTier::Warning,
                            Some(part_name.to_string()),
                            format!("duplicate w14:paraId='{}' within story part", pid_raw),
                        );
                    }
                }
                _ => {
                    audit.out_of_range_para_ids += 1;
                    rep.push(
                        "W14_PARA_ID_OUT_OF_RANGE",
                        WordConformanceTier::Warning,
                        Some(part_name.to_string()),
                        format!(
                            "w14:paraId='{}' must be 8 hex digits in (0..0x80000000) per [MS-DOCX]",
                            pid_raw
                        ),
                    );
                }
            }
        }

        if let Some(tid_raw) = el.attr("w14:textId") {
            audit.w14_text_ids_checked += 1;
            match parse_w14_hex_id(tid_raw) {
                Some(v) if v <= 0x7FFF_FFFF => {}
                _ => {
                    rep.push(
                        "W14_TEXT_ID_OUT_OF_RANGE",
                        WordConformanceTier::Warning,
                        Some(part_name.to_string()),
                        format!(
                            "w14:textId='{}' violates [MS-DOCX] < 0x80000000 constraint",
                            tid_raw
                        ),
                    );
                }
            }
        }

        let prefix = el.prefix();
        match (prefix, el.local_name()) {
            ("w14", "checkbox") => {
                audit.w14_checkboxes_checked += 1;
                if let Some(chk) = el.child_elements().find(|c| c.local_name() == "checked") {
                    if let Some(v) = chk.attr("w14:val").or_else(|| chk.attr_by_local("val")) {
                        if !matches!(v, "0" | "1" | "true" | "false") {
                            rep.push(
                                "W14_CHECKBOX_INVALID_VAL",
                                WordConformanceTier::EditRefusedCorrupt,
                                Some(part_name.to_string()),
                                format!("invalid w14:checked val='{}'", v),
                            );
                        }
                    }
                }
            }
            ("w15", "appearance") => {
                audit.w15_appearances_checked += 1;
                if let Some(v) = el.attr("w15:val").or_else(|| el.attr_by_local("val")) {
                    if !matches!(v, "boundingBox" | "tags" | "hidden") {
                        rep.push(
                            "W15_INVALID_SDT_APPEARANCE",
                            WordConformanceTier::Warning,
                            Some(part_name.to_string()),
                            format!("invalid w15:appearance val='{}'", v),
                        );
                    }
                }
            }
            ("wp14", "sizeRelH") | ("wp14", "sizeRelV") => {
                audit.wp14_relative_sizes_checked += 1;
                validate_wp14_size_rel(el, part_name, rep);
            }
            ("wpc", "wpc") => {
                audit.wordprocessing_canvases_checked += 1;
            }
            _ => {}
        }

        for c in el.child_elements() {
            stack.push(c);
        }
    }
}

fn parse_w14_hex_id(raw: &str) -> Option<u32> {
    if raw.len() != 8 || !raw.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(raw, 16).ok()
}

fn validate_wp14_size_rel(el: &XmlElement, part_name: &str, rep: &mut ValidationReport) {
    let is_h = el.local_name() == "sizeRelH";
    if let Some(rf) = el.attr("relativeFrom") {
        let ok = if is_h {
            matches!(
                rf,
                "margin" | "page" | "leftMargin" | "rightMargin" | "insideMargin" | "outsideMargin"
            )
        } else {
            matches!(
                rf,
                "margin" | "page" | "topMargin" | "bottomMargin" | "insideMargin" | "outsideMargin"
            )
        };
        if !ok {
            rep.push(
                "WP14_SIZEREL_INVALID_RELFROM",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                format!("invalid {} relativeFrom='{}'", el.qname, rf),
            );
        }
    }

    if let Some(pct_el) = el
        .child_elements()
        .find(|c| matches!(c.local_name(), "pctWidth" | "pctHeight"))
    {
        let txt = pct_el.text_concat();
        let trimmed = txt.trim().strip_suffix('%').unwrap_or(txt.trim());
        match trimmed.parse::<i64>() {
            Ok(v) if v >= 0 => {}
            _ => {
                rep.push(
                    "WP14_SIZEREL_NEGATIVE_PCT",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    format!("invalid {} percentage '{}'", pct_el.qname, txt.trim()),
                );
            }
        }
    }
}
