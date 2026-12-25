use std::collections::{BTreeMap, BTreeSet};

use docx4_opc::OpcPackage;
use docx4_xml::{parse_xml_bytes, XmlElement, XmlLimits};

use crate::{ValidationReport, WordConformanceTier};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StyleNumberingCrossRefSummary {
    pub declared_styles: usize,
    pub inheritance_cycles: usize,
    pub abstract_nums: usize,
    pub concrete_nums: usize,
    pub dangling_num_refs: usize,
}

#[derive(Debug, Clone)]
struct StyleMeta {
    style_type: String,
    is_default: bool,
    based_on: Option<String>,
    linked: Option<String>,
    next_style: Option<String>,
    num_id: Option<i32>,
}

pub fn validate_styles_and_numbering_crossrefs(
    pkg: &OpcPackage,
    limits: &XmlLimits,
    rep: &mut ValidationReport,
) -> StyleNumberingCrossRefSummary {
    let mut summary = StyleNumberingCrossRefSummary::default();
    let styles = collect_and_audit_styles(pkg, limits, &mut summary, rep);
    let valid_num_ids = collect_and_audit_numbering(pkg, limits, &styles, &mut summary, rep);

    for (sid, meta) in &styles {
        if let Some(nid) = meta.num_id {
            if nid > 0 && !valid_num_ids.is_empty() && !valid_num_ids.contains(&nid) {
                summary.dangling_num_refs += 1;
                rep.push(
                    "STYLE_DANGLING_NUM_ID",
                    WordConformanceTier::Warning,
                    Some(String::from("word/styles.xml")),
                    format!("style '{}' references non-existent w:numId={}", sid, nid),
                );
            }
        }
    }

    audit_body_style_and_num_references(pkg, limits, &styles, &valid_num_ids, &mut summary, rep);
    summary
}

