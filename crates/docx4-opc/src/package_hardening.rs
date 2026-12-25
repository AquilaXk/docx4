// SPDX-License-Identifier: MIT OR Apache-2.0
//! OPC relationship graph reachability/cycle/orphan analyzer, XML-DSig SHA-256 package
//! integrity auditor, and streaming ZIP64 consistency validator.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::diagnostics::{DiagnosticCode, DiagnosticSeverity, OpcDiagnostic, OpcDiagnosticReport};
use crate::OpcPackage;
use docx4_xml::c14n_digest::{canonical_c14n_sha256_base64, sha256_digest_bytes, C14nOptions};
use docx4_xml::{parse_xml_bytes, XmlLimits};

/// Summary of the directed OPC relationship graph rooted at `_rels/.rels`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelationshipGraphSummary {
    pub adjacency: BTreeMap<String, Vec<String>>,
    pub reachable_parts: BTreeSet<String>,
    pub orphan_parts: Vec<String>,
    pub dangling_edges: Vec<(String, String, String)>,
    pub cycles: Vec<Vec<String>>,
}

/// Directed graph analyzer auditing OPC reachability, cycles, dangling targets, and orphan parts.
pub struct RelationshipGraphAnalyzer;

impl RelationshipGraphAnalyzer {
    /// Builds and analyzes the full internal relationship graph of `pkg`.
    pub fn analyze(pkg: &OpcPackage) -> RelationshipGraphSummary {
        let mut adjacency: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut dangling_edges = Vec::new();

        for (rels_path, store) in &pkg.rels {
            let source_part = source_part_for_rels(rels_path);
            let base_dir = base_dir_of_part(&source_part);
            let entry = adjacency.entry(source_part.clone()).or_default();
            for rel in store.by_id.values() {
                if rel.is_external {
                    continue;
                }
                if let Some(target_part) = resolve_rel_target(&base_dir, &rel.target) {
                    if pkg.entries.contains_key(&target_part) {
                        if !entry.contains(&target_part) {
                            entry.push(target_part);
                        }
                    } else {
                        dangling_edges.push((rels_path.clone(), rel.id.0.clone(), target_part));
                    }
                } else {
                    dangling_edges.push((rels_path.clone(), rel.id.0.clone(), rel.target.clone()));
                }
            }
        }

        let reachable_parts = compute_reachable_closure(&adjacency);
        let orphan_parts = collect_orphan_parts(pkg, &reachable_parts);
        let cycles = detect_graph_cycles(&adjacency);

        RelationshipGraphSummary {
            adjacency,
            reachable_parts,
            orphan_parts,
            dangling_edges,
            cycles,
        }
    }

    /// Emits structured diagnostics for dangling links, cycles, and orphan parts.
    pub fn audit_to_report(pkg: &OpcPackage) -> OpcDiagnosticReport {
        let summary = Self::analyze(pkg);
        let mut report = OpcDiagnosticReport::default();

        for (rels, rid, target) in &summary.dangling_edges {
            report.push(
                OpcDiagnostic::new(
                    DiagnosticCode::DanglingRelationshipTarget,
                    DiagnosticSeverity::Error,
                    rels,
                    format!("Relationship '{rid}' references missing part '{target}'"),
                )
                .with_element_path(format!("/Relationships/Relationship[@Id='{rid}']"))
                .with_recovery_hint("Remove stale relationship or restore target part"),
            );
        }
        for cycle in &summary.cycles {
            let chain = cycle.join(" -> ");
            let head = cycle
                .first()
                .cloned()
                .unwrap_or_else(|| "<root>".to_string());
            report.push(
                OpcDiagnostic::new(
                    DiagnosticCode::RelationshipCycleDetected,
                    DiagnosticSeverity::Warning,
                    head,
                    format!("Circular relationship chain detected: {chain}"),
                )
                .with_recovery_hint(
                    "Break cyclic internal relationship targets to prevent infinite traversal",
                ),
            );
        }
        for orphan in &summary.orphan_parts {
            report.push(
                OpcDiagnostic::new(
                    DiagnosticCode::OrphanUnreferencedPart,
                    DiagnosticSeverity::Info,
                    orphan,
                    format!("Part '{orphan}' is unreachable from _rels/.rels"),
                )
                .with_recovery_hint("Prune unreferenced part or register a relationship to it"),
            );
        }
        report
    }
}

