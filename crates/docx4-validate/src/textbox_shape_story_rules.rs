use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::OpcPackage;
use docx4_xml::{XmlElement, XmlLimits};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TextboxShapeStoryAudit {
    pub wps_shapes_checked: usize,
    pub wpg_groups_checked: usize,
    pub standalone_textboxes: usize,
    pub linked_textbox_chains: usize,
    pub txbx_content_stories: usize,
}

pub fn validate_textbox_and_shape_stories(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    strict_mode: bool,
    rep: &mut ValidationReport,
) -> TextboxShapeStoryAudit {
    let mut audit = TextboxShapeStoryAudit::default();

    for (part_name, payload) in &pkg.entries {
        if !part_name.starts_with("word/") || !part_name.ends_with(".xml") {
            continue;
        }
        let doc = match docx4_xml::parse_xml_bytes(payload.bytes(), xml_limits) {
            Ok(d) => d,
            Err(_) => continue,
        };
        audit_part_shape_stories(&doc.root, part_name, strict_mode, &mut audit, rep);
    }

    audit
}

fn audit_part_shape_stories(
    root: &XmlElement,
    part_name: &str,
    strict_mode: bool,
    audit: &mut TextboxShapeStoryAudit,
    rep: &mut ValidationReport,
) {
    let mut head_txbx_ids: BTreeSet<u32> = BTreeSet::new();
    let mut linked_seqs_by_id: BTreeMap<u32, Vec<u32>> = BTreeMap::new();

    let mut stack: Vec<(&XmlElement, bool)> = vec![(root, false)];
    while let Some((el, in_fallback)) = stack.pop() {
        let now_fb = in_fallback || el.qname == "mc:Fallback";
        let prefix = el.prefix();
        let loc = el.local_name();

        match (prefix, loc) {
            ("wps", "wsp") => {
                audit.wps_shapes_checked += 1;
                inspect_wps_shape(
                    el,
                    part_name,
                    now_fb,
                    &mut head_txbx_ids,
                    &mut linked_seqs_by_id,
                    audit,
                    rep,
                );
            }
            ("wpg", "wgp") => {
                audit.wpg_groups_checked += 1;
                inspect_wpg_group(el, part_name, rep);
            }
            (_, "txbxContent") => {
                audit.txbx_content_stories += 1;
                inspect_txbx_content_story(el, part_name, strict_mode, rep);
            }
            _ => {}
        }

        for c in el.child_elements() {
            stack.push((c, now_fb));
        }
    }

    audit.linked_textbox_chains += linked_seqs_by_id.len();
    for (chain_id, mut seqs) in linked_seqs_by_id {
        if !head_txbx_ids.contains(&chain_id) {
            rep.push(
                "TXBX_LINKED_MISSING_HEAD",
                WordConformanceTier::ContentLoss,
                Some(part_name.to_string()),
                format!(
                    "wps:linkedTxbx id={} has no head <wps:txbx id='{}'>",
                    chain_id, chain_id
                ),
            );
        }
        seqs.sort_unstable();
        for (i, &sq) in seqs.iter().enumerate() {
            let expected = (i + 1) as u32;
            if sq != expected {
                rep.push(
                    "TXBX_LINKED_NON_CONTIGUOUS_SEQ",
                    WordConformanceTier::ContentLoss,
                    Some(part_name.to_string()),
                    format!(
                        "linked textbox chain id={} has non-contiguous seq={} (expected {})",
                        chain_id, sq, expected
                    ),
                );
                break;
            }
        }
    }
}

