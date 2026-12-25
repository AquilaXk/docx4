use docx4_opc::{
    lenient_recover::open_package_lenient,
    opc_part_catalog::OpcPartRole,
    part_delta_store::{deduplicate_package_media, prune_unreferenced_media_parts, PartDeltaStore},
    rel_uri_graph::{
        analyze_package_relationship_graph, classify_external_target_risk,
        make_opc_relative_target, resolve_opc_relative_target, ExternalTargetRisk,
    },
    zip64_preflight::{build_deterministic_zip64_archive, preflight_zip_archive},
    ContentTypesManifest, OpcError, OpcPackage, PackageLimits, RelStore,
};
use docx4_xml::XmlLimits;

#[test]
fn content_types_manifest_registers_removes_and_resolves_defaults_and_overrides() {
    let raw = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Default Extension="png" ContentType="image/png"/>
  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
</Types>"#;

    let mut manifest = ContentTypesManifest::parse_xml(raw, &XmlLimits::default()).unwrap();
    assert_eq!(
        manifest.mime_for_part("word/document.xml"),
        Some("application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml")
    );
    assert_eq!(
        manifest.mime_for_part("word/media/logo.png"),
        Some("image/png")
    );
    assert_eq!(
        manifest.mime_for_part("word/unknown.xml"),
        Some("application/xml")
    );

    manifest.register_override(
        "word/charts/chart1.xml",
        "application/vnd.openxmlformats-officedocument.drawingml.chart+xml",
    );
    assert_eq!(
        manifest.mime_for_part("word/charts/chart1.xml"),
        Some("application/vnd.openxmlformats-officedocument.drawingml.chart+xml")
    );

    let serialized = manifest.serialize_xml();
    let reparsed = ContentTypesManifest::parse_xml(&serialized, &XmlLimits::default()).unwrap();
    assert_eq!(
        reparsed.mime_for_part("word/charts/chart1.xml"),
        Some("application/vnd.openxmlformats-officedocument.drawingml.chart+xml")
    );

    manifest.remove_override("word/charts/chart1.xml");
    assert_eq!(
        manifest.mime_for_part("word/charts/chart1.xml"),
        Some("application/xml")
    );
}

#[test]
fn rel_store_allocates_monotonic_fresh_rids_and_resolves_nested_targets() {
    let rels_xml = br#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>
  <Relationship Id="rId7" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="https://example.com" TargetMode="External"/>
</Relationships>"#;

    let store = RelStore::parse_rels_xml(
        "word/_rels/document.xml.rels",
        rels_xml,
        &XmlLimits::default(),
    )
    .unwrap();
    let fresh = store.allocate_fresh_rid();
    assert_eq!(fresh.0, "rId8");
    assert_eq!(
        store.resolve_target_for_id("word", "rId1").as_deref(),
        Some("word/styles.xml")
    );
}

#[test]
fn strict_iso29500_package_detection_and_macro_part_rejection() {
    let strict_parts = vec![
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
  <Relationship Id="rId1" Type="http://purl.oclc.org/ooxml/officeDocument/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#
                .to_vec(),
        ),
        (
            String::from("word/document.xml"),
            br#"<w:document xmlns:w="http://purl.oclc.org/ooxml/wordprocessingml/main"><w:body><w:p><w:r><w:t>Strict Conformance</w:t></w:r></w:p></w:body></w:document>"#.to_vec(),
        ),
    ];

    let strict_zip = build_deterministic_zip64_archive(&strict_parts, false);
    let strict_pkg = OpcPackage::open(&strict_zip, &PackageLimits::default()).unwrap();
    let inv = strict_pkg.inventory();
    assert!(inv.has_strict_namespaces);
    let graph = analyze_package_relationship_graph(&strict_pkg);
    assert_eq!(graph.strict_conformance_edges, 1);
    assert_eq!(inv.by_role_counts.get(&OpcPartRole::MainDocument), Some(&1));

    let mut macro_parts = strict_parts.clone();
    macro_parts.push((
        String::from("word/vbaProject.bin"),
        vec![0xD0, 0xCF, 0x11, 0xE0],
    ));
    let macro_zip = build_deterministic_zip64_archive(&macro_parts, false);
    let block_limits = PackageLimits {
        block_macros: true,
        ..PackageLimits::default()
    };
    assert!(matches!(
        OpcPackage::open(&macro_zip, &block_limits),
        Err(OpcError::MacroContentForbidden(_))
    ));

    let compat_limits = PackageLimits::word_reader_compatible();
    assert!(compat_limits.allow_dangling_internal_rels);
}

