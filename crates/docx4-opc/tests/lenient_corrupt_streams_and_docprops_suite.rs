use std::collections::BTreeMap;

use docx4_opc::{
    cfb_container::CfbCompoundArchive,
    customxml_digitalsig::{
        discover_custom_xml_parts, find_custom_xml_by_store_id, insert_custom_xml_store_part,
        normalize_store_item_id,
    },
    docprops_core_app::{
        parse_custom_properties_xml, serialize_custom_properties_xml, CoreDocumentProperties,
        CustomPropValue, ExtendedAppProperties,
    },
    lenient_recover::{
        open_package_lenient, synthesize_content_types_xml, synthesize_root_rels_xml,
    },
    zip64_preflight::{build_deterministic_zip64_archive, preflight_zip_archive},
    OpcError, OpcPackage, PackageLimits,
};
use docx4_xml::XmlLimits;

#[test]
fn docprops_all_fields_and_vtypes_roundtrip_without_precision_or_text_loss() {
    let core = CoreDocumentProperties {
        title: Some(String::from("한글 및 영문 하이브리드 문서 제목")),
        subject: Some(String::from("Core Engine Parity Verification")),
        creator: Some(String::from("Architecture Group")),
        keywords: Some(String::from("ooxml, opc, zip64, cfb, strict")),
        description: Some(String::from(
            "Full roundtrip verification of Dublin Core metadata",
        )),
        last_modified_by: Some(String::from("Automated Verifier")),
        revision: Some(42),
        category: Some(String::from("Specification")),
        content_status: Some(String::from("Final")),
        language: Some(String::from("ko-KR")),
        created_iso: Some(String::from("2026-01-15T09:00:00Z")),
        modified_iso: Some(String::from("2026-12-23T18:45:12+09:00")),
    };
    let core_xml = core.serialize_xml();
    let parsed_core = CoreDocumentProperties::parse_xml(&core_xml, &XmlLimits::default()).unwrap();
    assert_eq!(parsed_core, core);
    assert_eq!(parsed_core.created_parsed().unwrap().year, 2026);
    assert_eq!(
        parsed_core.modified_parsed().unwrap().tz_offset_minutes,
        540
    );

    let app = ExtendedAppProperties {
        template: String::from("EnterpriseReport.dotx"),
        application: String::from("docx4 Core Engine"),
        app_version: String::from("16.0100"),
        pages: Some(188),
        words: Some(54_320),
        characters: Some(298_400),
        characters_with_spaces: Some(351_100),
        lines: Some(4_510),
        paragraphs: Some(2_152),
        total_time_minutes: Some(135),
        company: Some(String::from("Seoul Systems Lab")),
        doc_security: 4,
    };
    let app_xml = app.serialize_xml();
    let parsed_app = ExtendedAppProperties::parse_xml(&app_xml, &XmlLimits::default()).unwrap();
    assert_eq!(parsed_app, app);

    let mut custom = BTreeMap::new();
    custom.insert(
        String::from("Classification"),
        CustomPropValue::Text(String::from("Internal Engineering")),
    );
    custom.insert(String::from("BuildNumber"), CustomPropValue::Int32(202612));
    custom.insert(String::from("PassRate"), CustomPropValue::Float64(99.75));
    custom.insert(String::from("SignedOff"), CustomPropValue::Bool(true));
    custom.insert(
        String::from("FreezeTimestamp"),
        CustomPropValue::FileTimeIso(String::from("2026-12-23T00:00:00Z")),
    );

    let custom_xml = serialize_custom_properties_xml(&custom);
    let parsed_custom = parse_custom_properties_xml(&custom_xml, &XmlLimits::default()).unwrap();
    assert_eq!(parsed_custom, custom);
}

