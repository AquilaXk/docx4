// SPDX-License-Identifier: MIT OR Apache-2.0
//! Rich contextual `OpcDiagnostic` span reporting (part path, byte offset, line/col, element path,
//! recovery hint) and Fail-Closed ZIP/OPC bounds verification without panicking on hostile archives.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::{crc32_ieee, OpcError, OpcPackage, PackageLimits};

/// Severity level for an OPC structural or security diagnostic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DiagnosticSeverity {
    Info,
    Warning,
    Error,
}

impl DiagnosticSeverity {
    /// Returns the uppercase canonical severity label.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Info => "INFO",
            Self::Warning => "WARN",
            Self::Error => "ERROR",
        }
    }
}

/// Strongly typed machine-readable diagnostic identifier for OPC/ZIP validation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DiagnosticCode {
    NotAZipArchive,
    TruncatedZipHeader,
    EntryLimitExceeded,
    PartSizeLimitExceeded,
    TotalSizeLimitExceeded,
    CompressionRatioBomb,
    OverlappingZipEntryRange,
    PathTraversalOrInvalidName,
    DuplicatePartName,
    DuplicateCaseInsensitivePart,
    MacroContentForbidden,
    ActiveScriptForbidden,
    InvalidMediaMagic,
    UnsupportedCompressionMethod,
    DecompressionFailed,
    Crc32Mismatch,
    EncryptedEntryForbidden,
    ForbiddenExternalRelationship,
    DanglingRelationshipTarget,
    RelationshipCycleDetected,
    OrphanUnreferencedPart,
    MissingContentTypeMapping,
    XmlParseFailure,
    SignatureDigestMismatch,
}

impl DiagnosticCode {
    /// Returns a stable uppercase diagnostic code string (e.g. `OPC_ZIP_BOMB`).
    pub const fn code_str(self) -> &'static str {
        match self {
            Self::NotAZipArchive => "OPC_NOT_A_ZIP",
            Self::TruncatedZipHeader => "OPC_ZIP_TRUNCATED",
            Self::EntryLimitExceeded => "OPC_ENTRY_LIMIT",
            Self::PartSizeLimitExceeded => "OPC_PART_SIZE_LIMIT",
            Self::TotalSizeLimitExceeded => "OPC_TOTAL_SIZE_LIMIT",
            Self::CompressionRatioBomb => "OPC_ZIP_BOMB",
            Self::OverlappingZipEntryRange => "OPC_ZIP_OVERLAP",
            Self::PathTraversalOrInvalidName => "OPC_PATH_TRAVERSAL",
            Self::DuplicatePartName => "OPC_DUPLICATE_PART",
            Self::DuplicateCaseInsensitivePart => "OPC_CASE_COLLISION",
            Self::MacroContentForbidden => "OPC_MACRO_FORBIDDEN",
            Self::ActiveScriptForbidden => "OPC_SCRIPT_FORBIDDEN",
            Self::InvalidMediaMagic => "OPC_MEDIA_MAGIC",
            Self::UnsupportedCompressionMethod => "OPC_UNSUPPORTED_METHOD",
            Self::DecompressionFailed => "OPC_DECOMPRESS_FAIL",
            Self::Crc32Mismatch => "OPC_CRC_MISMATCH",
            Self::EncryptedEntryForbidden => "OPC_ENCRYPTED_ZIP",
            Self::ForbiddenExternalRelationship => "OPC_EXTERNAL_REL",
            Self::DanglingRelationshipTarget => "OPC_DANGLING_REL",
            Self::RelationshipCycleDetected => "OPC_REL_CYCLE",
            Self::OrphanUnreferencedPart => "OPC_ORPHAN_PART",
            Self::MissingContentTypeMapping => "OPC_MISSING_CTYPE",
            Self::XmlParseFailure => "OPC_XML_ERROR",
            Self::SignatureDigestMismatch => "OPC_SIG_MISMATCH",
        }
    }
}

/// Rich contextual diagnostic pinpointing exact OPC part, byte offset, line/column, element path, and recovery hint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpcDiagnostic {
    pub code: DiagnosticCode,
    pub severity: DiagnosticSeverity,
    pub part_path: String,
    pub byte_offset: Option<usize>,
    pub line_col: Option<(usize, usize)>,
    pub element_path: Option<String>,
    pub message: String,
    pub recovery_hint: Option<String>,
}

