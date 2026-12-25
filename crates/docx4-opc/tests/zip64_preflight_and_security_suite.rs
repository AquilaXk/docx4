// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::BTreeMap;

use docx4_opc::{
    cfb_container::{cfb_name_cmp, CfbCompoundArchive},
    crc32_bitwise_baseline, crc32_ieee,
    customxml_digitalsig::{
        audit_package_digital_signatures, create_package_part_digest_manifest,
        discover_custom_xml_parts, find_custom_xml_by_store_id, insert_custom_xml_store_part,
    },
    docprops_core_app::{
        read_package_metadata, write_package_metadata, CoreDocumentProperties, CustomPropValue,
        ExtendedAppProperties,
    },
    zip64_preflight::{
        build_deterministic_zip64_archive, extract_verified_entry_bytes, preflight_zip_archive,
        sanitize_and_validate_zip_path,
    },
    OpcError, OpcPackage, PackageLimits,
};
use docx4_xml::XmlLimits;

fn minimal_docx_parts() -> Vec<(String, Vec<u8>)> {
    vec![
        (
            String::from("[Content_Types].xml"),
            br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
</Types>"#
                .to_vec(),
        ),
        (
            String::from("_rels/.rels"),
            br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#
                .to_vec(),
        ),
        (
            String::from("word/document.xml"),
            br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body><w:p><w:r><w:t>Hello ZIP64 Preflight</w:t></w:r></w:p></w:body>
</w:document>"#
                .to_vec(),
        ),
    ]
}

#[test]
fn slicing_by_4_crc32_matches_bitwise_ieee_across_all_alignments() {
    for len in [0usize, 1, 2, 3, 4, 7, 15, 64, 257, 1025] {
        let data: Vec<u8> = (0..len).map(|i| ((i * 73 + 19) & 0xFF) as u8).collect();
        assert_eq!(crc32_ieee(&data), crc32_bitwise_baseline(&data));
    }
    assert_eq!(crc32_ieee(b"123456789"), 0xCBF4_3926);
}

#[test]
fn deterministic_zip32_and_zip64_archives_pass_preflight_and_extract_byte_identically() {
    let parts = minimal_docx_parts();
    let zip32_a = build_deterministic_zip64_archive(&parts, false);
    let zip32_b = build_deterministic_zip64_archive(&parts, false);
    assert_eq!(zip32_a, zip32_b);

    let rep32 = OpcPackage::preflight_archive(&zip32_a, &PackageLimits::default()).unwrap();
    assert!(!rep32.is_zip64_archive);
    assert_eq!(rep32.total_entries, 3);
    assert_eq!(rep32.overlapping_ranges, 0);

    let zip64 = build_deterministic_zip64_archive(&parts, true);
    let rep64 = preflight_zip_archive(&zip64, &PackageLimits::default()).unwrap();
    assert!(rep64.is_zip64_archive);
    assert_eq!(rep64.total_entries, 3);
    for desc in &rep64.entries {
        assert!(desc.is_zip64);
        let extracted = extract_verified_entry_bytes(&zip64, desc, 1024 * 1024).unwrap();
        let orig = parts
            .iter()
            .find(|(n, _)| n == &desc.normalized_name)
            .map(|(_, b)| b.as_slice())
            .unwrap();
        assert_eq!(extracted.as_slice(), orig);
    }
}

#[test]
fn zip_preflight_blocks_path_traversal_compression_bombs_and_entry_floods() {
    assert!(sanitize_and_validate_zip_path("../etc/passwd").is_err());
    assert!(sanitize_and_validate_zip_path("/absolute/path.xml").is_err());
    assert!(sanitize_and_validate_zip_path("C:\\Windows\\win.ini").is_err());
    assert_eq!(
        sanitize_and_validate_zip_path("word\\media\\./image1.png").unwrap(),
        "word/media/image1.png"
    );

    let bomb_parts = vec![(String::from("word/document.xml"), vec![b'A'; 200_000])];
    let bomb_zip = build_deterministic_zip64_archive(&bomb_parts, false);
    let strict_limits = PackageLimits {
        max_compression_ratio: 20,
        ..PackageLimits::default()
    };
    assert!(matches!(
        preflight_zip_archive(&bomb_zip, &strict_limits),
        Err(OpcError::CompressionRatioBomb { .. })
    ));

    let flood_limits = PackageLimits {
        max_entries: 2,
        ..PackageLimits::default()
    };
    let normal_zip = build_deterministic_zip64_archive(&minimal_docx_parts(), false);
    assert!(matches!(
        preflight_zip_archive(&normal_zip, &flood_limits),
        Err(OpcError::EntryFlood { .. })
    ));
}

