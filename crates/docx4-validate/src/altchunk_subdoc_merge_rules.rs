use crate::part_graph::{base_dir_for_part, rels_path_for_part};
use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::{OpcPackage, RelStore};
use docx4_xml::{XmlElement, XmlLimits};

const ADMITTED_ALTCHUNK_MIMES: &[&str] = &[
    "application/rtf",
    "application/vnd.ms-word.document.macroEnabled.main+xml",
    "application/vnd.ms-word.template.macroEnabledTemplate.main+xml",
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml",
    "application/vnd.openxmlformats-officedocument.wordprocessingml.template.main+xml",
    "application/xhtml+xml",
    "application/xml",
    "message/rfc822",
    "text/html",
    "text/plain",
    "text/rtf",
    "text/xml",
];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AltChunkSubDocAudit {
    pub alt_chunks_checked: usize,
    pub sub_docs_checked: usize,
    pub admitted_alt_chunk_parts: Vec<String>,
}

pub fn validate_altchunks_and_subdocuments(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    strict_conformance: bool,
    rep: &mut ValidationReport,
) -> AltChunkSubDocAudit {
    let mut audit = AltChunkSubDocAudit::default();

    for (part_name, payload) in &pkg.entries {
        if !part_name.starts_with("word/") || !part_name.ends_with(".xml") {
            continue;
        }
        let doc = match docx4_xml::parse_xml_bytes(payload.bytes(), xml_limits) {
            Ok(d) => d,
            Err(_) => continue,
        };
        let rels_name = rels_path_for_part(part_name);
        let part_rels = pkg.rels.get(&rels_name);
        let base_dir = base_dir_for_part(part_name);

        walk_altchunks_and_subdocs(
            &doc.root,
            part_name,
            pkg,
            part_rels,
            &base_dir,
            strict_conformance,
            &mut audit,
            rep,
        );
    }

    audit
}

#[allow(clippy::too_many_arguments)]
fn walk_altchunks_and_subdocs(
    root: &XmlElement,
    part_name: &str,
    pkg: &OpcPackage,
    part_rels: Option<&RelStore>,
    base_dir: &str,
    strict_conformance: bool,
    audit: &mut AltChunkSubDocAudit,
    rep: &mut ValidationReport,
) {
    let mut stack: Vec<(&XmlElement, &str)> = vec![(root, "")];

    while let Some((el, parent_loc)) = stack.pop() {
        let loc = el.local_name();
        match loc {
            "altChunk" => {
                audit.alt_chunks_checked += 1;
                if matches!(parent_loc, "r" | "pPr" | "rPr" | "tr") {
                    rep.push(
                        "ALTCHUNK_ILLEGAL_PARENT",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some(part_name.to_string()),
                        format!(
                            "<w:altChunk> cannot appear directly inside <w:{}>",
                            parent_loc
                        ),
                    );
                }
                if part_name.contains("/header")
                    || part_name.contains("/footer")
                    || part_name.ends_with("footnotes.xml")
                    || part_name.ends_with("endnotes.xml")
                    || part_name.ends_with("comments.xml")
                {
                    rep.push(
                        "ALTCHUNK_FORBIDDEN_IN_SUBSTORY",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some(part_name.to_string()),
                        "<w:altChunk> is forbidden inside header, footer, note, or comment stories",
                    );
                }
                inspect_alt_chunk_target(el, part_name, pkg, part_rels, base_dir, audit, rep);
            }
            "subDoc" => {
                audit.sub_docs_checked += 1;
                if strict_conformance {
                    let _ = strict_conformance;
                }
                inspect_sub_doc_target(el, part_name, part_rels, rep);
            }
            _ => {}
        }

        for c in el.child_elements() {
            stack.push((c, loc));
        }
    }
}

