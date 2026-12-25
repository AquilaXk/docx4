// SPDX-License-Identifier: MIT OR Apache-2.0

use docx4_opc::{
    part_delta_store::{prune_unreferenced_media_parts, PartDeltaStore},
    rel_uri_graph::{
        classify_external_target_risk, make_opc_relative_target, owner_part_from_rels_path,
        rels_path_for_owner_part, resolve_opc_relative_target,
        translate_rel_type_strict_to_transitional, translate_rel_type_transitional_to_strict,
        translate_xml_namespaces_strict_to_transitional,
        translate_xml_namespaces_transitional_to_strict, ExternalTargetRisk,
    },
    zip64_preflight::build_deterministic_zip64_archive,
    OpcPackage, PackageLimits,
};

#[test]
fn opc_relative_uri_resolution_strict_translation_and_ssrf_risk_classification() {
    assert_eq!(
        owner_part_from_rels_path("word/_rels/document.xml.rels"),
        "word/document.xml"
    );
    assert_eq!(owner_part_from_rels_path("_rels/.rels"), "");
    assert_eq!(
        rels_path_for_owner_part("word/charts/chart1.xml"),
        "word/charts/_rels/chart1.xml.rels"
    );
    assert_eq!(rels_path_for_owner_part(""), "_rels/.rels");

    assert_eq!(
        resolve_opc_relative_target("word/charts/chart1.xml", "../embeddings/Workbook1.xlsx")
            .unwrap(),
        "word/embeddings/Workbook1.xlsx"
    );
    assert_eq!(
        resolve_opc_relative_target("word/document.xml", "/word/media/image%201.png").unwrap(),
        "word/media/image 1.png"
    );
    assert!(resolve_opc_relative_target("word/document.xml", "../../outside.xml").is_err());

    assert_eq!(
        make_opc_relative_target("word/charts/chart1.xml", "word/media/image2.png"),
        "../media/image2.png"
    );
    assert_eq!(
        make_opc_relative_target("word/document.xml", "word/styles.xml"),
        "styles.xml"
    );

    let trans_rel =
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument";
    let strict_rel = translate_rel_type_transitional_to_strict(trans_rel);
    assert_eq!(
        strict_rel,
        "http://purl.oclc.org/ooxml/officeDocument/relationships/officeDocument"
    );
    assert_eq!(
        translate_rel_type_strict_to_transitional(&strict_rel),
        trans_rel
    );

    let trans_xml =
        r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"/>"#;
    let strict_xml = translate_xml_namespaces_transitional_to_strict(trans_xml);
    assert!(strict_xml.contains("http://purl.oclc.org/ooxml/wordprocessingml/main"));
    assert_eq!(
        translate_xml_namespaces_strict_to_transitional(&strict_xml),
        trans_xml
    );

    assert_eq!(
        classify_external_target_risk("https://example.org/spec.pdf"),
        ExternalTargetRisk::SafeWebHttps
    );
    assert_eq!(
        classify_external_target_risk("mailto:author@example.org"),
        ExternalTargetRisk::MailtoOrTel
    );
    assert_eq!(
        classify_external_target_risk("file:///etc/passwd"),
        ExternalTargetRisk::ForbiddenFileOrUnc
    );
    assert_eq!(
        classify_external_target_risk("\\\\10.0.0.5\\share\\template.dotm"),
        ExternalTargetRisk::ForbiddenFileOrUnc
    );
    assert_eq!(
        classify_external_target_risk("http://169.254.169.254/latest/meta-data"),
        ExternalTargetRisk::ForbiddenPrivateNetwork
    );
    assert_eq!(
        classify_external_target_risk("http://127.0.0.1:8080/hook"),
        ExternalTargetRisk::ForbiddenPrivateNetwork
    );
    assert_eq!(
        classify_external_target_risk("javascript:alert(1)"),
        ExternalTargetRisk::ForbiddenScriptScheme
    );
}

#[test]
fn part_delta_store_media_deduplication_and_relationship_graph_audit() {
    let png_bytes = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR\x00\x00\x00\x01\x00\x00\x00\x01\x08\x06\x00\x00\x00\x1f\x15\xc4\x89\x00\x00\x00\x00IEND\xaeB`\x82".to_vec();
    let parts = vec![
        (
            String::from("[Content_Types].xml"),
            br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Default Extension="png" ContentType="image/png"/>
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
  <w:body><w:p><w:r><w:t>Media Dedup Test</w:t></w:r></w:p></w:body>
</w:document>"#
                .to_vec(),
        ),
        (
            String::from("word/_rels/document.xml.rels"),
            br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rIdImg1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/image1.png"/>
  <Relationship Id="rIdImg2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/image2.png"/>
</Relationships>"#
                .to_vec(),
        ),
        (String::from("word/media/image1.png"), png_bytes.clone()),
        (String::from("word/media/image2.png"), png_bytes.clone()),
        (String::from("word/media/orphan3.png"), vec![1, 2, 3, 4]),
    ];

    let limits = PackageLimits {
        validate_media_magic: false,
        ..PackageLimits::default()
    };
    let zip_bytes = build_deterministic_zip64_archive(&parts, false);
    let mut pkg = OpcPackage::open(&zip_bytes, &limits).unwrap();

    let audit_before = pkg.audit_relationship_graph();
    assert_eq!(
        audit_before.orphan_parts,
        vec![String::from("word/media/orphan3.png")]
    );
    assert!(audit_before.dangling_targets.is_empty());
    assert!(!audit_before.cycle_detected);

    let dedup = pkg.deduplicate_media();
    assert_eq!(dedup.scanned_media_parts, 3);
    assert_eq!(dedup.removed_duplicate_parts, 1);
    assert_eq!(dedup.rewritten_relationships, 1);
    assert_eq!(dedup.reclaimed_bytes, png_bytes.len());
    assert!(pkg.part_bytes("word/media/image2.png").is_none());
    assert_eq!(
        pkg.resolve_media_bytes_for_part("word/document.xml", "rIdImg2"),
        Some(png_bytes.as_slice())
    );

    let pruned = prune_unreferenced_media_parts(&mut pkg);
    assert_eq!(pruned, 1);
    assert!(pkg.part_bytes("word/media/orphan3.png").is_none());

    let mut delta = PartDeltaStore::new();
    delta.stage_upsert("word/customNote.xml", b"<note>staged</note>".to_vec());
    assert_eq!(
        delta.resolve_part(&pkg, "word/customNote.xml"),
        Some(&b"<note>staged</note>"[..])
    );
    assert_eq!(delta.commit_into_package(&mut pkg), 1);
    assert_eq!(
        pkg.part_bytes("word/customNote.xml"),
        Some(&b"<note>staged</note>"[..])
    );
}