fn collect_and_audit_styles(
    pkg: &OpcPackage,
    limits: &XmlLimits,
    summary: &mut StyleNumberingCrossRefSummary,
    rep: &mut ValidationReport,
) -> BTreeMap<String, StyleMeta> {
    let mut map = BTreeMap::new();
    let bytes = match pkg.part_bytes("word/styles.xml") {
        Some(bytes) => bytes,
        _ => {
            return map;
        }
    };
    let doc = match parse_xml_bytes(bytes, limits) {
        Ok(doc) => doc,
        _ => {
            return map;
        }
    };

    let mut defaults_per_type: BTreeMap<String, String> = BTreeMap::new();

    for st in doc
        .root
        .child_elements()
        .filter(|c| c.local_name() == "style")
    {
        let style_id = match st.attr("w:styleId").or_else(|| st.attr_by_local("styleId")) {
            Some(style_id) => style_id,
            _ => {
                rep.push(
                    "STYLE_MISSING_ID",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(String::from("word/styles.xml")),
                    "<w:style> missing required @w:styleId",
                );
                continue;
            }
        };
        let style_type = st
            .attr("w:type")
            .or_else(|| st.attr_by_local("type"))
            .unwrap_or("paragraph")
            .to_string();
        let is_default = matches!(
            st.attr("w:default").or_else(|| st.attr_by_local("default")),
            Some("1" | "true" | "on")
        );

        if is_default {
            if let Some(prev) = defaults_per_type.insert(style_type.clone(), style_id.to_string()) {
                rep.push(
                    "STYLE_MULTIPLE_DEFAULTS_FOR_TYPE",
                    WordConformanceTier::Warning,
                    Some(String::from("word/styles.xml")),
                    format!(
                        "multiple default styles ('{}' and '{}') declared for type '{}'",
                        prev, style_id, style_type
                    ),
                );
            }
        }

        let based_on = find_w_val(st, "basedOn");
        let linked = find_w_val(st, "link");
        let next_style = find_w_val(st, "next");
        let num_id = st
            .child_elements()
            .find(|c| c.local_name() == "pPr")
            .and_then(|p| p.child_elements().find(|c| c.local_name() == "numPr"))
            .and_then(|np| find_w_val(np, "numId"))
            .and_then(|v| v.parse::<i32>().ok());

        if map.contains_key(style_id) {
            rep.push(
                "STYLE_DUPLICATE_ID",
                WordConformanceTier::EditRefusedCorrupt,
                Some(String::from("word/styles.xml")),
                format!("duplicate w:styleId '{}'", style_id),
            );
            continue;
        }

        summary.declared_styles += 1;
        map.insert(
            style_id.to_string(),
            StyleMeta {
                style_type,
                is_default,
                based_on,
                linked,
                next_style,
                num_id,
            },
        );
    }

    for (sid, meta) in &map {
        let _ = meta.is_default;
        if let Some(base) = &meta.based_on {
            match map.get(base) {
                None => {
                    rep.push(
                        "STYLE_DANGLING_BASEDON",
                        WordConformanceTier::Warning,
                        Some(String::from("word/styles.xml")),
                        format!("style '{}' basedOn missing style '{}'", sid, base),
                    );
                }
                Some(base_meta) if base_meta.style_type != meta.style_type => {
                    rep.push(
                        "STYLE_BASEDON_TYPE_MISMATCH",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some(String::from("word/styles.xml")),
                        format!(
                            "style '{}' (type '{}') inherits from '{}' (type '{}')",
                            sid, meta.style_type, base, base_meta.style_type
                        ),
                    );
                }
                _ => {}
            }
        }

        if let Some(lnk) = &meta.linked {
            if let Some(target_meta) = map.get(lnk) {
                let valid_pair = (meta.style_type == "paragraph"
                    && target_meta.style_type == "character")
                    || (meta.style_type == "character" && target_meta.style_type == "paragraph");
                if !valid_pair {
                    rep.push(
                        "STYLE_LINK_INVALID_PAIR",
                        WordConformanceTier::Warning,
                        Some(String::from("word/styles.xml")),
                        format!(
                            "style '{}' w:link '{}' is not a paragraph/character pair",
                            sid, lnk
                        ),
                    );
                }
            }
        }

        if let Some(nxt) = &meta.next_style {
            if !map.contains_key(nxt) {
                rep.push(
                    "STYLE_DANGLING_NEXT",
                    WordConformanceTier::Warning,
                    Some(String::from("word/styles.xml")),
                    format!("style '{}' w:next references missing style '{}'", sid, nxt),
                );
            }
        }

        let mut visited = BTreeSet::new();
        let mut cur = meta.based_on.as_deref();
        visited.insert(sid.as_str());
        while let Some(parent_id) = cur {
            if !visited.insert(parent_id) {
                if parent_id == sid.as_str() {
                    summary.inheritance_cycles += 1;
                    rep.push(
                        "STYLE_INHERITANCE_CYCLE",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some(String::from("word/styles.xml")),
                        format!("cyclic w:basedOn inheritance chain involving '{}'", sid),
                    );
                }
                break;
            }
            cur = map.get(parent_id).and_then(|m| m.based_on.as_deref());
        }
    }

    map
}

