use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::OpcPackage;
use docx4_xml::{XmlElement, XmlLimits};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RevisionCommentPeopleAudit {
    pub tracked_insertions: usize,
    pub tracked_deletions: usize,
    pub tracked_property_changes: usize,
    pub move_from_containers: usize,
    pub move_to_containers: usize,
    pub comments_defined: usize,
    pub comments_extended_defined: usize,
    pub people_authors_defined: usize,
    pub distinct_revision_authors: BTreeSet<String>,
}

pub fn validate_revisions_comments_and_people(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    strict_mode: bool,
    rep: &mut ValidationReport,
) -> RevisionCommentPeopleAudit {
    let mut summary = RevisionCommentPeopleAudit::default();

    let known_people = audit_people_part(pkg, xml_limits, &mut summary, rep);
    let comment_map = audit_comments_part(
        pkg,
        xml_limits,
        &known_people,
        strict_mode,
        &mut summary,
        rep,
    );
    let story_para_ids = collect_all_story_para_ids(pkg, xml_limits);
    audit_comments_extended_part(pkg, xml_limits, &story_para_ids, &mut summary, rep);
    audit_comments_ids_and_extensible(pkg, xml_limits, rep);

    for (part_name, payload) in &pkg.entries {
        if !is_story_part_for_revisions(part_name) {
            continue;
        }
        let doc = match docx4_xml::parse_xml_bytes(payload.bytes(), xml_limits) {
            Ok(d) => d,
            Err(_) => continue,
        };
        audit_story_revisions_and_comment_anchors(
            &doc.root,
            part_name,
            &comment_map,
            strict_mode,
            &mut summary,
            rep,
        );
    }

    summary
}

fn is_story_part_for_revisions(part_name: &str) -> bool {
    part_name == "word/document.xml"
        || (part_name.starts_with("word/")
            && part_name.ends_with(".xml")
            && (part_name.contains("header")
                || part_name.contains("footer")
                || part_name.ends_with("footnotes.xml")
                || part_name.ends_with("endnotes.xml")))
}

fn audit_people_part(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    summary: &mut RevisionCommentPeopleAudit,
    rep: &mut ValidationReport,
) -> BTreeSet<String> {
    let mut authors = BTreeSet::new();
    let bytes = match pkg.part_bytes("word/people.xml") {
        Some(b) => b,
        None => return authors,
    };
    let doc = match docx4_xml::parse_xml_bytes(bytes, xml_limits) {
        Ok(d) => d,
        Err(e) => {
            rep.push(
                "PEOPLE_XML_MALFORMED",
                WordConformanceTier::Warning,
                Some("word/people.xml".to_string()),
                format!("malformed word/people.xml: {:?}", e),
            );
            return authors;
        }
    };
    for person in doc
        .root
        .child_elements()
        .filter(|c| c.local_name() == "person")
    {
        if let Some(author) = person
            .attr("w15:author")
            .or_else(|| person.attr_by_local("author"))
        {
            if !author.trim().is_empty() {
                summary.people_authors_defined += 1;
                if !authors.insert(author.to_string()) {
                    rep.push(
                        "PEOPLE_DUPLICATE_AUTHOR",
                        WordConformanceTier::Warning,
                        Some("word/people.xml".to_string()),
                        format!("duplicate w15:person author '{}'", author),
                    );
                }
            }
        }
    }
    authors
}