fn source_part_for_rels(rels_path: &str) -> String {
    if rels_path == "_rels/.rels" {
        return String::new();
    }
    if let Some(idx) = rels_path.rfind("/_rels/") {
        let dir = &rels_path[..idx];
        let fname = rels_path[idx + 7..].trim_end_matches(".rels");
        return format!("{dir}/{fname}");
    }
    rels_path
        .trim_start_matches("_rels/")
        .trim_end_matches(".rels")
        .to_string()
}

fn base_dir_of_part(part: &str) -> String {
    match part.rfind('/') {
        Some(idx) => part[..idx].to_string(),
        None => String::new(),
    }
}

fn resolve_rel_target(base_dir: &str, raw_target: &str) -> Option<String> {
    let cleaned = raw_target.split('#').next().unwrap_or(raw_target);
    let mut segs: Vec<&str> = if cleaned.starts_with('/') || base_dir.is_empty() {
        Vec::new()
    } else {
        base_dir.split('/').filter(|s| !s.is_empty()).collect()
    };
    for part in cleaned.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                segs.pop()?;
            }
            other => segs.push(other),
        }
    }
    Some(segs.join("/"))
}

fn compute_reachable_closure(adj: &BTreeMap<String, Vec<String>>) -> BTreeSet<String> {
    let mut visited = BTreeSet::new();
    let mut queue = VecDeque::new();
    queue.push_back(String::new());
    while let Some(cur) = queue.pop_front() {
        if let Some(neighbors) = adj.get(&cur) {
            for next in neighbors {
                if visited.insert(next.clone()) {
                    queue.push_back(next.clone());
                }
            }
        }
    }
    visited
}

fn collect_orphan_parts(pkg: &OpcPackage, reachable: &BTreeSet<String>) -> Vec<String> {
    pkg.entries
        .keys()
        .filter(|name| {
            *name != "[Content_Types].xml" && !name.ends_with(".rels") && !reachable.contains(*name)
        })
        .cloned()
        .collect()
}

fn detect_graph_cycles(adj: &BTreeMap<String, Vec<String>>) -> Vec<Vec<String>> {
    let mut state: BTreeMap<String, u8> = BTreeMap::new();
    let mut stack: Vec<String> = Vec::new();
    let mut cycles: Vec<Vec<String>> = Vec::new();

    for node in adj.keys() {
        if state.get(node).copied().unwrap_or(0) == 0 {
            dfs_cycles(node, adj, &mut state, &mut stack, &mut cycles);
        }
    }
    cycles
}

fn dfs_cycles(
    node: &str,
    adj: &BTreeMap<String, Vec<String>>,
    state: &mut BTreeMap<String, u8>,
    stack: &mut Vec<String>,
    cycles: &mut Vec<Vec<String>>,
) {
    state.insert(node.to_string(), 1);
    stack.push(node.to_string());
    if let Some(neighbors) = adj.get(node) {
        for next in neighbors {
            match state.get(next).copied().unwrap_or(0) {
                0 => dfs_cycles(next, adj, state, stack, cycles),
                1 => {
                    if let Some(start) = stack.iter().position(|s| s == next) {
                        let mut cyc = stack[start..].to_vec();
                        cyc.push(next.clone());
                        cycles.push(cyc);
                    }
                }
                _ => {}
            }
        }
    }
    stack.pop();
    state.insert(node.to_string(), 2);
}

/// Verification result for a single XML-DSig `<Reference>` digest inside an OPC signature part.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignatureReferenceStatus {
    pub signature_part: String,
    pub target_uri: String,
    pub expected_digest_b64: String,
    pub computed_digest_b64: Option<String>,
    pub valid: bool,
}

/// OPC Digital Signature XML-DSig SHA-256 reference integrity auditor.
pub struct OpcSignatureAudit;