impl OpcDiagnostic {
    /// Constructs a new diagnostic with required fields and optional location/hint metadata.
    pub fn new(
        code: DiagnosticCode,
        severity: DiagnosticSeverity,
        part_path: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            code,
            severity,
            part_path: part_path.into(),
            byte_offset: None,
            line_col: None,
            element_path: None,
            message: message.into(),
            recovery_hint: None,
        }
    }

    /// Attaches a byte offset within the archive or part.
    pub fn with_byte_offset(mut self, offset: usize) -> Self {
        self.byte_offset = Some(offset);
        self
    }

    /// Attaches 1-based `(line, col)` coordinates inside an XML part.
    pub fn with_line_col(mut self, line: usize, col: usize) -> Self {
        self.line_col = Some((line, col));
        self
    }

    /// Attaches an XPath-style element path (e.g. `/w:document/w:body/w:p[12]`).
    pub fn with_element_path(mut self, path: impl Into<String>) -> Self {
        self.element_path = Some(path.into());
        self
    }

    /// Attaches an actionable recovery hint for callers or repair tools.
    pub fn with_recovery_hint(mut self, hint: impl Into<String>) -> Self {
        self.recovery_hint = Some(hint.into());
        self
    }

    /// Converts an `OpcError` into a rich contextual `OpcDiagnostic` with default recovery guidance.
    pub fn from_opc_error(err: &OpcError, fallback_part: &str) -> Self {
        match err {
            OpcError::NotAZipArchive => Self::new(
                DiagnosticCode::NotAZipArchive,
                DiagnosticSeverity::Error,
                fallback_part,
                "Input bytes do not contain a valid ZIP End-of-Central-Directory record",
            )
            .with_recovery_hint("Verify file is a valid .docx/.zip container and not an encrypted OLE/CFB stream"),
            OpcError::EntryFlood { count, limit } => Self::new(
                DiagnosticCode::EntryLimitExceeded,
                DiagnosticSeverity::Error,
                fallback_part,
                format!("ZIP archive declares {count} entries exceeding cap {limit}"),
            )
            .with_recovery_hint("Reject archive or raise PackageLimits::max_entries only for trusted inputs"),
            OpcError::PartTooLarge { part, limit } => Self::new(
                DiagnosticCode::PartSizeLimitExceeded,
                DiagnosticSeverity::Error,
                part,
                format!("Uncompressed part exceeds limit of {limit} bytes"),
            )
            .with_recovery_hint("Check for oversized embedded media or zip-bomb payloads"),
            OpcError::TotalSizeLimitExceeded { limit } => Self::new(
                DiagnosticCode::TotalSizeLimitExceeded,
                DiagnosticSeverity::Error,
                fallback_part,
                format!("Cumulative uncompressed package size exceeds {limit} bytes"),
            )
            .with_recovery_hint("Inspect archive entry totals before extraction"),
            OpcError::CompressionRatioBomb { part, ratio } => Self::new(
                DiagnosticCode::CompressionRatioBomb,
                DiagnosticSeverity::Error,
                part,
                format!("Suspicious compression ratio {ratio}x exceeds fail-closed ceiling"),
            )
            .with_recovery_hint("Quarantine archive as a potential decompression bomb"),
            OpcError::PathTraversalOrInvalidName(name) => Self::new(
                DiagnosticCode::PathTraversalOrInvalidName,
                DiagnosticSeverity::Error,
                name,
                format!("Illegal OPC part path or Zip-Slip sequence in '{name}'"),
            )
            .with_recovery_hint("Normalize paths and reject '..' or absolute drive/root prefixes"),
            OpcError::DuplicatePartName(part) => Self::new(
                DiagnosticCode::DuplicatePartName,
                DiagnosticSeverity::Error,
                part,
                format!("Duplicate normalized OPC part '{part}'"),
            )
            .with_recovery_hint("Deduplicate ZIP entries before repacking"),
            OpcError::MacroContentForbidden(part) => Self::new(
                DiagnosticCode::MacroContentForbidden,
                DiagnosticSeverity::Error,
                part,
                format!("Macro-enabled part '{part}' blocked by policy"),
            )
            .with_recovery_hint("Strip vbaProject.bin and macroEnabled content types"),
            OpcError::ActiveScriptInAltChunk(part) => Self::new(
                DiagnosticCode::ActiveScriptForbidden,
                DiagnosticSeverity::Error,
                part,
                format!("Active script payload detected inside altChunk '{part}'"),
            )
            .with_recovery_hint("Sanitize HTML/MHT altChunk or remove embedded script tags"),
            OpcError::InvalidMediaMagicBytes { part, expected_mime } => Self::new(
                DiagnosticCode::InvalidMediaMagic,
                DiagnosticSeverity::Error,
                part,
                format!("Binary header does not match declared MIME '{expected_mime}'"),
            )
            .with_recovery_hint("Reconcile [Content_Types].xml extension/override with actual binary signature"),
            OpcError::UnsupportedCompressionMethod(m) => Self::new(
                DiagnosticCode::UnsupportedCompressionMethod,
                DiagnosticSeverity::Error,
                fallback_part,
                format!("Unsupported ZIP compression method {m} (only Store=0 and Deflate=8 allowed)"),
            )
            .with_recovery_hint("Recompress package using standard Deflate"),
            OpcError::DecompressionFailed(msg) => Self::new(
                DiagnosticCode::DecompressionFailed,
                DiagnosticSeverity::Error,
                fallback_part,
                format!("Deflate decompression failed: {msg}"),
            )
            .with_recovery_hint("Use lenient_recover only for forensic salvage of truncated streams"),
            OpcError::CrcMismatch { part } => Self::new(
                DiagnosticCode::Crc32Mismatch,
                DiagnosticSeverity::Error,
                part,
                format!("IEEE 802.3 CRC-32 mismatch for part '{part}'"),
            )
            .with_recovery_hint("Archive bytes are corrupted; verify transport checksum"),
            OpcError::ForbiddenExternalRelationship { rel_type, target } => Self::new(
                DiagnosticCode::ForbiddenExternalRelationship,
                DiagnosticSeverity::Error,
                fallback_part,
                format!("Blocked external relationship ({rel_type}) targeting '{target}'"),
            )
            .with_element_path("/Relationships/Relationship")
            .with_recovery_hint("Use word_reader_compatible() with quarantine_external_beacons=true to strip beacons"),
            OpcError::DanglingRelationshipTarget { source_rels, id, target } => Self::new(
                DiagnosticCode::DanglingRelationshipTarget,
                DiagnosticSeverity::Error,
                source_rels,
                format!("Relationship {id} points to missing internal target '{target}'"),
            )
            .with_element_path(format!("/Relationships/Relationship[@Id='{id}']"))
            .with_recovery_hint("Remove stale relationship or restore missing target part"),
            OpcError::EncryptedZipEntryForbidden(part) => Self::new(
                DiagnosticCode::EncryptedEntryForbidden,
                DiagnosticSeverity::Error,
                part,
                format!("ZIP-level encryption bit set on '{part}'"),
            )
            .with_recovery_hint("OOXML uses ECMA-376 OLE/CFB encryption, not ZIP-entry encryption"),
            OpcError::ArchiveLimitExceeded(msg) => Self::new(
                DiagnosticCode::EntryLimitExceeded,
                DiagnosticSeverity::Error,
                fallback_part,
                msg.clone(),
            )
            .with_recovery_hint("Inspect ZIP64 headers and entry bounds"),
            OpcError::Xml(xe) => Self::new(
                DiagnosticCode::XmlParseFailure,
                DiagnosticSeverity::Error,
                fallback_part,
                format!("XML parse error: {xe}"),
            )
            .with_recovery_hint("Validate XML well-formedness, namespace declarations, and entity limits"),
        }
    }

    /// Formats this diagnostic as a deterministic JSON object string.
    pub fn to_json(&self) -> String {
        let mut out = String::from("{");
        out.push_str(&format!(
            "\"code\":\"{}\",\"severity\":\"{}\",\"part\":\"{}\",\"message\":\"{}\"",
            self.code.code_str(),
            self.severity.as_str(),
            escape_json_str(&self.part_path),
            escape_json_str(&self.message)
        ));
        if let Some(off) = self.byte_offset {
            out.push_str(&format!(",\"byteOffset\":{off}"));
        }
        if let Some((line, col)) = self.line_col {
            out.push_str(&format!(",\"line\":{line},\"col\":{col}"));
        }
        if let Some(ep) = &self.element_path {
            out.push_str(&format!(",\"elementPath\":\"{}\"", escape_json_str(ep)));
        }
        if let Some(hint) = &self.recovery_hint {
            out.push_str(&format!(",\"recoveryHint\":\"{}\"", escape_json_str(hint)));
        }
        out.push('}');
        out
    }
}

