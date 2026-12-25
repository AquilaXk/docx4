use docx4_model::OpcPackageModelExt;
use std::collections::BTreeMap;

use docx4_opc::{
    cfb_container::CfbCompoundArchive,
    customxml_digitalsig::{
        audit_package_digital_signatures, create_package_part_digest_manifest,
        find_custom_xml_by_store_id, insert_custom_xml_store_part,
    },
    docprops_core_app::{
        read_package_metadata, write_package_metadata, CoreDocumentProperties, CustomPropValue,
        ExtendedAppProperties,
    },
    lenient_recover::{open_package_lenient, RecoveryIssueKind},
    opc_part_catalog::{
        build_package_inventory, repair_missing_content_type_overrides, OpcPartRole,
    },
    part_delta_store::{deduplicate_package_media, prune_unreferenced_media_parts, PartDeltaStore},
    rel_uri_graph::{
        analyze_package_relationship_graph, translate_rel_type_strict_to_transitional,
        translate_rel_type_transitional_to_strict, translate_xml_namespaces_strict_to_transitional,
        translate_xml_namespaces_transitional_to_strict,
    },
    zip64_preflight::{build_deterministic_zip64_archive, preflight_zip_archive},
    OpcPackage, PackageLimits,
};
use docx4_xml::{
    mc_preprocessor::{preprocess_markup_compatibility, McCapabilityProfile},
    stream_writer::{XmlStreamWriter, XmlWriterConfig},
    xpath_query::{evaluate_xpath_text, mutate_xpath_value, parse_prefix_mappings},
    XmlDocument, XmlLimits,
};