#[test]
fn cfb_v3_compound_archive_roundtrips_mini_and_regular_streams_with_rb_order() {
    assert_eq!(
        cfb_name_cmp("Short", "LongerName"),
        std::cmp::Ordering::Less
    );
    assert_eq!(cfb_name_cmp("abc", "ABC"), std::cmp::Ordering::Equal);

    let mut streams = BTreeMap::new();
    streams.insert(
        String::from("EncryptionInfo"),
        vec![0x04, 0x00, 0x04, 0x00, 0x40, 0x00, 0x00, 0x00],
    );
    streams.insert(
        String::from("EncryptedPackage"),
        (0..9500usize)
            .map(|i| ((i * 31 + 7) & 0xFF) as u8)
            .collect(),
    );
    streams.insert(
        String::from("\u{0005}SummaryInformation"),
        vec![0xFE, 0xFF, 0x00, 0x00],
    );

    let cfb = CfbCompoundArchive {
        major_version: 3,
        sector_size: 512,
        streams: streams.clone(),
    };
    let encoded = cfb.encode_v3_bytes();
    assert!(OpcPackage::is_ole_compound_file(&encoded));

    let decoded = CfbCompoundArchive::parse(&encoded).unwrap();
    assert_eq!(decoded.major_version, 3);
    assert_eq!(decoded.sector_size, 512);
    assert_eq!(decoded.streams, streams);
}

#[test]
fn docprops_metadata_custom_xml_store_and_digital_signature_manifest_roundtrip() {
    let zip_bytes = build_deterministic_zip64_archive(&minimal_docx_parts(), false);
    let mut pkg = OpcPackage::open(&zip_bytes, &PackageLimits::default()).unwrap();

    let core = CoreDocumentProperties {
        title: Some(String::from("Core Engine Parity Spec")),
        creator: Some(String::from("docx4")),
        revision: Some(7),
        language: Some(String::from("ko-KR")),
        created_iso: Some(String::from("2026-12-23T09:00:00Z")),
        modified_iso: Some(String::from("2026-12-23T12:30:00Z")),
        ..CoreDocumentProperties::default()
    };
    let app = ExtendedAppProperties {
        pages: Some(12),
        words: Some(3450),
        paragraphs: Some(84),
        company: Some(String::from("Cleanroom Systems")),
        ..ExtendedAppProperties::default()
    };
    let mut custom = BTreeMap::new();
    custom.insert(
        String::from("ReleaseGate"),
        CustomPropValue::Text(String::from("OptionA")),
    );
    custom.insert(String::from("TargetLoc"), CustomPropValue::Int32(749_800));
    custom.insert(String::from("Verified"), CustomPropValue::Bool(true));

    write_package_metadata(&mut pkg, Some(&core), Some(&app), Some(&custom));
    insert_custom_xml_store_part(
        &mut pkg,
        1,
        "a1b2c3d4-e5f6-4711-8899-001122334455",
        Some("urn:contoso:schema:v1"),
        br#"<record xmlns="urn:contoso:schema:v1"><status>GREEN</status></record>"#.to_vec(),
    );

    let saved = pkg.save().unwrap();
    let reopened = OpcPackage::open(&saved, &PackageLimits::default()).unwrap();
    let xml_limits = XmlLimits::default();
    let (r_core, r_app, r_custom) = read_package_metadata(&reopened, &xml_limits).unwrap();
    assert_eq!(
        r_core.unwrap().title.as_deref(),
        Some("Core Engine Parity Spec")
    );
    assert_eq!(r_app.unwrap().pages, Some(12));
    assert_eq!(
        r_custom.get("TargetLoc"),
        Some(&CustomPropValue::Int32(749_800))
    );

    let stores = discover_custom_xml_parts(&reopened, &xml_limits).unwrap();
    assert_eq!(stores.len(), 1);
    let (_, found_doc) = find_custom_xml_by_store_id(
        &reopened,
        "{a1b2c3d4-e5f6-4711-8899-001122334455}",
        &xml_limits,
    )
    .unwrap()
    .expect("matched customXml store itemID");
    assert_eq!(found_doc.root.deep_text_concat(), "GREEN");

    let digests = create_package_part_digest_manifest(&reopened, &xml_limits);
    let doc_digest = digests.get("word/document.xml").unwrap().clone();
    let mut signed_pkg = reopened.clone();
    let sig_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<Signature xmlns="http://www.w3.org/2000/09/xmldsig#">
  <SignedInfo>
    <Reference URI="/word/document.xml?ContentType=application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml">
      <DigestValue>{}</DigestValue>
    </Reference>
  </SignedInfo>
</Signature>"#,
        doc_digest
    );
    signed_pkg
        .update_part("_xmlsignatures/origin.sigs", Vec::new())
        .unwrap();
    signed_pkg
        .update_part("_xmlsignatures/sig1.xml", sig_xml.into_bytes())
        .unwrap();

    let sig_audit = audit_package_digital_signatures(&signed_pkg, &xml_limits).unwrap();
    assert!(sig_audit.origin_part_present);
    assert_eq!(sig_audit.references.len(), 1);
    assert!(sig_audit.all_digests_valid);
}