impl fmt::Display for OpcDiagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "[{} {}] {}",
            self.severity.as_str(),
            self.code.code_str(),
            self.part_path
        )?;
        if let Some(off) = self.byte_offset {
            write!(f, "@0x{off:X}")?;
        }
        if let Some((l, c)) = self.line_col {
            write!(f, " ({l}:{c})")?;
        }
        if let Some(ep) = &self.element_path {
            write!(f, " <{ep}>")?;
        }
        write!(f, ": {}", self.message)?;
        if let Some(h) = &self.recovery_hint {
            write!(f, " [hint: {h}]")?;
        }
        Ok(())
    }
}

/// Aggregated report of all OPC/ZIP diagnostics collected during verification.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OpcDiagnosticReport {
    pub items: Vec<OpcDiagnostic>,
}

impl OpcDiagnosticReport {
    /// Appends a diagnostic to the report.
    pub fn push(&mut self, diag: OpcDiagnostic) {
        self.items.push(diag);
    }

    /// Returns `true` if at least one `Error`-level diagnostic is present.
    pub fn has_errors(&self) -> bool {
        self.items
            .iter()
            .any(|d| d.severity == DiagnosticSeverity::Error)
    }

    /// Returns the count of diagnostics at each severity level `(errors, warnings, infos)`.
    pub fn counts(&self) -> (usize, usize, usize) {
        let mut e = 0;
        let mut w = 0;
        let mut i = 0;
        for d in &self.items {
            match d.severity {
                DiagnosticSeverity::Error => e += 1,
                DiagnosticSeverity::Warning => w += 1,
                DiagnosticSeverity::Info => i += 1,
            }
        }
        (e, w, i)
    }

