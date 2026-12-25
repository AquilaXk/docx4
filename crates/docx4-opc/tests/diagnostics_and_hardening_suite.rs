// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tests for rich contextual `OpcDiagnostic` spans, Fail-Closed ZIP bounds verification,
//! relationship graph cycle/orphan detection, XML-DSig SHA-256 verification, and ZIP64 checks.

use std::collections::BTreeMap;

use docx4_opc::diagnostics::{
    DiagnosticCode, DiagnosticSeverity, FailClosedBoundsVerifier, OpcDiagnostic,
};
use docx4_opc::package_hardening::{
    validate_zip64_consistency, OpcSignatureAudit, RelationshipGraphAnalyzer,
};
use docx4_opc::{
    ContentTypesManifest, EntryPayload, OpcError, OpcPackage, PackageLimits, RelId, RelStore,
    Relationship,
};
use docx4_xml::c14n_digest::{canonical_c14n_sha256_base64, C14nOptions};
use docx4_xml::{parse_xml_bytes, XmlLimits};

fn build_minimal_package() -> OpcPackage {
    let mut entries = BTreeMap::new();
    let doc_xml = br#"<?xml version="1.0" encoding="UTF-8"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>Hello OPC</w:t></w:r></w:p></w:body></w:document>"#.to_vec();
    let mut ct = ContentTypesManifest::default();
    ct.defaults.insert(
        "rels".to_string(),
        "application/vnd.openxmlformats-package.relationships+xml".to_string(),
    );
    ct.defaults
        .insert("xml".to_string(), "application/xml".to_string());
    ct.register_override(
        "word/document.xml",
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml",
    );

    let mut root_rels = RelStore::default();
    root_rels.by_id.insert(
        RelId("rId1".to_string()),
        Relationship {
            id: RelId("rId1".to_string()),
            rel_type:
                "http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument"
                    .to_string(),
            target: "word/document.xml".to_string(),
            is_external: false,
        },
    );

    entries.insert(
        "[Content_Types].xml".to_string(),
        EntryPayload::DirtyUncompressed(ct.serialize_xml()),
    );
    entries.insert(
        "_rels/.rels".to_string(),
        EntryPayload::DirtyUncompressed(root_rels.serialize_xml()),
    );
    entries.insert(
        "word/document.xml".to_string(),
        EntryPayload::DirtyUncompressed(doc_xml),
    );

    let mut rels = BTreeMap::new();
    rels.insert("_rels/.rels".to_string(), root_rels);
    OpcPackage {
        entries,
        rels,
        content_types: Some(ct),
    }
}

#[test]
fn opc_diagnostic_formats_human_and_json_with_span_and_hint() {
    let d = OpcDiagnostic::new(
        DiagnosticCode::DanglingRelationshipTarget,
        DiagnosticSeverity::Error,
        "word/_rels/document.xml.rels",
        "Missing target media/img1.png",
    )
    .with_byte_offset(512)
    .with_line_col(14, 9)
    .with_element_path("/Relationships/Relationship[@Id='rId4']")
    .with_recovery_hint("Restore missing media part");

    let display = d.to_string();
    assert!(display.contains("OPC_DANGLING_REL"));
    assert!(display.contains("@0x200"));
    assert!(display.contains("(14:9)"));
    assert!(display.contains("hint: Restore missing media part"));

    let json = d.to_json();
    assert!(json.contains("\"code\":\"OPC_DANGLING_REL\""));
    assert!(json.contains("\"byteOffset\":512"));
    assert!(json.contains("\"line\":14"));
    assert!(json.contains("\"recoveryHint\":\"Restore missing media part\""));
}

#[test]
fn opc_diagnostic_from_opc_error_covers_security_variants() {
    let cases = vec![
        OpcError::NotAZipArchive,
        OpcError::EntryFlood {
            count: 20_000,
            limit: 10_000,
        },
        OpcError::CompressionRatioBomb {
            part: "word/document.xml".to_string(),
            ratio: 250,
        },
        OpcError::PathTraversalOrInvalidName("../evil.xml".to_string()),
        OpcError::MacroContentForbidden("word/vbaProject.bin".to_string()),
        OpcError::ActiveScriptInAltChunk("word/afchunk.html".to_string()),
        OpcError::EncryptedZipEntryForbidden("word/document.xml".to_string()),
        OpcError::CrcMismatch {
            part: "word/styles.xml".to_string(),
        },
    ];
    for err in cases {
        let diag = OpcDiagnostic::from_opc_error(&err, "<pkg>");
        assert_eq!(diag.severity, DiagnosticSeverity::Error);
        assert!(diag.recovery_hint.is_some());
    }
}

