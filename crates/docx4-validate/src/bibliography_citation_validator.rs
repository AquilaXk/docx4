use crate::field_rules::{parse_field_instruction, tokenize_field_tokens};
use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::OpcPackage;
use docx4_xml::{XmlElement, XmlLimits};
use std::collections::{BTreeMap, BTreeSet};

const VALID_BIB_SOURCE_TYPES: [&str; 17] = [
    "Art",
    "Book",
    "BookSection",
    "Case",
    "ConferenceProceedings",
    "DocumentFromInternetSite",
    "ElectronicSource",
    "Film",
    "InternetSite",
    "Interview",
    "JournalArticle",
    "Misc",
    "Patent",
    "Performance",
    "Periodical",
    "Report",
    "SoundRecording",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BibSourceRecord {
    pub tag: String,
    pub source_type: String,
    pub guid: Option<String>,
    pub title: Option<String>,
    pub year: Option<i32>,
    pub author_count: usize,
    pub lcid: Option<u32>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BibliographyAuditSummary {
    pub bibliography_parts_found: usize,
    pub sources_by_tag: BTreeMap<String, BibSourceRecord>,
    pub duplicate_tags: Vec<String>,
    pub citation_fields_checked: usize,
    pub bibliography_fields_checked: usize,
    pub unresolved_citation_tags: Vec<String>,
}

pub fn validate_bibliography_and_citations(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    strict_mode: bool,
    rep: &mut ValidationReport,
) -> BibliographyAuditSummary {
    let mut summary = BibliographyAuditSummary::default();

    for (part_name, payload) in &pkg.entries {
        if !part_name.ends_with(".xml") {
            continue;
        }
        if !part_name.starts_with("customXml/") && !part_name.contains("biblio") {
            continue;
        }
        let doc = match docx4_xml::parse_xml_bytes(payload.bytes(), xml_limits) {
            Ok(d) => d,
            Err(_) => continue,
        };
        if doc.root.local_name() == "Sources" {
            summary.bibliography_parts_found += 1;
            inspect_bib_sources_root(&doc.root, part_name, strict_mode, &mut summary, rep);
        }
    }

    for (part_name, payload) in &pkg.entries {
        if !is_story_part(part_name) {
            continue;
        }
        if let Ok(doc) = docx4_xml::parse_xml_bytes(payload.bytes(), xml_limits) {
            verify_story_citation_fields(&doc.root, part_name, strict_mode, &mut summary, rep);
        }
    }

    summary
}

fn is_story_part(part_name: &str) -> bool {
    part_name == "word/document.xml"
        || part_name.ends_with("footnotes.xml")
        || part_name.ends_with("endnotes.xml")
        || part_name.contains("/header")
        || part_name.contains("/footer")
}

fn inspect_bib_sources_root(
    root: &XmlElement,
    part_name: &str,
    strict_mode: bool,
    summary: &mut BibliographyAuditSummary,
    rep: &mut ValidationReport,
) {
    if let Some(style_name) = root
        .attr("StyleName")
        .or_else(|| root.attr_by_local("StyleName"))
    {
        if style_name.trim().is_empty() && strict_mode {
            rep.push(
                "BIB_EMPTY_STYLE_NAME",
                WordConformanceTier::Warning,
                Some(part_name.to_string()),
                "b:Sources StyleName attribute is empty",
            );
        }
    }

    let mut seen_guids = BTreeSet::new();
    for src in root.child_elements() {
        if src.local_name() != "Source" {
            rep.push(
                "BIB_UNEXPECTED_SOURCES_CHILD",
                WordConformanceTier::Warning,
                Some(part_name.to_string()),
                format!("unexpected child <{}> inside <b:Sources>", src.qname),
            );
            continue;
        }
        inspect_single_bib_source(src, part_name, &mut seen_guids, strict_mode, summary, rep);
    }
}

fn inspect_single_bib_source(
    src: &XmlElement,
    part_name: &str,
    seen_guids: &mut BTreeSet<String>,
    strict_mode: bool,
    summary: &mut BibliographyAuditSummary,
    rep: &mut ValidationReport,
) {
    let mut tag: Option<String> = None;
    let mut source_type: Option<String> = None;
    let mut guid: Option<String> = None;
    let mut title: Option<String> = None;
    let mut year: Option<i32> = None;
    let mut lcid: Option<u32> = None;
    let mut author_count = 0usize;
    let mut has_journal_name = false;
    let mut has_book_title = false;
    let mut has_url = false;

    for c in src.child_elements() {
        let val = c.text_concat().trim().to_string();
        match c.local_name() {
            "Tag" => {
                if !val.is_empty() {
                    tag = Some(val);
                }
            }
            "SourceType" => {
                if VALID_BIB_SOURCE_TYPES.binary_search(&val.as_str()).is_err() {
                    rep.push(
                        "BIB_INVALID_SOURCE_TYPE",
                        WordConformanceTier::Warning,
                        Some(part_name.to_string()),
                        format!("unknown ECMA-376 b:SourceType '{}'", val),
                    );
                }
                source_type = Some(val);
            }
            "Guid" => {
                if !val.is_empty() {
                    let up = val.to_ascii_uppercase();
                    if !seen_guids.insert(up) {
                        rep.push(
                            "BIB_DUPLICATE_GUID",
                            WordConformanceTier::Warning,
                            Some(part_name.to_string()),
                            format!("duplicate b:Guid '{}' across bibliography sources", val),
                        );
                    }
                    guid = Some(val);
                }
            }
            "Title" => {
                if !val.is_empty() {
                    title = Some(val);
                }
            }
            "JournalName" => has_journal_name = !val.is_empty(),
            "BookTitle" => has_book_title = !val.is_empty(),
            "URL" => has_url = !val.is_empty(),
            "Year" => {
                if !val.is_empty() {
                    match val.parse::<i32>() {
                        Ok(y) if (-3000..=9999).contains(&y) => year = Some(y),
                        _ => {
                            rep.push(
                                "BIB_INVALID_YEAR",
                                WordConformanceTier::Warning,
                                Some(part_name.to_string()),
                                format!("b:Year '{}' is not a plausible calendar year", val),
                            );
                        }
                    }
                }
            }
            "LCID" => {
                if !val.is_empty() {
                    match val.parse::<u32>() {
                        Ok(v) if v <= 0xFFFFF => lcid = Some(v),
                        _ => {
                            rep.push(
                                "BIB_INVALID_LCID",
                                WordConformanceTier::Warning,
                                Some(part_name.to_string()),
                                format!("invalid b:LCID '{}'", val),
                            );
                        }
                    }
                }
            }
            "Author" => {
                author_count += count_bib_contributors(c, part_name, rep);
            }
            "Pages" if !val.is_empty() && val.chars().any(|ch| ch.is_control()) => {
                rep.push(
                    "BIB_CONTROL_CHAR_IN_PAGES",
                    WordConformanceTier::Warning,
                    Some(part_name.to_string()),
                    "control character in b:Pages",
                );
            }
            _ => {}
        }
    }

    let resolved_tag = match tag {
        Some(t) => t,
        None => {
            rep.push(
                "BIB_SOURCE_MISSING_TAG",
                WordConformanceTier::ContentLoss,
                Some(part_name.to_string()),
                "<b:Source> missing required <b:Tag> identifier",
            );
            return;
        }
    };

    let resolved_stype = match source_type {
        Some(st) => st,
        None => {
            rep.push(
                "BIB_SOURCE_MISSING_TYPE",
                WordConformanceTier::Warning,
                Some(part_name.to_string()),
                format!("b:Source '{}' missing <b:SourceType>", resolved_tag),
            );
            "Misc".to_string()
        }
    };

    if strict_mode {
        if resolved_stype == "JournalArticle" && !has_journal_name {
            rep.push(
                "BIB_JOURNAL_MISSING_JOURNALNAME",
                WordConformanceTier::Warning,
                Some(part_name.to_string()),
                format!(
                    "JournalArticle source '{}' has no <b:JournalName>",
                    resolved_tag
                ),
            );
        }
        if resolved_stype == "BookSection" && !has_book_title {
            rep.push(
                "BIB_BOOKSECTION_MISSING_BOOKTITLE",
                WordConformanceTier::Warning,
                Some(part_name.to_string()),
                format!("BookSection source '{}' has no <b:BookTitle>", resolved_tag),
            );
        }
        if matches!(
            resolved_stype.as_str(),
            "InternetSite" | "DocumentFromInternetSite"
        ) && !has_url
        {
            rep.push(
                "BIB_WEB_SOURCE_MISSING_URL",
                WordConformanceTier::Warning,
                Some(part_name.to_string()),
                format!("web source '{}' has no <b:URL>", resolved_tag),
            );
        }
    }

    let rec = BibSourceRecord {
        tag: resolved_tag.clone(),
        source_type: resolved_stype,
        guid,
        title,
        year,
        author_count,
        lcid,
    };
    if summary
        .sources_by_tag
        .insert(resolved_tag.clone(), rec)
        .is_some()
    {
        summary.duplicate_tags.push(resolved_tag.clone());
        rep.push(
            "BIB_DUPLICATE_TAG",
            WordConformanceTier::Warning,
            Some(part_name.to_string()),
            format!("duplicate bibliography <b:Tag> '{}'", resolved_tag),
        );
    }
}

fn count_bib_contributors(
    author_root: &XmlElement,
    part_name: &str,
    rep: &mut ValidationReport,
) -> usize {
    let mut count = 0usize;
    let mut stack = vec![author_root];
    while let Some(el) = stack.pop() {
        if el.local_name() == "Person" {
            let has_last_or_first = el.child_elements().any(|c| {
                matches!(c.local_name(), "Last" | "First") && !c.text_concat().trim().is_empty()
            });
            if !has_last_or_first {
                rep.push(
                    "BIB_EMPTY_PERSON_NAME",
                    WordConformanceTier::Warning,
                    Some(part_name.to_string()),
                    "<b:Person> has neither <b:Last> nor <b:First>",
                );
            } else {
                count += 1;
            }
        } else if el.local_name() == "Corporate" && !el.text_concat().trim().is_empty() {
            count += 1;
        }
        for c in el.child_elements() {
            stack.push(c);
        }
    }
    count
}

fn verify_story_citation_fields(
    root: &XmlElement,
    part_name: &str,
    strict_mode: bool,
    summary: &mut BibliographyAuditSummary,
    rep: &mut ValidationReport,
) {
    let mut stack = vec![root];
    let mut in_instr = false;
    let mut acc = String::new();

    while let Some(el) = stack.pop() {
        match el.local_name() {
            "fldSimple" => {
                if let Some(instr) = el.attr("w:instr").or_else(|| el.attr_by_local("instr")) {
                    check_single_citation_instr(instr, part_name, strict_mode, summary, rep);
                }
            }
            "fldChar" => match el
                .attr("w:fldCharType")
                .or_else(|| el.attr_by_local("fldCharType"))
            {
                Some("begin") => {
                    acc.clear();
                    in_instr = true;
                }
                Some("separate") | Some("end") => {
                    if in_instr && !acc.trim().is_empty() {
                        check_single_citation_instr(&acc, part_name, strict_mode, summary, rep);
                    }
                    in_instr = false;
                    acc.clear();
                }
                _ => {}
            },
            "instrText" if in_instr => {
                acc.push_str(&el.text_concat());
            }
            _ => {}
        }

        let children: Vec<&XmlElement> = el.child_elements().collect();
        for c in children.into_iter().rev() {
            stack.push(c);
        }
    }
}

fn check_single_citation_instr(
    raw_instr: &str,
    part_name: &str,
    strict_mode: bool,
    summary: &mut BibliographyAuditSummary,
    rep: &mut ValidationReport,
) {
    let tokens = tokenize_field_tokens(raw_instr);
    let parsed = match parse_field_instruction(&tokens.join(" ")) {
        Some(p) => p,
        None => return,
    };

    if parsed.keyword == "BIBLIOGRAPHY" {
        summary.bibliography_fields_checked += 1;
        return;
    }
    if parsed.keyword != "CITATION" {
        return;
    }

    summary.citation_fields_checked += 1;
    let primary_tag = match parsed.positional_args.first() {
        Some(t) if !t.trim().is_empty() => t.trim(),
        _ => {
            rep.push(
                "CITATION_MISSING_SOURCE_TAG",
                WordConformanceTier::Warning,
                Some(part_name.to_string()),
                "CITATION field specifies no bibliography source tag",
            );
            return;
        }
    };

    let mut referenced_tags = vec![primary_tag.to_string()];
    for (sw, arg) in &parsed.switches {
        if sw == "\\m" {
            if let Some(extra_tag) = arg {
                if !extra_tag.trim().is_empty() {
                    referenced_tags.push(extra_tag.trim().to_string());
                }
            }
        } else if !matches!(
            sw.as_str(),
            "\\l" | "\\p" | "\\v" | "\\s" | "\\n" | "\\y" | "\\t" | "\\f" | "\\* MERGEFORMAT"
        ) && !sw.starts_with("\\*")
        {
            rep.push(
                "CITATION_UNKNOWN_SWITCH",
                WordConformanceTier::Warning,
                Some(part_name.to_string()),
                format!("unknown CITATION field switch '{}'", sw),
            );
        }
    }

    for tg in referenced_tags {
        if !summary.sources_by_tag.is_empty() && !summary.sources_by_tag.contains_key(&tg) {
            summary.unresolved_citation_tags.push(tg.clone());
            let tier = if strict_mode {
                WordConformanceTier::ContentLoss
            } else {
                WordConformanceTier::Warning
            };
            rep.push(
                "CITATION_TAG_NOT_IN_SOURCES",
                tier,
                Some(part_name.to_string()),
                format!(
                    "CITATION references tag '{}' absent from customXml b:Sources",
                    tg
                ),
            );
        }
    }
}