    /// Filters diagnostics affecting `part_path`.
    pub fn for_part<'a>(&'a self, part_path: &str) -> Vec<&'a OpcDiagnostic> {
        self.items
            .iter()
            .filter(|d| d.part_path == part_path)
            .collect()
    }

    /// Serializes the full report as deterministic JSON.
    pub fn to_json(&self) -> String {
        let (e, w, i) = self.counts();
        let mut out = format!("{{\"errors\":{e},\"warnings\":{w},\"infos\":{i},\"diagnostics\":[");
        for (idx, d) in self.items.iter().enumerate() {
            if idx > 0 {
                out.push(',');
            }
            out.push_str(&d.to_json());
        }
        out.push_str("]}");
        out
    }
}

/// Fail-closed pre-extraction bounds and structural verifier over raw ZIP/OPC archive bytes.
pub struct FailClosedBoundsVerifier;

impl FailClosedBoundsVerifier {
    /// Audits raw ZIP bytes against `limits` without allocating unbounded decompression buffers.
    pub fn verify_zip_bytes(zip_bytes: &[u8], limits: &PackageLimits) -> OpcDiagnosticReport {
        let mut report = OpcDiagnosticReport::default();
        let Some(eocd_pos) = find_eocd_offset(zip_bytes) else {
            report.push(OpcDiagnostic::from_opc_error(
                &OpcError::NotAZipArchive,
                "<archive>",
            ));
            return report;
        };
        let entry_count = read_u16_le(zip_bytes, eocd_pos + 10) as usize;
        let cd_size = read_u32_le(zip_bytes, eocd_pos + 12) as usize;
        let cd_offset = read_u32_le(zip_bytes, eocd_pos + 16) as usize;

        if entry_count > limits.max_entries {
            report.push(
                OpcDiagnostic::from_opc_error(
                    &OpcError::EntryFlood {
                        count: entry_count,
                        limit: limits.max_entries,
                    },
                    "<central-directory>",
                )
                .with_byte_offset(eocd_pos),
            );
        }
        if cd_offset
            .checked_add(cd_size)
            .map(|end| end > zip_bytes.len())
            .unwrap_or(true)
        {
            report.push(
                OpcDiagnostic::new(
                    DiagnosticCode::TruncatedZipHeader,
                    DiagnosticSeverity::Error,
                    "<central-directory>",
                    "Central Directory range extends beyond end of archive",
                )
                .with_byte_offset(cd_offset)
                .with_recovery_hint("Archive appears truncated or malformed"),
            );
            return report;
        }
        scan_central_directory_entries(
            zip_bytes,
            cd_offset,
            cd_offset + cd_size,
            limits,
            &mut report,
        );
        report
    }

