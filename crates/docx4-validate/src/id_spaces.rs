// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::OpcPackage;
use docx4_xml::{XmlElement, XmlLimits};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StyleNode {
    pub style_id: String,
    pub kind: String,
    pub is_default: bool,
    pub based_on: Option<String>,
    pub next_style: Option<String>,
    pub linked_style: Option<String>,
    pub num_id: Option<i32>,
}

#[derive(Debug, Clone, Default)]
pub struct StyleGraphReport {
    pub styles: BTreeMap<String, StyleNode>,
    pub based_on_cycles: Vec<Vec<String>>,
    pub link_mismatches: Vec<(String, String)>,
    pub cross_kind_inheritance: Vec<(String, String)>,
    pub duplicate_defaults: Vec<String>,
    pub dangling_based_on: Vec<(String, String)>,
}

#[derive(Debug, Clone, Default)]
pub struct NumberingGraphReport {
    pub abstract_nums: BTreeSet<i32>,
    pub concrete_nums: BTreeMap<i32, i32>,
    pub dangling_abstract_refs: Vec<(i32, i32)>,
    pub invalid_level_indices: Vec<(i32, i32)>,
    pub invalid_lvl_text_placeholders: Vec<(i32, i32, String)>,
    pub zero_or_negative_num_ids: Vec<i32>,
}

#[derive(Debug, Clone, Default)]
pub struct PackageIdSpaceReport {
    pub style_graph: StyleGraphReport,
    pub numbering_graph: NumberingGraphReport,
    pub unclosed_bookmarks: Vec<(String, String)>,
    pub orphan_bookmark_ends: Vec<(String, String)>,
    pub duplicate_bookmark_names: Vec<(String, String)>,
    pub invalid_bookmark_names: Vec<(String, String)>,
    pub unclosed_comment_ranges: Vec<(String, String)>,
    pub dangling_comment_ex_para_ids: Vec<String>,
    pub comment_parent_cycles: Vec<String>,
    pub nested_note_references: Vec<(String, String)>,
    pub invalid_para_ids: Vec<(String, String)>,
    pub zero_drawing_ids: Vec<(String, String)>,
    pub duplicate_sdt_ids: Vec<(String, String)>,
    pub unclosed_permissions: Vec<(String, String)>,
}

pub fn audit_package_id_spaces(
    pkg: &OpcPackage,
    strict_mode: bool,
    rep: &mut ValidationReport,
) -> PackageIdSpaceReport {
    let mut out = PackageIdSpaceReport::default();
    let lim = XmlLimits::default();

    out.style_graph = audit_styles_part(pkg, &lim, strict_mode, rep);
    out.numbering_graph = audit_numbering_part(pkg, &lim, strict_mode, rep);

    let mut all_story_para_ids = BTreeSet::new();
    let mut seen_sdt_ids = BTreeSet::new();

    for (part_name, payload) in &pkg.entries {
        if !part_name.ends_with(".xml") || part_name == "[Content_Types].xml" {
            continue;
        }
        let is_story = part_name == "word/document.xml"
            || part_name.contains("/header")
            || part_name.contains("/footer")
            || part_name.ends_with("/footnotes.xml")
            || part_name.ends_with("/endnotes.xml")
            || part_name.ends_with("/comments.xml");
        if !is_story {
            continue;
        }
        let doc = match docx4_xml::parse_xml_bytes(payload.bytes(), &lim) {
            Ok(d) => d,
            Err(_) => continue,
        };
        audit_story_local_ids(
            &doc.root,
            part_name,
            strict_mode,
            &mut all_story_para_ids,
            &mut seen_sdt_ids,
            &mut out,
            rep,
        );
    }

    audit_comments_extended_part(pkg, &lim, &all_story_para_ids, strict_mode, &mut out, rep);
    out
}

