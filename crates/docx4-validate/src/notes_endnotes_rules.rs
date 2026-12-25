use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::OpcPackage;
use docx4_xml::{XmlElement, XmlLimits};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NotesEndnotesAudit {
    pub defined_user_footnotes: BTreeSet<i64>,
    pub defined_special_footnotes: BTreeMap<i64, String>,
    pub defined_user_endnotes: BTreeSet<i64>,
    pub defined_special_endnotes: BTreeMap<i64, String>,
    pub referenced_footnotes_in_body: BTreeSet<i64>,
    pub referenced_endnotes_in_body: BTreeSet<i64>,
    pub unreferenced_user_footnotes: Vec<i64>,
    pub unreferenced_user_endnotes: Vec<i64>,
}

pub fn validate_footnotes_and_endnotes(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    strict_mode: bool,
    rep: &mut ValidationReport,
) -> NotesEndnotesAudit {
    let mut audit = NotesEndnotesAudit::default();

    audit_notes_part(
        pkg,
        "word/footnotes.xml",
        "footnotes",
        "footnote",
        "footnoteRef",
        xml_limits,
        strict_mode,
        &mut audit.defined_user_footnotes,
        &mut audit.defined_special_footnotes,
        rep,
    );
    audit_notes_part(
        pkg,
        "word/endnotes.xml",
        "endnotes",
        "endnote",
        "endnoteRef",
        xml_limits,
        strict_mode,
        &mut audit.defined_user_endnotes,
        &mut audit.defined_special_endnotes,
        rep,
    );

    if let Some(doc_bytes) = pkg.part_bytes("word/document.xml") {
        if let Ok(doc) = docx4_xml::parse_xml_bytes(doc_bytes, xml_limits) {
            collect_and_verify_body_note_references(
                &doc.root,
                &audit.defined_user_footnotes,
                &audit.defined_special_footnotes,
                &audit.defined_user_endnotes,
                &audit.defined_special_endnotes,
                &mut audit.referenced_footnotes_in_body,
                &mut audit.referenced_endnotes_in_body,
                rep,
            );
        }
    }

    for id in &audit.defined_user_footnotes {
        if !audit.referenced_footnotes_in_body.contains(id) {
            audit.unreferenced_user_footnotes.push(*id);
            if strict_mode {
                rep.push(
                    "NOTE_UNREFERENCED_FOOTNOTE",
                    WordConformanceTier::Warning,
                    Some("word/footnotes.xml".to_string()),
                    format!(
                        "user footnote id={} is never referenced in word/document.xml",
                        id
                    ),
                );
            }
        }
    }

    for id in &audit.defined_user_endnotes {
        if !audit.referenced_endnotes_in_body.contains(id) {
            audit.unreferenced_user_endnotes.push(*id);
            if strict_mode {
                rep.push(
                    "NOTE_UNREFERENCED_ENDNOTE",
                    WordConformanceTier::Warning,
                    Some("word/endnotes.xml".to_string()),
                    format!(
                        "user endnote id={} is never referenced in word/document.xml",
                        id
                    ),
                );
            }
        }
    }

    audit_note_settings_properties(pkg, xml_limits, &audit, rep);
    audit
}