fn audit_comments_part(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    known_people: &BTreeSet<String>,
    strict_mode: bool,
    summary: &mut RevisionCommentPeopleAudit,
    rep: &mut ValidationReport,
) -> BTreeMap<i64, String> {
    let mut comments = BTreeMap::new();
    let bytes = match pkg.part_bytes("word/comments.xml") {
        Some(b) => b,
        None => return comments,
    };
    let doc = match docx4_xml::parse_xml_bytes(bytes, xml_limits) {
        Ok(d) => d,
        Err(_) => return comments,
    };
    for cm in doc
        .root
        .child_elements()
        .filter(|c| c.local_name() == "comment")
    {
        summary.comments_defined += 1;
        let id_raw = match cm.attr("w:id").or_else(|| cm.attr_by_local("id")) {
            Some(v) => v,
            None => {
                rep.push(
                    "COMMENT_MISSING_ID",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some("word/comments.xml".to_string()),
                    "<w:comment> missing required w:id attribute",
                );
                continue;
            }
        };
        let cid = match id_raw.parse::<i64>() {
            Ok(n) => n,
            Err(_) => {
                rep.push(
                    "COMMENT_NON_INTEGER_ID",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some("word/comments.xml".to_string()),
                    format!("<w:comment> has non-integer w:id='{}'", id_raw),
                );
                continue;
            }
        };
        let author = cm
            .attr("w:author")
            .or_else(|| cm.attr_by_local("author"))
            .unwrap_or("")
            .to_string();
        if author.is_empty() && strict_mode {
            rep.push(
                "COMMENT_MISSING_AUTHOR",
                WordConformanceTier::Warning,
                Some("word/comments.xml".to_string()),
                format!("comment id={} has empty or missing w:author", cid),
            );
        }
        if !author.is_empty() {
            summary.distinct_revision_authors.insert(author.clone());
            if strict_mode && !known_people.is_empty() && !known_people.contains(&author) {
                rep.push(
                    "COMMENT_AUTHOR_ABSENT_FROM_PEOPLE",
                    WordConformanceTier::Warning,
                    Some("word/comments.xml".to_string()),
                    format!(
                        "comment author '{}' has no entry in word/people.xml",
                        author
                    ),
                );
            }
        }
        if let Some(dt) = cm.attr("w:date").or_else(|| cm.attr_by_local("date")) {
            if !is_plausible_iso8601_datetime(dt) {
                rep.push(
                    "COMMENT_INVALID_DATE",
                    WordConformanceTier::Warning,
                    Some("word/comments.xml".to_string()),
                    format!("comment id={} has invalid ISO-8601 w:date='{}'", cid, dt),
                );
            }
        }
        comments.insert(cid, author);
    }
    comments
}

fn collect_all_story_para_ids(pkg: &OpcPackage, xml_limits: &XmlLimits) -> BTreeSet<String> {
    let mut ids = BTreeSet::new();
    for (part_name, payload) in &pkg.entries {
        if !part_name.starts_with("word/") || !part_name.ends_with(".xml") {
            continue;
        }
        if let Ok(doc) = docx4_xml::parse_xml_bytes(payload.bytes(), xml_limits) {
            let mut stack = vec![&doc.root];
            while let Some(el) = stack.pop() {
                if el.local_name() == "p" {
                    if let Some(pid) = el.attr("w14:paraId").or_else(|| el.attr_by_local("paraId"))
                    {
                        ids.insert(pid.to_ascii_uppercase());
                    }
                }
                for c in el.child_elements() {
                    stack.push(c);
                }
            }
        }
    }
    ids
}

fn audit_comments_extended_part(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    story_para_ids: &BTreeSet<String>,
    summary: &mut RevisionCommentPeopleAudit,
    rep: &mut ValidationReport,
) {
    let bytes = match pkg.part_bytes("word/commentsExtended.xml") {
        Some(b) => b,
        None => return,
    };
    let doc = match docx4_xml::parse_xml_bytes(bytes, xml_limits) {
        Ok(d) => d,
        Err(_) => return,
    };

    let mut parent_links: BTreeMap<String, String> = BTreeMap::new();
    for cex in doc
        .root
        .child_elements()
        .filter(|c| c.local_name() == "commentEx")
    {
        summary.comments_extended_defined += 1;
        let pid = match cex
            .attr("w15:paraId")
            .or_else(|| cex.attr_by_local("paraId"))
        {
            Some(v) => v.to_ascii_uppercase(),
            None => {
                rep.push(
                    "COMMENT_EX_MISSING_PARA_ID",
                    WordConformanceTier::Warning,
                    Some("word/commentsExtended.xml".to_string()),
                    "<w15:commentEx> missing w15:paraId",
                );
                continue;
            }
        };
        if !is_valid_hex8_id(&pid) {
            rep.push(
                "COMMENT_EX_INVALID_HEX8",
                WordConformanceTier::Warning,
                Some("word/commentsExtended.xml".to_string()),
                format!("w15:paraId '{}' must be 8 hexadecimal digits", pid),
            );
        } else if !story_para_ids.is_empty() && !story_para_ids.contains(&pid) {
            rep.push(
                "COMMENT_EX_DANGLING_PARA_ID",
                WordConformanceTier::Warning,
                Some("word/commentsExtended.xml".to_string()),
                format!(
                    "w15:commentEx paraId '{}' not found in any comment paragraph",
                    pid
                ),
            );
        }

        if let Some(par) = cex
            .attr("w15:paraIdParent")
            .or_else(|| cex.attr_by_local("paraIdParent"))
        {
            parent_links.insert(pid, par.to_ascii_uppercase());
        }
    }

    for start in parent_links.keys() {
        let mut visited = BTreeSet::new();
        let mut cur = start.as_str();
        while let Some(next) = parent_links.get(cur) {
            if !visited.insert(cur) {
                rep.push(
                    "COMMENT_EX_REPLY_CYCLE",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some("word/commentsExtended.xml".to_string()),
                    format!(
                        "cyclic comment reply chain detected starting at paraId '{}'",
                        start
                    ),
                );
                break;
            }
            cur = next.as_str();
        }
    }
}