#[test]
fn multi_directory_media_dedup_pruning_and_ssrf_network_classification() {
    for forbidden in [
        "http://10.24.0.9/beacon.png",
        "http://172.16.0.1/internal",
        "http://172.31.255.254/internal",
        "http://192.168.1.10/router",
        "http://localhost:9000/track",
        "https://metadata.internal/token",
        "http://printer.local/ipp",
    ] {
        assert_eq!(
            classify_external_target_risk(forbidden),
            ExternalTargetRisk::ForbiddenPrivateNetwork,
            "expected private network refusal for {}",
            forbidden
        );
    }
    assert_eq!(
        classify_external_target_risk("http://172.32.0.1/public"),
        ExternalTargetRisk::PlainHttp
    );

    assert_eq!(
        make_opc_relative_target("word/header1.xml", "word/media/shared_banner.png"),
        "media/shared_banner.png"
    );
    assert_eq!(
        resolve_opc_relative_target("word/header1.xml", "media/shared_banner.png").unwrap(),
        "word/media/shared_banner.png"
    );

    let shared_gif = b"GIF89a\x01\x00\x01\x00\x80\x00\x00\xff\xff\xff\x00\x00\x00!\xf9\x04\x01\x00\x00\x00\x00,\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\x02D\x01\x00;".to_vec();
    let parts = vec![
        (
            String::from("[Content_Types].xml"),
            br#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Default Extension="gif" ContentType="image/gif"/>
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
            br#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>Banner</w:t></w:r></w:p></w:body></w:document>"#.to_vec(),
        ),
        (
            String::from("word/header1.xml"),
            br#"<w:hdr xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:p/></w:hdr>"#.to_vec(),
        ),
        (
            String::from("word/_rels/document.xml.rels"),
            br#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rIdHdr" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/header" Target="header1.xml"/>
  <Relationship Id="rIdGifA" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/a.gif"/>
</Relationships>"#
                .to_vec(),
        ),
        (
            String::from("word/_rels/header1.xml.rels"),
            br#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rIdGifB" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/b.gif"/>
</Relationships>"#
                .to_vec(),
        ),
        (String::from("word/media/a.gif"), shared_gif.clone()),
        (String::from("word/media/b.gif"), shared_gif.clone()),
        (String::from("word/media/unused.gif"), vec![0x47, 0x49, 0x46, 0x38, 0x39, 0x61]),
    ];

    let zip = build_deterministic_zip64_archive(&parts, false);
    assert!(preflight_zip_archive(&zip, &PackageLimits::default()).is_ok());

    let lim = PackageLimits {
        validate_media_magic: false,
        ..PackageLimits::default()
    };
    let mut pkg = OpcPackage::open(&zip, &lim).unwrap();
    let names = OpcPackage::inspect_raw_zip_entry_names(&zip).unwrap();
    assert_eq!(names.len(), 9);

    let dedup = deduplicate_package_media(&mut pkg);
    assert_eq!(dedup.removed_duplicate_parts, 1);
    assert_eq!(dedup.rewritten_relationships, 1);
    assert_eq!(
        pkg.resolve_media_bytes_for_part("word/header1.xml", "rIdGifB"),
        Some(shared_gif.as_slice())
    );
    assert_eq!(prune_unreferenced_media_parts(&mut pkg), 1);

    let saved = pkg.save_unchecked();
    let recovered = open_package_lenient(&saved, &lim).unwrap();
    assert!(!recovered.used_local_header_salvage);

    let mut overlay = PartDeltaStore::default();
    overlay.stage_delete("word/media/a.gif");
    assert_eq!(overlay.commit_into_package(&mut pkg), 1);
}
