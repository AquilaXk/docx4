use std::collections::BTreeMap;

use docx4_opc::{
    cfb_container::{cfb_name_cmp, CfbCompoundArchive, CfbContainerError},
    crc32_bitwise_baseline, crc32_ieee,
    customxml_digitalsig::{
        audit_package_digital_signatures, create_package_part_digest_manifest,
        discover_custom_xml_parts, find_custom_xml_by_store_id, insert_custom_xml_store_part,
        normalize_store_item_id,
    },
    docprops_core_app::{
        parse_custom_properties_xml, read_package_metadata, serialize_custom_properties_xml,
        write_package_metadata, CoreDocumentProperties, CustomPropValue, ExtendedAppProperties,
    },
    lenient_recover::{open_package_lenient, RecoveryIssueKind},
    opc_part_catalog::{
        build_package_inventory, classify_by_canonical_path_convention,
        classify_explicit_content_type, default_mime_for_role,
        repair_missing_content_type_overrides, OpcPartRole,
    },
    part_delta_store::{deduplicate_package_media, prune_unreferenced_media_parts, PartDeltaStore},
    rel_uri_graph::{
        analyze_package_relationship_graph, classify_external_target_risk,
        make_opc_relative_target, owner_part_from_rels_path, rels_path_for_owner_part,
        resolve_opc_relative_target, translate_rel_type_strict_to_transitional,
        translate_rel_type_transitional_to_strict, ExternalTargetRisk,
    },
    zip64_preflight::{
        build_deterministic_zip64_archive, extract_verified_entry_bytes, locate_eocd32,
        locate_zip64_eocd, preflight_zip_archive, sanitize_and_validate_zip_path,
    },
    ContentTypesManifest, OpcError, OpcPackage, PackageLimits, RelStore,
};
use docx4_xml::{
    c14n_digest::{
        canonical_c14n_sha256_base64, render_canonical_c14n, C14nOptions, CanonicalXmlMode,
    },
    dom_patch::{apply_dom_edit, diff_xml_elements, measure_xml_tree_stats, DomEditOp},
    mc_preprocessor::{preprocess_markup_compatibility, McCapabilityProfile},
    stream_pull::{XmlPullEvent, XmlPullReader},
    stream_writer::{XmlStreamWriter, XmlWriterConfig},
    xpath_query::{evaluate_xpath_text, mutate_xpath_value, parse_prefix_mappings},
    XmlDocument, XmlElement, XmlLimits,
};

