// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::element_contracts::{audit_tree_element_contracts, ElementContractAudit};
use crate::enum_domains::{audit_tree_enumerations, EnumAuditResult};
use crate::field_rules::{audit_story_fields, StoryFieldAudit};
use crate::grammar_dml::{audit_dml_and_omml_tree, DmlOmmlAuditStats};
use crate::grammar_wml::{audit_wml_part_grammar, WmlGrammarStats};
use crate::id_spaces::{audit_package_id_spaces, PackageIdSpaceReport};
use crate::media_admission::{audit_media_part_admission, MediaInspection, MediaSafetyLimits};
use crate::part_graph::{build_and_audit_part_graph, PartGraph};
use crate::prop_constraints::{audit_package_property_constraints, PropertyConstraintReport};
use crate::strict_map::{audit_package_conformance_class, ConformanceAudit, ConformanceClass};
use crate::table_rules::{audit_story_tables, StoryTableAuditSummary};
use crate::{validate_docx_bytes, ValidationFinding, ValidationReport, WordConformanceTier};
use docx4_opc::{build_zip_from_named_parts, OpcPackage, PackageLimits};
use docx4_xml::{XmlElement, XmlLimits, XmlNode};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValidationProfile {
    WordDesktopEmpirical,
    IsoStrictConformance,
    SecurityHardened,
    AuthoringPreSave,
}

