// SPDX-License-Identifier: MIT OR Apache-2.0
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::error::Error as _;

use docx4_flate::crc32_ieee;
use docx4_opc::zip_codec::{try_write_zip_archive, write_zip_archive, ZipOutEntry};
use docx4_opc::{build_zip_from_named_parts, OpcError, OpcPackage, PackageLimits, RelStore};
use docx4_xml::{XmlError, XmlLimits};

#[test]
fn opc_error_display_and_source_cover_all_variants_and_real_triggers() {
    // 1. NotAZipArchive (real trigger)
    let err_not_zip = OpcPackage::open(b"not-a-zip", &PackageLimits::default()).unwrap_err();
    assert_eq!(err_not_zip, OpcError::NotAZipArchive);
    assert_eq!(
        err_not_zip.to_string(),
        "input is not a valid ZIP/OPC archive"
    );
    assert!(err_not_zip.source().is_none());

    // 2. EntryFlood (real trigger)
    let zip_two = build_zip_from_named_parts(&[
        ("a.xml".to_string(), b"<a/>".to_vec(), false),
        ("b.xml".to_string(), b"<b/>".to_vec(), false),
    ]);
    let lim_entries = PackageLimits {
        max_entries: 1,
        ..PackageLimits::default()
    };
    let err_flood = OpcPackage::open(&zip_two, &lim_entries).unwrap_err();
    assert!(matches!(
        err_flood,
        OpcError::EntryFlood { count: 2, limit: 1 }
    ));
    assert_eq!(
        err_flood.to_string(),
        "OPC archive entry count 2 exceeds limit 1"
    );
    assert!(err_flood.source().is_none());

    // 3. PartTooLarge (real trigger: stored part exceeds max_part_uncompressed_bytes)
    let zip_big_part =
        build_zip_from_named_parts(&[("word/document.xml".to_string(), vec![b'x'; 64], false)]);
    let lim_part = PackageLimits {
        max_part_uncompressed_bytes: 16,
        ..PackageLimits::default()
    };
    let err_part = OpcPackage::open(&zip_big_part, &lim_part).unwrap_err();
    assert!(matches!(
        err_part,
        OpcError::PartTooLarge { ref part, limit: 16 } if part == "word/document.xml"
    ));
    assert_eq!(
        err_part.to_string(),
        "OPC part 'word/document.xml' exceeds byte limit 16"
    );
    assert!(err_part.source().is_none());

    // 4. TotalSizeLimitExceeded (real trigger: sum of 2 parts exceeds total limit)
    let zip_two_medium = build_zip_from_named_parts(&[
        ("word/a.bin".to_string(), vec![b'a'; 20], false),
        ("word/b.bin".to_string(), vec![b'b'; 20], false),
    ]);
    let lim_total = PackageLimits {
        max_part_uncompressed_bytes: 32,
        max_total_uncompressed_bytes: 30,
        ..PackageLimits::default()
    };
    let err_total = OpcPackage::open(&zip_two_medium, &lim_total).unwrap_err();
    assert_eq!(err_total, OpcError::TotalSizeLimitExceeded { limit: 30 });
    assert_eq!(
        err_total.to_string(),
        "OPC archive total expanded size exceeds limit 30"
    );
    assert!(err_total.source().is_none());

    // 5. CompressionRatioBomb (real trigger)
    let zip_bomb =
        build_zip_from_named_parts(&[("word/document.xml".to_string(), vec![b' '; 200_000], true)]);
    let err_bomb = OpcPackage::open(&zip_bomb, &PackageLimits::default()).unwrap_err();
    assert!(matches!(err_bomb, OpcError::CompressionRatioBomb { .. }));
    let bomb_msg = err_bomb.to_string();
    assert!(bomb_msg.contains("word/document.xml"));
    assert!(bomb_msg.contains(":1 exceeds safety ceiling"));
    assert!(err_bomb.source().is_none());

    // 6. PathTraversalOrInvalidName (real trigger)
    let mut empty_pkg = OpcPackage {
        entries: BTreeMap::new(),
        rels: BTreeMap::new(),
        content_types: None,
    };
    let err_trav = empty_pkg
        .update_part("../etc/passwd", b"<x/>".to_vec())
        .unwrap_err();
    assert_eq!(
        err_trav,
        OpcError::PathTraversalOrInvalidName("../etc/passwd".to_string())
    );
    assert_eq!(
        err_trav.to_string(),
        "invalid or escaping OPC part path '../etc/passwd'"
    );
    assert!(err_trav.source().is_none());

    // 7. DuplicatePartName (real trigger)
    let zip_dup = build_zip_from_named_parts(&[
        ("word/document.xml".to_string(), b"<a/>".to_vec(), false),
        ("word/document.xml".to_string(), b"<b/>".to_vec(), false),
    ]);
    let err_dup = OpcPackage::open(&zip_dup, &PackageLimits::default()).unwrap_err();
    assert_eq!(
        err_dup,
        OpcError::DuplicatePartName("word/document.xml".to_string())
    );
    assert_eq!(
        err_dup.to_string(),
        "duplicate OPC part name 'word/document.xml'"
    );
    assert!(err_dup.source().is_none());

    // 8. MacroContentForbidden (real trigger)
    let zip_macro =
        build_zip_from_named_parts(&[("word/vbaProject.bin".to_string(), b"VBA".to_vec(), false)]);
    let err_macro = OpcPackage::open(&zip_macro, &PackageLimits::default()).unwrap_err();
    assert_eq!(
        err_macro,
        OpcError::MacroContentForbidden("word/vbaProject.bin".to_string())
    );
    assert_eq!(
        err_macro.to_string(),
        "macro-enabled payload forbidden in OPC package: 'word/vbaProject.bin'"
    );
    assert!(err_macro.source().is_none());

    // 9. ActiveScriptInAltChunk (real trigger)
    let zip_alt = build_zip_from_named_parts(&[(
        "word/afchunk1.html".to_string(),
        b"<html><script>alert(1)</script></html>".to_vec(),
        false,
    )]);
    let err_alt = OpcPackage::open(&zip_alt, &PackageLimits::default()).unwrap_err();
    assert_eq!(
        err_alt,
        OpcError::ActiveScriptInAltChunk("word/afchunk1.html".to_string())
    );
    assert_eq!(
        err_alt.to_string(),
        "active script payload forbidden in altChunk 'word/afchunk1.html'"
    );
    assert!(err_alt.source().is_none());

    // 10. InvalidMediaMagicBytes (real trigger)
    let zip_bad_png = build_zip_from_named_parts(&[(
        "word/media/image1.png".to_string(),
        b"NOT_PNG".to_vec(),
        false,
    )]);
    let err_magic = OpcPackage::open(&zip_bad_png, &PackageLimits::default()).unwrap_err();
    assert_eq!(
        err_magic,
        OpcError::InvalidMediaMagicBytes {
            part: "word/media/image1.png".to_string(),
            expected_mime: "image/png".to_string(),
        }
    );
    assert_eq!(
        err_magic.to_string(),
        "OPC media part 'word/media/image1.png' header does not match declared image/png"
    );
    assert!(err_magic.source().is_none());

    // 11. UnsupportedCompressionMethod (real trigger: method 12 BZIP2)
    let raw_payload = b"<w:document/>".to_vec();
    let zip_m12 = write_zip_archive(&[ZipOutEntry {
        name: "word/document.xml".to_string(),
        method: 12,
        crc32: crc32_ieee(&raw_payload),
        uncompressed_len: raw_payload.len() as u64,
        compressed: raw_payload,
    }]);
    let err_method = OpcPackage::open(&zip_m12, &PackageLimits::default()).unwrap_err();
    assert_eq!(err_method, OpcError::UnsupportedCompressionMethod(12));
    assert_eq!(
        err_method.to_string(),
        "unsupported ZIP compression method 12"
    );
    assert!(err_method.source().is_none());

    // 12. DecompressionFailed (real trigger: deflate entry with empty compressed stream)
    let zip_bad_deflate = write_zip_archive(&[ZipOutEntry {
        name: "word/document.xml".to_string(),
        method: 8,
        crc32: 0,
        uncompressed_len: 0,
        compressed: Vec::new(),
    }]);
    let err_decomp = OpcPackage::open(&zip_bad_deflate, &PackageLimits::default()).unwrap_err();
    assert!(matches!(err_decomp, OpcError::DecompressionFailed(_)));
    assert!(err_decomp
        .to_string()
        .starts_with("OPC stream decompression failed:"));
    assert!(err_decomp.source().is_none());

    // 13. CrcMismatch (real trigger: stored entry with corrupted CRC)
    let crc_data = b"<w:document/>".to_vec();
    let zip_bad_crc = write_zip_archive(&[ZipOutEntry {
        name: "word/document.xml".to_string(),
        method: 0,
        crc32: crc32_ieee(&crc_data) ^ 0xDEAD_BEEF,
        uncompressed_len: crc_data.len() as u64,
        compressed: crc_data,
    }]);
    let err_crc = OpcPackage::open(&zip_bad_crc, &PackageLimits::default()).unwrap_err();
    assert_eq!(
        err_crc,
        OpcError::CrcMismatch {
            part: "word/document.xml".to_string(),
        }
    );
    assert_eq!(
        err_crc.to_string(),
        "CRC-32 mismatch in OPC part 'word/document.xml'"
    );
    assert!(err_crc.source().is_none());

    // 14. ForbiddenExternalRelationship (real trigger)
    let beacon_rels = br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/attachedTemplate" Target="https://evil.example/a.dotm" TargetMode="External"/></Relationships>"#;
    let err_ext = RelStore::parse_rels_xml(
        "word/_rels/settings.xml.rels",
        beacon_rels,
        &XmlLimits::default(),
    )
    .unwrap_err();
    assert!(matches!(
        err_ext,
        OpcError::ForbiddenExternalRelationship { .. }
    ));
    let ext_msg = err_ext.to_string();
    assert!(ext_msg.contains("forbidden external OPC relationship"));
    assert!(ext_msg.contains("attachedTemplate"));
    assert!(ext_msg.contains("https://evil.example/a.dotm"));
    assert!(err_ext.source().is_none());

    // 15. DanglingRelationshipTarget (real trigger)
    let dangling_rels = br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId9" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/missing.png"/></Relationships>"#;
    let zip_dangling = build_zip_from_named_parts(&[
        (
            "word/_rels/document.xml.rels".to_string(),
            dangling_rels.to_vec(),
            false,
        ),
        (
            "word/document.xml".to_string(),
            b"<w:document/>".to_vec(),
            false,
        ),
    ]);
    let err_dangling = OpcPackage::open(&zip_dangling, &PackageLimits::default()).unwrap_err();
    assert_eq!(
        err_dangling,
        OpcError::DanglingRelationshipTarget {
            source_rels: "word/_rels/document.xml.rels".to_string(),
            id: "rId9".to_string(),
            target: "word/media/missing.png".to_string(),
        }
    );
    assert_eq!(
        err_dangling.to_string(),
        "dangling OPC relationship word/_rels/document.xml.rels (rId9) -> 'word/media/missing.png'"
    );
    assert!(err_dangling.source().is_none());

    // 16. EncryptedZipEntryForbidden (real trigger: method 99 AES)
    let zip_enc = write_zip_archive(&[ZipOutEntry {
        name: "word/secret.xml".to_string(),
        method: 99,
        crc32: 0,
        uncompressed_len: 0,
        compressed: Vec::new(),
    }]);
    let err_enc = OpcPackage::open(&zip_enc, &PackageLimits::default()).unwrap_err();
    assert_eq!(
        err_enc,
        OpcError::EncryptedZipEntryForbidden("word/secret.xml".to_string())
    );
    assert_eq!(
        err_enc.to_string(),
        "encrypted ZIP entry forbidden in OPC package: 'word/secret.xml'"
    );
    assert!(err_enc.source().is_none());

    // 17. ArchiveLimitExceeded (real trigger: entry name exceeding u16::MAX)
    let huge_name = "a".repeat(70_000);
    let err_limit = try_write_zip_archive(&[ZipOutEntry {
        name: huge_name,
        method: 0,
        crc32: 0,
        uncompressed_len: 0,
        compressed: Vec::new(),
    }])
    .unwrap_err();
    assert!(matches!(err_limit, OpcError::ArchiveLimitExceeded(_)));
    assert!(err_limit
        .to_string()
        .starts_with("OPC archive limit exceeded:"));
    assert!(err_limit.source().is_none());

    // 18. Xml(XmlError) — verify Error::source() returns Some(inner) and cover all XmlError Display arms
    let xml_variants = vec![
        (XmlError::DtdForbidden, "DOCTYPE/DTD"),
        (
            XmlError::DepthLimitExceeded { limit: 64 },
            "depth exceeded limit (64)",
        ),
        (
            XmlError::TableDepthLimitExceeded { limit: 8 },
            "nested <w:tbl> depth exceeded limit (8)",
        ),
        (
            XmlError::AttributeLimitExceeded { limit: 32 },
            "attribute count exceeded limit (32)",
        ),
        (
            XmlError::NodeLimitExceeded { limit: 1000 },
            "node count exceeded limit (1000)",
        ),
        (
            XmlError::CdataLimitExceeded { limit: 4096 },
            "CDATA byte length exceeded limit (4096)",
        ),
        (
            XmlError::UndeclaredNamespacePrefix("foo".to_string()),
            "undeclared XML namespace prefix 'foo'",
        ),
        (XmlError::InvalidUtf8, "invalid UTF-8"),
        (
            XmlError::MalformedSyntax("unexpected token"),
            "malformed XML syntax: unexpected token",
        ),
        (
            XmlError::MismatchedClosingTag {
                expected: "w:p".to_string(),
                found: "w:r".to_string(),
            },
            "expected </w:p>, found </w:r>",
        ),
        (XmlError::UnclosedTags, "unclosed XML elements"),
    ];

    for (xml_err, expected_substr) in xml_variants {
        let inner_msg = xml_err.to_string();
        assert!(
            inner_msg.contains(expected_substr),
            "expected '{}' in '{}'",
            expected_substr,
            inner_msg
        );
        let opc_err = OpcError::from(xml_err);
        assert_eq!(opc_err.to_string(), format!("OPC XML error: {}", inner_msg));
        let src = opc_err
            .source()
            .expect("OpcError::Xml must expose inner XmlError via Error::source()");
        assert_eq!(src.to_string(), inner_msg);
    }
}