#[test]
fn synthesized_manifests_and_multi_store_custom_xml_discovery() {
    assert_eq!(
        normalize_store_item_id("aabbccdd-1122-3344-5566-77889900aabb"),
        "{AABBCCDD-1122-3344-5566-77889900AABB}"
    );

    let mut raw_parts = BTreeMap::new();
    raw_parts.insert(
        String::from("word/document.xml"),
        br#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>Salvage</w:t></w:r></w:p></w:body></w:document>"#.to_vec(),
    );
    raw_parts.insert(String::from("word/styles.xml"), b"<w:styles/>".to_vec());
    raw_parts.insert(
        String::from("word/footnotes.xml"),
        b"<w:footnotes/>".to_vec(),
    );
    raw_parts.insert(String::from("word/endnotes.xml"), b"<w:endnotes/>".to_vec());
    raw_parts.insert(String::from("word/comments.xml"), b"<w:comments/>".to_vec());
    raw_parts.insert(String::from("word/fontTable.xml"), b"<w:fonts/>".to_vec());
    raw_parts.insert(
        String::from("word/numbering.xml"),
        b"<w:numbering/>".to_vec(),
    );
    raw_parts.insert(String::from("word/settings.xml"), b"<w:settings/>".to_vec());

    let ct_bytes = synthesize_content_types_xml(&raw_parts);
    let rels_bytes = synthesize_root_rels_xml("word/document.xml");

    let archive_vec = vec![
        (String::from("[Content_Types].xml"), ct_bytes),
        (String::from("_rels/.rels"), rels_bytes),
        (
            String::from("word/document.xml"),
            raw_parts.get("word/document.xml").unwrap().clone(),
        ),
    ];
    let zip = build_deterministic_zip64_archive(&archive_vec, false);
    let mut pkg = OpcPackage::open(&zip, &PackageLimits::default()).unwrap();

    insert_custom_xml_store_part(
        &mut pkg,
        1,
        "{11111111-2222-3333-4444-555555555555}",
        Some("urn:schema:alpha"),
        b"<alpha><val>One</val></alpha>".to_vec(),
    );
    insert_custom_xml_store_part(
        &mut pkg,
        2,
        "66666666-7777-8888-9999-aaaaaaaaaaaa",
        Some("urn:schema:beta"),
        b"<beta><val>Two</val></beta>".to_vec(),
    );

    let xl = XmlLimits::default();
    let discovered = discover_custom_xml_parts(&pkg, &xl).unwrap();
    assert_eq!(discovered.len(), 2);
    assert_eq!(
        discovered[0].schema_uris,
        vec![String::from("urn:schema:alpha")]
    );
    assert_eq!(
        discovered[1].schema_uris,
        vec![String::from("urn:schema:beta")]
    );

    let (part_b, doc_b) =
        find_custom_xml_by_store_id(&pkg, "{66666666-7777-8888-9999-AAAAAAAAAAAA}", &xl)
            .unwrap()
            .unwrap();
    assert_eq!(part_b, "customXml/item2.xml");
    assert_eq!(doc_b.root.deep_text_concat(), "Two");
    assert!(
        find_custom_xml_by_store_id(&pkg, "{99999999-0000-0000-0000-000000000000}", &xl)
            .unwrap()
            .is_none()
    );
}

#[test]
fn non_zip_and_oversize_inputs_fail_gracefully_across_strict_lenient_and_cfb_paths() {
    let garbage = b"plain ascii text that is neither PK zip nor D0CF compound binary";
    assert_eq!(
        preflight_zip_archive(garbage, &PackageLimits::default()),
        Err(OpcError::NotAZipArchive)
    );
    assert_eq!(
        open_package_lenient(garbage, &PackageLimits::default()).unwrap_err(),
        OpcError::NotAZipArchive
    );
    assert!(!CfbCompoundArchive::is_cfb_bytes(garbage));

    let parts = vec![(String::from("word/document.xml"), vec![b'x'; 8192])];
    let zip = build_deterministic_zip64_archive(&parts, false);
    let tiny_limits = PackageLimits {
        max_part_uncompressed_bytes: 2048,
        ..PackageLimits::default()
    };
    assert!(matches!(
        preflight_zip_archive(&zip, &tiny_limits),
        Err(OpcError::PartTooLarge { .. })
    ));
}