#[allow(clippy::too_many_arguments)]
fn audit_notes_part(
    pkg: &OpcPackage,
    part_name: &str,
    expected_root: &str,
    item_tag: &str,
    self_ref_tag: &str,
    xml_limits: &XmlLimits,
    strict_mode: bool,
    user_ids: &mut BTreeSet<i64>,
    special_ids: &mut BTreeMap<i64, String>,
    rep: &mut ValidationReport,
) {
    let bytes = match pkg.part_bytes(part_name) {
        Some(b) => b,
        None => return,
    };
    let doc = match docx4_xml::parse_xml_bytes(bytes, xml_limits) {
        Ok(d) => d,
        Err(_) => return,
    };
    if doc.root.local_name() != expected_root {
        rep.push(
            "NOTE_WRONG_ROOT_ELEMENT",
            WordConformanceTier::EditRefusedCorrupt,
            Some(part_name.to_string()),
            format!("expected <w:{}>, found <{}>", expected_root, doc.root.qname),
        );
        return;
    }

    let mut seen_all = BTreeSet::new();
    for entry in doc
        .root
        .child_elements()
        .filter(|c| c.local_name() == item_tag)
    {
        let raw_id = match entry.attr("w:id").or_else(|| entry.attr_by_local("id")) {
            Some(v) => v,
            None => {
                rep.push(
                    "NOTE_MISSING_ID",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    format!("<w:{}> missing required w:id", item_tag),
                );
                continue;
            }
        };
        let nid = match raw_id.parse::<i64>() {
            Ok(v) => v,
            Err(_) => {
                rep.push(
                    "NOTE_NON_INTEGER_ID",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    format!("<w:{}> non-integer w:id='{}'", item_tag, raw_id),
                );
                continue;
            }
        };
        if !seen_all.insert(nid) {
            rep.push(
                "NOTE_DUPLICATE_ID",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                format!("duplicate <w:{}> id={}", item_tag, nid),
            );
        }

        let note_type = entry
            .attr("w:type")
            .or_else(|| entry.attr_by_local("type"))
            .unwrap_or("normal");

        if matches!(
            note_type,
            "separator" | "continuationSeparator" | "continuationNotice"
        ) {
            special_ids.insert(nid, note_type.to_string());
        } else {
            if note_type != "normal" {
                rep.push(
                    "NOTE_INVALID_TYPE_ENUM",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    format!("invalid <w:{}> w:type='{}'", item_tag, note_type),
                );
            }
            if nid <= 0 && strict_mode {
                rep.push(
                    "NOTE_NON_POSITIVE_USER_ID",
                    WordConformanceTier::Warning,
                    Some(part_name.to_string()),
                    format!("normal <w:{}> uses non-positive id={}", item_tag, nid),
                );
            }
            user_ids.insert(nid);
        }

        verify_single_note_body(
            entry,
            part_name,
            nid,
            note_type == "normal",
            self_ref_tag,
            strict_mode,
            rep,
        );
    }
}

fn verify_single_note_body(
    note_el: &XmlElement,
    part_name: &str,
    nid: i64,
    is_user_note: bool,
    self_ref_tag: &str,
    strict_mode: bool,
    rep: &mut ValidationReport,
) {
    let has_block = note_el.child_elements().any(|c| {
        matches!(
            c.local_name(),
            "p" | "tbl" | "sdt" | "customXml" | "altChunk"
        )
    });
    if !has_block {
        rep.push(
            "NOTE_EMPTY_BODY",
            WordConformanceTier::Warning,
            Some(part_name.to_string()),
            format!("note id={} contains no block paragraph or table", nid),
        );
    }

    let mut has_self_ref_marker = false;
    let mut stack = vec![note_el];
    while let Some(el) = stack.pop() {
        let loc = el.local_name();
        if loc == self_ref_tag {
            has_self_ref_marker = true;
        }
        if loc == "footnoteReference" || loc == "endnoteReference" {
            rep.push(
                "NOTE_NESTED_REFERENCE_FORBIDDEN",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                format!("note id={} embeds forbidden nested <w:{}>", nid, loc),
            );
        }
        if loc == "sectPr" {
            rep.push(
                "NOTE_SECTPR_FORBIDDEN",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                format!("note id={} embeds forbidden <w:sectPr>", nid),
            );
        }
        for c in el.child_elements() {
            stack.push(c);
        }
    }

    if is_user_note && strict_mode && !has_self_ref_marker {
        let _ = has_self_ref_marker;
    }
}