    /// Audits an already-opened `OpcPackage` for CRC consistency, missing content types, and case collisions.
    pub fn verify_open_package(pkg: &OpcPackage, limits: &PackageLimits) -> OpcDiagnosticReport {
        let mut report = OpcDiagnosticReport::default();
        let mut lower_seen: BTreeMap<String, String> = BTreeMap::new();
        let mut total = 0usize;

        for (name, payload) in &pkg.entries {
            let low = name.to_ascii_lowercase();
            if let Some(existing) = lower_seen.insert(low, name.clone()) {
                report.push(
                    OpcDiagnostic::new(
                        DiagnosticCode::DuplicateCaseInsensitivePart,
                        DiagnosticSeverity::Error,
                        name,
                        format!("Case-insensitive OPC part name collision with '{existing}'"),
                    )
                    .with_recovery_hint(
                        "ECMA-376 Part 2 forbids part names differing only by ASCII case",
                    ),
                );
            }
            let bytes = payload.bytes();
            total = total.saturating_add(bytes.len());
            if bytes.len() > limits.max_part_uncompressed_bytes {
                report.push(OpcDiagnostic::from_opc_error(
                    &OpcError::PartTooLarge {
                        part: name.clone(),
                        limit: limits.max_part_uncompressed_bytes,
                    },
                    name,
                ));
            }
            if let crate::EntryPayload::CleanUncompressed { crc32, .. } = payload {
                if crc32_ieee(bytes) != *crc32 {
                    report.push(OpcDiagnostic::from_opc_error(
                        &OpcError::CrcMismatch { part: name.clone() },
                        name,
                    ));
                }
            }
            if name != "[Content_Types].xml" {
                let mapped = pkg
                    .content_types
                    .as_ref()
                    .and_then(|ct| ct.mime_for_part(name))
                    .is_some();
                if !mapped {
                    report.push(
                        OpcDiagnostic::new(
                            DiagnosticCode::MissingContentTypeMapping,
                            DiagnosticSeverity::Warning,
                            name,
                            "Part has no matching Default or Override entry in [Content_Types].xml",
                        )
                        .with_recovery_hint(
                            "Add an Override or Default extension mapping in [Content_Types].xml",
                        ),
                    );
                }
            }
        }
        if total > limits.max_total_uncompressed_bytes {
            report.push(OpcDiagnostic::from_opc_error(
                &OpcError::TotalSizeLimitExceeded {
                    limit: limits.max_total_uncompressed_bytes,
                },
                "<package>",
            ));
        }
        report
    }
}

fn scan_central_directory_entries(
    zip: &[u8],
    start: usize,
    end: usize,
    limits: &PackageLimits,
    report: &mut OpcDiagnosticReport,
) {
    let mut pos = start;
    let mut seen_lower: BTreeSet<String> = BTreeSet::new();
    let mut data_ranges: Vec<(usize, usize, String)> = Vec::new();
    let mut total_uncomp: usize = 0;

    while pos + 46 <= end {
        if &zip[pos..pos + 4] != b"PK\x01\x02" {
            report.push(
                OpcDiagnostic::new(
                    DiagnosticCode::TruncatedZipHeader,
                    DiagnosticSeverity::Error,
                    "<central-directory>",
                    "Invalid Central Directory header signature",
                )
                .with_byte_offset(pos),
            );
            break;
        }
        let flags = read_u16_le(zip, pos + 8);
        let method = read_u16_le(zip, pos + 10);
        let comp_sz = read_u32_le(zip, pos + 20) as usize;
        let uncomp_sz = read_u32_le(zip, pos + 24) as usize;
        let name_len = read_u16_le(zip, pos + 28) as usize;
        let extra_len = read_u16_le(zip, pos + 30) as usize;
        let comment_len = read_u16_le(zip, pos + 32) as usize;
        let lfh_off = read_u32_le(zip, pos + 42) as usize;

        if pos + 46 + name_len + extra_len + comment_len > end {
            report.push(
                OpcDiagnostic::new(
                    DiagnosticCode::TruncatedZipHeader,
                    DiagnosticSeverity::Error,
                    "<central-directory>",
                    "Central Directory entry extends past directory end",
                )
                .with_byte_offset(pos),
            );
            break;
        }
        let name = String::from_utf8_lossy(&zip[pos + 46..pos + 46 + name_len]).to_string();
        check_cd_entry_policy(
            &name, flags, method, comp_sz, uncomp_sz, pos, limits, report,
        );
        if !seen_lower.insert(name.to_ascii_lowercase()) {
            report.push(
                OpcDiagnostic::new(
                    DiagnosticCode::DuplicateCaseInsensitivePart,
                    DiagnosticSeverity::Error,
                    &name,
                    format!("Duplicate or case-colliding ZIP entry '{name}'"),
                )
                .with_byte_offset(pos),
            );
        }
        total_uncomp = total_uncomp.saturating_add(uncomp_sz);
        if comp_sz > 0 {
            data_ranges.push((
                lfh_off,
                lfh_off.saturating_add(30).saturating_add(comp_sz),
                name,
            ));
        }
        pos += 46 + name_len + extra_len + comment_len;
    }

    if total_uncomp > limits.max_total_uncompressed_bytes {
        report.push(OpcDiagnostic::from_opc_error(
            &OpcError::TotalSizeLimitExceeded {
                limit: limits.max_total_uncompressed_bytes,
            },
            "<archive>",
        ));
    }
    detect_overlapping_ranges(&mut data_ranges, report);
}