#[test]
fn multi_section_academic_thesis_package_exercises_all_story_charts_diagrams_and_fonts() {
    let mut doc_writer = XmlStreamWriter::with_config(XmlWriterConfig::default());
    doc_writer.start_element(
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
        ],
    );
    doc_writer.start_element("w:body", &[]);
    for chapter in 1..=10 {
        doc_writer.start_element("w:p", &[]);
        doc_writer.start_element("w:pPr", &[]);
        doc_writer.empty_element("w:pStyle", &[("w:val", "Heading1")]);
        doc_writer.end_element();
        doc_writer.start_element("w:r", &[]);
        doc_writer.write_text_element(
            "w:t",
            &format!("Chapter {}: Distributed Typesetting", chapter),
        );
        doc_writer.end_element();
        doc_writer.end_element();

        doc_writer.start_element("w:p", &[]);
        doc_writer.start_element("w:r", &[]);
        doc_writer.write_text_element(
            "w:t",
            "Deterministic fixed-point layout guarantees identical line breaks across architectures.",
        );
        doc_writer.end_element();
        doc_writer.end_element();
    }
    doc_writer.end_element();
    doc_writer.end_element();

    let mut parts = vec![
        (
            String::from("[Content_Types].xml"),
            br#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Default Extension="odttf" ContentType="application/vnd.openxmlformats-officedocument.obfuscatedFont"/>
  <Default Extension="emf" ContentType="image/x-emf"/>
  <Default Extension="xlsx" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"/>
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
        (String::from("word/document.xml"), doc_writer.finish_bytes()),
        (
            String::from("word/styles.xml"),
            br#"<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"/>"#.to_vec(),
        ),
        (
            String::from("word/numbering.xml"),
            br#"<w:numbering xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"/>"#.to_vec(),
        ),
        (
            String::from("word/fontTable.xml"),
            br#"<w:fonts xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"/>"#.to_vec(),
        ),
        (
            String::from("word/theme/theme1.xml"),
            br#"<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="ThesisTheme"/>"#.to_vec(),
        ),
        (
            String::from("word/charts/chart1.xml"),
            br#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"/>"#.to_vec(),
        ),
        (
            String::from("word/charts/chartEx1.xml"),
            br#"<cx:chartSpace xmlns:cx="http://schemas.microsoft.com/office/drawing/2014/chartex"/>"#.to_vec(),
        ),
        (
            String::from("word/diagrams/data1.xml"),
            br#"<dgm:dataModel xmlns:dgm="http://schemas.openxmlformats.org/drawingml/2006/diagram"/>"#.to_vec(),
        ),
        (
            String::from("word/diagrams/layout1.xml"),
            br#"<dgm:layoutDef xmlns:dgm="http://schemas.openxmlformats.org/drawingml/2006/diagram"/>"#.to_vec(),
        ),
        (
            String::from("word/embeddings/Workbook1.xlsx"),
            vec![0x50, 0x4B, 0x03, 0x04, 0x14, 0x00],
        ),
        (
            String::from("word/fonts/font1.odttf"),
            vec![0x01; 128],
        ),
        (
            String::from("word/media/figure1.emf"),
            vec![0x01, 0x00, 0x00, 0x00, 0x6C, 0x00, 0x00, 0x00],
        ),
        (
            String::from("word/_rels/document.xml.rels"),
            br#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rIdSt" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>
  <Relationship Id="rIdNm" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/numbering" Target="numbering.xml"/>
  <Relationship Id="rIdFt" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/fontTable" Target="fontTable.xml"/>
  <Relationship Id="rIdTh" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="theme/theme1.xml"/>
  <Relationship Id="rIdCh" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart" Target="charts/chart1.xml"/>
  <Relationship Id="rIdCx" Type="http://schemas.microsoft.com/office/2014/relationships/chartEx" Target="charts/chartEx1.xml"/>
  <Relationship Id="rIdDg" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/diagramData" Target="diagrams/data1.xml"/>
  <Relationship Id="rIdDl" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/diagramLayout" Target="diagrams/layout1.xml"/>
  <Relationship Id="rIdEm" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/Image" Target="media/figure1.emf"/>
</Relationships>"#
                .to_vec(),
        ),
        (
            String::from("word/charts/_rels/chart1.xml.rels"),
            br#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rIdWb" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/package" Target="../embeddings/Workbook1.xlsx"/>
</Relationships>"#
                .to_vec(),
        ),
        (
            String::from("word/_rels/fontTable.xml.rels"),
            br#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rIdF1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/font" Target="fonts/font1.odttf"/>
</Relationships>"#
                .to_vec(),
        ),
    ];

    parts.sort_by(|a, b| a.0.cmp(&b.0));
    let zip64 = build_deterministic_zip64_archive(&parts, true);
    let eocd32 = locate_eocd32(&zip64).unwrap();
    let (z64_cnt, _, _) = locate_zip64_eocd(&zip64, eocd32).unwrap();
    assert_eq!(z64_cnt as usize, parts.len());

    let lim = PackageLimits {
        validate_media_magic: false,
        ..PackageLimits::default()
    };
    let pre = preflight_zip_archive(&zip64, &lim).unwrap();
    for ent in &pre.entries {
        let data = extract_verified_entry_bytes(&zip64, ent, 1024 * 1024).unwrap();
        assert_eq!(crc32_ieee(&data), ent.crc32_expected);
        assert_eq!(crc32_bitwise_baseline(&data), ent.crc32_expected);
    }

    let zip32 = build_deterministic_zip64_archive(&parts, false);
    let mut pkg = OpcPackage::open(&zip32, &lim).unwrap();
    let added_overrides = repair_missing_content_type_overrides(&mut pkg).unwrap();
    assert!(added_overrides >= 7);

    let inv = build_package_inventory(&pkg);
    assert_eq!(inv.by_role_counts.get(&OpcPartRole::ChartSpace), Some(&1));
    assert_eq!(inv.by_role_counts.get(&OpcPartRole::ChartExSpace), Some(&1));
    assert_eq!(inv.by_role_counts.get(&OpcPartRole::DiagramData), Some(&1));
    assert_eq!(
        inv.by_role_counts.get(&OpcPartRole::EmbeddedSpreadsheet),
        Some(&1)
    );
    assert_eq!(
        inv.by_role_counts.get(&OpcPartRole::EmbeddedFontOdttf),
        Some(&1)
    );
    assert_eq!(
        inv.by_role_counts.get(&OpcPartRole::MediaVectorMetafile),
        Some(&1)
    );
    assert!(inv.total_embedded_bytes >= 134);
    assert!(inv.total_media_bytes >= 8);

    let graph = analyze_package_relationship_graph(&pkg);
    assert!(graph.dangling_targets.is_empty());
    assert!(graph.orphan_parts.is_empty());
    assert!(!graph.cycle_detected);
}