#[test]
fn fail_closed_bounds_verifier_passes_clean_zip_and_rejects_non_zip() {
    let pkg = build_minimal_package();
    let zip_bytes = pkg.save().unwrap();
    let report = FailClosedBoundsVerifier::verify_zip_bytes(&zip_bytes, &PackageLimits::default());
    assert!(
        !report.has_errors(),
        "unexpected errors: {:?}",
        report.items
    );

    let bad =
        FailClosedBoundsVerifier::verify_zip_bytes(b"not a zip archive", &PackageLimits::default());
    assert!(bad.has_errors());
    assert_eq!(bad.items[0].code, DiagnosticCode::NotAZipArchive);
}

#[test]
fn fail_closed_bounds_verifier_detects_entry_flood_and_part_size_overflow() {
    let pkg = build_minimal_package();
    let zip_bytes = pkg.save().unwrap();
    let tight = PackageLimits {
        max_entries: 1,
        max_part_uncompressed_bytes: 16,
        max_total_uncompressed_bytes: 32,
        ..PackageLimits::default()
    };
    let report = FailClosedBoundsVerifier::verify_zip_bytes(&zip_bytes, &tight);
    assert!(report.has_errors());
    assert!(report
        .items
        .iter()
        .any(|d| d.code == DiagnosticCode::EntryLimitExceeded));
    assert!(report
        .items
        .iter()
        .any(|d| d.code == DiagnosticCode::PartSizeLimitExceeded));
    assert!(report
        .items
        .iter()
        .any(|d| d.code == DiagnosticCode::TotalSizeLimitExceeded));
}

#[test]
fn fail_closed_bounds_verifier_detects_case_collision_and_missing_content_type() {
    let mut pkg = build_minimal_package();
    pkg.entries.insert(
        "word/Document.xml".to_string(),
        EntryPayload::DirtyUncompressed(b"<x/>".to_vec()),
    );
    pkg.entries.insert(
        "word/unmapped.custombin".to_string(),
        EntryPayload::DirtyUncompressed(b"1234".to_vec()),
    );
    let report = FailClosedBoundsVerifier::verify_open_package(&pkg, &PackageLimits::default());
    assert!(report
        .items
        .iter()
        .any(|d| d.code == DiagnosticCode::DuplicateCaseInsensitivePart));
    assert!(report
        .items
        .iter()
        .any(|d| d.code == DiagnosticCode::MissingContentTypeMapping));
    assert!(report.to_json().contains("\"diagnostics\":["));
}

#[test]
fn fail_closed_bounds_verifier_detects_overlapping_zip_entry_ranges() {
    let pkg = build_minimal_package();
    let mut zip_bytes = pkg.save().unwrap();
    let eocd_pos = zip_bytes
        .windows(4)
        .rposition(|w| w == b"PK\x05\x06")
        .unwrap();
    let cd_off = u32::from_le_bytes([
        zip_bytes[eocd_pos + 16],
        zip_bytes[eocd_pos + 17],
        zip_bytes[eocd_pos + 18],
        zip_bytes[eocd_pos + 19],
    ]) as usize;
    let first_name_len =
        u16::from_le_bytes([zip_bytes[cd_off + 28], zip_bytes[cd_off + 29]]) as usize;
    let first_extra_len =
        u16::from_le_bytes([zip_bytes[cd_off + 30], zip_bytes[cd_off + 31]]) as usize;
    let first_comment_len =
        u16::from_le_bytes([zip_bytes[cd_off + 32], zip_bytes[cd_off + 33]]) as usize;
    let second_cd = cd_off + 46 + first_name_len + first_extra_len + first_comment_len;
    zip_bytes[second_cd + 42..second_cd + 46].copy_from_slice(&0u32.to_le_bytes());

    let report = FailClosedBoundsVerifier::verify_zip_bytes(&zip_bytes, &PackageLimits::default());
    assert!(report
        .items
        .iter()
        .any(|d| d.code == DiagnosticCode::OverlappingZipEntryRange));
}

