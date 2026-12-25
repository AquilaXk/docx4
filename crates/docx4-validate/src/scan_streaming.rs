use std::collections::{BTreeMap, BTreeSet};

use docx4_opc::{
    zip64_preflight::{extract_verified_entry_bytes, preflight_zip_archive},
    PackageLimits,
};
use docx4_xml::{
    mc_preprocessor::McCapabilityProfile,
    stream_pull::{XmlPullEvent, XmlPullReader},
    XmlLimits,
};

use crate::{ValidationReport, WordConformanceTier};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StreamingScanMetrics {
    pub scanned_parts: usize,
    pub scanned_xml_events: usize,
    pub max_xml_depth: usize,
    pub paragraph_count: usize,
    pub run_count: usize,
    pub table_count: usize,
    pub drawing_count: usize,
    pub math_zone_count: usize,
}

#[derive(Debug, Clone)]
struct ElementContextFrame {
    qname: String,
    local: String,
    has_child_p_or_block: bool,
    in_inactive_mc_fallback: bool,
    in_del_container: bool,
}

pub fn validate_docx_package_streaming(
    zip_bytes: &[u8],
    strict_mode: bool,
) -> (ValidationReport, StreamingScanMetrics) {
    let mut rep = ValidationReport {
        worst_tier: WordConformanceTier::Clean,
        findings: Vec::new(),
    };
    let mut metrics = StreamingScanMetrics::default();

    let mut lim = PackageLimits::word_reader_compatible();
    lim.max_entries = 32_768;
    let preflight = match preflight_zip_archive(zip_bytes, &lim) {
        Ok(p) => p,
        Err(err) => {
            rep.push(
                "STREAM_ZIP_PREFLIGHT_FATAL",
                WordConformanceTier::OpenRefusedFatal,
                None,
                format!("streaming preflight failed: {}", err),
            );
            return (rep, metrics);
        }
    };

    let mut lower_seen: BTreeMap<String, String> = BTreeMap::new();
    let mut has_content_types = false;
    let mut has_root_rels = false;

    for desc in &preflight.entries {
        let low = desc.normalized_name.to_ascii_lowercase();
        if let Some(prev) = lower_seen.insert(low, desc.normalized_name.clone()) {
            rep.push(
                "STREAM_ZIP_CASE_COLLISION",
                WordConformanceTier::OpenRefusedFatal,
                Some(desc.normalized_name.clone()),
                format!("case-insensitive entry collision with {}", prev),
            );
        }
        if desc
            .normalized_name
            .eq_ignore_ascii_case("[Content_Types].xml")
        {
            has_content_types = true;
        }
        if desc.normalized_name == "_rels/.rels" {
            has_root_rels = true;
        }
    }

    if !has_content_types {
        rep.push(
            "STREAM_CT_MISSING",
            WordConformanceTier::OpenRefusedFatal,
            Some(String::from("[Content_Types].xml")),
            "missing [Content_Types].xml in archive",
        );
    }
    if !has_root_rels {
        rep.push(
            "STREAM_ROOT_RELS_MISSING",
            WordConformanceTier::OpenRefusedFatal,
            Some(String::from("_rels/.rels")),
            "missing _rels/.rels package relationships",
        );
    }

    let xml_limits = XmlLimits::default();
    let mc_prof = McCapabilityProfile::word_2024_desktop();

    for desc in &preflight.entries {
        let is_xml =
            desc.normalized_name.ends_with(".xml") || desc.normalized_name.ends_with(".rels");
        if !is_xml {
            continue;
        }
        metrics.scanned_parts += 1;
        let part_bytes =
            match extract_verified_entry_bytes(zip_bytes, desc, lim.max_part_uncompressed_bytes) {
                Ok(b) => b,
                Err(e) => {
                    rep.push(
                        "STREAM_PART_EXTRACT_ERROR",
                        WordConformanceTier::OpenRefusedFatal,
                        Some(desc.normalized_name.clone()),
                        format!("part extraction failed: {}", e),
                    );
                    continue;
                }
            };

        scan_single_xml_part_streaming(
            &desc.normalized_name,
            &part_bytes,
            &xml_limits,
            &mc_prof,
            strict_mode,
            &mut rep,
            &mut metrics,
        );
    }

    (rep, metrics)
}

