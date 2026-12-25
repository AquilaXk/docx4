use crate::{ValidationReport, WordConformanceTier};
use docx4_xml::stream_pull::{XmlPullEvent, XmlPullReader};
use docx4_xml::XmlLimits;
use std::collections::BTreeSet;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StreamingStoryFsmReport {
    pub total_events: usize,
    pub max_stack_depth: usize,
    pub paragraphs_seen: usize,
    pub runs_seen: usize,
    pub tables_seen: usize,
    pub cells_seen: usize,
    pub drawings_seen: usize,
    pub peak_field_depth: usize,
    pub doc_pr_ids_tracked: usize,
}

#[derive(Debug, Clone)]
struct FrameCtx {
    qname: String,
    in_del: bool,
    in_fallback: bool,
    is_tc: bool,
    tc_has_block: bool,
}

pub fn validate_wml_story_pull_fsm(
    part_name: &str,
    xml_bytes: &[u8],
    xml_limits: &XmlLimits,
    rep: &mut ValidationReport,
) -> StreamingStoryFsmReport {
    let mut out = StreamingStoryFsmReport::default();

    if contains_doctype_header(xml_bytes) {
        rep.push(
            "XML_DTD_FORBIDDEN",
            WordConformanceTier::OpenRefusedFatal,
            Some(part_name.to_string()),
            "DOCTYPE / DTD declaration prohibited in OPC XML stream",
        );
        return out;
    }

    let mut reader = match XmlPullReader::from_bytes(xml_bytes, xml_limits.clone()) {
        Ok(r) => r,
        Err(e) => {
            rep.push(
                "XML_MALFORMED_REFERENCED",
                WordConformanceTier::OpenRefusedFatal,
                Some(part_name.to_string()),
                format!("streaming pull XML error: {:?}", e),
            );
            return out;
        }
    };
    let mut stack: Vec<FrameCtx> = Vec::with_capacity(64);
    let mut fld_depth = 0i32;
    let mut seen_docpr_ids = BTreeSet::new();
    let mut move_from_names = BTreeSet::new();
    let mut move_to_names = BTreeSet::new();

    loop {
        match reader.next_event() {
            Ok(XmlPullEvent::EndOfDocument) => break,
            Ok(ev @ XmlPullEvent::StartElement { .. })
            | Ok(ev @ XmlPullEvent::EmptyElement { .. }) => {
                let (qname, attrs, self_closing) = match ev {
                    XmlPullEvent::StartElement { qname, attrs, .. } => (qname, attrs, false),
                    XmlPullEvent::EmptyElement { qname, attrs, .. } => (qname, attrs, true),
                    _ => unreachable!(),
                };
                out.total_events += 1;
                let local = local_from_qname(&qname);
                let parent_in_del = stack.last().map(|f| f.in_del).unwrap_or(false);
                let parent_in_fb = stack.last().map(|f| f.in_fallback).unwrap_or(false);

                if let Some(parent) = stack.last_mut() {
                    if parent.is_tc
                        && matches!(local, "p" | "tbl" | "sdt" | "altChunk" | "customXml")
                    {
                        parent.tc_has_block = true;
                    }
                }

                let now_in_del = parent_in_del || qname == "w:del";
                let now_in_fb = parent_in_fb || qname == "mc:Fallback";

                match local {
                    "p" if qname.starts_with("w:") => out.paragraphs_seen += 1,
                    "r" if qname.starts_with("w:") => out.runs_seen += 1,
                    "tbl" if qname.starts_with("w:") => out.tables_seen += 1,
                    "tc" if qname.starts_with("w:") => out.cells_seen += 1,
                    "drawing" => out.drawings_seen += 1,
                    "fldChar" => {
                        if let Some(ft) = find_attr(&attrs, "w:fldCharType", "fldCharType") {
                            if ft == "begin" {
                                fld_depth += 1;
                                if fld_depth as usize > out.peak_field_depth {
                                    out.peak_field_depth = fld_depth as usize;
                                }
                            } else if ft == "end" {
                                fld_depth -= 1;
                                if fld_depth < 0 {
                                    rep.push(
                                        "FIELD_UNBALANCED_END",
                                        WordConformanceTier::EditRefusedCorrupt,
                                        Some(part_name.to_string()),
                                        "streaming FSM encountered w:fldChar end without begin",
                                    );
                                    fld_depth = 0;
                                }
                            }
                        }
                    }
                    "docPr" if qname == "wp:docPr" => {
                        if let Some(id_s) = find_attr(&attrs, "id", "id") {
                            if let Ok(id) = id_s.parse::<u32>() {
                                out.doc_pr_ids_tracked += 1;
                                if !now_in_fb && !seen_docpr_ids.insert(id) {
                                    rep.push(
                                        "DML_DUP_DOCPR_ID",
                                        WordConformanceTier::Warning,
                                        Some(part_name.to_string()),
                                        format!("duplicate wp:docPr id={}", id),
                                    );
                                }
                            }
                        }
                    }
                    "moveFromRangeStart" => {
                        if let Some(nm) = find_attr(&attrs, "w:name", "name") {
                            move_from_names.insert(nm.to_string());
                        }
                    }
                    "moveToRangeStart" => {
                        if let Some(nm) = find_attr(&attrs, "w:name", "name") {
                            move_to_names.insert(nm.to_string());
                        }
                    }
                    "delText" if !now_in_del => {
                        rep.push(
                            "REV_DELTEXT_OUTSIDE_DEL",
                            WordConformanceTier::Warning,
                            Some(part_name.to_string()),
                            "<w:delText> outside <w:del>",
                        );
                    }
                    "t" if now_in_del && qname == "w:t" => {
                        rep.push(
                            "REV_T_INSIDE_DEL",
                            WordConformanceTier::Warning,
                            Some(part_name.to_string()),
                            "<w:t> inside <w:del>",
                        );
                    }
                    "pt" | "arcTo" | "off" | "ext" | "extent" | "posOffset" => {
                        for (ak, av) in &attrs {
                            if matches!(ak.as_str(), "x" | "y" | "cx" | "cy" | "wR" | "hR")
                                && av.contains('.')
                                && av.parse::<f64>().is_ok()
                            {
                                let tier = if now_in_fb {
                                    WordConformanceTier::Warning
                                } else {
                                    WordConformanceTier::EditRefusedCorrupt
                                };
                                rep.push(
                                    "DML_FRACTIONAL_COORD",
                                    tier,
                                    Some(part_name.to_string()),
                                    format!("fractional coordinate {}='{}'", ak, av),
                                );
                            }
                        }
                    }
                    _ => {}
                }

                if self_closing {
                    if local == "tc" && qname == "w:tc" {
                        rep.push(
                            "TABLE_TC_NO_PARAGRAPH",
                            WordConformanceTier::Warning,
                            Some(part_name.to_string()),
                            "self-closing <w:tc/> contains no <w:p>",
                        );
                    }
                } else {
                    let is_tc = local == "tc";
                    stack.push(FrameCtx {
                        qname,
                        in_del: now_in_del,
                        in_fallback: now_in_fb,
                        is_tc,
                        tc_has_block: false,
                    });
                    if stack.len() > out.max_stack_depth {
                        out.max_stack_depth = stack.len();
                    }
                }
            }
            Ok(XmlPullEvent::EndElement { qname, .. }) => {
                out.total_events += 1;
                if let Some(frame) = stack.pop() {
                    if frame.is_tc && frame.qname == "w:tc" && !frame.tc_has_block {
                        rep.push(
                            "TABLE_TC_NO_PARAGRAPH",
                            WordConformanceTier::Warning,
                            Some(part_name.to_string()),
                            format!("<{}> closed without block content", qname),
                        );
                    }
                }
            }
            Ok(_) => {
                out.total_events += 1;
            }
            Err(e) => {
                rep.push(
                    "XML_MALFORMED_REFERENCED",
                    WordConformanceTier::OpenRefusedFatal,
                    Some(part_name.to_string()),
                    format!("streaming pull XML error: {:?}", e),
                );
                return out;
            }
        }
    }

    if fld_depth != 0 {
        rep.push(
            "FIELD_UNBALANCED_BEGIN",
            WordConformanceTier::EditRefusedCorrupt,
            Some(part_name.to_string()),
            format!("{} unclosed w:fldChar begin marker(s)", fld_depth),
        );
    }
    if move_from_names != move_to_names {
        rep.push(
            "REV_MOVE_UNPAIRED",
            WordConformanceTier::ContentLoss,
            Some(part_name.to_string()),
            "unpaired moveFrom / moveTo range names",
        );
    }

    out
}

fn contains_doctype_header(bytes: &[u8]) -> bool {
    let prefix = &bytes[..bytes.len().min(4096)];
    prefix
        .windows(9)
        .any(|w| w.eq_ignore_ascii_case(b"<!DOCTYPE") || w.eq_ignore_ascii_case(b"<!ENTITY "))
}

fn local_from_qname(q: &str) -> &str {
    match q.split_once(':') {
        Some((_, loc)) => loc,
        None => q,
    }
}

fn find_attr<'a>(attrs: &'a [(String, String)], qkey: &str, lkey: &str) -> Option<&'a str> {
    for (k, v) in attrs {
        if k == qkey || k == lkey {
            return Some(v.as_str());
        }
    }
    None
}