fn collect_and_audit_numbering(
    pkg: &OpcPackage,
    limits: &XmlLimits,
    styles: &BTreeMap<String, StyleMeta>,
    summary: &mut StyleNumberingCrossRefSummary,
    rep: &mut ValidationReport,
) -> BTreeSet<i32> {
    let mut valid_nums = BTreeSet::new();
    let bytes = match pkg.part_bytes("word/numbering.xml") {
        Some(bytes) => bytes,
        _ => {
            return valid_nums;
        }
    };
    let doc = match parse_xml_bytes(bytes, limits) {
        Ok(doc) => doc,
        _ => {
            return valid_nums;
        }
    };

    let mut abstract_ids = BTreeSet::new();
    for abs in doc
        .root
        .child_elements()
        .filter(|c| c.local_name() == "abstractNum")
    {
        let aid_str = match abs
            .attr("w:abstractNumId")
            .or_else(|| abs.attr_by_local("abstractNumId"))
        {
            Some(s) => s,
            None => continue,
        };
        let aid = match aid_str.parse::<i32>() {
            Ok(aid) => aid,
            _ => {
                rep.push(
                    "NUM_ABSTRACT_NON_INT_ID",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(String::from("word/numbering.xml")),
                    format!("non-integer abstractNumId '{}'", aid_str),
                );
                continue;
            }
        };
        if !abstract_ids.insert(aid) {
            rep.push(
                "NUM_DUPLICATE_ABSTRACT_ID",
                WordConformanceTier::EditRefusedCorrupt,
                Some(String::from("word/numbering.xml")),
                format!("duplicate w:abstractNumId={}", aid),
            );
        }
        summary.abstract_nums += 1;

        for hex_tag in ["nsid", "tmpl"] {
            if let Some(hex_val) = find_w_val(abs, hex_tag) {
                if hex_val.len() != 8 || !hex_val.bytes().all(|b| b.is_ascii_hexdigit()) {
                    rep.push(
                        "NUM_INVALID_HEX8_TAG",
                        WordConformanceTier::Warning,
                        Some(String::from("word/numbering.xml")),
                        format!(
                            "abstractNum {} w:{}='{}' must be 8 hex digits",
                            aid, hex_tag, hex_val
                        ),
                    );
                }
            }
        }

        for link_tag in ["styleLink", "numStyleLink"] {
            if let Some(st_ref) = find_w_val(abs, link_tag) {
                if !styles.is_empty() && !styles.contains_key(&st_ref) {
                    rep.push(
                        "NUM_DANGLING_STYLE_LINK",
                        WordConformanceTier::Warning,
                        Some(String::from("word/numbering.xml")),
                        format!(
                            "abstractNum {} w:{} references missing style '{}'",
                            aid, link_tag, st_ref
                        ),
                    );
                }
            }
        }

        let mut seen_lvls = BTreeSet::new();
        for lvl in abs.child_elements().filter(|c| c.local_name() == "lvl") {
            if let Some(ilvl_s) = lvl.attr("w:ilvl").or_else(|| lvl.attr_by_local("ilvl")) {
                if let Ok(ilvl) = ilvl_s.parse::<i32>() {
                    if !(0..=8).contains(&ilvl) {
                        rep.push(
                            "NUM_ILVL_OUT_OF_BOUNDS",
                            WordConformanceTier::EditRefusedCorrupt,
                            Some(String::from("word/numbering.xml")),
                            format!("abstractNum {} w:lvl @w:ilvl={} outside 0..=8", aid, ilvl),
                        );
                    } else if !seen_lvls.insert(ilvl) {
                        rep.push(
                            "NUM_DUPLICATE_LVL",
                            WordConformanceTier::EditRefusedCorrupt,
                            Some(String::from("word/numbering.xml")),
                            format!("abstractNum {} has duplicate w:lvl @w:ilvl={}", aid, ilvl),
                        );
                    }
                }
            }
        }
    }

    for num_el in doc
        .root
        .child_elements()
        .filter(|c| c.local_name() == "num")
    {
        let nid_str = match num_el
            .attr("w:numId")
            .or_else(|| num_el.attr_by_local("numId"))
        {
            Some(nid_str) => nid_str,
            _ => {
                continue;
            }
        };
        let nid = match nid_str.parse::<i32>() {
            Ok(nid) => nid,
            _ => {
                continue;
            }
        };
        if nid <= 0 {
            rep.push(
                "NUM_NON_POSITIVE_NUM_ID",
                WordConformanceTier::Warning,
                Some(String::from("word/numbering.xml")),
                format!("w:num @w:numId={} should be >= 1", nid),
            );
        }
        if !valid_nums.insert(nid) {
            rep.push(
                "NUM_DUPLICATE_NUM_ID",
                WordConformanceTier::EditRefusedCorrupt,
                Some(String::from("word/numbering.xml")),
                format!("duplicate w:num @w:numId={}", nid),
            );
        }
        summary.concrete_nums += 1;

        match find_w_val(num_el, "abstractNumId").and_then(|s| s.parse::<i32>().ok()) {
            Some(aid) => {
                if !abstract_ids.contains(&aid) {
                    summary.dangling_num_refs += 1;
                    rep.push(
                        "NUM_DANGLING_ABSTRACT_REF",
                        WordConformanceTier::ContentLoss,
                        Some(String::from("word/numbering.xml")),
                        format!("w:num {} references missing abstractNumId={}", nid, aid),
                    );
                }
            }
            None => {
                rep.push(
                    "NUM_MISSING_ABSTRACT_REF",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(String::from("word/numbering.xml")),
                    format!("w:num {} lacks required <w:abstractNumId>", nid),
                );
            }
        }
    }

    valid_nums
}

