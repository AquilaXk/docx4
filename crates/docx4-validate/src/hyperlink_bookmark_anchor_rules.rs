use crate::field_rules::{parse_field_instruction, tokenize_field_tokens};
use crate::id_spaces::is_valid_word_bookmark_name;
use crate::part_graph::rels_path_for_part;
use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::{OpcPackage, RelStore};
use docx4_xml::{XmlElement, XmlLimits};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HyperlinkBookmarkAudit {
    pub defined_bookmarks: BTreeSet<String>,
    pub internal_anchor_links: usize,
    pub external_rel_links: usize,
    pub dml_hlink_clicks: usize,
    pub crossref_fields_checked: usize,
    pub dangling_anchor_targets: Vec<String>,
}

pub fn validate_hyperlinks_bookmarks_and_crossrefs(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    strict_mode: bool,
    rep: &mut ValidationReport,
) -> HyperlinkBookmarkAudit {
    let mut audit = HyperlinkBookmarkAudit::default();
    let mut lower_bookmarks = BTreeSet::new();

    for (part_name, payload) in &pkg.entries {
        if !is_story_xml_part(part_name) {
            continue;
        }
        if let Ok(doc) = docx4_xml::parse_xml_bytes(payload.bytes(), xml_limits) {
            collect_part_bookmarks(
                &doc.root,
                part_name,
                &mut audit.defined_bookmarks,
                &mut lower_bookmarks,
                rep,
            );
        }
    }
    lower_bookmarks.insert("_top".to_string());

    for (part_name, payload) in &pkg.entries {
        if !is_story_xml_part(part_name) {
            continue;
        }
        let doc = match docx4_xml::parse_xml_bytes(payload.bytes(), xml_limits) {
            Ok(d) => d,
            Err(_) => continue,
        };
        let rels_name = rels_path_for_part(part_name);
        let part_rels = pkg.rels.get(&rels_name);

        verify_part_hyperlinks_and_fields(
            &doc.root,
            part_name,
            part_rels,
            &lower_bookmarks,
            strict_mode,
            &mut audit,
            rep,
        );
    }

    audit
}

fn is_story_xml_part(part_name: &str) -> bool {
    part_name == "word/document.xml"
        || (part_name.starts_with("word/")
            && part_name.ends_with(".xml")
            && (part_name.contains("header")
                || part_name.contains("footer")
                || part_name.ends_with("footnotes.xml")
                || part_name.ends_with("endnotes.xml")
                || part_name.ends_with("comments.xml")))
}

fn collect_part_bookmarks(
    root: &XmlElement,
    part_name: &str,
    exact_names: &mut BTreeSet<String>,
    lower_names: &mut BTreeSet<String>,
    rep: &mut ValidationReport,
) {
    let mut open_ids: BTreeMap<i64, String> = BTreeMap::new();
    let mut closed_ids: BTreeSet<i64> = BTreeSet::new();

    let mut stack = vec![root];
    while let Some(el) = stack.pop() {
        match el.local_name() {
            "bookmarkStart" => {
                let id_opt = el
                    .attr("w:id")
                    .or_else(|| el.attr_by_local("id"))
                    .and_then(|s| s.parse::<i64>().ok());
                let nm = el
                    .attr("w:name")
                    .or_else(|| el.attr_by_local("name"))
                    .unwrap_or("");
                if !nm.is_empty() {
                    if !is_valid_word_bookmark_name(nm) && nm != "_GoBack" {
                        rep.push(
                            "BOOKMARK_INVALID_IDENTIFIER",
                            WordConformanceTier::Warning,
                            Some(part_name.to_string()),
                            format!(
                                "bookmark name '{}' violates ECMA-376 40-char identifier rules",
                                nm
                            ),
                        );
                    }
                    let low = nm.to_ascii_lowercase();
                    if low != "_goback" && !lower_names.insert(low) {
                        rep.push(
                            "BOOKMARK_CASE_INSENSITIVE_DUP",
                            WordConformanceTier::Warning,
                            Some(part_name.to_string()),
                            format!("duplicate case-insensitive bookmark name '{}'", nm),
                        );
                    }
                    exact_names.insert(nm.to_string());
                }
                if let (Some(cf), Some(cl)) = (
                    el.attr("w:colFirst").and_then(|s| s.parse::<i64>().ok()),
                    el.attr("w:colLast").and_then(|s| s.parse::<i64>().ok()),
                ) {
                    if cf < 0 || cl < cf {
                        rep.push(
                            "BOOKMARK_INVALID_COL_SPAN",
                            WordConformanceTier::Warning,
                            Some(part_name.to_string()),
                            format!("bookmarkStart colFirst={} > colLast={}", cf, cl),
                        );
                    }
                }
                if let Some(id) = id_opt {
                    open_ids.insert(id, nm.to_string());
                }
            }
            "bookmarkEnd" => {
                if let Some(id) = el
                    .attr("w:id")
                    .or_else(|| el.attr_by_local("id"))
                    .and_then(|s| s.parse::<i64>().ok())
                {
                    closed_ids.insert(id);
                }
            }
            _ => {}
        }

        let children: Vec<&XmlElement> = el.child_elements().collect();
        for c in children.into_iter().rev() {
            stack.push(c);
        }
    }

    for (id, nm) in &open_ids {
        if !closed_ids.contains(id) {
            rep.push(
                "BOOKMARK_UNCLOSED_RANGE",
                WordConformanceTier::Warning,
                Some(part_name.to_string()),
                format!(
                    "bookmarkStart id={} ('{}') missing matching bookmarkEnd",
                    id, nm
                ),
            );
        }
    }
}