pub fn scan_single_xml_part_streaming(
    part_name: &str,
    xml_bytes: &[u8],
    xml_limits: &XmlLimits,
    mc_prof: &McCapabilityProfile,
    strict_mode: bool,
    rep: &mut ValidationReport,
    metrics: &mut StreamingScanMetrics,
) {
    let mut reader = match XmlPullReader::from_bytes(xml_bytes, xml_limits.clone()) {
        Ok(r) => r,
        Err(e) => {
            rep.push(
                "STREAM_XML_UTF8_FATAL",
                WordConformanceTier::OpenRefusedFatal,
                Some(part_name.to_string()),
                format!("invalid UTF-8 in XML part: {:?}", e),
            );
            return;
        }
    };

    let mut frames: Vec<ElementContextFrame> = Vec::with_capacity(32);
    let mut alt_choice_matched_stack: Vec<bool> = Vec::new();
    let mut fld_char_depth = 0i32;
    let mut doc_pr_ids: BTreeSet<String> = BTreeSet::new();
    let mut rel_ids: BTreeSet<String> = BTreeSet::new();
    let mut bookmark_starts: BTreeSet<String> = BTreeSet::new();
    let mut bookmark_ends: BTreeSet<String> = BTreeSet::new();

    loop {
        let ev = match reader.next_event() {
            Ok(event) => event,
            Err(err) => {
                let tier = if is_core_referenced_story(part_name) || strict_mode {
                    WordConformanceTier::OpenRefusedFatal
                } else {
                    WordConformanceTier::Warning
                };
                rep.push(
                    "STREAM_XML_SYNTAX_ERROR",
                    tier,
                    Some(part_name.to_string()),
                    format!(
                        "streaming XML error at {:?}: {:?}",
                        reader.cursor_position(),
                        err
                    ),
                );
                return;
            }
        };

        metrics.scanned_xml_events += 1;
        match ev {
            XmlPullEvent::StartElement {
                qname,
                attrs,
                depth,
                ..
            } => {
                if depth + 1 > metrics.max_xml_depth {
                    metrics.max_xml_depth = depth + 1;
                }
                check_undeclared_prefixes(part_name, &qname, &attrs, reader.namespaces(), rep);

                let local = local_of(&qname).to_string();
                let parent_inactive = frames
                    .last()
                    .map(|f| f.in_inactive_mc_fallback)
                    .unwrap_or(false);
                let parent_in_del = frames.last().map(|f| f.in_del_container).unwrap_or(false);

                let mut this_inactive = parent_inactive;
                if qname == "mc:AlternateContent" || local == "AlternateContent" {
                    alt_choice_matched_stack.push(false);
                } else if qname == "mc:Choice" || local == "Choice" {
                    let req = find_attr_local(&attrs, "Requires").unwrap_or("");
                    let scope_map: BTreeMap<String, String> =
                        reader.namespaces().active_bindings().into_iter().collect();
                    let ok = !req.is_empty()
                        && req
                            .split_whitespace()
                            .all(|p| mc_prof.understands_prefix(p, &scope_map));
                    if let Some(matched) = alt_choice_matched_stack.last_mut() {
                        if !*matched && ok {
                            *matched = true;
                        } else {
                            this_inactive = true;
                        }
                    }
                } else if (qname == "mc:Fallback" || local == "Fallback")
                    && alt_choice_matched_stack.last() == Some(&true)
                {
                    this_inactive = true;
                }

                notify_parent_of_block(&mut frames, &local);
                inspect_element_attributes(
                    part_name,
                    &qname,
                    &local,
                    &attrs,
                    this_inactive,
                    parent_in_del,
                    &mut fld_char_depth,
                    &mut doc_pr_ids,
                    &mut rel_ids,
                    &mut bookmark_starts,
                    &mut bookmark_ends,
                    metrics,
                    rep,
                );

                let in_del = parent_in_del || local == "del";
                frames.push(ElementContextFrame {
                    qname,
                    local,
                    has_child_p_or_block: false,
                    in_inactive_mc_fallback: this_inactive,
                    in_del_container: in_del,
                });
            }
            XmlPullEvent::EmptyElement {
                qname,
                attrs,
                depth,
                ..
            } => {
                if depth + 1 > metrics.max_xml_depth {
                    metrics.max_xml_depth = depth + 1;
                }
                check_undeclared_prefixes(part_name, &qname, &attrs, reader.namespaces(), rep);
                let local = local_of(&qname);
                let parent_inactive = frames
                    .last()
                    .map(|f| f.in_inactive_mc_fallback)
                    .unwrap_or(false);
                let parent_in_del = frames.last().map(|f| f.in_del_container).unwrap_or(false);

                notify_parent_of_block(&mut frames, local);
                inspect_element_attributes(
                    part_name,
                    &qname,
                    local,
                    &attrs,
                    parent_inactive,
                    parent_in_del,
                    &mut fld_char_depth,
                    &mut doc_pr_ids,
                    &mut rel_ids,
                    &mut bookmark_starts,
                    &mut bookmark_ends,
                    metrics,
                    rep,
                );
                if local == "tc" {
                    rep.push(
                        "STREAM_TC_EMPTY_NO_PARA",
                        WordConformanceTier::Warning,
                        Some(part_name.to_string()),
                        "self-closing <w:tc/> lacks required <w:p> block child",
                    );
                }
            }
            XmlPullEvent::EndElement { qname, .. } => {
                if let Some(popped) = frames.pop() {
                    if popped.local == "tc" && !popped.has_child_p_or_block {
                        rep.push(
                            "STREAM_TC_MISSING_PARA",
                            WordConformanceTier::Warning,
                            Some(part_name.to_string()),
                            "<w:tc> closed without containing a <w:p>, <w:sdt>, or altChunk child",
                        );
                    }
                    if popped.qname == "mc:AlternateContent" || popped.local == "AlternateContent" {
                        alt_choice_matched_stack.pop();
                    }
                }
                let _ = qname;
            }
            XmlPullEvent::EndOfDocument => break,
            _ => {}
        }
    }

    if fld_char_depth != 0 {
        rep.push(
            "STREAM_UNBALANCED_FLDCHAR",
            WordConformanceTier::EditRefusedCorrupt,
            Some(part_name.to_string()),
            format!(
                "unbalanced w:fldChar begin/end stack (residual={})",
                fld_char_depth
            ),
        );
    }

    for bm_id in &bookmark_starts {
        if !bookmark_ends.contains(bm_id) {
            rep.push(
                "STREAM_UNCLOSED_BOOKMARK",
                WordConformanceTier::Warning,
                Some(part_name.to_string()),
                format!("w:bookmarkStart id={} has no matching w:bookmarkEnd", bm_id),
            );
        }
    }
}

