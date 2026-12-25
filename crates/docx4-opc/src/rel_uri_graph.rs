// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::{BTreeMap, BTreeSet};

use crate::{OpcError, OpcPackage};

const TRANSITIONAL_REL_PREFIX: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/";
const STRICT_REL_PREFIX: &str = "http://purl.oclc.org/ooxml/officeDocument/relationships/";

const TRANSITIONAL_NS_PAIRS: &[(&str, &str)] = &[
    (
        "http://schemas.openxmlformats.org/wordprocessingml/2006/main",
        "http://purl.oclc.org/ooxml/wordprocessingml/main",
    ),
    (
        "http://schemas.openxmlformats.org/drawingml/2006/main",
        "http://purl.oclc.org/ooxml/drawingml/main",
    ),
    (
        "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing",
        "http://purl.oclc.org/ooxml/drawingml/wordprocessingDrawing",
    ),
    (
        "http://schemas.openxmlformats.org/drawingml/2006/picture",
        "http://purl.oclc.org/ooxml/drawingml/picture",
    ),
    (
        "http://schemas.openxmlformats.org/drawingml/2006/chart",
        "http://purl.oclc.org/ooxml/drawingml/chart",
    ),
    (
        "http://schemas.openxmlformats.org/officeDocument/2006/math",
        "http://purl.oclc.org/ooxml/officeDocument/math",
    ),
    (
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships",
        "http://purl.oclc.org/ooxml/officeDocument/relationships",
    ),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExternalTargetRisk {
    SafeWebHttps,
    PlainHttp,
    MailtoOrTel,
    ForbiddenFileOrUnc,
    ForbiddenPrivateNetwork,
    ForbiddenScriptScheme,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelationshipGraphAudit {
    pub total_relationships: usize,
    pub internal_edges: usize,
    pub external_edges: usize,
    pub strict_conformance_edges: usize,
    pub dangling_targets: Vec<(String, String, String)>,
    pub orphan_parts: Vec<String>,
    pub cycle_detected: bool,
}

pub fn owner_part_from_rels_path(rels_part: &str) -> String {
    if rels_part == "_rels/.rels" {
        return String::new();
    }
    if let Some(idx) = rels_part.rfind("_rels/") {
        let dir = &rels_part[..idx];
        let tail = &rels_part[idx + 6..];
        if let Some(base) = tail.strip_suffix(".rels") {
            return format!("{}{}", dir, base);
        }
    }
    String::new()
}

pub fn rels_path_for_owner_part(owner_part: &str) -> String {
    let trimmed = owner_part.trim_start_matches('/');
    if trimmed.is_empty() {
        return String::from("_rels/.rels");
    }
    match trimmed.rfind('/') {
        Some(slash) => format!("{}/_rels/{}.rels", &trimmed[..slash], &trimmed[slash + 1..]),
        None => format!("_rels/{}.rels", trimmed),
    }
}

pub fn resolve_opc_relative_target(owner_part: &str, target: &str) -> Result<String, OpcError> {
    let clean_target = target.split('#').next().unwrap_or(target).trim();
    if clean_target.is_empty() {
        return Ok(owner_part.trim_start_matches('/').to_string());
    }
    let decoded = percent_decode_utf8(clean_target);
    let mut stack: Vec<&str> = Vec::new();
    if !decoded.starts_with('/') {
        let owner_norm = owner_part.trim_start_matches('/');
        if let Some(slash) = owner_norm.rfind('/') {
            for seg in owner_norm[..slash].split('/') {
                if !seg.is_empty() {
                    stack.push(seg);
                }
            }
        }
    }
    for seg in decoded.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            if stack.pop().is_none() {
                return Err(OpcError::PathTraversalOrInvalidName(target.to_string()));
            }
        } else {
            stack.push(seg);
        }
    }
    if stack.is_empty() {
        return Err(OpcError::PathTraversalOrInvalidName(target.to_string()));
    }
    Ok(stack.join("/"))
}

pub fn make_opc_relative_target(from_owner_part: &str, to_target_part: &str) -> String {
    let owner_clean = from_owner_part.trim_start_matches('/');
    let target_clean = to_target_part.trim_start_matches('/');
    let owner_dir: Vec<&str> = match owner_clean.rfind('/') {
        Some(slash) => owner_clean[..slash]
            .split('/')
            .filter(|s| !s.is_empty())
            .collect(),
        None => Vec::new(),
    };
    let target_segs: Vec<&str> = target_clean.split('/').filter(|s| !s.is_empty()).collect();

    let mut common = 0usize;
    while common < owner_dir.len()
        && common < target_segs.len().saturating_sub(1)
        && owner_dir[common] == target_segs[common]
    {
        common += 1;
    }

    let mut rel_parts: Vec<&str> = vec![".."; owner_dir.len().saturating_sub(common)];
    rel_parts.extend_from_slice(&target_segs[common..]);
    rel_parts.join("/")
}

pub fn translate_rel_type_strict_to_transitional(rel_type: &str) -> String {
    if let Some(rest) = rel_type.strip_prefix(STRICT_REL_PREFIX) {
        format!("{}{}", TRANSITIONAL_REL_PREFIX, rest)
    } else {
        rel_type.to_string()
    }
}

pub fn translate_rel_type_transitional_to_strict(rel_type: &str) -> String {
    if let Some(rest) = rel_type.strip_prefix(TRANSITIONAL_REL_PREFIX) {
        format!("{}{}", STRICT_REL_PREFIX, rest)
    } else {
        rel_type.to_string()
    }
}

pub fn translate_xml_namespaces_strict_to_transitional(xml: &str) -> String {
    let mut out = xml.to_string();
    for &(trans, strict) in TRANSITIONAL_NS_PAIRS {
        if out.contains(strict) {
            out = out.replace(strict, trans);
        }
    }
    out
}