#[test]
fn package_limits_strict_vs_word_reader_compatible_profiles() {
    let strict = PackageLimits::default();
    assert!(strict.block_macros);
    assert!(strict.validate_media_magic);
    assert!(strict.eager_validate_all_xml);
    assert!(!strict.allow_dangling_internal_rels);
    assert!(!strict.allow_external_images);
    assert!(!strict.quarantine_external_beacons);

    let lenient = PackageLimits::word_reader_compatible();
    assert!(lenient.block_macros);
    assert!(!lenient.validate_media_magic);
    assert!(!lenient.eager_validate_all_xml);
    assert!(lenient.allow_dangling_internal_rels);
    assert!(lenient.allow_external_images);
    assert!(lenient.quarantine_external_beacons);

    // Lenient profile quarantines external beacons and skips eager XML/magic checks
    let beacon_rels = br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/attachedTemplate" Target="https://evil.example/t.dotm" TargetMode="External"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/missing.png"/></Relationships>"#;
    let zip = build_zip_from_named_parts(&[
        (
            "word/_rels/document.xml.rels".to_string(),
            beacon_rels.to_vec(),
            false,
        ),
        (
            "word/document.xml".to_string(),
            b"<w:document/>".to_vec(),
            false,
        ),
        (
            "word/media/bad.png".to_string(),
            b"NOT_A_PNG".to_vec(),
            false,
        ),
    ]);

    assert!(OpcPackage::open(&zip, &strict).is_err());
    let pkg = OpcPackage::open(&zip, &lenient).expect("lenient profile should open package");
    let store = pkg
        .rels
        .get("word/_rels/document.xml.rels")
        .expect("rels store present");
    assert_eq!(store.quarantined_external.len(), 1);
    assert!(store.quarantined_external[0]
        .0
        .ends_with("/attachedTemplate"));
}