fn audit_styles_part(
    pkg: &OpcPackage,
    lim: &XmlLimits,
    strict_mode: bool,
    rep: &mut ValidationReport,
) -> StyleGraphReport {
    let mut sg = StyleGraphReport::default();
    let bytes = match pkg.part_bytes("word/styles.xml") {
        Some(b) => b,
        None => return sg,
    };
    let doc = match docx4_xml::parse_xml_bytes(bytes, lim) {
        Ok(d) => d,
        Err(_) => return sg,
    };

    let mut default_by_kind: BTreeMap<String, String> = BTreeMap::new();
    for ch in doc.root.child_elements() {
        if ch.local_name() != "style" {
            continue;
        }
        let sid = match ch.attr("w:styleId").or_else(|| ch.attr("styleId")) {
            Some(s) if !s.is_empty() => s.to_string(),
            _ => continue,
        };
        let kind = ch
            .attr("w:type")
            .or_else(|| ch.attr("type"))
            .unwrap_or("paragraph")
            .to_string();
        let is_def = matches!(
            ch.attr("w:default").or_else(|| ch.attr("default")),
            Some("1") | Some("true") | Some("on")
        );
        if is_def && default_by_kind.insert(kind.clone(), sid.clone()).is_some() {
            sg.duplicate_defaults.push(kind.clone());
            if strict_mode {
                rep.push(
                    "STYLE_DUPLICATE_DEFAULT",
                    WordConformanceTier::Warning,
                    Some("word/styles.xml".to_string()),
                    format!("multiple w:default='1' styles declared for type '{}'", kind),
                );
            }
        }
        let mut based_on = None;
        let mut next_style = None;
        let mut linked_style = None;
        let mut num_id = None;
        for sub in ch.child_elements() {
            match sub.local_name() {
                "basedOn" => {
                    based_on = sub
                        .attr("w:val")
                        .or_else(|| sub.attr("val"))
                        .map(str::to_string)
                }
                "next" => {
                    next_style = sub
                        .attr("w:val")
                        .or_else(|| sub.attr("val"))
                        .map(str::to_string)
                }
                "link" => {
                    linked_style = sub
                        .attr("w:val")
                        .or_else(|| sub.attr("val"))
                        .map(str::to_string)
                }
                "pPr" => {
                    for p_sub in sub.child_elements() {
                        if p_sub.local_name() == "numPr" {
                            for n_sub in p_sub.child_elements() {
                                if n_sub.local_name() == "numId" {
                                    num_id = n_sub
                                        .attr("w:val")
                                        .or_else(|| n_sub.attr("val"))
                                        .and_then(|v| v.parse::<i32>().ok());
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        if sg.styles.contains_key(&sid) {
            rep.push(
                "STYLE_DUP_ID",
                WordConformanceTier::EditRefusedCorrupt,
                Some("word/styles.xml".to_string()),
                format!("duplicate w:style/@w:styleId '{}'", sid),
            );
        }
        sg.styles.insert(
            sid.clone(),
            StyleNode {
                style_id: sid,
                kind,
                is_default: is_def,
                based_on,
                next_style,
                linked_style,
                num_id,
            },
        );
    }

    for (sid, node) in &sg.styles {
        if let Some(parent_id) = &node.based_on {
            match sg.styles.get(parent_id) {
                None => {
                    sg.dangling_based_on.push((sid.clone(), parent_id.clone()));
                    if strict_mode {
                        rep.push(
                            "STYLE_DANGLING_BASEDON",
                            WordConformanceTier::Warning,
                            Some("word/styles.xml".to_string()),
                            format!("style '{}' basedOn missing style '{}'", sid, parent_id),
                        );
                    }
                }
                Some(parent) => {
                    if parent.kind != node.kind {
                        sg.cross_kind_inheritance
                            .push((sid.clone(), parent_id.clone()));
                        rep.push(
                            "STYLE_CROSS_TYPE_BASEDON",
                            WordConformanceTier::EditRefusedCorrupt,
                            Some("word/styles.xml".to_string()),
                            format!(
                                "style '{}' ({}) cannot inherit from '{}' ({})",
                                sid, node.kind, parent_id, parent.kind
                            ),
                        );
                    }
                }
            }
        }
        if let Some(link_id) = &node.linked_style {
            if let Some(target) = sg.styles.get(link_id) {
                let valid_pair = (node.kind == "paragraph" && target.kind == "character")
                    || (node.kind == "character" && target.kind == "paragraph");
                let reciprocal = target.linked_style.as_deref() == Some(sid.as_str());
                if !valid_pair || !reciprocal {
                    sg.link_mismatches.push((sid.clone(), link_id.clone()));
                    if strict_mode {
                        rep.push(
                            "STYLE_ASYMMETRIC_LINK",
                            WordConformanceTier::Warning,
                            Some("word/styles.xml".to_string()),
                            format!(
                                "style '{}' and '{}' have non-reciprocal or incompatible w:link",
                                sid, link_id
                            ),
                        );
                    }
                }
            }
        }
    }

    let mut globally_checked = BTreeSet::new();
    for sid in sg.styles.keys() {
        if globally_checked.contains(sid) {
            continue;
        }
        let mut chain = Vec::new();
        let mut seen_idx = BTreeMap::new();
        let mut cur = Some(sid.as_str());
        while let Some(c) = cur {
            if let Some(&pos) = seen_idx.get(c) {
                let mut cyc: Vec<String> = chain[pos..]
                    .iter()
                    .map(|s: &&str| (*s).to_string())
                    .collect();
                cyc.push(c.to_string());
                rep.push(
                    "STYLE_BASEDON_CYCLE",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some("word/styles.xml".to_string()),
                    format!("w:basedOn inheritance cycle: {}", cyc.join(" -> ")),
                );
                sg.based_on_cycles.push(cyc);
                break;
            }
            if globally_checked.contains(c) {
                break;
            }
            seen_idx.insert(c, chain.len());
            chain.push(c);
            cur = sg.styles.get(c).and_then(|n| n.based_on.as_deref());
        }
        for visited in chain {
            globally_checked.insert(visited.to_string());
        }
    }

    sg
}

fn audit_numbering_part(
    pkg: &OpcPackage,
    lim: &XmlLimits,
    strict_mode: bool,
    rep: &mut ValidationReport,
) -> NumberingGraphReport {
    let mut ng = NumberingGraphReport::default();
    let bytes = match pkg.part_bytes("word/numbering.xml") {
        Some(b) => b,
        None => return ng,
    };
    let doc = match docx4_xml::parse_xml_bytes(bytes, lim) {
        Ok(d) => d,
        Err(_) => return ng,
    };

    for ch in doc.root.child_elements() {
        match ch.local_name() {
            "abstractNum" => {
                let aid = match ch
                    .attr("w:abstractNumId")
                    .or_else(|| ch.attr("abstractNumId"))
                    .and_then(|s| s.parse::<i32>().ok())
                {
                    Some(v) => v,
                    None => continue,
                };
                if !ng.abstract_nums.insert(aid) {
                    rep.push(
                        "NUM_DUP_ABSTRACT_ID",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some("word/numbering.xml".to_string()),
                        format!("duplicate w:abstractNumId '{}'", aid),
                    );
                }
                for lvl in ch.child_elements() {
                    if lvl.local_name() != "lvl" {
                        continue;
                    }
                    let ilvl = lvl
                        .attr("w:ilvl")
                        .or_else(|| lvl.attr("ilvl"))
                        .and_then(|s| s.parse::<i32>().ok())
                        .unwrap_or(-1);
                    if !(0..=8).contains(&ilvl) {
                        ng.invalid_level_indices.push((aid, ilvl));
                        rep.push(
                            "NUM_ILVL_OUT_OF_RANGE",
                            WordConformanceTier::EditRefusedCorrupt,
                            Some("word/numbering.xml".to_string()),
                            format!("abstractNum {} has out-of-range w:ilvl '{}'", aid, ilvl),
                        );
                    }
                    for sub in lvl.child_elements() {
                        if sub.local_name() == "lvlText" {
                            if let Some(txt) = sub.attr("w:val").or_else(|| sub.attr("val")) {
                                if !validate_lvl_text_placeholders(txt) {
                                    ng.invalid_lvl_text_placeholders.push((
                                        aid,
                                        ilvl,
                                        txt.to_string(),
                                    ));
                                    if strict_mode {
                                        rep.push(
                                            "NUM_INVALID_LVLTEXT_PLACEHOLDER",
                                            WordConformanceTier::Warning,
                                            Some("word/numbering.xml".to_string()),
                                            format!(
                                                "abstractNum {} lvl {} has invalid lvlText '{}'",
                                                aid, ilvl, txt
                                            ),
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
            }
            "num" => {
                let nid = match ch
                    .attr("w:numId")
                    .or_else(|| ch.attr("numId"))
                    .and_then(|s| s.parse::<i32>().ok())
                {
                    Some(v) => v,
                    None => continue,
                };
                if nid <= 0 {
                    ng.zero_or_negative_num_ids.push(nid);
                    rep.push(
                        "NUM_NON_POSITIVE_NUMID",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some("word/numbering.xml".to_string()),
                        format!("w:num/@w:numId '{}' must be >= 1", nid),
                    );
                }
                let mut target_aid = None;
                for sub in ch.child_elements() {
                    if sub.local_name() == "abstractNumId" {
                        target_aid = sub
                            .attr("w:val")
                            .or_else(|| sub.attr("val"))
                            .and_then(|s| s.parse::<i32>().ok());
                    } else if sub.local_name() == "lvlOverride" {
                        let ov_lvl = sub
                            .attr("w:ilvl")
                            .or_else(|| sub.attr("ilvl"))
                            .and_then(|s| s.parse::<i32>().ok())
                            .unwrap_or(-1);
                        if !(0..=8).contains(&ov_lvl) {
                            ng.invalid_level_indices.push((nid, ov_lvl));
                            rep.push(
                                "NUM_OVERRIDE_ILVL_OUT_OF_RANGE",
                                WordConformanceTier::EditRefusedCorrupt,
                                Some("word/numbering.xml".to_string()),
                                format!("num {} lvlOverride has invalid ilvl '{}'", nid, ov_lvl),
                            );
                        }
                    }
                }
                if let Some(aid) = target_aid {
                    if ng.concrete_nums.insert(nid, aid).is_some() {
                        rep.push(
                            "NUM_DUP_NUMID",
                            WordConformanceTier::EditRefusedCorrupt,
                            Some("word/numbering.xml".to_string()),
                            format!("duplicate w:num/@w:numId '{}'", nid),
                        );
                    }
                }
            }
            _ => {}
        }
    }

    for (&nid, &aid) in &ng.concrete_nums {
        if !ng.abstract_nums.contains(&aid) {
            ng.dangling_abstract_refs.push((nid, aid));
            rep.push(
                "NUM_DANGLING_ABSTRACT_REF",
                WordConformanceTier::ContentLoss,
                Some("word/numbering.xml".to_string()),
                format!("w:num {} references missing abstractNumId {}", nid, aid),
            );
        }
    }

    ng
}

fn validate_lvl_text_placeholders(txt: &str) -> bool {
    let bytes = txt.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 1 >= bytes.len() {
                return false;
            }
            let nxt = bytes[i + 1];
            if nxt == b'%' {
                i += 2;
                continue;
            }
            if !(b'1'..=b'9').contains(&nxt) {
                return false;
            }
            i += 2;
        } else {
            i += 1;
        }
    }
    true
}

fn audit_story_local_ids(
    root: &XmlElement,
    part_name: &str,
    strict_mode: bool,
    all_story_para_ids: &mut BTreeSet<String>,
    seen_sdt_ids: &mut BTreeSet<String>,
    out: &mut PackageIdSpaceReport,
    rep: &mut ValidationReport,
) {
    let is_notes_part =
        part_name.ends_with("/footnotes.xml") || part_name.ends_with("/endnotes.xml");
    let mut open_bookmarks: BTreeSet<String> = BTreeSet::new();
    let mut bookmark_names_lower: BTreeSet<String> = BTreeSet::new();
    let mut open_comment_ranges: BTreeSet<String> = BTreeSet::new();
    let mut open_permissions: BTreeSet<String> = BTreeSet::new();

    let mut stack = vec![(root, false)];
    while let Some((el, in_fallback)) = stack.pop() {
        if el.qname == "mc:AlternateContent" {
            let mut choice_taken = false;
            let fwd: Vec<&XmlElement> = el.child_elements().collect();
            let mut tagged = Vec::with_capacity(fwd.len());
            for c in fwd {
                if c.qname == "mc:Choice" {
                    let req = c.attr("Requires").unwrap_or("");
                    let ok = req.split_whitespace().all(|p| {
                        matches!(
                            p,
                            "wps"
                                | "wpg"
                                | "wpi"
                                | "wpc"
                                | "w14"
                                | "w15"
                                | "w16"
                                | "w16cid"
                                | "w16cex"
                                | "wp14"
                                | "v"
                        )
                    });
                    if !choice_taken && ok {
                        choice_taken = true;
                        tagged.push((c, in_fallback));
                    } else {
                        tagged.push((c, true));
                    }
                } else if c.qname == "mc:Fallback" {
                    tagged.push((c, in_fallback || choice_taken));
                } else {
                    tagged.push((c, in_fallback));
                }
            }
            for item in tagged.into_iter().rev() {
                stack.push(item);
            }
            continue;
        }

        let local = el.local_name();
        match local {
            "p" => {
                if let Some(pid) = el.attr("w14:paraId").or_else(|| el.attr("paraId")) {
                    all_story_para_ids.insert(pid.to_ascii_uppercase());
                    if let Ok(val) = u32::from_str_radix(pid, 16) {
                        if val == 0 || val >= 0x8000_0000 {
                            out.invalid_para_ids
                                .push((part_name.to_string(), pid.to_string()));
                            if strict_mode {
                                rep.push(
                                    "W14_PARAID_OUT_OF_RANGE",
                                    WordConformanceTier::Warning,
                                    Some(part_name.to_string()),
                                    format!(
                                        "w14:paraId '{}' outside valid 00000001..7FFFFFFF range",
                                        pid
                                    ),
                                );
                            }
                        }
                    }
                }
            }
            "bookmarkStart" => {
                if let Some(id) = el.attr("w:id").or_else(|| el.attr("id")) {
                    open_bookmarks.insert(id.to_string());
                }
                if let Some(nm) = el.attr("w:name").or_else(|| el.attr("name")) {
                    if !is_valid_word_bookmark_name(nm) {
                        out.invalid_bookmark_names
                            .push((part_name.to_string(), nm.to_string()));
                        if strict_mode {
                            rep.push(
                                "BOOKMARK_INVALID_NAME",
                                WordConformanceTier::Warning,
                                Some(part_name.to_string()),
                                format!("invalid bookmark name '{}'", nm),
                            );
                        }
                    }
                    let low = nm.to_ascii_lowercase();
                    if low != "_goback" && !bookmark_names_lower.insert(low) {
                        out.duplicate_bookmark_names
                            .push((part_name.to_string(), nm.to_string()));
                        if strict_mode {
                            rep.push(
                                "BOOKMARK_DUP_NAME",
                                WordConformanceTier::Warning,
                                Some(part_name.to_string()),
                                format!("duplicate case-insensitive bookmark name '{}'", nm),
                            );
                        }
                    }
                }
            }
            "bookmarkEnd" => {
                if let Some(id) = el.attr("w:id").or_else(|| el.attr("id")) {
                    if !open_bookmarks.remove(id) {
                        out.orphan_bookmark_ends
                            .push((part_name.to_string(), id.to_string()));
                        if strict_mode {
                            rep.push(
                                "BOOKMARK_ORPHAN_END",
                                WordConformanceTier::Warning,
                                Some(part_name.to_string()),
                                format!("bookmarkEnd w:id='{}' without matching bookmarkStart", id),
                            );
                        }
                    }
                }
            }
            "commentRangeStart" => {
                if let Some(id) = el.attr("w:id").or_else(|| el.attr("id")) {
                    open_comment_ranges.insert(id.to_string());
                }
            }
            "commentRangeEnd" => {
                if let Some(id) = el.attr("w:id").or_else(|| el.attr("id")) {
                    open_comment_ranges.remove(id);
                }
            }
            "permStart" => {
                if let Some(id) = el.attr("w:id").or_else(|| el.attr("id")) {
                    open_permissions.insert(id.to_string());
                }
            }
            "permEnd" => {
                if let Some(id) = el.attr("w:id").or_else(|| el.attr("id")) {
                    open_permissions.remove(id);
                }
            }
            "footnoteReference" | "endnoteReference" if is_notes_part => {
                let id = el.attr("w:id").unwrap_or("").to_string();
                out.nested_note_references
                    .push((part_name.to_string(), id.clone()));
                rep.push(
                    "NOTE_NESTED_REFERENCE_FORBIDDEN",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    format!("nested <{}> (id='{}') inside note story", el.qname, id),
                );
            }
            "docPr" | "cNvPr" if !in_fallback => {
                if let Some(id_raw) = el.attr("id") {
                    if id_raw == "0" {
                        out.zero_drawing_ids
                            .push((part_name.to_string(), el.qname.clone()));
                        if strict_mode {
                            rep.push(
                                "DML_ZERO_OBJECT_ID",
                                WordConformanceTier::Warning,
                                Some(part_name.to_string()),
                                format!(
                                    "<{}> @id='0' violates positive integer requirement",
                                    el.qname
                                ),
                            );
                        }
                    }
                }
            }
            "sdtPr" => {
                for sub in el.child_elements() {
                    if sub.local_name() == "id" {
                        if let Some(v) = sub.attr("w:val").or_else(|| sub.attr("val")) {
                            if !seen_sdt_ids.insert(v.to_string()) {
                                out.duplicate_sdt_ids
                                    .push((part_name.to_string(), v.to_string()));
                                if strict_mode {
                                    rep.push(
                                        "SDT_DUP_ID",
                                        WordConformanceTier::Warning,
                                        Some(part_name.to_string()),
                                        format!("duplicate w:sdtPr/w:id '{}'", v),
                                    );
                                }
                            }
                        }
                    }
                }
            }
            _ => {}
        }

        let children: Vec<&XmlElement> = el.child_elements().collect();
        for ch in children.into_iter().rev() {
            stack.push((ch, in_fallback));
        }
    }

    for id in open_bookmarks {
        out.unclosed_bookmarks
            .push((part_name.to_string(), id.clone()));
        if strict_mode {
            rep.push(
                "BOOKMARK_UNCLOSED_START",
                WordConformanceTier::Warning,
                Some(part_name.to_string()),
                format!("unclosed bookmarkStart w:id='{}'", id),
            );
        }
    }
    for id in open_comment_ranges {
        out.unclosed_comment_ranges
            .push((part_name.to_string(), id));
    }
    for id in open_permissions {
        out.unclosed_permissions
            .push((part_name.to_string(), id.clone()));
        if strict_mode {
            rep.push(
                "PERM_UNCLOSED_START",
                WordConformanceTier::Warning,
                Some(part_name.to_string()),
                format!("unclosed permStart w:id='{}'", id),
            );
        }
    }
}

pub fn is_valid_word_bookmark_name(name: &str) -> bool {
    if name.is_empty() || name.chars().count() > 40 {
        return false;
    }
    let mut chars = name.chars();
    let first = match chars.next() {
        Some(c) => c,
        None => return false,
    };
    if !(first.is_alphabetic() || first == '_') {
        return false;
    }
    chars.all(|c| c.is_alphanumeric() || c == '_')
}

fn audit_comments_extended_part(
    pkg: &OpcPackage,
    lim: &XmlLimits,
    all_story_para_ids: &BTreeSet<String>,
    strict_mode: bool,
    out: &mut PackageIdSpaceReport,
    rep: &mut ValidationReport,
) {
    let bytes = match pkg.part_bytes("word/commentsExtended.xml") {
        Some(b) => b,
        None => return,
    };
    let doc = match docx4_xml::parse_xml_bytes(bytes, lim) {
        Ok(d) => d,
        Err(_) => return,
    };

    let mut parent_map: BTreeMap<String, String> = BTreeMap::new();
    for ch in doc.root.child_elements() {
        if ch.local_name() != "commentEx" {
            continue;
        }
        let pid = match ch.attr("w15:paraId").or_else(|| ch.attr("paraId")) {
            Some(p) => p.to_ascii_uppercase(),
            None => continue,
        };
        if !all_story_para_ids.is_empty() && !all_story_para_ids.contains(&pid) {
            out.dangling_comment_ex_para_ids.push(pid.clone());
            if strict_mode {
                rep.push(
                    "COMMENT_EX_DANGLING_PARAID",
                    WordConformanceTier::Warning,
                    Some("word/commentsExtended.xml".to_string()),
                    format!(
                        "commentEx paraId '{}' missing from comments.xml paragraphs",
                        pid
                    ),
                );
            }
        }
        if let Some(par) = ch
            .attr("w15:paraIdParent")
            .or_else(|| ch.attr("paraIdParent"))
        {
            parent_map.insert(pid, par.to_ascii_uppercase());
        }
    }

    for start in parent_map.keys() {
        let mut seen = BTreeSet::new();
        let mut cur = Some(start.as_str());
        while let Some(c) = cur {
            if !seen.insert(c) {
                out.comment_parent_cycles.push(c.to_string());
                rep.push(
                    "COMMENT_EX_PARENT_CYCLE",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some("word/commentsExtended.xml".to_string()),
                    format!("threaded comment reply cycle at paraId '{}'", c),
                );
                break;
            }
            cur = parent_map.get(c).map(String::as_str);
        }
    }
}