fn verify_part_hyperlinks_and_fields(
    root: &XmlElement,
    part_name: &str,
    part_rels: Option<&RelStore>,
    lower_bookmarks: &BTreeSet<String>,
    strict_mode: bool,
    audit: &mut HyperlinkBookmarkAudit,
    rep: &mut ValidationReport,
) {
    let mut stack = vec![root];
    let mut instr_acc = String::new();
    let mut in_field_instr = false;

    while let Some(el) = stack.pop() {
        match el.local_name() {
            "hyperlink" => {
                let rid = el.attr("r:id").or_else(|| el.attr_by_local("id"));
                let anchor = el.attr("w:anchor").or_else(|| el.attr_by_local("anchor"));
                if rid.is_none() && anchor.is_none() {
                    rep.push(
                        "HYPERLINK_NO_TARGET",
                        WordConformanceTier::Warning,
                        Some(part_name.to_string()),
                        "<w:hyperlink> has neither r:id nor w:anchor",
                    );
                }
                if let Some(r) = rid {
                    audit.external_rel_links += 1;
                    verify_hyperlink_rel(r, part_name, part_rels, rep);
                }
                if let Some(anc) = anchor {
                    if rid.is_none() {
                        audit.internal_anchor_links += 1;
                        let low = anc.to_ascii_lowercase();
                        if !low.is_empty() && !lower_bookmarks.contains(&low) {
                            audit.dangling_anchor_targets.push(anc.to_string());
                            if strict_mode {
                                rep.push(
                                    "HYPERLINK_DANGLING_ANCHOR",
                                    WordConformanceTier::Warning,
                                    Some(part_name.to_string()),
                                    format!(
                                        "<w:hyperlink> w:anchor='{}' targets missing bookmark",
                                        anc
                                    ),
                                );
                            }
                        }
                    }
                }
            }
            "hlinkClick" | "hlinkHover" => {
                audit.dml_hlink_clicks += 1;
                if let Some(rid) = el.attr("r:id").or_else(|| el.attr_by_local("id")) {
                    if !rid.is_empty() {
                        verify_hyperlink_rel(rid, part_name, part_rels, rep);
                    }
                }
            }
            "fldSimple" => {
                if let Some(instr) = el.attr("w:instr").or_else(|| el.attr_by_local("instr")) {
                    verify_crossref_field_instruction(
                        instr,
                        part_name,
                        lower_bookmarks,
                        strict_mode,
                        audit,
                        rep,
                    );
                }
            }
            "fldChar" => {
                match el
                    .attr("w:fldCharType")
                    .or_else(|| el.attr_by_local("fldCharType"))
                {
                    Some("begin") => {
                        instr_acc.clear();
                        in_field_instr = true;
                    }
                    Some("separate") | Some("end") => {
                        if in_field_instr && !instr_acc.trim().is_empty() {
                            verify_crossref_field_instruction(
                                &instr_acc,
                                part_name,
                                lower_bookmarks,
                                strict_mode,
                                audit,
                                rep,
                            );
                        }
                        in_field_instr = false;
                        instr_acc.clear();
                    }
                    _ => {}
                }
            }
            "instrText" if in_field_instr => {
                instr_acc.push_str(&el.text_concat());
            }
            _ => {}
        }

        let children: Vec<&XmlElement> = el.child_elements().collect();
        for c in children.into_iter().rev() {
            stack.push(c);
        }
    }
}

fn verify_hyperlink_rel(
    rid: &str,
    part_name: &str,
    part_rels: Option<&RelStore>,
    rep: &mut ValidationReport,
) {
    match part_rels.and_then(|rs| rs.by_id.get(&docx4_opc::RelId(rid.to_string()))) {
        Some(rel) => {
            if !rel.rel_type.ends_with("/hyperlink") {
                rep.push(
                    "HYPERLINK_WRONG_REL_TYPE",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    format!(
                        "hyperlink relationship '{}' has wrong Type '{}'",
                        rid, rel.rel_type
                    ),
                );
            }
        }
        None => {
            rep.push(
                "HYPERLINK_DANGLING_RID",
                WordConformanceTier::ContentLoss,
                Some(part_name.to_string()),
                format!("hyperlink references undefined relationship '{}'", rid),
            );
        }
    }
}

fn verify_crossref_field_instruction(
    raw_instr: &str,
    part_name: &str,
    lower_bookmarks: &BTreeSet<String>,
    strict_mode: bool,
    audit: &mut HyperlinkBookmarkAudit,
    rep: &mut ValidationReport,
) {
    let tokens = tokenize_field_tokens(raw_instr);
    let parsed = match parse_field_instruction(&tokens.join(" ")) {
        Some(p) => p,
        None => return,
    };
    if matches!(parsed.keyword.as_str(), "REF" | "PAGEREF" | "NOTEREF") {
        audit.crossref_fields_checked += 1;
        if let Some(target_bmk) = parsed.positional_args.first() {
            let low = target_bmk.to_ascii_lowercase();
            if !lower_bookmarks.contains(&low) {
                audit.dangling_anchor_targets.push(target_bmk.clone());
                if strict_mode {
                    rep.push(
                        "FIELD_REF_MISSING_BOOKMARK",
                        WordConformanceTier::Warning,
                        Some(part_name.to_string()),
                        format!(
                            "{} field references undefined bookmark '{}'",
                            parsed.keyword, target_bmk
                        ),
                    );
                }
            }
        }
    }
}