#[test]
fn stress_cfb_multi_stream_tree_and_delta_overlay_idempotence() {
    let mut cfb_map = BTreeMap::new();
    for idx in 0..32 {
        let name = format!("Stream_{:02X}", idx);
        let len = if idx % 3 == 0 {
            0
        } else if idx % 2 == 0 {
            190 + idx * 17
        } else {
            4200 + idx * 131
        };
        let payload: Vec<u8> = (0..len).map(|b| ((b * 29 + idx) & 0xFF) as u8).collect();
        cfb_map.insert(name, payload);
    }

    let cfb = CfbCompoundArchive {
        major_version: 3,
        sector_size: 512,
        streams: cfb_map.clone(),
    };
    let raw_cfb = cfb.encode_v3_bytes();
    let decoded = CfbCompoundArchive::parse(&raw_cfb).unwrap();
    assert_eq!(decoded.streams, cfb_map);
    assert_eq!(
        CfbCompoundArchive::parse(&raw_cfb[..516]),
        Err(CfbContainerError::TruncatedSector)
    );
    assert_eq!(cfb_name_cmp("A", "BB"), std::cmp::Ordering::Less);

    assert_eq!(
        sanitize_and_validate_zip_path("./word//charts/./chart1.xml").unwrap(),
        "word/charts/chart1.xml"
    );
    assert_eq!(
        owner_part_from_rels_path("word/charts/_rels/chart1.xml.rels"),
        "word/charts/chart1.xml"
    );
    assert_eq!(
        rels_path_for_owner_part("word/document.xml"),
        "word/_rels/document.xml.rels"
    );
    assert_eq!(
        make_opc_relative_target("word/diagrams/data1.xml", "word/media/icon.png"),
        "../media/icon.png"
    );
    assert_eq!(
        resolve_opc_relative_target("word/diagrams/data1.xml", "../media/icon.png").unwrap(),
        "word/media/icon.png"
    );
    assert_eq!(
        classify_external_target_risk("vbscript:msgbox(1)"),
        ExternalTargetRisk::ForbiddenScriptScheme
    );
    assert_eq!(
        classify_by_canonical_path_convention("docProps/thumbnail.jpeg"),
        OpcPartRole::ThumbnailImage
    );
    assert_eq!(
        classify_explicit_content_type("application/rtf"),
        Some(OpcPartRole::AltChunkRtf)
    );
    assert!(default_mime_for_role(OpcPartRole::UnknownPart).is_none());

    let t_rel = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles";
    let s_rel = translate_rel_type_transitional_to_strict(t_rel);
    assert_eq!(translate_rel_type_strict_to_transitional(&s_rel), t_rel);

    let xl = XmlLimits::default();
    let ct_raw = br#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/></Types>"#;
    let ct = ContentTypesManifest::parse_xml(ct_raw, &xl).unwrap();
    assert_eq!(ct.mime_for_part("foo.xml"), Some("application/xml"));

    let rel_raw = br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId3" Type="urn:t" Target="styles.xml"/></Relationships>"#;
    let rs = RelStore::parse_rels_xml("word/_rels/document.xml.rels", rel_raw, &xl).unwrap();
    assert_eq!(rs.allocate_fresh_rid().0, "rId4");

    let base_parts = vec![
        (String::from("[Content_Types].xml"), ct.serialize_xml()),
        (
            String::from("_rels/.rels"),
            br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#.to_vec(),
        ),
        (
            String::from("word/document.xml"),
            br#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>Idempotent Base</w:t></w:r></w:p></w:body></w:document>"#.to_vec(),
        ),
    ];
    let z = build_deterministic_zip64_archive(&base_parts, false);
    let mut pkg = OpcPackage::open(&z, &PackageLimits::default()).unwrap();

    let mut store = PartDeltaStore::new();
    store.stage_upsert("word/extra.xml", b"<extra/>".to_vec());
    store.stage_upsert("word/extra.xml", b"<extra v='2'/>".to_vec());
    assert_eq!(store.staged_count(), 1);
    store.commit_into_package(&mut pkg);
    assert_eq!(
        pkg.part_bytes("word/extra.xml"),
        Some(&b"<extra v='2'/>"[..])
    );

    assert_eq!(deduplicate_package_media(&mut pkg).scanned_media_parts, 0);
    assert_eq!(prune_unreferenced_media_parts(&mut pkg), 0);

    let norm_guid = normalize_store_item_id("{00112233-4455-6677-8899-aabbccddeeff}");
    insert_custom_xml_store_part(
        &mut pkg,
        1,
        &norm_guid,
        None,
        b"<root><k>v</k></root>".to_vec(),
    );
    assert_eq!(discover_custom_xml_parts(&pkg, &xl).unwrap().len(), 1);
    assert!(find_custom_xml_by_store_id(&pkg, &norm_guid, &xl)
        .unwrap()
        .is_some());

    let core = CoreDocumentProperties::default();
    let app = ExtendedAppProperties::default();
    let mut cprops = BTreeMap::new();
    cprops.insert(String::from("Flag"), CustomPropValue::Bool(false));
    let cxml = serialize_custom_properties_xml(&cprops);
    assert_eq!(parse_custom_properties_xml(&cxml, &xl).unwrap(), cprops);
    write_package_metadata(&mut pkg, Some(&core), Some(&app), Some(&cprops));
    assert!(read_package_metadata(&pkg, &xl).is_ok());

    let mf = create_package_part_digest_manifest(&pkg, &xl);
    assert!(mf.contains_key("word/document.xml"));
    let empty_sig = audit_package_digital_signatures(&pkg, &xl).unwrap();
    assert!(!empty_sig.all_digests_valid);

    let saved = pkg.save().unwrap();
    let broken = &saved[..saved.len() - 28];
    let rec = open_package_lenient(broken, &PackageLimits::default()).unwrap();
    assert!(rec
        .warnings
        .iter()
        .any(|w| w.kind == RecoveryIssueKind::MissingCentralDirectory));

    let doc_bytes = rec.package.part_bytes("word/document.xml").unwrap();
    let mut reader = XmlPullReader::from_bytes(doc_bytes, xl.clone()).unwrap();
    while reader.next_event().unwrap() != XmlPullEvent::EndOfDocument {}

    let mut xdoc = XmlDocument::parse_streaming(doc_bytes, &xl).unwrap();
    let _ =
        preprocess_markup_compatibility(&xdoc, &McCapabilityProfile::word_2024_desktop()).unwrap();
    let ns = parse_prefix_mappings(
        "xmlns:w='http://schemas.openxmlformats.org/wordprocessingml/2006/main'",
    );
    assert_eq!(
        evaluate_xpath_text(&xdoc.root, "//w:t", &ns).unwrap(),
        Some(String::from("Idempotent Base"))
    );
    mutate_xpath_value(&mut xdoc.root, "//w:t", &ns, "Mutated Base").unwrap();
    let mut child = XmlElement::new("w:p");
    child.set_attr("w:tag", "added");
    apply_dom_edit(
        &mut xdoc.root,
        DomEditOp::InsertChild {
            parent_path: vec![0],
            index: 1,
            element: child,
        },
    );
    let _ = measure_xml_tree_stats(&xdoc.root);
    let _ = diff_xml_elements(&xdoc.root, &xdoc.root);
    let _ = render_canonical_c14n(
        &xdoc,
        &C14nOptions {
            mode: CanonicalXmlMode::InclusiveC14n10,
            ..C14nOptions::default()
        },
    );
    assert!(!canonical_c14n_sha256_base64(&xdoc, &C14nOptions::default()).is_empty());
    assert_ne!(
        OpcError::NotAZipArchive,
        OpcError::UnsupportedCompressionMethod(99)
    );
}
