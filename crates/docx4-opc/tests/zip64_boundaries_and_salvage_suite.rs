use docx4_opc::{
    customxml_digitalsig::{audit_package_digital_signatures, create_package_part_digest_manifest},
    part_delta_store::{deduplicate_package_media, PartDeltaStore},
    rel_uri_graph::analyze_package_relationship_graph,
    zip64_preflight::{
        build_deterministic_zip64_archive, extract_verified_entry_bytes, locate_eocd32,
        locate_zip64_eocd, preflight_zip_archive,
    },
    OpcError, OpcPackage, PackageLimits,
};
use docx4_xml::XmlLimits;

fn make_base_archive(force_zip64: bool) -> Vec<u8> {
    let mut parts = vec![
        (
            String::from("[Content_Types].xml"),
            br#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
</Types>"#
                .to_vec(),
        ),
        (
            String::from("_rels/.rels"),
            br#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#
                .to_vec(),
        ),
        (
            String::from("word/document.xml"),
            br#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body><w:p><w:r><w:t>ZIP64 Boundary Payload</w:t></w:r></w:p></w:body>
</w:document>"#
                .to_vec(),
        ),
    ];
    for idx in 0..16 {
        let name = format!("word/header{}.xml", idx + 1);
        let xml = format!(
            "<w:hdr xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:p><w:r><w:t>Section Header {}</w:t></w:r></w:p></w:hdr>",
            idx + 1
        );
        parts.push((name, xml.into_bytes()));
    }
    build_deterministic_zip64_archive(&parts, force_zip64)
}

#[test]
fn zip64_eocd_locator_and_crc_tamper_detection_enforce_archive_integrity() {
    let z64 = make_base_archive(true);
    let eocd_pos = locate_eocd32(&z64).expect("located EOCD32");
    let (count, cd_sz, cd_off) = locate_zip64_eocd(&z64, eocd_pos).expect("located ZIP64 EOCD");
    assert_eq!(count, 19);
    assert!(cd_sz > 500);
    assert!(cd_off > 300);

    let report = preflight_zip_archive(&z64, &PackageLimits::default()).unwrap();
    assert!(report.is_zip64_archive);
    assert_eq!(report.entries.len(), 19);

    let doc_desc = report
        .entries
        .iter()
        .find(|e| e.normalized_name == "word/document.xml")
        .unwrap()
        .clone();
    let mut corrupted = z64.clone();
    let mid_byte = ((doc_desc.data_start_offset + doc_desc.data_end_offset) / 2) as usize;
    corrupted[mid_byte] ^= 0x5A;

    let err = extract_verified_entry_bytes(&corrupted, &doc_desc, 1024 * 1024);
    assert!(
        matches!(
            err,
            Err(OpcError::CrcMismatch { .. }) | Err(OpcError::DecompressionFailed(_))
        ),
        "expected CRC or inflate failure on tampered byte, got {:?}",
        err
    );
}

#[test]
fn part_delta_store_tombstones_upserts_and_signature_tamper_invalidation() {
    let raw = make_base_archive(false);
    let mut pkg = OpcPackage::open(&raw, &PackageLimits::default()).unwrap();
    let xl = XmlLimits::default();

    let mut delta = PartDeltaStore::new();
    assert!(delta.is_empty());
    delta.stage_delete("word/header16.xml");
    delta.stage_upsert(
        "word/footer1.xml",
        b"<w:ftr xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"/>"
            .to_vec(),
    );
    assert_eq!(delta.staged_count(), 2);
    assert!(delta.resolve_part(&pkg, "word/header16.xml").is_none());
    assert!(delta.resolve_part(&pkg, "word/footer1.xml").is_some());

    let eff_names = delta.effective_part_names(&pkg);
    assert!(!eff_names.contains(&String::from("word/header16.xml")));
    assert!(eff_names.contains(&String::from("word/footer1.xml")));

    let committed = delta.commit_into_package(&mut pkg);
    assert_eq!(committed, 2);
    assert!(delta.is_empty());
    assert!(pkg.part_bytes("word/header16.xml").is_none());
    assert!(pkg.part_bytes("word/footer1.xml").is_some());

    let digests = create_package_part_digest_manifest(&pkg, &xl);
    let orig_doc_digest = digests.get("word/document.xml").unwrap().clone();
    let sig_xml = format!(
        r#"<Signature xmlns="http://www.w3.org/2000/09/xmldsig#">
  <SignedInfo>
    <Reference URI="/word/document.xml">
      <DigestValue>{}</DigestValue>
    </Reference>
  </SignedInfo>
</Signature>"#,
        orig_doc_digest
    );
    pkg.update_part("_xmlsignatures/origin.sigs", Vec::new())
        .unwrap();
    pkg.update_part("_xmlsignatures/sig1.xml", sig_xml.into_bytes())
        .unwrap();

    let valid_audit = audit_package_digital_signatures(&pkg, &xl).unwrap();
    assert!(valid_audit.all_digests_valid);

    pkg.update_part(
        "word/document.xml",
        br#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>Tampered After Signing</w:t></w:r></w:p></w:body></w:document>"#.to_vec(),
    )
    .unwrap();
    let invalid_audit = audit_package_digital_signatures(&pkg, &xl).unwrap();
    assert!(!invalid_audit.all_digests_valid);
    assert!(!invalid_audit.references[0].digest_matches);
}

#[test]
fn relationship_graph_cycle_and_dangling_target_detection() {
    let parts = vec![
        (
            String::from("[Content_Types].xml"),
            br#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
</Types>"#
                .to_vec(),
        ),
        (
            String::from("_rels/.rels"),
            br#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#
                .to_vec(),
        ),
        (
            String::from("word/document.xml"),
            br#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body/></w:document>"#.to_vec(),
        ),
        (
            String::from("word/partA.xml"),
            b"<a/>".to_vec(),
        ),
        (
            String::from("word/_rels/document.xml.rels"),
            br#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rIdA" Type="urn:rel:a" Target="partA.xml"/>
  <Relationship Id="rIdMissing" Type="urn:rel:missing" Target="doesNotExist.xml"/>
</Relationships>"#
                .to_vec(),
        ),
        (
            String::from("word/_rels/partA.xml.rels"),
            br#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rIdBack" Type="urn:rel:back" Target="document.xml"/>
</Relationships>"#
                .to_vec(),
        ),
    ];

    let limits = PackageLimits {
        allow_dangling_internal_rels: true,
        ..PackageLimits::default()
    };
    let raw = build_deterministic_zip64_archive(&parts, false);
    let mut pkg = OpcPackage::open(&raw, &limits).unwrap();

    let audit = analyze_package_relationship_graph(&pkg);
    assert!(audit.cycle_detected);
    assert_eq!(audit.dangling_targets.len(), 1);
    assert_eq!(audit.dangling_targets[0].1, "rIdMissing");

    let no_media_dedup = deduplicate_package_media(&mut pkg);
    assert_eq!(no_media_dedup.removed_duplicate_parts, 0);
}