impl OpcSignatureAudit {
    /// Audits all `_xmlsignatures/*.xml` signature parts inside `pkg` against referenced part bytes.
    pub fn audit_signatures(
        pkg: &OpcPackage,
    ) -> (Vec<SignatureReferenceStatus>, OpcDiagnosticReport) {
        let mut statuses = Vec::new();
        let mut report = OpcDiagnosticReport::default();
        let limits = XmlLimits::default();

        for (name, payload) in &pkg.entries {
            if !name.starts_with("_xmlsignatures/") || !name.ends_with(".xml") {
                continue;
            }
            let Ok(doc) = parse_xml_bytes(payload.bytes(), &limits) else {
                report.push(OpcDiagnostic::new(
                    DiagnosticCode::XmlParseFailure,
                    DiagnosticSeverity::Error,
                    name,
                    "Failed to parse XML digital signature part",
                ));
                continue;
            };
            collect_reference_checks(pkg, name, &doc.root, &mut statuses, &mut report);
        }
        (statuses, report)
    }
}

fn collect_reference_checks(
    pkg: &OpcPackage,
    sig_part: &str,
    el: &docx4_xml::XmlElement,
    statuses: &mut Vec<SignatureReferenceStatus>,
    report: &mut OpcDiagnosticReport,
) {
    if el.local_name() == "Reference" {
        if let Some(uri) = el.attr("URI") {
            let norm_part = uri
                .split('?')
                .next()
                .unwrap_or(uri)
                .trim_start_matches('/')
                .to_string();
            let expected = el
                .child_elements()
                .find(|c| c.local_name() == "DigestValue")
                .map(|c| c.deep_text_concat().trim().to_string())
                .unwrap_or_default();
            if !norm_part.is_empty() && !norm_part.starts_with('#') && !expected.is_empty() {
                let computed = pkg.part_bytes(&norm_part).map(|raw| {
                    let raw_b64 = base64_encode(&sha256_digest_bytes(raw));
                    if raw_b64 == expected {
                        raw_b64
                    } else if norm_part.ends_with(".xml") || norm_part.ends_with(".rels") {
                        parse_xml_bytes(raw, &XmlLimits::default())
                            .map(|x| canonical_c14n_sha256_base64(&x, &C14nOptions::default()))
                            .unwrap_or(raw_b64)
                    } else {
                        raw_b64
                    }
                });
                let valid = computed.as_deref() == Some(expected.as_str());
                if !valid {
                    report.push(
                        OpcDiagnostic::new(
                            DiagnosticCode::SignatureDigestMismatch,
                            DiagnosticSeverity::Error,
                            &norm_part,
                            format!("XML-DSig digest mismatch referenced by '{sig_part}'"),
                        )
                        .with_element_path(format!("//Reference[@URI='{uri}']"))
                        .with_recovery_hint(
                            "Part was modified after signing or is missing from package",
                        ),
                    );
                }
                statuses.push(SignatureReferenceStatus {
                    signature_part: sig_part.to_string(),
                    target_uri: uri.to_string(),
                    expected_digest_b64: expected,
                    computed_digest_b64: computed,
                    valid,
                });
            }
        }
    }
    for child in el.child_elements() {
        collect_reference_checks(pkg, sig_part, child, statuses, report);
    }
}

/// Validates ZIP64 End-of-Central-Directory Locator & Record alignment and local-header consistency.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Zip64ConsistencyReport {
    pub has_zip64: bool,
    pub declared_entries: u64,
    pub cd_offset: u64,
    pub cd_size: u64,
    pub local_headers_checked: usize,
    pub mismatches: Vec<String>,
}