fn audit_comments_ids_and_extensible(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    rep: &mut ValidationReport,
) {
    for part in ["word/commentsIds.xml", "word/commentsExtensible.xml"] {
        if let Some(bytes) = pkg.part_bytes(part) {
            if let Err(e) = docx4_xml::parse_xml_bytes(bytes, xml_limits) {
                rep.push(
                    "COMMENTS_MODERN_PART_MALFORMED",
                    WordConformanceTier::Warning,
                    Some(part.to_string()),
                    format!("malformed modern comments extension part: {:?}", e),
                );
            }
        }
    }
}

fn is_valid_hex8_id(s: &str) -> bool {
    if s.len() != 8 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return false;
    }
    match u32::from_str_radix(s, 16) {
        Ok(v) => v > 0 && v < 0x8000_0000,
        Err(_) => false,
    }
}

fn is_plausible_iso8601_datetime(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() >= 10
        && b[0..4].iter().all(|c| c.is_ascii_digit())
        && b[4] == b'-'
        && b[5..7].iter().all(|c| c.is_ascii_digit())
        && b[7] == b'-'
        && b[8..10].iter().all(|c| c.is_ascii_digit())
}

fn audit_story_revisions_and_comment_anchors(
    root: &XmlElement,
    part_name: &str,
    comment_map: &BTreeMap<i64, String>,
    strict_mode: bool,
    summary: &mut RevisionCommentPeopleAudit,
    rep: &mut ValidationReport,
) {
    let mut open_comment_ranges: BTreeSet<i64> = BTreeSet::new();
    let mut closed_comment_ranges: BTreeSet<i64> = BTreeSet::new();
    let mut open_move_ranges: BTreeMap<i64, (&'static str, String)> = BTreeMap::new();

    let mut stack = vec![root];
    while let Some(el) = stack.pop() {
        let loc = el.local_name();
        match loc {
            "ins" | "del" | "moveFrom" | "moveTo" => {
                match loc {
                    "ins" => summary.tracked_insertions += 1,
                    "del" => summary.tracked_deletions += 1,
                    "moveFrom" => summary.move_from_containers += 1,
                    "moveTo" => summary.move_to_containers += 1,
                    _ => {}
                }
                check_revision_metadata_attrs(el, part_name, strict_mode, summary, rep);
            }
            "rPrChange" | "pPrChange" | "sectPrChange" | "tblPrChange" | "trPrChange"
            | "tcPrChange" | "tblGridChange" | "numberingChange" => {
                summary.tracked_property_changes += 1;
                check_revision_metadata_attrs(el, part_name, strict_mode, summary, rep);
            }
            "moveFromRangeStart" | "moveToRangeStart" => {
                if let Some(id_val) = parse_int_attr(el, "id") {
                    let nm = el
                        .attr("w:name")
                        .or_else(|| el.attr_by_local("name"))
                        .unwrap_or("")
                        .to_string();
                    if nm.is_empty() {
                        rep.push(
                            "REV_MOVE_RANGE_EMPTY_NAME",
                            WordConformanceTier::ContentLoss,
                            Some(part_name.to_string()),
                            format!("{} id={} missing required w:name", loc, id_val),
                        );
                    }
                    let kind = if loc == "moveFromRangeStart" {
                        "from"
                    } else {
                        "to"
                    };
                    open_move_ranges.insert(id_val, (kind, nm));
                }
            }
            "moveFromRangeEnd" | "moveToRangeEnd" => {
                if let Some(id_val) = parse_int_attr(el, "id") {
                    if open_move_ranges.remove(&id_val).is_none() {
                        rep.push(
                            "REV_MOVE_RANGE_END_WITHOUT_START",
                            WordConformanceTier::Warning,
                            Some(part_name.to_string()),
                            format!("{} id={} has no preceding range start", loc, id_val),
                        );
                    }
                }
            }
            "commentRangeStart" => {
                if let Some(cid) = parse_int_attr(el, "id") {
                    open_comment_ranges.insert(cid);
                    if !comment_map.contains_key(&cid) {
                        rep.push(
                            "COMMENT_RANGE_DANGLING_ID",
                            WordConformanceTier::EditRefusedCorrupt,
                            Some(part_name.to_string()),
                            format!("commentRangeStart id={} absent from word/comments.xml", cid),
                        );
                    }
                }
            }
            "commentRangeEnd" => {
                if let Some(cid) = parse_int_attr(el, "id") {
                    closed_comment_ranges.insert(cid);
                    if !open_comment_ranges.contains(&cid) {
                        rep.push(
                            "COMMENT_RANGE_END_BEFORE_START",
                            WordConformanceTier::Warning,
                            Some(part_name.to_string()),
                            format!(
                                "commentRangeEnd id={} without matching commentRangeStart",
                                cid
                            ),
                        );
                    }
                }
            }
            _ => {}
        }

        let children: Vec<&XmlElement> = el.child_elements().collect();
        for c in children.into_iter().rev() {
            stack.push(c);
        }
    }

    for unclosed_move in open_move_ranges.keys() {
        rep.push(
            "REV_MOVE_RANGE_UNCLOSED",
            WordConformanceTier::ContentLoss,
            Some(part_name.to_string()),
            format!(
                "move range start id={} has no matching range end",
                unclosed_move
            ),
        );
    }

    for cid in &open_comment_ranges {
        if !closed_comment_ranges.contains(cid) && strict_mode {
            rep.push(
                "COMMENT_RANGE_UNCLOSED",
                WordConformanceTier::Warning,
                Some(part_name.to_string()),
                format!(
                    "commentRangeStart id={} has no matching commentRangeEnd",
                    cid
                ),
            );
        }
    }
}

fn parse_int_attr(el: &XmlElement, local: &str) -> Option<i64> {
    let q = format!("w:{}", local);
    el.attr(&q)
        .or_else(|| el.attr_by_local(local))
        .and_then(|v| v.parse::<i64>().ok())
}

fn check_revision_metadata_attrs(
    el: &XmlElement,
    part_name: &str,
    strict_mode: bool,
    summary: &mut RevisionCommentPeopleAudit,
    rep: &mut ValidationReport,
) {
    if el.attr("w:id").or_else(|| el.attr_by_local("id")).is_none() {
        rep.push(
            "REV_MISSING_ID",
            WordConformanceTier::EditRefusedCorrupt,
            Some(part_name.to_string()),
            format!("revision element <{}> missing required w:id", el.qname),
        );
    }
    match el.attr("w:author").or_else(|| el.attr_by_local("author")) {
        Some(a) if !a.is_empty() => {
            summary.distinct_revision_authors.insert(a.to_string());
        }
        _ => {
            if strict_mode {
                rep.push(
                    "REV_MISSING_AUTHOR",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    format!("revision element <{}> missing required w:author", el.qname),
                );
            }
        }
    }
    if let Some(dt) = el.attr("w:date").or_else(|| el.attr_by_local("date")) {
        if !is_plausible_iso8601_datetime(dt) {
            rep.push(
                "REV_INVALID_DATE",
                WordConformanceTier::Warning,
                Some(part_name.to_string()),
                format!(
                    "revision element <{}> has malformed w:date='{}'",
                    el.qname, dt
                ),
            );
        }
    }
}