fn audit_body_style_and_num_references(
    pkg: &OpcPackage,
    limits: &XmlLimits,
    styles: &BTreeMap<String, StyleMeta>,
    valid_nums: &BTreeSet<i32>,
    summary: &mut StyleNumberingCrossRefSummary,
    rep: &mut ValidationReport,
) {
    let doc_bytes = match pkg.part_bytes("word/document.xml") {
        Some(doc_bytes) => doc_bytes,
        _ => {
            return;
        }
    };
    let doc = match parse_xml_bytes(doc_bytes, limits) {
        Ok(doc) => doc,
        _ => {
            return;
        }
    };
    let has_numbering_part = pkg.entries.contains_key("word/numbering.xml");
    walk_doc_refs(
        &doc.root,
        styles,
        valid_nums,
        has_numbering_part,
        summary,
        rep,
    );
}

fn walk_doc_refs(
    el: &XmlElement,
    styles: &BTreeMap<String, StyleMeta>,
    valid_nums: &BTreeSet<i32>,
    has_numbering_part: bool,
    summary: &mut StyleNumberingCrossRefSummary,
    rep: &mut ValidationReport,
) {
    match el.local_name() {
        "pStyle" | "rStyle" | "tblStyle" => {
            if let Some(sid) = el.attr("w:val").or_else(|| el.attr_by_local("val")) {
                if !styles.is_empty() && !styles.contains_key(sid) {
                    rep.push(
                        "DOC_UNKNOWN_STYLE_REF",
                        WordConformanceTier::Warning,
                        Some(String::from("word/document.xml")),
                        format!("<{}> references undefined styleId '{}'", el.qname, sid),
                    );
                }
            }
        }
        "numId" => {
            if let Some(v) = el.attr("w:val").or_else(|| el.attr_by_local("val")) {
                if let Ok(nid) = v.parse::<i32>() {
                    if nid > 0 && (!has_numbering_part || !valid_nums.contains(&nid)) {
                        summary.dangling_num_refs += 1;
                        rep.push(
                            "DOC_DANGLING_NUM_ID",
                            WordConformanceTier::Warning,
                            Some(String::from("word/document.xml")),
                            format!("paragraph w:numId={} not defined in numbering.xml", nid),
                        );
                    }
                }
            }
        }
        _ => {}
    }
    for ch in el.child_elements() {
        walk_doc_refs(ch, styles, valid_nums, has_numbering_part, summary, rep);
    }
}

fn find_w_val(parent: &XmlElement, child_local: &str) -> Option<String> {
    parent
        .child_elements()
        .find(|c| c.local_name() == child_local)
        .and_then(|c| c.attr("w:val").or_else(|| c.attr_by_local("val")))
        .map(str::to_string)
}