#[test]
fn relationship_graph_analyzer_detects_reachable_orphans_dangling_and_cycles() {
    let mut pkg = build_minimal_package();
    pkg.entries.insert(
        "word/orphan.xml".to_string(),
        EntryPayload::DirtyUncompressed(b"<o/>".to_vec()),
    );
    pkg.entries.insert(
        "word/styles.xml".to_string(),
        EntryPayload::DirtyUncompressed(b"<s/>".to_vec()),
    );

    let mut doc_rels = RelStore::default();
    doc_rels.by_id.insert(
        RelId("rId1".to_string()),
        Relationship {
            id: RelId("rId1".to_string()),
            rel_type: "urn:styles".to_string(),
            target: "styles.xml".to_string(),
            is_external: false,
        },
    );
    doc_rels.by_id.insert(
        RelId("rId2".to_string()),
        Relationship {
            id: RelId("rId2".to_string()),
            rel_type: "urn:missing".to_string(),
            target: "media/missing.png".to_string(),
            is_external: false,
        },
    );
    let mut styles_rels = RelStore::default();
    styles_rels.by_id.insert(
        RelId("rId1".to_string()),
        Relationship {
            id: RelId("rId1".to_string()),
            rel_type: "urn:back".to_string(),
            target: "document.xml".to_string(),
            is_external: false,
        },
    );
    pkg.rels
        .insert("word/_rels/document.xml.rels".to_string(), doc_rels);
    pkg.rels
        .insert("word/_rels/styles.xml.rels".to_string(), styles_rels);

    let summary = RelationshipGraphAnalyzer::analyze(&pkg);
    assert!(summary.reachable_parts.contains("word/document.xml"));
    assert!(summary.reachable_parts.contains("word/styles.xml"));
    assert_eq!(summary.orphan_parts, vec!["word/orphan.xml".to_string()]);
    assert_eq!(summary.dangling_edges.len(), 1);
    assert!(!summary.cycles.is_empty());

    let report = RelationshipGraphAnalyzer::audit_to_report(&pkg);
    assert!(report
        .items
        .iter()
        .any(|d| d.code == DiagnosticCode::DanglingRelationshipTarget));
    assert!(report
        .items
        .iter()
        .any(|d| d.code == DiagnosticCode::RelationshipCycleDetected));
    assert!(report
        .items
        .iter()
        .any(|d| d.code == DiagnosticCode::OrphanUnreferencedPart));
}

#[test]
fn opc_signature_audit_verifies_valid_digest_and_catches_tampering() {
    let mut pkg = build_minimal_package();
    let doc_bytes = pkg.part_bytes("word/document.xml").unwrap().to_vec();
    let xdoc = parse_xml_bytes(&doc_bytes, &XmlLimits::default()).unwrap();
    let digest_b64 = canonical_c14n_sha256_base64(&xdoc, &C14nOptions::default());

    let sig_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><Signature xmlns="http://www.w3.org/2000/09/xmldsig#"><SignedInfo><Reference URI="/word/document.xml"><DigestValue>{digest_b64}</DigestValue></Reference></SignedInfo></Signature>"#
    );
    pkg.entries.insert(
        "_xmlsignatures/sig1.xml".to_string(),
        EntryPayload::DirtyUncompressed(sig_xml.into_bytes()),
    );

    let (ok_status, ok_report) = OpcSignatureAudit::audit_signatures(&pkg);
    assert_eq!(ok_status.len(), 1);
    assert!(ok_status[0].valid);
    assert!(!ok_report.has_errors());

    pkg.entries.insert(
        "word/document.xml".to_string(),
        EntryPayload::DirtyUncompressed(
            br#"<?xml version="1.0"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>TAMPERED</w:t></w:r></w:p></w:body></w:document>"#.to_vec(),
        ),
    );
    let (bad_status, bad_report) = OpcSignatureAudit::audit_signatures(&pkg);
    assert_eq!(bad_status.len(), 1);
    assert!(!bad_status[0].valid);
    assert!(bad_report
        .items
        .iter()
        .any(|d| d.code == DiagnosticCode::SignatureDigestMismatch));
}

#[test]
fn zip64_consistency_validator_checks_local_headers_against_central_directory() {
    let pkg = build_minimal_package();
    let zip_bytes = pkg.save().unwrap();
    let rep = validate_zip64_consistency(&zip_bytes);
    assert!(
        rep.mismatches.is_empty(),
        "mismatches: {:?}",
        rep.mismatches
    );
    assert_eq!(rep.local_headers_checked, 3);
    assert_eq!(rep.declared_entries, 3);
}

#[test]
fn zip64_consistency_validator_reports_corrupted_local_header_crc_and_method() {
    let pkg = build_minimal_package();
    let mut zip_bytes = pkg.save().unwrap();
    zip_bytes[8] = 99;
    zip_bytes[14] ^= 0xFF;
    let rep = validate_zip64_consistency(&zip_bytes);
    assert!(rep.mismatches.len() >= 2);
}