fn inspect_alt_chunk_target(
    el: &XmlElement,
    part_name: &str,
    pkg: &OpcPackage,
    part_rels: Option<&RelStore>,
    base_dir: &str,
    audit: &mut AltChunkSubDocAudit,
    rep: &mut ValidationReport,
) {
    let rid = match el.attr("r:id").or_else(|| el.attr_by_local("id")) {
        Some(r) if !r.is_empty() => r,
        _ => {
            rep.push(
                "ALTCHUNK_MISSING_RID",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                "<w:altChunk> missing required r:id attribute",
            );
            return;
        }
    };

    let rels = match part_rels {
        Some(r) => r,
        None => {
            rep.push(
                "ALTCHUNK_MISSING_PART_RELS",
                WordConformanceTier::ContentLoss,
                Some(part_name.to_string()),
                format!("<w:altChunk> references '{}' without part .rels", rid),
            );
            return;
        }
    };

    let rel = match rels.by_id.get(&docx4_opc::RelId(rid.to_string())) {
        Some(r) => r,
        None => {
            rep.push(
                "ALTCHUNK_UNKNOWN_RID",
                WordConformanceTier::ContentLoss,
                Some(part_name.to_string()),
                format!("<w:altChunk> references undefined relationship '{}'", rid),
            );
            return;
        }
    };

    if !rel.rel_type.ends_with("/aFChunk") {
        rep.push(
            "ALTCHUNK_WRONG_REL_TYPE",
            WordConformanceTier::EditRefusedCorrupt,
            Some(part_name.to_string()),
            format!(
                "<w:altChunk> relationship '{}' must have */aFChunk type, got '{}'",
                rid, rel.rel_type
            ),
        );
    }

    if rel.is_external {
        rep.push(
            "ALTCHUNK_EXTERNAL_TARGET_FORBIDDEN",
            WordConformanceTier::EditRefusedCorrupt,
            Some(part_name.to_string()),
            "<w:altChunk> relationship must have TargetMode=Internal",
        );
        return;
    }

    if let Some(tp) = rels.resolve_target_for_id(base_dir, rid) {
        if !pkg.entries.contains_key(&tp) {
            rep.push(
                "ALTCHUNK_DANGLING_PART",
                WordConformanceTier::ContentLoss,
                Some(part_name.to_string()),
                format!("<w:altChunk> targets missing internal part '{}'", tp),
            );
            return;
        }
        audit.admitted_alt_chunk_parts.push(tp.clone());
        let mime = pkg
            .content_types
            .as_ref()
            .and_then(|ct| ct.mime_for_part(&tp))
            .unwrap_or("");
        if !ADMITTED_ALTCHUNK_MIMES
            .iter()
            .any(|m| m.eq_ignore_ascii_case(mime))
        {
            rep.push(
                "ALTCHUNK_UNSUPPORTED_CONTENT_TYPE",
                WordConformanceTier::EditRefusedCorrupt,
                Some(tp),
                format!(
                    "altChunk ContentType '{}' is not admitted by ECMA-376",
                    mime
                ),
            );
        }
    }
}

fn inspect_sub_doc_target(
    el: &XmlElement,
    part_name: &str,
    part_rels: Option<&RelStore>,
    rep: &mut ValidationReport,
) {
    let rid = match el.attr("r:id").or_else(|| el.attr_by_local("id")) {
        Some(r) if !r.is_empty() => r,
        _ => {
            rep.push(
                "SUBDOC_MISSING_RID",
                WordConformanceTier::ContentLoss,
                Some(part_name.to_string()),
                "<w:subDoc> missing required r:id attribute",
            );
            return;
        }
    };

    if let Some(rs) = part_rels {
        match rs.by_id.get(&docx4_opc::RelId(rid.to_string())) {
            Some(rel) => {
                if !rel.rel_type.ends_with("/subDocument") {
                    rep.push(
                        "SUBDOC_WRONG_REL_TYPE",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some(part_name.to_string()),
                        format!(
                            "<w:subDoc> relationship '{}' has wrong type '{}'",
                            rid, rel.rel_type
                        ),
                    );
                }
                if !rel.is_external {
                    rep.push(
                        "SUBDOC_MUST_BE_EXTERNAL",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some(part_name.to_string()),
                        "<w:subDoc> relationship requires TargetMode='External' per ECMA-376 §17.17.1.1",
                    );
                }
            }
            None => {
                rep.push(
                    "SUBDOC_UNKNOWN_RID",
                    WordConformanceTier::ContentLoss,
                    Some(part_name.to_string()),
                    format!("<w:subDoc> references undefined relationship '{}'", rid),
                );
            }
        }
    }
}