fn notify_parent_of_block(frames: &mut [ElementContextFrame], child_local: &str) {
    if matches!(
        child_local,
        "p" | "sdt" | "altChunk" | "ins" | "del" | "moveFrom" | "moveTo" | "customXml"
    ) {
        if let Some(parent) = frames.last_mut() {
            parent.has_child_p_or_block = true;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn inspect_element_attributes(
    part_name: &str,
    qname: &str,
    local: &str,
    attrs: &[(String, String)],
    in_inactive_fallback: bool,
    in_del_container: bool,
    fld_char_depth: &mut i32,
    doc_pr_ids: &mut BTreeSet<String>,
    rel_ids: &mut BTreeSet<String>,
    bookmark_starts: &mut BTreeSet<String>,
    bookmark_ends: &mut BTreeSet<String>,
    metrics: &mut StreamingScanMetrics,
    rep: &mut ValidationReport,
) {
    match local {
        "p" if qname.starts_with("w:") || qname == "p" => metrics.paragraph_count += 1,
        "r" if qname.starts_with("w:") || qname == "r" => metrics.run_count += 1,
        "tbl" => metrics.table_count += 1,
        "drawing" => metrics.drawing_count += 1,
        "oMath" => metrics.math_zone_count += 1,
        "delText" if !in_del_container => {
            rep.push(
                "STREAM_DELTEXT_OUTSIDE_DEL",
                WordConformanceTier::Warning,
                Some(part_name.to_string()),
                "<w:delText> encountered outside <w:del> ancestor",
            );
        }
        "Relationship" if part_name.ends_with(".rels") => {
            if let Some(id) = find_attr_local(attrs, "Id") {
                if !rel_ids.insert(id.to_string()) {
                    rep.push(
                        "STREAM_REL_DUP_ID",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some(part_name.to_string()),
                        format!("duplicate Relationship Id '{}'", id),
                    );
                }
            }
        }
        "fldChar" => {
            if let Some(ft) = find_attr_local(attrs, "fldCharType") {
                match ft {
                    "begin" => *fld_char_depth += 1,
                    "end" => {
                        *fld_char_depth -= 1;
                        if *fld_char_depth < 0 {
                            rep.push(
                                "STREAM_FLDCHAR_UNDERFLOW",
                                WordConformanceTier::EditRefusedCorrupt,
                                Some(part_name.to_string()),
                                "w:fldChar end encountered before matching begin",
                            );
                            *fld_char_depth = 0;
                        }
                    }
                    _ => {}
                }
            }
        }
        "docPr" => {
            if let Some(id) = find_attr_local(attrs, "id") {
                if !in_inactive_fallback && !doc_pr_ids.insert(id.to_string()) {
                    rep.push(
                        "STREAM_DOCPR_DUP_ID",
                        WordConformanceTier::Warning,
                        Some(part_name.to_string()),
                        format!("duplicate wp:docPr id='{}'", id),
                    );
                }
            }
        }
        "bookmarkStart" => {
            if let Some(id) = find_attr_local(attrs, "id") {
                if !bookmark_starts.insert(id.to_string()) {
                    rep.push(
                        "STREAM_BOOKMARK_DUP_ID",
                        WordConformanceTier::Warning,
                        Some(part_name.to_string()),
                        format!("duplicate w:bookmarkStart id='{}'", id),
                    );
                }
            }
        }
        "bookmarkEnd" => {
            if let Some(id) = find_attr_local(attrs, "id") {
                bookmark_ends.insert(id.to_string());
            }
        }
        "extent" | "off" | "ext" | "chOff" | "chExt" => {
            for attr_key in ["cx", "cy", "x", "y"] {
                if let Some(val) = find_attr_local(attrs, attr_key) {
                    if val.contains('.') && val.trim().parse::<i64>().is_err() {
                        let tier = if in_inactive_fallback {
                            WordConformanceTier::Warning
                        } else {
                            WordConformanceTier::EditRefusedCorrupt
                        };
                        rep.push(
                            "STREAM_DML_FRACTIONAL_COORD",
                            tier,
                            Some(part_name.to_string()),
                            format!(
                                "fractional DrawingML coordinate {}='{}' on <{}>",
                                attr_key, val, qname
                            ),
                        );
                    }
                }
            }
        }
        _ => {}
    }
}

fn check_undeclared_prefixes(
    part_name: &str,
    qname: &str,
    attrs: &[(String, String)],
    ns: &docx4_xml::stream_pull::ScopedNamespaceStack,
    rep: &mut ValidationReport,
) {
    if let Some((pfx, _)) = qname.split_once(':') {
        if ns.resolve_prefix(pfx).is_none() {
            rep.push(
                "STREAM_XML_UNDECLARED_PREFIX",
                WordConformanceTier::OpenRefusedFatal,
                Some(part_name.to_string()),
                format!(
                    "undeclared namespace prefix '{}' on element <{}>",
                    pfx, qname
                ),
            );
        }
    }
    for (ak, _) in attrs {
        if ak == "xmlns" || ak.starts_with("xmlns:") {
            continue;
        }
        if let Some((apfx, _)) = ak.split_once(':') {
            if ns.resolve_prefix(apfx).is_none() {
                rep.push(
                    "STREAM_XML_UNDECLARED_ATTR_PREFIX",
                    WordConformanceTier::OpenRefusedFatal,
                    Some(part_name.to_string()),
                    format!("undeclared namespace prefix '{}' on attribute {}", apfx, ak),
                );
            }
        }
    }
}

fn local_of(qname: &str) -> &str {
    match qname.split_once(':') {
        Some((_, l)) => l,
        None => qname,
    }
}

fn find_attr_local<'a>(attrs: &'a [(String, String)], want_local: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|(k, _)| local_of(k) == want_local)
        .map(|(_, v)| v.as_str())
}

fn is_core_referenced_story(part_name: &str) -> bool {
    matches!(
        part_name,
        "[Content_Types].xml"
            | "_rels/.rels"
            | "word/document.xml"
            | "word/_rels/document.xml.rels"
            | "word/styles.xml"
            | "word/numbering.xml"
            | "word/settings.xml"
    ) || part_name.starts_with("word/header")
        || part_name.starts_with("word/footer")
}