fn build_enterprise_package(force_zip64: bool) -> Vec<u8> {
    let mut doc_w = XmlStreamWriter::with_config(XmlWriterConfig::default());
    doc_w.start_element(
        "w:document",
        &[
            (
                "xmlns:w",
                "http://schemas.openxmlformats.org/wordprocessingml/2006/main",
            ),
            (
                "xmlns:r",
                "http://schemas.openxmlformats.org/officeDocument/2006/relationships",
            ),
            (
                "xmlns:mc",
                "http://schemas.openxmlformats.org/markup-compatibility/2006",
            ),
            (
                "xmlns:w14",
                "http://schemas.microsoft.com/office/word/2010/wordml",
            ),
            ("mc:Ignorable", "w14"),
        ],
    );
    doc_w.start_element("w:body", &[]);
    for idx in 1..=12 {
        doc_w.start_element("w:p", &[("w14:paraId", &format!("{:08X}", idx * 4099))]);
        doc_w.start_element("w:r", &[]);
        doc_w.write_text_element("w:t", &format!("Enterprise Clause {} ", idx));
        doc_w.end_element();
        doc_w.end_element();
    }
    doc_w.end_element();
    doc_w.end_element();

    let png_stub = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR\x00\x00\x00\x02\x00\x00\x00\x02\x08\x02\x00\x00\x00\xfd\xd4\x9as\x00\x00\x00\x00IEND\xaeB`\x82".to_vec();

    let parts = vec![
        (
            String::from("[Content_Types].xml"),
            br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Default Extension="png" ContentType="image/png"/>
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
        (String::from("word/document.xml"), doc_w.finish_bytes()),
        (
            String::from("word/styles.xml"),
            br#"<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"/>"#.to_vec(),
        ),
        (
            String::from("word/settings.xml"),
            br#"<w:settings xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:defaultTabStop w:val="720"/></w:settings>"#.to_vec(),
        ),
        (
            String::from("word/header1.xml"),
            br#"<w:hdr xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:p><w:r><w:t>Top Banner</w:t></w:r></w:p></w:hdr>"#.to_vec(),
        ),
        (
            String::from("word/footer1.xml"),
            br#"<w:ftr xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:p><w:r><w:t>Bottom Notice</w:t></w:r></w:p></w:ftr>"#.to_vec(),
        ),
        (
            String::from("word/_rels/document.xml.rels"),
            br#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rIdStyles" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>
  <Relationship Id="rIdSettings" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/settings" Target="settings.xml"/>
  <Relationship Id="rIdHdr1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/header" Target="header1.xml"/>
  <Relationship Id="rIdFtr1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/footer" Target="footer1.xml"/>
  <Relationship Id="rIdLogoA" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/logo_a.png"/>
  <Relationship Id="rIdLogoB" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/logo_b.png"/>
</Relationships>"#
                .to_vec(),
        ),
        (String::from("word/media/logo_a.png"), png_stub.clone()),
        (String::from("word/media/logo_b.png"), png_stub),
        (String::from("word/media/stale_cache.png"), vec![9, 9, 9, 9]),
    ];

    build_deterministic_zip64_archive(&parts, force_zip64)
}

#[test]
fn full_lifecycle_preflight_repair_customxml_xpath_dedup_sign_and_cfb_wrap() {
    let zip64_bytes = build_enterprise_package(true);
    let preflight = preflight_zip_archive(&zip64_bytes, &PackageLimits::default()).unwrap();
    assert!(preflight.is_zip64_archive);
    assert_eq!(preflight.total_entries, 11);

    let zip32_bytes = build_enterprise_package(false);
    let lim = PackageLimits {
        validate_media_magic: false,
        ..PackageLimits::default()
    };
    let mut pkg = OpcPackage::open(&zip32_bytes, &lim).unwrap();
    let xl = XmlLimits::default();

    let fixed_ct = repair_missing_content_type_overrides(&mut pkg).unwrap();
    assert!(fixed_ct >= 5);

    let dedup = deduplicate_package_media(&mut pkg);
    assert_eq!(dedup.removed_duplicate_parts, 1);
    assert_eq!(prune_unreferenced_media_parts(&mut pkg), 1);

    insert_custom_xml_store_part(
        &mut pkg,
        1,
        "{CAFEBABE-1234-5678-9ABC-DEF012345678}",
        Some("urn:enterprise:contract:2026"),
        br#"<c:contract xmlns:c="urn:enterprise:contract:2026"><c:client>Hanbit Corp</c:client><c:value>120000000</c:value></c:contract>"#.to_vec(),
    );

    let (store_path, mut store_doc) =
        find_custom_xml_by_store_id(&pkg, "cafebabe-1234-5678-9abc-def012345678", &xl)
            .unwrap()
            .unwrap();
    let ns_map = parse_prefix_mappings("xmlns:k='urn:enterprise:contract:2026'");
    assert_eq!(
        evaluate_xpath_text(&store_doc.root, "/k:contract/k:client", &ns_map).unwrap(),
        Some(String::from("Hanbit Corp"))
    );
    mutate_xpath_value(
        &mut store_doc.root,
        "/k:contract/k:value",
        &ns_map,
        "150000000",
    )
    .unwrap();
    pkg.update_part(&store_path, store_doc.canonical_bytes())
        .unwrap();

    let core = CoreDocumentProperties {
        title: Some(String::from("Master Service Agreement")),
        creator: Some(String::from("Legal Ops")),
        revision: Some(3),
        ..CoreDocumentProperties::default()
    };
    let app = ExtendedAppProperties {
        pages: Some(4),
        words: Some(980),
        ..ExtendedAppProperties::default()
    };
    let mut custom = BTreeMap::new();
    custom.insert(
        String::from("ContractId"),
        CustomPropValue::Text(String::from("MSA-2026-09")),
    );
    write_package_metadata(&mut pkg, Some(&core), Some(&app), Some(&custom));

    let mut delta = PartDeltaStore::new();
    delta.stage_upsert(
        "word/webSettings.xml",
        br#"<w:webSettings xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:optimizeForBrowser/></w:webSettings>"#.to_vec(),
    );
    delta.commit_into_package(&mut pkg);

    let digests = create_package_part_digest_manifest(&pkg, &xl);
    let doc_hash = digests.get("word/document.xml").unwrap();
    let store_hash = digests.get("customXml/item1.xml").unwrap();
    let sig_doc = format!(
        r#"<Signature xmlns="http://www.w3.org/2000/09/xmldsig#">
  <SignedInfo>
    <Reference URI="/word/document.xml"><DigestValue>{}</DigestValue></Reference>
    <Reference URI="/customXml/item1.xml"><DigestValue>{}</DigestValue></Reference>
  </SignedInfo>
</Signature>"#,
        doc_hash, store_hash
    );
    pkg.update_part("_xmlsignatures/origin.sigs", Vec::new())
        .unwrap();
    pkg.update_part("_xmlsignatures/sig1.xml", sig_doc.into_bytes())
        .unwrap();

    let sig_check = audit_package_digital_signatures(&pkg, &xl).unwrap();
    assert!(sig_check.all_digests_valid);
    assert_eq!(sig_check.references.len(), 2);

    let final_zip = pkg.save().unwrap();

    let mut ole_streams = BTreeMap::new();
    ole_streams.insert(String::from("Package"), final_zip.clone());
    ole_streams.insert(String::from("CompObj"), vec![1, 0, 254, 255]);
    let cfb = CfbCompoundArchive {
        major_version: 3,
        sector_size: 512,
        streams: ole_streams,
    };
    let cfb_bytes = cfb.encode_v3_bytes();
    let parsed_cfb = CfbCompoundArchive::parse(&cfb_bytes).unwrap();
    let inner_zip = parsed_cfb.streams.get("Package").unwrap();

    let reopened = OpcPackage::open(inner_zip, &lim).unwrap();
    let inv = build_package_inventory(&reopened);
    assert_eq!(inv.by_role_counts.get(&OpcPartRole::MainDocument), Some(&1));
    assert_eq!(inv.by_role_counts.get(&OpcPartRole::WebSettings), Some(&1));
    let rel_audit = analyze_package_relationship_graph(&reopened);
    assert!(rel_audit.dangling_targets.is_empty());

    let (rc, ra, rcu) = read_package_metadata(&reopened, &xl).unwrap();
    assert_eq!(rc.unwrap().revision, Some(3));
    assert_eq!(ra.unwrap().pages, Some(4));
    assert_eq!(
        rcu.get("ContractId"),
        Some(&CustomPropValue::Text(String::from("MSA-2026-09")))
    );

    let raw_doc_xml = reopened.part_bytes("word/document.xml").unwrap();
    let xml_doc = XmlDocument::parse_streaming(raw_doc_xml, &xl).unwrap();
    let mut strip_2007 = McCapabilityProfile::word_2007_baseline();
    strip_2007.strip_ignorable_attributes = true;
    let downgraded = preprocess_markup_compatibility(&xml_doc, &strip_2007).unwrap();
    let body_el = downgraded.root.child_elements().next().unwrap();
    let first_p = body_el.child_elements().next().unwrap();
    assert_eq!(first_p.attr("w14:paraId"), None);

    let doc_str = std::str::from_utf8(raw_doc_xml).unwrap();
    let strict_doc = translate_xml_namespaces_transitional_to_strict(doc_str);
    assert_ne!(strict_doc, doc_str);
    assert_eq!(
        translate_xml_namespaces_strict_to_transitional(&strict_doc),
        doc_str
    );

    let rel_t = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/header";
    let rel_s = translate_rel_type_transitional_to_strict(rel_t);
    assert_eq!(translate_rel_type_strict_to_transitional(&rel_s), rel_t);

    let cut = final_zip.len() - 40;
    let recovered = open_package_lenient(&final_zip[..cut], &lim).unwrap();
    assert!(recovered.used_local_header_salvage);
    assert!(recovered
        .warnings
        .iter()
        .any(|w| w.kind == RecoveryIssueKind::MissingCentralDirectory));
    assert!(recovered
        .package
        .load_main_document(&xl)
        .unwrap()
        .plain_text()
        .contains("Enterprise Clause 1"));
}