fn inspect_wps_shape(
    wsp: &XmlElement,
    part_name: &str,
    in_fallback: bool,
    head_ids: &mut BTreeSet<u32>,
    linked_map: &mut BTreeMap<u32, Vec<u32>>,
    audit: &mut TextboxShapeStoryAudit,
    rep: &mut ValidationReport,
) {
    let mut txbx_count = 0usize;
    let mut linked_count = 0usize;

    for c in wsp.child_elements() {
        match c.local_name() {
            "txbx" => {
                txbx_count += 1;
                audit.standalone_textboxes += 1;
                if let Some(id_raw) = c.attr("id") {
                    match id_raw.parse::<u32>() {
                        Ok(id) => {
                            if !in_fallback && !head_ids.insert(id) {
                                rep.push(
                                    "TXBX_DUPLICATE_HEAD_ID",
                                    WordConformanceTier::EditRefusedCorrupt,
                                    Some(part_name.to_string()),
                                    format!("duplicate wps:txbx id={}", id),
                                );
                            }
                        }
                        Err(_) => {
                            rep.push(
                                "TXBX_NON_UINT_ID",
                                WordConformanceTier::EditRefusedCorrupt,
                                Some(part_name.to_string()),
                                format!("non-integer wps:txbx id='{}'", id_raw),
                            );
                        }
                    }
                }
            }
            "linkedTxbx" => {
                linked_count += 1;
                let id_opt = c.attr("id").and_then(|s| s.parse::<u32>().ok());
                let seq_opt = c.attr("seq").and_then(|s| s.parse::<u32>().ok());
                match (id_opt, seq_opt) {
                    (Some(id), Some(seq)) => {
                        if !in_fallback {
                            linked_map.entry(id).or_default().push(seq);
                        }
                    }
                    _ => {
                        rep.push(
                            "TXBX_LINKED_MISSING_ID_OR_SEQ",
                            WordConformanceTier::EditRefusedCorrupt,
                            Some(part_name.to_string()),
                            "<wps:linkedTxbx> requires unsigned integer id and seq attributes",
                        );
                    }
                }
            }
            "bodyPr" => {
                inspect_wps_body_pr(c, part_name, rep);
            }
            _ => {}
        }
    }

    if txbx_count > 0 && linked_count > 0 {
        rep.push(
            "TXBX_CONFLICTING_HEAD_AND_LINKED",
            WordConformanceTier::EditRefusedCorrupt,
            Some(part_name.to_string()),
            "<wps:wsp> cannot contain both <wps:txbx> and <wps:linkedTxbx>",
        );
    }
}

fn inspect_wps_body_pr(body_pr: &XmlElement, part_name: &str, rep: &mut ValidationReport) {
    for inset in ["lIns", "tIns", "rIns", "bIns"] {
        if let Some(raw) = body_pr.attr(inset) {
            if let Ok(v) = raw.parse::<i64>() {
                if v < 0 {
                    rep.push(
                        "TXBX_NEGATIVE_BODYPR_INSET",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some(part_name.to_string()),
                        format!("wps:bodyPr {}={} cannot be negative", inset, v),
                    );
                }
            }
        }
    }
    if let Some(anc) = body_pr.attr("anchor") {
        if !matches!(anc, "t" | "ctr" | "b" | "just" | "dist") {
            rep.push(
                "TXBX_INVALID_BODYPR_ANCHOR",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                format!("invalid wps:bodyPr anchor='{}'", anc),
            );
        }
    }
}

fn inspect_wpg_group(wgp: &XmlElement, part_name: &str, rep: &mut ValidationReport) {
    if let Some(grp_sp_pr) = wgp.child_elements().find(|c| c.local_name() == "grpSpPr") {
        if let Some(xfrm) = grp_sp_pr
            .child_elements()
            .find(|c| c.local_name() == "xfrm")
        {
            if let Some(ch_ext) = xfrm.child_elements().find(|c| c.local_name() == "chExt") {
                for axis in ["cx", "cy"] {
                    if let Some(v) = ch_ext.attr(axis).and_then(|s| s.parse::<i64>().ok()) {
                        if v < 0 {
                            rep.push(
                                "WPG_NEGATIVE_CHILD_EXTENT",
                                WordConformanceTier::EditRefusedCorrupt,
                                Some(part_name.to_string()),
                                format!("wpg:grpSpPr a:chExt {}={} cannot be negative", axis, v),
                            );
                        }
                    }
                }
            }
        }
    }
}

fn inspect_txbx_content_story(
    txbx: &XmlElement,
    part_name: &str,
    strict_mode: bool,
    rep: &mut ValidationReport,
) {
    let has_block = txbx.child_elements().any(|c| {
        matches!(
            c.local_name(),
            "p" | "tbl" | "sdt" | "customXml" | "altChunk"
        )
    });
    if !has_block && strict_mode {
        rep.push(
            "TXBX_EMPTY_CONTENT_STORY",
            WordConformanceTier::Warning,
            Some(part_name.to_string()),
            "<w:txbxContent> contains no block paragraph or table",
        );
    }

    let mut stack = vec![txbx];
    while let Some(el) = stack.pop() {
        match el.local_name() {
            "sectPr" => {
                rep.push(
                    "TXBX_FORBIDDEN_SECTPR",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    "<w:txbxContent> cannot contain <w:sectPr>",
                );
            }
            "footnoteReference" | "endnoteReference" => {
                rep.push(
                    "TXBX_FORBIDDEN_NOTE_REF",
                    WordConformanceTier::ContentLoss,
                    Some(part_name.to_string()),
                    "<w:txbxContent> cannot contain footnote or endnote references",
                );
            }
            _ => {}
        }
        for c in el.child_elements() {
            stack.push(c);
        }
    }
}