#[allow(clippy::too_many_arguments)]
fn check_cd_entry_policy(
    name: &str,
    flags: u16,
    method: u16,
    comp_sz: usize,
    uncomp_sz: usize,
    offset: usize,
    limits: &PackageLimits,
    report: &mut OpcDiagnosticReport,
) {
    if (flags & 1) != 0 {
        report.push(
            OpcDiagnostic::from_opc_error(
                &OpcError::EncryptedZipEntryForbidden(name.to_string()),
                name,
            )
            .with_byte_offset(offset),
        );
    }
    if method != 0 && method != 8 {
        report.push(
            OpcDiagnostic::from_opc_error(&OpcError::UnsupportedCompressionMethod(method), name)
                .with_byte_offset(offset),
        );
    }
    if name.contains("..") || name.starts_with('/') || name.starts_with('\\') || name.contains(':')
    {
        report.push(
            OpcDiagnostic::from_opc_error(
                &OpcError::PathTraversalOrInvalidName(name.to_string()),
                name,
            )
            .with_byte_offset(offset),
        );
    }
    if uncomp_sz > limits.max_part_uncompressed_bytes {
        report.push(
            OpcDiagnostic::from_opc_error(
                &OpcError::PartTooLarge {
                    part: name.to_string(),
                    limit: limits.max_part_uncompressed_bytes,
                },
                name,
            )
            .with_byte_offset(offset),
        );
    }
    if comp_sz > 0 && uncomp_sz > 65_536 {
        let ratio = uncomp_sz / comp_sz;
        if ratio > limits.max_compression_ratio {
            report.push(
                OpcDiagnostic::from_opc_error(
                    &OpcError::CompressionRatioBomb {
                        part: name.to_string(),
                        ratio,
                    },
                    name,
                )
                .with_byte_offset(offset),
            );
        }
    }
}

fn detect_overlapping_ranges(
    ranges: &mut [(usize, usize, String)],
    report: &mut OpcDiagnosticReport,
) {
    ranges.sort_unstable_by_key(|(s, e, _)| (*s, *e));
    for win in ranges.windows(2) {
        let (_, prev_end, prev_name) = &win[0];
        let (cur_start, _, cur_name) = &win[1];
        if *cur_start < *prev_end {
            report.push(
                OpcDiagnostic::new(
                    DiagnosticCode::OverlappingZipEntryRange,
                    DiagnosticSeverity::Error,
                    cur_name,
                    format!("ZIP payload range overlaps prior entry '{prev_name}' (potential overlapping-entry zip bomb)"),
                )
                .with_byte_offset(*cur_start)
                .with_recovery_hint("Reject archives with overlapping local file data extents"),
            );
        }
    }
}

fn find_eocd_offset(bytes: &[u8]) -> Option<usize> {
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
fn read_u16_le(bytes: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([bytes[off], bytes[off + 1]])
}

#[inline]
fn read_u32_le(bytes: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]])
}

fn escape_json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}
