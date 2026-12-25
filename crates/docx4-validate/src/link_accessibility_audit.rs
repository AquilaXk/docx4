use docx4_opc::{
    rel_uri_graph::{classify_external_target_risk, ExternalTargetRisk},
    OpcPackage,
};
use docx4_xml::{parse_xml_bytes, XmlElement, XmlLimits};

use crate::{ValidationReport, WordConformanceTier};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LinkAndAccessibilityAudit {
    pub external_template_injections: usize,
    pub external_ole_or_frame_vectors: usize,
    pub dangerous_dde_fields: usize,
    pub private_network_beacons: usize,
    pub images_missing_alt_text: usize,
    pub heading_level_skips: usize,
    pub tables_missing_header_row: usize,
}

pub fn audit_package_links_and_accessibility(
    pkg: &OpcPackage,
    limits: &XmlLimits,
    rep: &mut ValidationReport,
) -> LinkAndAccessibilityAudit {
    let mut audit = LinkAndAccessibilityAudit::default();

    for (rels_path, store) in &pkg.rels {
        for rel in store.by_id.values() {
            if !rel.is_external {
                continue;
            }
            let risk = classify_external_target_risk(&rel.target);
            match risk {
                ExternalTargetRisk::ForbiddenFileOrUnc
                | ExternalTargetRisk::ForbiddenPrivateNetwork
                | ExternalTargetRisk::ForbiddenScriptScheme => {
                    audit.private_network_beacons += 1;
                    rep.push(
                        "SEC_HOSTILE_EXTERNAL_TARGET",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some(rels_path.clone()),
                        format!(
                            "external relationship '{}' points to high-risk target '{}' ({:?})",
                            rel.id.0, rel.target, risk
                        ),
                    );
                }
                ExternalTargetRisk::PlainHttp
                | ExternalTargetRisk::SafeWebHttps
                | ExternalTargetRisk::MailtoOrTel => {}
            }

            if rel.rel_type.ends_with("/attachedTemplate") {
                audit.external_template_injections += 1;
                rep.push(
                    "SEC_EXTERNAL_ATTACHED_TEMPLATE",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(rels_path.clone()),
                    format!(
                        "remote template injection vector on '{}' -> '{}'",
                        rel.id.0, rel.target
                    ),
                );
            } else if rel.rel_type.ends_with("/oleObject")
                || rel.rel_type.ends_with("/frame")
                || rel.rel_type.ends_with("/subDocument")
            {
                audit.external_ole_or_frame_vectors += 1;
                rep.push(
                    "SEC_EXTERNAL_OLE_OR_FRAME",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(rels_path.clone()),
                    format!(
                        "external active object/frame relationship '{}' -> '{}'",
                        rel.rel_type, rel.target
                    ),
                );
            }
        }
    }

    if let Some(doc_bytes) = pkg.part_bytes("word/document.xml") {
        if let Ok(doc) = parse_xml_bytes(doc_bytes, limits) {
            let mut last_heading_lvl: Option<u8> = None;
            walk_security_and_a11y(&doc.root, &mut last_heading_lvl, &mut audit, rep);
        }
    }

    audit
}

fn walk_security_and_a11y(
    el: &XmlElement,
    last_heading_lvl: &mut Option<u8>,
    audit: &mut LinkAndAccessibilityAudit,
    rep: &mut ValidationReport,
) {
    match el.local_name() {
        "instrText" | "fldSimple" => {
            let instr = if el.local_name() == "fldSimple" {
                el.attr("w:instr")
                    .or_else(|| el.attr_by_local("instr"))
                    .unwrap_or("")
                    .to_string()
            } else {
                el.deep_text_concat()
            };
            check_field_instruction_security(&instr, audit, rep);
        }
        "docPr" => {
            let descr = el
                .attr("descr")
                .or_else(|| el.attr_by_local("descr"))
                .unwrap_or("");
            let title = el
                .attr("title")
                .or_else(|| el.attr_by_local("title"))
                .unwrap_or("");
            if descr.trim().is_empty() && title.trim().is_empty() {
                audit.images_missing_alt_text += 1;
            }
        }
        "p" => {
            if let Some(lvl) = extract_paragraph_heading_level(el) {
                if let Some(prev) = *last_heading_lvl {
                    if lvl > prev + 1 {
                        audit.heading_level_skips += 1;
                    }
                }
                *last_heading_lvl = Some(lvl);
            }
        }
        "tbl" => {
            let rows: Vec<&XmlElement> = el
                .child_elements()
                .filter(|c| c.local_name() == "tr")
                .collect();
            if rows.len() >= 2 {
                let first_has_hdr = rows[0]
                    .child_elements()
                    .find(|c| c.local_name() == "trPr")
                    .map(|pr| pr.child_elements().any(|c| c.local_name() == "tblHeader"))
                    .unwrap_or(false);
                if !first_has_hdr {
                    audit.tables_missing_header_row += 1;
                }
            }
        }
        _ => {}
    }

    for ch in el.child_elements() {
        walk_security_and_a11y(ch, last_heading_lvl, audit, rep);
    }
}

fn check_field_instruction_security(
    instr: &str,
    audit: &mut LinkAndAccessibilityAudit,
    rep: &mut ValidationReport,
) {
    let first_tok = instr
        .trim_start()
        .split(|c: char| c.is_whitespace() || c == '\\')
        .find(|s| !s.is_empty())
        .unwrap_or("");
    if first_tok.eq_ignore_ascii_case("DDE") || first_tok.eq_ignore_ascii_case("DDEAUTO") {
        audit.dangerous_dde_fields += 1;
        rep.push(
            "SEC_DDE_FIELD_EXECUTION",
            WordConformanceTier::EditRefusedCorrupt,
            Some(String::from("word/document.xml")),
            format!("dangerous Dynamic Data Exchange field '{}'", first_tok),
        );
    } else if (first_tok.eq_ignore_ascii_case("INCLUDEPICTURE")
        || first_tok.eq_ignore_ascii_case("INCLUDETEXT")
        || first_tok.eq_ignore_ascii_case("LINK")
        || first_tok.eq_ignore_ascii_case("RD"))
        && (instr.contains("\\\\") || instr.contains("file:") || instr.contains("http://"))
    {
        audit.private_network_beacons += 1;
        rep.push(
            "SEC_EXTERNAL_FIELD_INCLUDE",
            WordConformanceTier::Warning,
            Some(String::from("word/document.xml")),
            format!("external resource inclusion field '{}'", first_tok),
        );
    }
}

fn extract_paragraph_heading_level(p_el: &XmlElement) -> Option<u8> {
    let p_pr = p_el.child_elements().find(|c| c.local_name() == "pPr")?;
    if let Some(ol) = p_pr
        .child_elements()
        .find(|c| c.local_name() == "outlineLvl")
    {
        if let Some(v) = ol.attr("w:val").or_else(|| ol.attr_by_local("val")) {
            if let Ok(n) = v.parse::<u8>() {
                if n < 9 {
                    return Some(n + 1);
                }
            }
        }
    }
    if let Some(ps) = p_pr.child_elements().find(|c| c.local_name() == "pStyle") {
        if let Some(val) = ps.attr("w:val").or_else(|| ps.attr_by_local("val")) {
            let low = val.to_ascii_lowercase();
            if let Some(num_s) = low.strip_prefix("heading") {
                if let Ok(n) = num_s.trim().parse::<u8>() {
                    if (1..=9).contains(&n) {
                        return Some(n);
                    }
                }
            }
        }
    }
    None
}