/// Audits ZIP64 structures and Local File Header <-> Central Directory agreement.
pub fn validate_zip64_consistency(zip: &[u8]) -> Zip64ConsistencyReport {
    let mut rep = Zip64ConsistencyReport {
        has_zip64: false,
        declared_entries: 0,
        cd_offset: 0,
        cd_size: 0,
        local_headers_checked: 0,
        mismatches: Vec::new(),
    };
    let Some(eocd_off) = locate_eocd(zip) else {
        rep.mismatches.push("Missing EOCD record".to_string());
        return rep;
    };
    rep.declared_entries = u16::from_le_bytes([zip[eocd_off + 10], zip[eocd_off + 11]]) as u64;
    rep.cd_size = u32::from_le_bytes([
        zip[eocd_off + 12],
        zip[eocd_off + 13],
        zip[eocd_off + 14],
        zip[eocd_off + 15],
    ]) as u64;
    rep.cd_offset = u32::from_le_bytes([
        zip[eocd_off + 16],
        zip[eocd_off + 17],
        zip[eocd_off + 18],
        zip[eocd_off + 19],
    ]) as u64;

    if eocd_off >= 20 && &zip[eocd_off - 20..eocd_off - 16] == b"PK\x06\x07" {
        rep.has_zip64 = true;
        let z64_off = u64::from_le_bytes([
            zip[eocd_off - 12],
            zip[eocd_off - 11],
            zip[eocd_off - 10],
            zip[eocd_off - 9],
            zip[eocd_off - 8],
            zip[eocd_off - 7],
            zip[eocd_off - 6],
            zip[eocd_off - 5],
        ]) as usize;
        if z64_off + 56 > zip.len() || &zip[z64_off..z64_off + 4] != b"PK\x06\x06" {
            rep.mismatches
                .push("ZIP64 EOCD locator points to invalid ZIP64 EOCD record".to_string());
            return rep;
        }
        rep.declared_entries = read_u64_le(zip, z64_off + 32);
        rep.cd_size = read_u64_le(zip, z64_off + 40);
        rep.cd_offset = read_u64_le(zip, z64_off + 48);
    }

    verify_cd_against_local_headers(zip, &mut rep);
    rep
}

fn verify_cd_against_local_headers(zip: &[u8], rep: &mut Zip64ConsistencyReport) {
    let start = rep.cd_offset as usize;
    let end = start.saturating_add(rep.cd_size as usize).min(zip.len());
    let mut pos = start;
    while pos + 46 <= end && &zip[pos..pos + 4] == b"PK\x01\x02" {
        let cd_method = u16::from_le_bytes([zip[pos + 10], zip[pos + 11]]);
        let cd_crc = read_u32_le(zip, pos + 16);
        let name_len = u16::from_le_bytes([zip[pos + 28], zip[pos + 29]]) as usize;
        let extra_len = u16::from_le_bytes([zip[pos + 30], zip[pos + 31]]) as usize;
        let comment_len = u16::from_le_bytes([zip[pos + 32], zip[pos + 33]]) as usize;
        let lfh_off = read_u32_le(zip, pos + 42) as usize;
        if lfh_off + 30 > zip.len() || &zip[lfh_off..lfh_off + 4] != b"PK\x03\x04" {
            rep.mismatches
                .push(format!("Invalid local header signature at 0x{lfh_off:X}"));
        } else {
            let lfh_flags = u16::from_le_bytes([zip[lfh_off + 6], zip[lfh_off + 7]]);
            let lfh_method = u16::from_le_bytes([zip[lfh_off + 8], zip[lfh_off + 9]]);
            let lfh_crc = read_u32_le(zip, lfh_off + 14);
            if lfh_method != cd_method {
                rep.mismatches
                    .push(format!("Compression method mismatch at LFH 0x{lfh_off:X}"));
            }
            if (lfh_flags & 0x08) == 0 && lfh_crc != cd_crc {
                rep.mismatches.push(format!(
                    "CRC header mismatch between CD and LFH at 0x{lfh_off:X}"
                ));
            }
            rep.local_headers_checked += 1;
        }
        pos += 46 + name_len + extra_len + comment_len;
    }
}

fn locate_eocd(bytes: &[u8]) -> Option<usize> {
    if bytes.len() < 22 {
        return None;
    }
    let min_pos = bytes.len().saturating_sub(65_557);
    let mut pos = bytes.len() - 22;
    loop {
        if &bytes[pos..pos + 4] == b"PK\x05\x06" {
            return Some(pos);
        }
        if pos == min_pos {
            return None;
        }
        pos -= 1;
    }
}

#[inline]
fn read_u32_le(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

#[inline]
fn read_u64_le(b: &[u8], o: usize) -> u64 {
    u64::from_le_bytes([
        b[o],
        b[o + 1],
        b[o + 2],
        b[o + 3],
        b[o + 4],
        b[o + 5],
        b[o + 6],
        b[o + 7],
    ])
}

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((triple >> 6) & 0x3F) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(triple & 0x3F) as usize] as char
        } else {
            '='
        });
    }
    out
}
