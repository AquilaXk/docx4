use crate::part_graph::base_dir_for_part;
use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::OpcPackage;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PackUriAnomaly {
    EmptyPartName,
    TrailingSlashDirectory,
    BackslashSeparator,
    WindowsDrivePrefix,
    UncNetworkPath,
    UnescapedControlOrSpace,
    InvalidPercentEncoding,
    EscapedSlashInSegment,
    DotSegmentEscapeRoot,
    FragmentInPartName,
    QueryInInternalTarget,
    DuplicateConsecutiveSlashes,
    NonAsciiUnnormalizedCaseCollision,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UriResolutionAudit {
    pub inspected_part_names: usize,
    pub inspected_internal_targets: usize,
    pub inspected_external_targets: usize,
    pub canonical_part_map: BTreeMap<String, String>,
    pub part_name_anomalies: Vec<(String, PackUriAnomaly)>,
    pub target_anomalies: Vec<(String, String, PackUriAnomaly)>,
}

pub fn decode_percent_encoded_utf8(input: &str) -> Result<String, PackUriAnomaly> {
    let bytes = input.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return Err(PackUriAnomaly::InvalidPercentEncoding);
            }
            let hi = hex_nibble(bytes[i + 1]).ok_or(PackUriAnomaly::InvalidPercentEncoding)?;
            let lo = hex_nibble(bytes[i + 2]).ok_or(PackUriAnomaly::InvalidPercentEncoding)?;
            let decoded = (hi << 4) | lo;
            if decoded == b'/' || decoded == b'\\' {
                return Err(PackUriAnomaly::EscapedSlashInSegment);
            }
            out.push(decoded);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).map_err(|_| PackUriAnomaly::InvalidPercentEncoding)
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

pub fn inspect_opc_part_name_syntax(raw_name: &str) -> Vec<PackUriAnomaly> {
    let mut anomalies = Vec::new();
    if raw_name.is_empty() {
        anomalies.push(PackUriAnomaly::EmptyPartName);
        return anomalies;
    }
    if raw_name.ends_with('/') {
        anomalies.push(PackUriAnomaly::TrailingSlashDirectory);
    }
    if raw_name.contains('\\') {
        anomalies.push(PackUriAnomaly::BackslashSeparator);
    }
    if raw_name.contains("//") {
        anomalies.push(PackUriAnomaly::DuplicateConsecutiveSlashes);
    }
    if raw_name.contains('#') {
        anomalies.push(PackUriAnomaly::FragmentInPartName);
    }
    if has_windows_drive_prefix(raw_name) {
        anomalies.push(PackUriAnomaly::WindowsDrivePrefix);
    }
    for ch in raw_name.chars() {
        if ch.is_control() {
            anomalies.push(PackUriAnomaly::UnescapedControlOrSpace);
            break;
        }
    }
    if let Err(err) = decode_percent_encoded_utf8(raw_name) {
        anomalies.push(err);
    }
    for seg in raw_name.trim_start_matches('/').split('/') {
        if seg == "." || seg == ".." {
            anomalies.push(PackUriAnomaly::DotSegmentEscapeRoot);
            break;
        }
    }
    anomalies
}

fn has_windows_drive_prefix(s: &str) -> bool {
    let trimmed = s.trim_start_matches('/');
    let b = trimmed.as_bytes();
    b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':'
}

pub fn resolve_pack_relative_target(
    base_dir: &str,
    raw_target: &str,
) -> Result<String, PackUriAnomaly> {
    if raw_target.is_empty() {
        return Err(PackUriAnomaly::EmptyPartName);
    }
    if raw_target.starts_with("//") || raw_target.starts_with("\\\\") {
        return Err(PackUriAnomaly::UncNetworkPath);
    }
    if raw_target.contains('\\') {
        return Err(PackUriAnomaly::BackslashSeparator);
    }
    if has_windows_drive_prefix(raw_target) || raw_target.to_ascii_lowercase().starts_with("file:")
    {
        return Err(PackUriAnomaly::WindowsDrivePrefix);
    }
    let without_frag = match raw_target.find('#') {
        Some(idx) => &raw_target[..idx],
        None => raw_target,
    };
    if without_frag.contains('?') {
        return Err(PackUriAnomaly::QueryInInternalTarget);
    }
    let decoded = decode_percent_encoded_utf8(without_frag)?;
    let mut stack: Vec<&str> = Vec::new();
    if !decoded.starts_with('/') && !base_dir.is_empty() {
        for seg in base_dir.trim_matches('/').split('/') {
            if !seg.is_empty() {
                stack.push(seg);
            }
        }
    }
    for seg in decoded.trim_start_matches('/').split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            if stack.pop().is_none() {
                return Err(PackUriAnomaly::DotSegmentEscapeRoot);
            }
        } else {
            stack.push(seg);
        }
    }
    if stack.is_empty() {
        return Err(PackUriAnomaly::EmptyPartName);
    }
    Ok(stack.join("/"))
}

pub fn validate_external_uri_syntax(target: &str) -> Option<PackUriAnomaly> {
    let trimmed = target.trim();
    if trimmed.is_empty() {
        return Some(PackUriAnomaly::EmptyPartName);
    }
    if trimmed.starts_with("\\\\") || trimmed.starts_with("//") {
        return Some(PackUriAnomaly::UncNetworkPath);
    }
    if has_windows_drive_prefix(trimmed) {
        return Some(PackUriAnomaly::WindowsDrivePrefix);
    }
    if trimmed.chars().any(|c| c.is_control()) {
        return Some(PackUriAnomaly::UnescapedControlOrSpace);
    }
    None
}