#[test]
fn diagnostic_report_filters_by_part_and_counts_severities() {
    let mut rep = docx4_opc::diagnostics::OpcDiagnosticReport::default();
    rep.push(OpcDiagnostic::new(
        DiagnosticCode::OrphanUnreferencedPart,
        DiagnosticSeverity::Info,
        "word/orphan.xml",
        "unused part",
    ));
    rep.push(OpcDiagnostic::new(
        DiagnosticCode::MissingContentTypeMapping,
        DiagnosticSeverity::Warning,
        "word/orphan.xml",
        "missing mime",
    ));
    rep.push(OpcDiagnostic::new(
        DiagnosticCode::Crc32Mismatch,
        DiagnosticSeverity::Error,
        "word/document.xml",
        "bad crc",
    ));
    assert_eq!(rep.counts(), (1, 1, 1));
    assert!(rep.has_errors());
    assert_eq!(rep.for_part("word/orphan.xml").len(), 2);
    assert_eq!(rep.for_part("word/document.xml").len(), 1);
}

#[test]
fn fail_closed_bounds_verifier_detects_encrypted_flag_and_unsupported_method() {
    let pkg = build_minimal_package();
    let mut zip_bytes = pkg.save().unwrap();
    let eocd_pos = zip_bytes
        .windows(4)
        .rposition(|w| w == b"PK\x05\x06")
        .unwrap();
    let cd_off = u32::from_le_bytes([
        zip_bytes[eocd_pos + 16],
        zip_bytes[eocd_pos + 17],
        zip_bytes[eocd_pos + 18],
        zip_bytes[eocd_pos + 19],
    ]) as usize;
    zip_bytes[cd_off + 8] |= 1;
    zip_bytes[cd_off + 10] = 14;
    let report = FailClosedBoundsVerifier::verify_zip_bytes(&zip_bytes, &PackageLimits::default());
    assert!(report
        .items
        .iter()
        .any(|d| d.code == DiagnosticCode::EncryptedEntryForbidden));
    assert!(report
        .items
        .iter()
        .any(|d| d.code == DiagnosticCode::UnsupportedCompressionMethod));
}

#[test]
fn fail_closed_bounds_verifier_catches_truncated_central_directory() {
    let pkg = build_minimal_package();
    let mut zip_bytes = pkg.save().unwrap();
    let eocd_pos = zip_bytes
        .windows(4)
        .rposition(|w| w == b"PK\x05\x06")
        .unwrap();
    zip_bytes[eocd_pos + 12..eocd_pos + 16].copy_from_slice(&0x0FFF_FFFFu32.to_le_bytes());
    let report = FailClosedBoundsVerifier::verify_zip_bytes(&zip_bytes, &PackageLimits::default());
    assert!(report.has_errors());
    assert!(report
        .items
        .iter()
        .any(|d| d.code == DiagnosticCode::TruncatedZipHeader));
}

#[test]
fn fail_closed_bounds_verifier_detects_clean_part_crc_corruption_in_open_package() {
    let mut pkg = build_minimal_package();
    pkg.entries.insert(
        "word/document.xml".to_string(),
        EntryPayload::CleanUncompressed {
            method: 0,
            crc32: 0xDEAD_BEEF,
            bytes: b"<w:document/>".to_vec(),
        },
    );
    let report = FailClosedBoundsVerifier::verify_open_package(&pkg, &PackageLimits::default());
    assert!(report
        .items
        .iter()
        .any(|d| d.code == DiagnosticCode::Crc32Mismatch));
}

#[test]
fn opc_signature_audit_reports_missing_referenced_part() {
    let mut pkg = build_minimal_package();
    let sig_xml = r#"<?xml version="1.0"?><Signature xmlns="http://www.w3.org/2000/09/xmldsig#"><SignedInfo><Reference URI="/word/missing_part.xml"><DigestValue>AAAA</DigestValue></Reference></SignedInfo></Signature>"#;
    pkg.entries.insert(
        "_xmlsignatures/sig_missing.xml".to_string(),
        EntryPayload::DirtyUncompressed(sig_xml.as_bytes().to_vec()),
    );
    let (statuses, rep) = OpcSignatureAudit::audit_signatures(&pkg);
    assert_eq!(statuses.len(), 1);
    assert!(!statuses[0].valid);
    assert!(statuses[0].computed_digest_b64.is_none());
    assert!(rep.has_errors());
}

#[test]
fn relationship_graph_clean_package_has_no_errors_or_cycles() {
    let pkg = build_minimal_package();
    let summary = RelationshipGraphAnalyzer::analyze(&pkg);
    assert!(summary.dangling_edges.is_empty());
    assert!(summary.cycles.is_empty());
    assert!(summary.orphan_parts.is_empty());
    assert!(summary.reachable_parts.contains("word/document.xml"));
    let report = RelationshipGraphAnalyzer::audit_to_report(&pkg);
    assert!(!report.has_errors());
}