#[derive(Debug, Clone)]
pub struct FullPackageAudit {
    pub profile: ValidationProfile,
    pub report: ValidationReport,
    pub part_graph: Option<PartGraph>,
    pub conformance: Option<ConformanceAudit>,
    pub id_spaces: Option<PackageIdSpaceReport>,
    pub prop_constraints: Option<PropertyConstraintReport>,
    pub wml_stats: BTreeMap<String, WmlGrammarStats>,
    pub dml_stats: BTreeMap<String, DmlOmmlAuditStats>,
    pub enum_stats: BTreeMap<String, EnumAuditResult>,
    pub element_contracts: BTreeMap<String, ElementContractAudit>,
    pub tables: BTreeMap<String, StoryTableAuditSummary>,
    pub fields: BTreeMap<String, StoryFieldAudit>,
    pub media: Vec<(String, MediaInspection)>,
    pub deep_bundle: Option<crate::deep_suite_orchestrator::DeepSubsystemAuditBundle>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoundTripDiffReport {
    pub before_tier: WordConformanceTier,
    pub after_tier: WordConformanceTier,
    pub text_preserved: bool,
    pub before_text: String,
    pub after_text: String,
    pub before_paragraphs: usize,
    pub after_paragraphs: usize,
    pub before_tables: usize,
    pub after_tables: usize,
    pub missing_parts: Vec<String>,
    pub added_parts: Vec<String>,
    pub altered_media_digests: Vec<String>,
    pub tier_regressed: bool,
}

impl RoundTripDiffReport {
    pub fn is_lossless(&self) -> bool {
        self.text_preserved
            && !self.tier_regressed
            && self.before_tables == self.after_tables
            && self.altered_media_digests.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepairPlanItem {
    pub code: &'static str,
    pub action: String,
    pub automatic: bool,
}

pub fn validate_docx_with_profile(bytes: &[u8], profile: ValidationProfile) -> ValidationReport {
    full_audit_docx_bytes(bytes, profile).report
}

pub fn full_audit_docx_bytes(bytes: &[u8], profile: ValidationProfile) -> FullPackageAudit {
    let mut rep = validate_docx_bytes(bytes);
    let strict_mode = matches!(
        profile,
        ValidationProfile::IsoStrictConformance | ValidationProfile::AuthoringPreSave
    );
    let security_mode = profile == ValidationProfile::SecurityHardened;

    let limits = PackageLimits::word_reader_compatible();
    let pkg = match OpcPackage::open(bytes, &limits) {
        Ok(p) => p,
        Err(_) => {
            return FullPackageAudit {
                profile,
                report: rep,
                part_graph: None,
                conformance: None,
                id_spaces: None,
                prop_constraints: None,
                wml_stats: BTreeMap::new(),
                dml_stats: BTreeMap::new(),
                enum_stats: BTreeMap::new(),
                element_contracts: BTreeMap::new(),
                tables: BTreeMap::new(),
                fields: BTreeMap::new(),
                media: Vec::new(),
                deep_bundle: None,
            };
        }
    };

    let ct = match &pkg.content_types {
        Some(c) => c.clone(),
        None => {
            return FullPackageAudit {
                profile,
                report: rep,
                part_graph: None,
                conformance: None,
                id_spaces: None,
                prop_constraints: None,
                wml_stats: BTreeMap::new(),
                dml_stats: BTreeMap::new(),
                enum_stats: BTreeMap::new(),
                element_contracts: BTreeMap::new(),
                tables: BTreeMap::new(),
                fields: BTreeMap::new(),
                media: Vec::new(),
                deep_bundle: None,
            };
        }
    };

    let mut scratch = ValidationReport {
        worst_tier: WordConformanceTier::Clean,
        findings: Vec::new(),
    };

    let pg = build_and_audit_part_graph(&pkg, &ct, strict_mode || security_mode, &mut scratch);
    let conf = audit_package_conformance_class(&pkg, strict_mode, &mut scratch);
    let ids = audit_package_id_spaces(&pkg, strict_mode, &mut scratch);
    let props = audit_package_property_constraints(&pkg, strict_mode, &mut scratch);
    let deep_bundle = crate::deep_suite_orchestrator::run_all_deep_subsystem_validators(
        &pkg,
        profile,
        &mut scratch,
    );

    let xml_lim = XmlLimits::default();
    let mut wml_stats = BTreeMap::new();
    let mut dml_stats = BTreeMap::new();
    let mut enum_stats = BTreeMap::new();
    let mut element_contracts = BTreeMap::new();
    let mut tables = BTreeMap::new();
    let mut fields = BTreeMap::new();
    let mut media = Vec::new();

    let media_limits = if security_mode {
        MediaSafetyLimits {
            max_dimension_px: 16_384,
            max_total_pixels: 50_000_000,
            max_decoded_rgba_bytes: 256 * 1024 * 1024,
            forbid_svg_active_scripts: true,
        }
    } else {
        MediaSafetyLimits::default()
    };

    for (part_name, payload) in &pkg.entries {
        if part_name == "[Content_Types].xml" || part_name.ends_with(".rels") {
            continue;
        }
        if part_name.ends_with(".xml") {
            if !pg.reachable_parts.contains(part_name) {
                continue;
            }
            if let Ok(doc) = docx4_xml::parse_xml_bytes(payload.bytes(), &xml_lim) {
                let ws = audit_wml_part_grammar(&doc.root, part_name, strict_mode, &mut scratch);
                wml_stats.insert(part_name.clone(), ws);

                let ds =
                    audit_dml_and_omml_tree(&doc.root, part_name, strict_mode, false, &mut scratch);
                dml_stats.insert(part_name.clone(), ds);

                let es = audit_tree_enumerations(
                    &doc.root,
                    part_name,
                    conf.class == ConformanceClass::Strict,
                    strict_mode,
                    &mut scratch,
                );
                enum_stats.insert(part_name.clone(), es);

                let ec =
                    audit_tree_element_contracts(&doc.root, part_name, strict_mode, &mut scratch);
                element_contracts.insert(part_name.clone(), ec);

                let is_story = part_name == "word/document.xml"
                    || part_name.contains("/header")
                    || part_name.contains("/footer")
                    || part_name.ends_with("/footnotes.xml")
                    || part_name.ends_with("/endnotes.xml")
                    || part_name.ends_with("/comments.xml");
                if is_story {
                    let tb =
                        audit_story_tables(&doc.root, part_name, strict_mode, false, &mut scratch);
                    tables.insert(part_name.clone(), tb);
                    let fl =
                        audit_story_fields(&doc.root, part_name, strict_mode, false, &mut scratch);
                    fields.insert(part_name.clone(), fl);
                }
            }
        } else if pg.reachable_parts.contains(part_name) {
            let dm = ct.mime_for_part(part_name).unwrap_or("");
            let mut m_rep = ValidationReport {
                worst_tier: WordConformanceTier::Clean,
                findings: Vec::new(),
            };
            let info = audit_media_part_admission(
                part_name,
                dm,
                payload.bytes(),
                &media_limits,
                &mut m_rep,
            );
            for f in m_rep.findings {
                if f.code != "MEDIA_MAGIC_MISMATCH" {
                    scratch.push(f.code, f.tier, f.part, f.detail);
                }
            }
            media.push((part_name.clone(), info));
        }
    }

    if profile != ValidationProfile::WordDesktopEmpirical {
        for f in scratch.findings {
            let already = rep
                .findings
                .iter()
                .any(|ef| ef.code == f.code && ef.part == f.part && ef.detail == f.detail);
            if !already {
                rep.push(f.code, f.tier, f.part, f.detail);
            }
        }
    } else {
        for f in scratch.findings {
            if matches!(
                f.code,
                "OPC_PART_GRAPH_CYCLE"
                    | "REL_CROSS_PART_ISOLATION_VIOLATION"
                    | "STYLE_BASEDON_CYCLE"
                    | "STYLE_CROSS_TYPE_BASEDON"
                    | "COMMENT_EX_PARENT_CYCLE"
                    | "NOTE_NESTED_REFERENCE_FORBIDDEN"
                    | "TABLE_EMPTY_ROW"
                    | "TABLE_NO_ROWS"
                    | "TABLE_NON_POSITIVE_GRIDSPAN"
                    | "FIELD_DUPLICATE_SEPARATE"
                    | "FIELD_ORPHAN_SEPARATE"
                    | "MEDIA_PIXEL_BUDGET_EXCEEDED"
                    | "MEDIA_SVG_ACTIVE_SCRIPT_FORBIDDEN"
                    | "DML_NEGATIVE_EXTENT"
            ) {
                let already = rep
                    .findings
                    .iter()
                    .any(|ef| ef.code == f.code && ef.part == f.part);
                if !already {
                    rep.push(f.code, f.tier, f.part, f.detail);
                }
            }
        }
    }

    FullPackageAudit {
        profile,
        report: rep,
        part_graph: Some(pg),
        conformance: Some(conf),
        id_spaces: Some(ids),
        prop_constraints: Some(props),
        wml_stats,
        dml_stats,
        enum_stats,
        element_contracts,
        tables,
        fields,
        media,
        deep_bundle: Some(deep_bundle),
    }
}

pub fn compare_roundtrip_docx(before_bytes: &[u8], after_bytes: &[u8]) -> RoundTripDiffReport {
    let before_rep = validate_docx_bytes(before_bytes);
    let after_rep = validate_docx_bytes(after_bytes);
    let lim = PackageLimits::word_reader_compatible();
    let xml_lim = XmlLimits::default();

    let pkg_a = OpcPackage::open(before_bytes, &lim).ok();
    let pkg_b = OpcPackage::open(after_bytes, &lim).ok();

    let (txt_a, p_a, t_a) = extract_doc_metrics(pkg_a.as_ref(), &xml_lim);
    let (txt_b, p_b, t_b) = extract_doc_metrics(pkg_b.as_ref(), &xml_lim);

    let mut missing_parts = Vec::new();
    let mut added_parts = Vec::new();
    let mut altered_media_digests = Vec::new();

    if let (Some(a), Some(b)) = (pkg_a.as_ref(), pkg_b.as_ref()) {
        let keys_a: BTreeSet<&String> = a.entries.keys().collect();
        let keys_b: BTreeSet<&String> = b.entries.keys().collect();
        for &k in keys_a.difference(&keys_b) {
            missing_parts.push(k.clone());
        }
        for &k in keys_b.difference(&keys_a) {
            added_parts.push(k.clone());
        }
        for &k in keys_a.intersection(&keys_b) {
            if !k.ends_with(".xml") && !k.ends_with(".rels") {
                let da = fnv1a_64(a.part_bytes(k).unwrap_or(&[]));
                let db = fnv1a_64(b.part_bytes(k).unwrap_or(&[]));
                if da != db {
                    altered_media_digests.push(k.clone());
                }
            }
        }
    }

    let tier_regressed = after_rep.worst_tier > before_rep.worst_tier;
    RoundTripDiffReport {
        before_tier: before_rep.worst_tier,
        after_tier: after_rep.worst_tier,
        text_preserved: txt_a == txt_b,
        before_text: txt_a,
        after_text: txt_b,
        before_paragraphs: p_a,
        after_paragraphs: p_b,
        before_tables: t_a,
        after_tables: t_b,
        missing_parts,
        added_parts,
        altered_media_digests,
        tier_regressed,
    }
}

fn extract_doc_metrics(pkg: Option<&OpcPackage>, lim: &XmlLimits) -> (String, usize, usize) {
    let p = match pkg {
        Some(x) => x,
        None => return (String::new(), 0, 0),
    };
    let bytes = match p.part_bytes("word/document.xml") {
        Some(b) => b,
        None => return (String::new(), 0, 0),
    };
    let doc = match docx4_xml::parse_xml_bytes(bytes, lim) {
        Ok(d) => d,
        Err(_) => return (String::new(), 0, 0),
    };
    let mut text = String::new();
    let mut paras = 0usize;
    let mut tbls = 0usize;
    collect_metrics_rec(&doc.root, &mut text, &mut paras, &mut tbls);
    (text, paras, tbls)
}

fn collect_metrics_rec(el: &XmlElement, text: &mut String, paras: &mut usize, tbls: &mut usize) {
    match el.local_name() {
        "p" => {
            if *paras > 0 {
                text.push('\n');
            }
            *paras += 1;
        }
        "tbl" => *tbls += 1,
        "t" => text.push_str(&collect_el_text(el)),
        _ => {}
    }
    for ch in el.child_elements() {
        collect_metrics_rec(ch, text, paras, tbls);
    }
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

pub fn plan_package_repairs(rep: &ValidationReport) -> Vec<RepairPlanItem> {
    let mut out = Vec::new();
    for f in &rep.findings {
        let (action, auto) = match f.code {
            "TABLE_TC_NO_PARAGRAPH" => ("insert empty <w:p/> inside <w:tc>".to_string(), true),
            "DML_DUP_DOCPR_ID" => (
                "renumber duplicate wp:docPr/@id monotonically".to_string(),
                true,
            ),
            "BOOKMARK_DUP_ID" => (
                "renumber duplicate bookmarkStart/bookmarkEnd IDs".to_string(),
                true,
            ),
            "REV_DELTEXT_OUTSIDE_DEL" => (
                "convert <w:delText> outside <w:del> to <w:t>".to_string(),
                true,
            ),
            "REV_T_INSIDE_DEL" => (
                "convert <w:t> inside <w:del> to <w:delText>".to_string(),
                true,
            ),
            "FIELD_UNBALANCED_BEGIN" => (
                "append balancing w:fldChar end run at story tail".to_string(),
                true,
            ),
            "REL_DANGLING_TARGET" => (
                "prune dangling Relationship entry from .rels".to_string(),
                true,
            ),
            "CT_UNDECLARED_PART" => (
                "register missing extension Default in [Content_Types].xml".to_string(),
                true,
            ),
            _ => (format!("manual review required for {}", f.code), false),
        };
        out.push(RepairPlanItem {
            code: f.code,
            action,
            automatic: auto,
        });
    }
    out
}

pub fn auto_repair_docx_bytes(
    bytes: &[u8],
) -> Result<(Vec<u8>, Vec<String>), crate::repair_planner_engine::RepairError> {
    auto_repair_docx_bytes_inner(bytes).map_err(crate::repair_planner_engine::RepairError::Failed)
}

fn auto_repair_docx_bytes_inner(bytes: &[u8]) -> Result<(Vec<u8>, Vec<String>), String> {
    let lim = PackageLimits::word_reader_compatible();
    let xml_lim = XmlLimits::default();
    let pkg = OpcPackage::open(bytes, &lim).map_err(|e| e.to_string())?;

    let mut fixes = Vec::new();
    let mut part_map: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for (name, payload) in &pkg.entries {
        part_map.insert(name.clone(), payload.bytes().to_vec());
    }

    let existing_keys: BTreeSet<String> = part_map.keys().cloned().collect();

    let rel_keys: Vec<String> = part_map
        .keys()
        .filter(|k| k.ends_with(".rels"))
        .cloned()
        .collect();
    for rk in rel_keys {
        if let Some(rbytes) = part_map.get(&rk).cloned() {
            if let Ok(mut xdoc) = docx4_xml::parse_xml_bytes(&rbytes, &xml_lim) {
                let base_dir = if rk == "_rels/.rels" {
                    String::new()
                } else if let Some(pos) = rk.find("/_rels/") {
                    rk[..pos].to_string()
                } else {
                    String::new()
                };
                let mut seen_ids = BTreeSet::new();
                let mut kept_children = Vec::new();
                for node in xdoc.root.children.drain(..) {
                    match node {
                        XmlNode::Element(el) if el.local_name() == "Relationship" => {
                            let rid = el.attr("Id").unwrap_or("").to_string();
                            if !seen_ids.insert(rid.clone()) {
                                fixes.push(format!(
                                    "removed duplicate Relationship Id '{}' in {}",
                                    rid, rk
                                ));
                                continue;
                            }
                            let is_ext = el
                                .attr("TargetMode")
                                .map(|m| m.eq_ignore_ascii_case("External"))
                                .unwrap_or(false);
                            if !is_ext {
                                let tgt = el.attr("Target").unwrap_or("");
                                let resolved = resolve_opc_rel(&base_dir, tgt);
                                if !existing_keys.contains(&resolved) {
                                    fixes.push(format!(
                                        "removed dangling Relationship {} -> {} in {}",
                                        rid, resolved, rk
                                    ));
                                    continue;
                                }
                            }
                            kept_children.push(XmlNode::Element(el));
                        }
                        other => kept_children.push(other),
                    }
                }
                xdoc.root.children = kept_children;
                let mut out_xml =
                    String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n");
                docx4_xml::serialize_element(&xdoc.root, &mut out_xml);
                part_map.insert(rk, out_xml.into_bytes());
            }
        }
    }

    if let Some(doc_bytes) = part_map.get("word/document.xml").cloned() {
        if let Ok(mut doc_xml) = docx4_xml::parse_xml_bytes(&doc_bytes, &xml_lim) {
            let mut next_docpr = 1000u32;
            let mut seen_docpr = BTreeSet::new();
            let mut seen_bm = BTreeSet::new();
            let mut next_bm = 5000u32;
            let mut fld_balance = 0i32;

            repair_document_element(
                &mut doc_xml.root,
                false,
                &mut seen_docpr,
                &mut next_docpr,
                &mut seen_bm,
                &mut next_bm,
                &mut fld_balance,
                &mut fixes,
            );

            if fld_balance > 0 {
                if let Some(body) = doc_xml.root.children.iter_mut().find_map(|n| match n {
                    XmlNode::Element(e) if e.local_name() == "body" => Some(e),
                    _ => None,
                }) {
                    for _ in 0..fld_balance {
                        let mut fld_char = XmlElement::new("w:fldChar");
                        fld_char
                            .attrs
                            .push(("w:fldCharType".to_string(), "end".to_string()));
                        let mut run = XmlElement::new("w:r");
                        run.children.push(XmlNode::Element(fld_char));
                        let mut para = XmlElement::new("w:p");
                        para.children.push(XmlNode::Element(run));
                        body.children.insert(
                            body.children.len().saturating_sub(1),
                            XmlNode::Element(para),
                        );
                        fixes.push("appended balancing w:fldChar end marker".to_string());
                    }
                }
            }

            let mut out_xml =
                String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n");
            docx4_xml::serialize_element(&doc_xml.root, &mut out_xml);
            part_map.insert("word/document.xml".to_string(), out_xml.into_bytes());
        }
    }

    if let Some(ct_bytes) = part_map.get("[Content_Types].xml").cloned() {
        if let Ok(mut ct_xml) = docx4_xml::parse_xml_bytes(&ct_bytes, &xml_lim) {
            let mut known_exts = BTreeSet::new();
            let mut known_parts = BTreeSet::new();
            for ch in ct_xml.root.child_elements() {
                if ch.local_name() == "Default" {
                    if let Some(ext) = ch.attr("Extension") {
                        known_exts.insert(ext.to_ascii_lowercase());
                    }
                } else if ch.local_name() == "Override" {
                    if let Some(pn) = ch.attr("PartName") {
                        known_parts.insert(pn.trim_start_matches('/').to_string());
                    }
                }
            }
            for k in existing_keys.iter() {
                if k == "[Content_Types].xml" || k.ends_with(".rels") || known_parts.contains(k) {
                    continue;
                }
                if let Some((_, ext)) = k.rsplit_once('.') {
                    let low = ext.to_ascii_lowercase();
                    if !known_exts.contains(&low) {
                        let guessed_mime = match low.as_str() {
                            "xml" => "application/xml",
                            "png" => "image/png",
                            "jpg" | "jpeg" => "image/jpeg",
                            "gif" => "image/gif",
                            "bmp" => "image/bmp",
                            "svg" => "image/svg+xml",
                            "emf" => "image/x-emf",
                            "wmf" => "image/x-wmf",
                            _ => "application/octet-stream",
                        };
                        let mut def_el = XmlElement::new("Default");
                        def_el.attrs.push(("Extension".to_string(), low.clone()));
                        def_el
                            .attrs
                            .push(("ContentType".to_string(), guessed_mime.to_string()));
                        ct_xml.root.children.push(XmlNode::Element(def_el));
                        known_exts.insert(low.clone());
                        fixes.push(format!("registered Default ContentType for .{}", low));
                    }
                }
            }
            let mut out_xml =
                String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n");
            docx4_xml::serialize_element(&ct_xml.root, &mut out_xml);
            part_map.insert("[Content_Types].xml".to_string(), out_xml.into_bytes());
        }
    }

    let entries: Vec<(String, Vec<u8>, bool)> = part_map
        .into_iter()
        .map(|(k, v)| {
            let compress = k.ends_with(".xml") || k.ends_with(".rels");
            (k, v, compress)
        })
        .collect();
    Ok((build_zip_from_named_parts(&entries), fixes))
}

fn resolve_opc_rel(base_dir: &str, target: &str) -> String {
    if let Some(stripped) = target.strip_prefix('/') {
        return stripped.to_string();
    }
    let mut segs: Vec<&str> = if base_dir.is_empty() {
        Vec::new()
    } else {
        base_dir.split('/').collect()
    };
    for part in target.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                segs.pop();
            }
            other => segs.push(other),
        }
    }
    segs.join("/")
}

#[allow(clippy::too_many_arguments)]
fn repair_document_element(
    el: &mut XmlElement,
    in_del: bool,
    seen_docpr: &mut BTreeSet<String>,
    next_docpr: &mut u32,
    seen_bm: &mut BTreeSet<String>,
    next_bm: &mut u32,
    fld_balance: &mut i32,
    fixes: &mut Vec<String>,
) {
    let local = el.local_name().to_string();
    let now_in_del = in_del || local == "del";

    match local.as_str() {
        "tc" => {
            let has_block = el.child_elements().any(|c| {
                matches!(
                    c.local_name(),
                    "p" | "tbl" | "sdt" | "altChunk" | "customXml"
                )
            });
            if !has_block {
                el.children.push(XmlNode::Element(XmlElement::new("w:p")));
                fixes.push("inserted missing <w:p/> inside empty <w:tc>".to_string());
            }
        }
        "docPr" => {
            for (ak, av) in &mut el.attrs {
                if ak == "id" && !seen_docpr.insert(av.clone()) {
                    *av = next_docpr.to_string();
                    *next_docpr += 1;
                    seen_docpr.insert(av.clone());
                    fixes.push(format!("renumbered duplicate wp:docPr/@id to {}", av));
                }
            }
        }
        "bookmarkStart" => {
            for (ak, av) in &mut el.attrs {
                if ak == "w:id" && !seen_bm.insert(av.clone()) {
                    *av = next_bm.to_string();
                    *next_bm += 1;
                    seen_bm.insert(av.clone());
                    fixes.push(format!("renumbered duplicate bookmarkStart w:id to {}", av));
                }
            }
        }
        "delText" if !now_in_del => {
            el.qname = "w:t".to_string();
            fixes.push("converted <w:delText> outside <w:del> to <w:t>".to_string());
        }
        "t" if now_in_del && el.qname == "w:t" => {
            el.qname = "w:delText".to_string();
            fixes.push("converted <w:t> inside <w:del> to <w:delText>".to_string());
        }
        "fldChar" => match el.attr("w:fldCharType") {
            Some("begin") => *fld_balance += 1,
            Some("end") if *fld_balance > 0 => *fld_balance -= 1,
            _ => {}
        },
        _ => {}
    }

    for child in &mut el.children {
        if let XmlNode::Element(sub) = child {
            repair_document_element(
                sub,
                now_in_del,
                seen_docpr,
                next_docpr,
                seen_bm,
                next_bm,
                fld_balance,
                fixes,
            );
        }
    }
}

pub fn format_report_json(rep: &ValidationReport) -> String {
    let mut s = String::from("{\"worst_tier\":\"");
    s.push_str(tier_label(rep.worst_tier));
    s.push_str("\",\"editable\":");
    s.push_str(if rep.is_word_editable_clean() {
        "true"
    } else {
        "false"
    });
    s.push_str(",\"findings\":[");
    for (idx, f) in rep.findings.iter().enumerate() {
        if idx > 0 {
            s.push(',');
        }
        s.push_str("{\"code\":\"");
        s.push_str(&escape_json(f.code));
        s.push_str("\",\"tier\":\"");
        s.push_str(tier_label(f.tier));
        s.push_str("\",\"part\":");
        match &f.part {
            Some(p) => {
                s.push('"');
                s.push_str(&escape_json(p));
                s.push('"');
            }
            None => s.push_str("null"),
        }
        s.push_str(",\"detail\":\"");
        s.push_str(&escape_json(&f.detail));
        s.push_str("\"}");
    }
    s.push_str("]}");
    s
}

pub fn format_report_sarif_json(rep: &ValidationReport, artifact_uri: &str) -> String {
    let mut s = String::from("{\"version\":\"2.1.0\",\"runs\":[{\"tool\":{\"driver\":{\"name\":\"docx4-validate\",\"version\":\"0.2.0\"}},\"results\":[");
    for (idx, f) in rep.findings.iter().enumerate() {
        if idx > 0 {
            s.push(',');
        }
        let level = match f.tier {
            WordConformanceTier::Clean => "none",
            WordConformanceTier::Warning => "warning",
            WordConformanceTier::ContentLoss
            | WordConformanceTier::EditRefusedCorrupt
            | WordConformanceTier::OpenRefusedFatal => "error",
        };
        render_sarif_finding(&mut s, f, level, artifact_uri);
    }
    s.push_str("]}]}");
    s
}

fn render_sarif_finding(s: &mut String, f: &ValidationFinding, level: &str, artifact_uri: &str) {
    s.push_str("{\"ruleId\":\"");
    s.push_str(&escape_json(f.code));
    s.push_str("\",\"level\":\"");
    s.push_str(level);
    s.push_str("\",\"message\":{\"text\":\"");
    s.push_str(&escape_json(&f.detail));
    s.push_str("\"},\"locations\":[{\"physicalLocation\":{\"artifactLocation\":{\"uri\":\"");
    let loc_uri = match &f.part {
        Some(p) => format!("{}#{}", artifact_uri, p),
        None => artifact_uri.to_string(),
    };
    s.push_str(&escape_json(&loc_uri));
    s.push_str("\"}}}]}")
}

fn tier_label(t: WordConformanceTier) -> &'static str {
    match t {
        WordConformanceTier::Clean => "Clean",
        WordConformanceTier::Warning => "Warning",
        WordConformanceTier::ContentLoss => "ContentLoss",
        WordConformanceTier::EditRefusedCorrupt => "EditRefusedCorrupt",
        WordConformanceTier::OpenRefusedFatal => "OpenRefusedFatal",
    }
}

fn escape_json(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for c in raw.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            other => out.push(other),
        }
    }
    out
}

fn collect_el_text(el: &XmlElement) -> String {
    let mut s = String::new();
    for ch in &el.children {
        match ch {
            docx4_xml::XmlNode::Text(t) => s.push_str(t),
            docx4_xml::XmlNode::Element(sub) => s.push_str(&collect_el_text(sub)),
        }
    }
    s
}