pub fn translate_xml_namespaces_transitional_to_strict(xml: &str) -> String {
    let mut out = xml.to_string();
    for &(trans, strict) in TRANSITIONAL_NS_PAIRS {
        if out.contains(trans) {
            out = out.replace(trans, strict);
        }
    }
    out
}

pub fn classify_external_target_risk(target: &str) -> ExternalTargetRisk {
    let t = target.trim();
    let lower = t.to_ascii_lowercase();
    if lower.starts_with("javascript:")
        || lower.starts_with("vbscript:")
        || lower.starts_with("data:")
        || lower.starts_with("mhtml:")
    {
        return ExternalTargetRisk::ForbiddenScriptScheme;
    }
    if lower.starts_with("file:")
        || lower.starts_with("\\\\")
        || lower.starts_with("//")
        || lower.starts_with("smb:")
    {
        return ExternalTargetRisk::ForbiddenFileOrUnc;
    }
    if lower.starts_with("mailto:") || lower.starts_with("tel:") {
        return ExternalTargetRisk::MailtoOrTel;
    }
    if let Some(after_scheme) = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"))
    {
        let host = after_scheme
            .split(&['/', ':', '?', '#'][..])
            .next()
            .unwrap_or("");
        if is_private_or_loopback_host(host) {
            return ExternalTargetRisk::ForbiddenPrivateNetwork;
        }
        if lower.starts_with("https://") {
            return ExternalTargetRisk::SafeWebHttps;
        }
        return ExternalTargetRisk::PlainHttp;
    }
    ExternalTargetRisk::SafeWebHttps
}

fn is_private_or_loopback_host(host: &str) -> bool {
    if host == "localhost"
        || host == "127.0.0.1"
        || host == "::1"
        || host == "[::1]"
        || host == "0.0.0.0"
        || host == "169.254.169.254"
        || host.ends_with(".internal")
        || host.ends_with(".local")
    {
        return true;
    }
    if host.starts_with("127.")
        || host.starts_with("10.")
        || host.starts_with("192.168.")
        || host.starts_with("169.254.")
    {
        return true;
    }
    if let Some(rest) = host.strip_prefix("172.") {
        if let Some(second_str) = rest.split('.').next() {
            if let Ok(second) = second_str.parse::<u8>() {
                if (16..=31).contains(&second) {
                    return true;
                }
            }
        }
    }
    false
}

pub fn analyze_package_relationship_graph(pkg: &OpcPackage) -> RelationshipGraphAudit {
    let mut total = 0usize;
    let mut internal = 0usize;
    let mut external = 0usize;
    let mut strict_edges = 0usize;
    let mut dangling = Vec::new();
    let mut adj: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut reachable: BTreeSet<String> = BTreeSet::new();

    for (rels_path, store) in &pkg.rels {
        let owner = owner_part_from_rels_path(rels_path);
        for rel in store.by_id.values() {
            total += 1;
            if rel.rel_type.starts_with(STRICT_REL_PREFIX) {
                strict_edges += 1;
            }
            if rel.is_external {
                external += 1;
                continue;
            }
            internal += 1;
            match resolve_opc_relative_target(&owner, &rel.target) {
                Ok(resolved) => {
                    let exists = pkg.entries.contains_key(&resolved)
                        || pkg
                            .entries
                            .keys()
                            .any(|k| k.eq_ignore_ascii_case(&resolved));
                    if !exists {
                        dangling.push((rels_path.clone(), rel.id.0.clone(), resolved));
                    } else {
                        reachable.insert(resolved.clone());
                        adj.entry(owner.clone()).or_default().push(resolved);
                    }
                }
                Err(_) => {
                    dangling.push((rels_path.clone(), rel.id.0.clone(), rel.target.clone()));
                }
            }
        }
    }

    let mut orphans = Vec::new();
    for part_name in pkg.entries.keys() {
        if part_name.eq_ignore_ascii_case("[Content_Types].xml") || part_name.ends_with(".rels") {
            continue;
        }
        let hit = reachable.contains(part_name)
            || reachable.iter().any(|r| r.eq_ignore_ascii_case(part_name));
        if !hit {
            orphans.push(part_name.clone());
        }
    }

    let cycle_detected = detect_directed_cycle(&adj);

    RelationshipGraphAudit {
        total_relationships: total,
        internal_edges: internal,
        external_edges: external,
        strict_conformance_edges: strict_edges,
        dangling_targets: dangling,
        orphan_parts: orphans,
        cycle_detected,
    }
}

fn detect_directed_cycle(adj: &BTreeMap<String, Vec<String>>) -> bool {
    let mut state: BTreeMap<&str, u8> = BTreeMap::new();
    for node in adj.keys() {
        if dfs_cycle(node.as_str(), adj, &mut state) {
            return true;
        }
    }
    false
}

fn dfs_cycle<'a>(
    node: &'a str,
    adj: &'a BTreeMap<String, Vec<String>>,
    state: &mut BTreeMap<&'a str, u8>,
) -> bool {
    match state.get(node).copied().unwrap_or(0) {
        1 => return true,
        2 => return false,
        _ => {}
    }
    state.insert(node, 1);
    if let Some(neighbors) = adj.get(node) {
        for next in neighbors {
            if dfs_cycle(next.as_str(), adj, state) {
                return true;
            }
        }
    }
    state.insert(node, 2);
    false
}

fn percent_decode_utf8(input: &str) -> String {
    if !input.contains('%') {
        return input.to_string();
    }
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_nibble(bytes[i + 1]), hex_nibble(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}
