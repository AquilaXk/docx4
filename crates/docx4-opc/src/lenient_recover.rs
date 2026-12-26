// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::{BTreeMap, BTreeSet};

use docx4_xml::XmlLimits;

use crate::{
    crc32_ieee, zip64_preflight::sanitize_and_validate_zip_path, zlib_ffi, ContentTypesManifest,
    EntryPayload, OpcError, OpcPackage, PackageLimits, RelStore,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecoveryIssueKind {
    MissingCentralDirectory,
    CrcMismatchAccepted,
    TruncatedEntrySkipped,
    SynthesizedContentTypes,
    SynthesizedRootRels,
    InvalidXmlPartDropped,
    /// A later local header repeated an earlier part name (ASCII
    /// case-insensitively); the first occurrence was kept.
    DuplicateEntrySkipped,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveryWarning {
    pub kind: RecoveryIssueKind,
    pub part_name: Option<String>,
    pub detail: String,
}

#[derive(Debug, Clone)]
pub struct RecoveredPackageOutcome {
    pub package: OpcPackage,
    pub warnings: Vec<RecoveryWarning>,
    pub used_local_header_salvage: bool,
}

pub fn open_package_lenient(
    raw_bytes: &[u8],
    limits: &PackageLimits,
) -> Result<RecoveredPackageOutcome, OpcError> {
    if let Ok(pkg) = OpcPackage::open(raw_bytes, limits) {
        return Ok(RecoveredPackageOutcome {
            package: pkg,
            warnings: Vec::new(),
            used_local_header_salvage: false,
        });
    }

    let mut warnings = Vec::new();
    warnings.push(RecoveryWarning {
        kind: RecoveryIssueKind::MissingCentralDirectory,
        part_name: None,
        detail: String::from(
            "strict central directory open failed; scanning PK local file headers",
        ),
    });

    let salvaged_parts = scan_local_headers_for_parts(raw_bytes, limits, &mut warnings)?;
    if salvaged_parts.is_empty() {
        return Err(OpcError::NotAZipArchive);
    }

    assemble_recovered_opc_package(salvaged_parts, limits, warnings)
}

fn scan_local_headers_for_parts(
    data: &[u8],
    limits: &PackageLimits,
    warnings: &mut Vec<RecoveryWarning>,
) -> Result<BTreeMap<String, Vec<u8>>, OpcError> {
    let mut parts: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut folded_names: BTreeSet<String> = BTreeSet::new();
    let mut total_uncomp = 0usize;
    let mut pos = 0usize;

    while pos + 30 <= data.len() {
        let next_rel = match find_local_header_magic(&data[pos..]) {
            Some(r) => r,
            None => break,
        };
        let hdr = pos + next_rel;
        if hdr + 30 > data.len() {
            break;
        }
        let gp_flags = u16::from_le_bytes([data[hdr + 6], data[hdr + 7]]);
        let method = u16::from_le_bytes([data[hdr + 8], data[hdr + 9]]);
        let crc_expect = u32::from_le_bytes([
            data[hdr + 14],
            data[hdr + 15],
            data[hdr + 16],
            data[hdr + 17],
        ]);
        let comp_sz = u32::from_le_bytes([
            data[hdr + 18],
            data[hdr + 19],
            data[hdr + 20],
            data[hdr + 21],
        ]) as usize;
        let name_len = u16::from_le_bytes([data[hdr + 26], data[hdr + 27]]) as usize;
        let extra_len = u16::from_le_bytes([data[hdr + 28], data[hdr + 29]]) as usize;

        let name_start = hdr + 30;
        let data_start = name_start + name_len + extra_len;
        if data_start > data.len() {
            warnings.push(RecoveryWarning {
                kind: RecoveryIssueKind::TruncatedEntrySkipped,
                part_name: None,
                detail: format!("local header at byte {} truncated before payload", hdr),
            });
            break;
        }

        let raw_name = match std::str::from_utf8(&data[name_start..name_start + name_len]) {
            Ok(s) => s,
            Err(_) => {
                pos = hdr + 4;
                continue;
            }
        };
        if raw_name.ends_with('/') {
            pos = data_start;
            continue;
        }
        let norm_name = match sanitize_and_validate_zip_path(raw_name) {
            Ok(n) => n,
            Err(_) => {
                pos = data_start;
                continue;
            }
        };

        let next_pk_rel = find_any_pk_signature(&data[data_start..]);
        let effective_comp_len = if comp_sz > 0 && data_start + comp_sz <= data.len() {
            comp_sz
        } else if (gp_flags & 0x0008) != 0 || comp_sz == 0 || data_start + comp_sz > data.len() {
            next_pk_rel.unwrap_or(data.len() - data_start)
        } else {
            comp_sz
        };

        if data_start + effective_comp_len > data.len() {
            warnings.push(RecoveryWarning {
                kind: RecoveryIssueKind::TruncatedEntrySkipped,
                part_name: Some(norm_name),
                detail: String::from("compressed payload extends past archive EOF"),
            });
            pos = hdr + 4;
            continue;
        }

        let comp_slice = &data[data_start..data_start + effective_comp_len];
        let decoded_res = match method {
            0 => {
                if comp_slice.len() <= limits.max_part_uncompressed_bytes {
                    Ok(comp_slice.to_vec())
                } else {
                    Err(String::from(
                        "stored part exceeds max_part_uncompressed_bytes",
                    ))
                }
            }
            8 => salvage_deflate_slice(comp_slice, limits.max_part_uncompressed_bytes),
            _ => Err(format!("unsupported compression method {}", method)),
        };

        match decoded_res {
            Ok(bytes) => {
                if crc_expect != 0 && crc32_ieee(&bytes) != crc_expect {
                    warnings.push(RecoveryWarning {
                        kind: RecoveryIssueKind::CrcMismatchAccepted,
                        part_name: Some(norm_name.clone()),
                        detail: String::from("CRC-32 mismatch tolerated during lenient recovery"),
                    });
                }
                total_uncomp = total_uncomp.saturating_add(bytes.len());
                if total_uncomp > limits.max_total_uncompressed_bytes {
                    return Err(OpcError::TotalSizeLimitExceeded {
                        limit: limits.max_total_uncompressed_bytes,
                    });
                }
                if !folded_names.insert(norm_name.to_ascii_lowercase()) {
                    // Local-header salvage can meet nested archives (stored
                    // embeddings) or appended rewrites; the earliest header is
                    // the outer, original entry, so later collisions never
                    // replace it.
                    warnings.push(RecoveryWarning {
                        kind: RecoveryIssueKind::DuplicateEntrySkipped,
                        part_name: Some(norm_name),
                        detail: String::from("part name repeats an earlier entry; kept the first"),
                    });
                    pos = (data_start + effective_comp_len).max(hdr + 4);
                    continue;
                }
                parts.insert(norm_name, bytes);
                if parts.len() > limits.max_entries {
                    return Err(OpcError::EntryFlood {
                        count: parts.len(),
                        limit: limits.max_entries,
                    });
                }
            }
            Err(reason) => {
                warnings.push(RecoveryWarning {
                    kind: RecoveryIssueKind::TruncatedEntrySkipped,
                    part_name: Some(norm_name),
                    detail: reason,
                });
            }
        }

        pos = (data_start + effective_comp_len).max(hdr + 4);
    }

    Ok(parts)
}

fn find_local_header_magic(haystack: &[u8]) -> Option<usize> {
    haystack
        .windows(4)
        .position(|w| w == [0x50, 0x4B, 0x03, 0x04])
}

fn find_any_pk_signature(haystack: &[u8]) -> Option<usize> {
    haystack.windows(4).position(|w| {
        w == [0x50, 0x4B, 0x03, 0x04]
            || w == [0x50, 0x4B, 0x01, 0x02]
            || w == [0x50, 0x4B, 0x05, 0x06]
            || w == [0x50, 0x4B, 0x07, 0x08]
    })
}

fn salvage_deflate_slice(comp_slice: &[u8], max_out: usize) -> Result<Vec<u8>, String> {
    if let Ok(full) = zlib_ffi::inflate_raw_bounded(comp_slice, max_out) {
        return Ok(full);
    }
    let mut hi = comp_slice.len();
    while hi > 2 {
        hi -= 1;
        if let Ok(trimmed) = zlib_ffi::inflate_raw_bounded(&comp_slice[..hi], max_out) {
            if !trimmed.is_empty() {
                return Ok(trimmed);
            }
        }
        if comp_slice.len() - hi > 64 {
            break;
        }
    }
    Err(String::from("deflate stream unrecoverable"))
}

fn assemble_recovered_opc_package(
    mut parts: BTreeMap<String, Vec<u8>>,
    limits: &PackageLimits,
    mut warnings: Vec<RecoveryWarning>,
) -> Result<RecoveredPackageOutcome, OpcError> {
    if !parts.contains_key("word/document.xml") {
        let alt_main = parts
            .keys()
            .find(|k| k.ends_with("/document.xml") || k.ends_with("document2.xml"))
            .cloned();
        if alt_main.is_none() {
            return Err(OpcError::NotAZipArchive);
        }
    }

    if !parts.contains_key("[Content_Types].xml") {
        let synth_ct = synthesize_content_types_xml(&parts);
        parts.insert(String::from("[Content_Types].xml"), synth_ct);
        warnings.push(RecoveryWarning {
            kind: RecoveryIssueKind::SynthesizedContentTypes,
            part_name: Some(String::from("[Content_Types].xml")),
            detail: String::from(
                "reconstructed missing [Content_Types].xml from recovered part names",
            ),
        });
    }

    if !parts.contains_key("_rels/.rels") {
        let main_doc = if parts.contains_key("word/document.xml") {
            String::from("word/document.xml")
        } else {
            parts
                .keys()
                .find(|k| k.ends_with("document.xml"))
                .cloned()
                .unwrap_or_else(|| String::from("word/document.xml"))
        };
        let synth_rels = synthesize_root_rels_xml(&main_doc);
        parts.insert(String::from("_rels/.rels"), synth_rels);
        warnings.push(RecoveryWarning {
            kind: RecoveryIssueKind::SynthesizedRootRels,
            part_name: Some(String::from("_rels/.rels")),
            detail: format!("reconstructed missing _rels/.rels pointing to {}", main_doc),
        });
    }

    let xml_limits = XmlLimits::default();
    let mut entries = BTreeMap::new();
    let mut rels = BTreeMap::new();
    let mut content_types = None;

    for (name, bytes) in parts {
        if limits.block_macros && (name.ends_with(".bin") && name.contains("vbaProject")) {
            continue;
        }
        if name.eq_ignore_ascii_case("[Content_Types].xml") {
            if let Ok(ct) = ContentTypesManifest::parse_xml(&bytes, &xml_limits) {
                content_types = Some(ct);
            }
        } else if name.ends_with(".rels") {
            if let Ok(rs) = RelStore::parse_rels_xml_with_opts(&name, &bytes, &xml_limits, true) {
                rels.insert(name.clone(), rs);
            } else {
                warnings.push(RecoveryWarning {
                    kind: RecoveryIssueKind::InvalidXmlPartDropped,
                    part_name: Some(name.clone()),
                    detail: String::from("dropped malformed .rels XML during recovery"),
                });
                continue;
            }
        } else if name.ends_with(".xml")
            && name != "word/document.xml"
            && docx4_xml::parse_xml_bytes(&bytes, &xml_limits).is_err()
        {
            warnings.push(RecoveryWarning {
                kind: RecoveryIssueKind::InvalidXmlPartDropped,
                part_name: Some(name.clone()),
                detail: String::from("dropped non-essential malformed XML sidecar part"),
            });
            continue;
        }
        entries.insert(name, EntryPayload::DirtyUncompressed(bytes));
    }

    Ok(RecoveredPackageOutcome {
        package: OpcPackage {
            entries,
            rels,
            content_types,
        },
        warnings,
        used_local_header_salvage: true,
    })
}

pub fn synthesize_content_types_xml(parts: &BTreeMap<String, Vec<u8>>) -> Vec<u8> {
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
<Default Extension=\"xml\" ContentType=\"application/xml\"/>\
<Default Extension=\"png\" ContentType=\"image/png\"/>\
<Default Extension=\"jpeg\" ContentType=\"image/jpeg\"/>\
<Default Extension=\"jpg\" ContentType=\"image/jpeg\"/>",
    );
    for name in parts.keys() {
        let ct = match name.as_str() {
            "word/document.xml" => Some(
                "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml",
            ),
            "word/styles.xml" => {
                Some("application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml")
            }
            "word/settings.xml" => {
                Some("application/vnd.openxmlformats-officedocument.wordprocessingml.settings+xml")
            }
            "word/numbering.xml" => {
                Some("application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml")
            }
            "word/fontTable.xml" => {
                Some("application/vnd.openxmlformats-officedocument.wordprocessingml.fontTable+xml")
            }
            "word/footnotes.xml" => {
                Some("application/vnd.openxmlformats-officedocument.wordprocessingml.footnotes+xml")
            }
            "word/endnotes.xml" => {
                Some("application/vnd.openxmlformats-officedocument.wordprocessingml.endnotes+xml")
            }
            "word/comments.xml" => {
                Some("application/vnd.openxmlformats-officedocument.wordprocessingml.comments+xml")
            }
            _ => None,
        };
        if let Some(mime) = ct {
            xml.push_str(&format!(
                "<Override PartName=\"/{}\" ContentType=\"{}\"/>",
                name, mime
            ));
        }
    }
    xml.push_str("</Types>");
    xml.into_bytes()
}

pub fn synthesize_root_rels_xml(main_doc_part: &str) -> Vec<u8> {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"{}\"/>\
</Relationships>",
        main_doc_part
    )
    .into_bytes()
}