pub(crate) fn audit_package_uri_resolution(
    pkg: &OpcPackage,
    strict_mode: bool,
    rep: &mut ValidationReport,
) -> UriResolutionAudit {
    let mut audit = UriResolutionAudit::default();
    let mut case_folded_seen: BTreeMap<String, String> = BTreeMap::new();
    let known_parts: BTreeSet<String> = pkg.entries.keys().cloned().collect();

    for part_name in pkg.entries.keys() {
        audit.inspected_part_names += 1;
        let anomalies = inspect_opc_part_name_syntax(part_name);
        for anom in anomalies {
            let tier = match anom {
                PackUriAnomaly::BackslashSeparator
                | PackUriAnomaly::DotSegmentEscapeRoot
                | PackUriAnomaly::WindowsDrivePrefix
                | PackUriAnomaly::EscapedSlashInSegment => WordConformanceTier::OpenRefusedFatal,
                _ => {
                    if strict_mode {
                        WordConformanceTier::EditRefusedCorrupt
                    } else {
                        WordConformanceTier::Warning
                    }
                }
            };
            rep.push(
                "OPC_URI_PARTNAME_SYNTAX",
                tier,
                Some(part_name.clone()),
                format!(
                    "part name '{}' violated ECMA-376 Part 2 URI syntax ({:?})",
                    part_name, anom
                ),
            );
            audit.part_name_anomalies.push((part_name.clone(), anom));
        }

        let decoded_norm = decode_percent_encoded_utf8(part_name)
            .unwrap_or_else(|_| part_name.clone())
            .to_lowercase();
        if let Some(prev) = case_folded_seen.insert(decoded_norm.clone(), part_name.clone()) {
            if prev != *part_name {
                audit.part_name_anomalies.push((
                    part_name.clone(),
                    PackUriAnomaly::NonAsciiUnnormalizedCaseCollision,
                ));
                rep.push(
                    "OPC_URI_EQUIVALENCE_COLLISION",
                    WordConformanceTier::OpenRefusedFatal,
                    Some(part_name.clone()),
                    format!(
                        "percent-decoded case-equivalent part name collides with '{}'",
                        prev
                    ),
                );
            }
        }
        audit
            .canonical_part_map
            .insert(part_name.clone(), decoded_norm);
    }

    for (rels_name, rel_set) in &pkg.rels {
        let base_dir = owner_base_dir_from_rels(rels_name);
        for rel in rel_set.by_id.values() {
            if rel.is_external {
                audit.inspected_external_targets += 1;
                if let Some(anom) = validate_external_uri_syntax(&rel.target) {
                    audit.target_anomalies.push((
                        rels_name.clone(),
                        rel.id.0.clone(),
                        anom.clone(),
                    ));
                    let tier = match anom {
                        PackUriAnomaly::UncNetworkPath | PackUriAnomaly::WindowsDrivePrefix => {
                            if strict_mode {
                                WordConformanceTier::EditRefusedCorrupt
                            } else {
                                WordConformanceTier::Warning
                            }
                        }
                        _ => WordConformanceTier::Warning,
                    };
                    rep.push(
                        "REL_EXTERNAL_URI_ANOMALY",
                        tier,
                        Some(rels_name.clone()),
                        format!(
                            "external relationship '{}' Target '{}' raised {:?}",
                            rel.id.0, rel.target, anom
                        ),
                    );
                }
            } else {
                audit.inspected_internal_targets += 1;
                if rel.target.contains('\\') {
                    audit.target_anomalies.push((
                        rels_name.clone(),
                        rel.id.0.clone(),
                        PackUriAnomaly::BackslashSeparator,
                    ));
                    rep.push(
                        "REL_INTERNAL_BACKSLASH_URI",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some(rels_name.clone()),
                        format!(
                            "internal relationship '{}' uses backslash in Target '{}'",
                            rel.id.0, rel.target
                        ),
                    );
                }
                match resolve_pack_relative_target(&base_dir, &rel.target) {
                    Ok(resolved) => {
                        if !known_parts.contains(&resolved) {
                            let case_hit = known_parts
                                .iter()
                                .find(|p| p.eq_ignore_ascii_case(&resolved))
                                .cloned();
                            if let Some(actual_cased) = case_hit {
                                rep.push(
                                    "REL_TARGET_CASE_MISMATCH",
                                    if strict_mode {
                                        WordConformanceTier::EditRefusedCorrupt
                                    } else {
                                        WordConformanceTier::Warning
                                    },
                                    Some(rels_name.clone()),
                                    format!(
                                        "relationship '{}' resolves to '{}' differing in case from archive entry '{}'",
                                        rel.id.0, resolved, actual_cased
                                    ),
                                );
                            }
                        }
                    }
                    Err(anom) => {
                        audit.target_anomalies.push((
                            rels_name.clone(),
                            rel.id.0.clone(),
                            anom.clone(),
                        ));
                        rep.push(
                            "REL_INTERNAL_URI_INVALID",
                            WordConformanceTier::EditRefusedCorrupt,
                            Some(rels_name.clone()),
                            format!(
                                "internal relationship '{}' Target '{}' failed pack URI resolution ({:?})",
                                rel.id.0, rel.target, anom
                            ),
                        );
                    }
                }
            }
        }
    }

    audit
}

fn owner_base_dir_from_rels(rels_name: &str) -> String {
    if rels_name == "_rels/.rels" {
        return String::new();
    }
    if let Some(idx) = rels_name.rfind("/_rels/") {
        return base_dir_for_part(&format!("{}/x", &rels_name[..idx]));
    }
    String::new()
}