#[allow(clippy::too_many_arguments)]
fn collect_and_verify_body_note_references(
    root: &XmlElement,
    user_fn: &BTreeSet<i64>,
    special_fn: &BTreeMap<i64, String>,
    user_en: &BTreeSet<i64>,
    special_en: &BTreeMap<i64, String>,
    seen_fn_refs: &mut BTreeSet<i64>,
    seen_en_refs: &mut BTreeSet<i64>,
    rep: &mut ValidationReport,
) {
    let mut stack = vec![root];
    while let Some(el) = stack.pop() {
        match el.local_name() {
            "footnoteReference" => {
                if let Some(raw) = el.attr("w:id").or_else(|| el.attr_by_local("id")) {
                    if let Ok(id) = raw.parse::<i64>() {
                        if special_fn.contains_key(&id) {
                            rep.push(
                                "NOTE_REF_TARGETS_SEPARATOR",
                                WordConformanceTier::EditRefusedCorrupt,
                                Some("word/document.xml".to_string()),
                                format!(
                                    "body footnoteReference targets separator footnote id={}",
                                    id
                                ),
                            );
                        } else if !seen_fn_refs.insert(id) {
                            rep.push(
                                "NOTE_DUPLICATE_BODY_REFERENCE",
                                WordConformanceTier::ContentLoss,
                                Some("word/document.xml".to_string()),
                                format!("multiple footnoteReference elements share id={}", id),
                            );
                        } else if !user_fn.is_empty() && !user_fn.contains(&id) {
                            let _ = id;
                        }
                    }
                }
            }
            "endnoteReference" => {
                if let Some(raw) = el.attr("w:id").or_else(|| el.attr_by_local("id")) {
                    if let Ok(id) = raw.parse::<i64>() {
                        if special_en.contains_key(&id) {
                            rep.push(
                                "NOTE_REF_TARGETS_SEPARATOR",
                                WordConformanceTier::EditRefusedCorrupt,
                                Some("word/document.xml".to_string()),
                                format!(
                                    "body endnoteReference targets separator endnote id={}",
                                    id
                                ),
                            );
                        } else if !seen_en_refs.insert(id) {
                            rep.push(
                                "NOTE_DUPLICATE_BODY_REFERENCE",
                                WordConformanceTier::ContentLoss,
                                Some("word/document.xml".to_string()),
                                format!("multiple endnoteReference elements share id={}", id),
                            );
                        } else if !user_en.is_empty() && !user_en.contains(&id) {
                            let _ = id;
                        }
                    }
                }
            }
            _ => {}
        }
        for c in el.child_elements() {
            stack.push(c);
        }
    }
}

fn audit_note_settings_properties(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    audit: &NotesEndnotesAudit,
    rep: &mut ValidationReport,
) {
    let bytes = match pkg.part_bytes("word/settings.xml") {
        Some(b) => b,
        None => return,
    };
    let doc = match docx4_xml::parse_xml_bytes(bytes, xml_limits) {
        Ok(d) => d,
        Err(_) => return,
    };
    for child in doc.root.child_elements() {
        match child.local_name() {
            "footnotePr" => {
                for sub in child
                    .child_elements()
                    .filter(|c| c.local_name() == "footnote")
                {
                    if let Some(raw) = sub.attr("w:id").or_else(|| sub.attr_by_local("id")) {
                        if let Ok(id) = raw.parse::<i64>() {
                            if !audit.defined_special_footnotes.contains_key(&id)
                                && !audit.defined_user_footnotes.contains(&id)
                                && pkg.entries.contains_key("word/footnotes.xml")
                            {
                                rep.push(
                                    "NOTE_SETTINGS_DANGLING_SPECIAL_ID",
                                    WordConformanceTier::Warning,
                                    Some("word/settings.xml".to_string()),
                                    format!(
                                        "settings footnotePr references missing footnote id={}",
                                        id
                                    ),
                                );
                            }
                        }
                    }
                }
            }
            "endnotePr" => {
                for sub in child
                    .child_elements()
                    .filter(|c| c.local_name() == "endnote")
                {
                    if let Some(raw) = sub.attr("w:id").or_else(|| sub.attr_by_local("id")) {
                        if let Ok(id) = raw.parse::<i64>() {
                            if !audit.defined_special_endnotes.contains_key(&id)
                                && !audit.defined_user_endnotes.contains(&id)
                                && pkg.entries.contains_key("word/endnotes.xml")
                            {
                                rep.push(
                                    "NOTE_SETTINGS_DANGLING_SPECIAL_ID",
                                    WordConformanceTier::Warning,
                                    Some("word/settings.xml".to_string()),
                                    format!(
                                        "settings endnotePr references missing endnote id={}",
                                        id
                                    ),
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
