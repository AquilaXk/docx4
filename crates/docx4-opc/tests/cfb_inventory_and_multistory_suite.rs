use docx4_model::OpcPackageModelExt;
use std::collections::BTreeMap;

use docx4_opc::{
    cfb_container::{cfb_name_cmp, CfbCompoundArchive, CfbContainerError},
    opc_part_catalog::{
        build_package_inventory, classify_by_canonical_path_convention,
        classify_explicit_content_type, classify_mime_and_path, default_mime_for_role,
        repair_missing_content_type_overrides, OpcPartRole,
    },
    zip64_preflight::build_deterministic_zip64_archive,
    OpcPackage, PackageLimits,
};
use docx4_xml::XmlLimits;

#[test]
fn cfb_archive_handles_empty_mini_and_multi_sector_streams_and_rejects_corrupt_headers() {
    assert_eq!(
        CfbCompoundArchive::parse(b"not-a-cfb"),
        Err(CfbContainerError::InvalidMagic)
    );

    let mut streams = BTreeMap::new();
    streams.insert(String::from("EmptyStream"), Vec::new());
    streams.insert(String::from("TinyMiniStream"), vec![0xAA; 63]);
    streams.insert(String::from("ExactMiniBlock"), vec![0xBB; 64]);
    streams.insert(String::from("NearMiniCutoff"), vec![0xCC; 4095]);
    streams.insert(String::from("AtRegularCutoff"), vec![0xDD; 4096]);
    streams.insert(
        String::from("LargeWordDocument"),
        (0..18_750usize)
            .map(|i| ((i * 53 + 11) & 0xFF) as u8)
            .collect(),
    );

    let archive = CfbCompoundArchive {
        major_version: 3,
        sector_size: 512,
        streams: streams.clone(),
    };
    let encoded = archive.encode_v3_bytes();
    assert!(encoded.len() >= 512 * 40);

    let parsed = CfbCompoundArchive::parse(&encoded).unwrap();
    assert_eq!(parsed.streams.len(), streams.len());
    for (k, v) in &streams {
        assert_eq!(parsed.streams.get(k), Some(v), "stream mismatch on {}", k);
    }

    let mut names = [
        "WordDocument",
        "1Table",
        "Data",
        "\u{0005}SummaryInformation",
        "CompObj",
    ];
    names.sort_by(|a, b| cfb_name_cmp(a, b));
    assert_eq!(names[0], "Data");
    assert_eq!(names[1], "1Table");
    assert_eq!(names[2], "CompObj");

    let mut bad_ver = encoded.clone();
    bad_ver[26] = 5;
    bad_ver[27] = 0;
    assert_eq!(
        CfbCompoundArchive::parse(&bad_ver),
        Err(CfbContainerError::UnsupportedMajorVersion(5))
    );
}

#[test]
fn opc_part_catalog_classifies_all_ooxml_roles_and_repairs_missing_overrides() {
    assert_eq!(
        classify_mime_and_path("[Content_Types].xml", None),
        OpcPartRole::ContentTypesManifest
    );
    assert_eq!(
        classify_mime_and_path("_rels/.rels", None),
        OpcPartRole::PackageRelationships
    );
    assert_eq!(
        classify_mime_and_path("word/_rels/document.xml.rels", None),
        OpcPartRole::PartRelationships
    );
    assert_eq!(
        classify_by_canonical_path_convention("word/glossary/document.xml"),
        OpcPartRole::GlossaryDocument
    );
    assert_eq!(
        classify_by_canonical_path_convention("word/stylesWithEffects.xml"),
        OpcPartRole::StylesWithEffects
    );
    assert_eq!(
        classify_by_canonical_path_convention("word/webSettings.xml"),
        OpcPartRole::WebSettings
    );
    assert_eq!(
        classify_by_canonical_path_convention("word/fontTable.xml"),
        OpcPartRole::FontTable
    );
    assert_eq!(
        classify_by_canonical_path_convention("word/theme/theme1.xml"),
        OpcPartRole::ThemePart
    );
    assert_eq!(
        classify_by_canonical_path_convention("word/header1.xml"),
        OpcPartRole::HeaderStory
    );
    assert_eq!(
        classify_by_canonical_path_convention("word/footer2.xml"),
        OpcPartRole::FooterStory
    );
    assert_eq!(
        classify_by_canonical_path_convention("word/footnotes.xml"),
        OpcPartRole::FootnotesStory
    );
    assert_eq!(
        classify_by_canonical_path_convention("word/endnotes.xml"),
        OpcPartRole::EndnotesStory
    );
    assert_eq!(
        classify_by_canonical_path_convention("word/comments.xml"),
        OpcPartRole::CommentsStory
    );
    assert_eq!(
        classify_by_canonical_path_convention("word/commentsExtended.xml"),
        OpcPartRole::CommentsExtended
    );
    assert_eq!(
        classify_by_canonical_path_convention("word/commentsIds.xml"),
        OpcPartRole::CommentsIds
    );
    assert_eq!(
        classify_by_canonical_path_convention("word/people.xml"),
        OpcPartRole::PeopleDirectory
    );
    assert_eq!(
        classify_by_canonical_path_convention("word/charts/chart1.xml"),
        OpcPartRole::ChartSpace
    );
    assert_eq!(
        classify_by_canonical_path_convention("word/charts/chartEx1.xml"),
        OpcPartRole::ChartExSpace
    );
    assert_eq!(
        classify_by_canonical_path_convention("word/diagrams/data1.xml"),
        OpcPartRole::DiagramData
    );
    assert_eq!(
        classify_by_canonical_path_convention("word/diagrams/layout1.xml"),
        OpcPartRole::DiagramLayout
    );
    assert_eq!(
        classify_by_canonical_path_convention("word/diagrams/quickStyle1.xml"),
        OpcPartRole::DiagramQuickStyle
    );
    assert_eq!(
        classify_by_canonical_path_convention("word/diagrams/colors1.xml"),
        OpcPartRole::DiagramColors
    );
    assert_eq!(
        classify_by_canonical_path_convention("word/diagrams/drawing1.xml"),
        OpcPartRole::DiagramDrawing
    );
    assert_eq!(
        classify_by_canonical_path_convention("word/embeddings/Workbook1.xlsx"),
        OpcPartRole::EmbeddedSpreadsheet
    );
    assert_eq!(
        classify_by_canonical_path_convention("word/embeddings/oleObject1.bin"),
        OpcPartRole::EmbeddedOleObject
    );
    assert_eq!(
        classify_by_canonical_path_convention("word/fonts/font1.odttf"),
        OpcPartRole::EmbeddedFontOdttf
    );
    assert_eq!(
        classify_by_canonical_path_convention("word/media/diagram.emf"),
        OpcPartRole::MediaVectorMetafile
    );
    assert_eq!(
        classify_by_canonical_path_convention("word/media/photo.webp"),
        OpcPartRole::MediaRaster
    );
    assert_eq!(
        classify_explicit_content_type("text/html; charset=utf-8"),
        Some(OpcPartRole::AltChunkHtml)
    );
    assert!(default_mime_for_role(OpcPartRole::MainDocument).is_some());

    let incomplete_ct = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
</Types>"#;

    let parts = vec![
        (String::from("[Content_Types].xml"), incomplete_ct.to_vec()),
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
            br#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>Body</w:t></w:r></w:p></w:body></w:document>"#.to_vec(),
        ),
        (
            String::from("word/styles.xml"),
            br#"<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"/>"#.to_vec(),
        ),
        (
            String::from("word/numbering.xml"),
            br#"<w:numbering xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"/>"#.to_vec(),
        ),
    ];

    let limits = PackageLimits {
        allow_dangling_internal_rels: true,
        ..PackageLimits::default()
    };
    let raw = build_deterministic_zip64_archive(&parts, false);
    let mut pkg = OpcPackage::open(&raw, &limits).unwrap();

    let inv = pkg.inventory();
    assert_eq!(inv.by_role_counts.get(&OpcPartRole::MainDocument), Some(&1));
    assert_eq!(inv.by_role_counts.get(&OpcPartRole::Stylesheet), Some(&1));
    assert_eq!(
        inv.by_role_counts.get(&OpcPartRole::NumberingDefinitions),
        Some(&1)
    );
    assert!(inv.total_xml_bytes > 200);
    assert!(!inv.has_strict_namespaces);

    let repaired_count = repair_missing_content_type_overrides(&mut pkg).unwrap();
    assert_eq!(repaired_count, 3);

    let post_inv = build_package_inventory(&pkg);
    let doc_row = post_inv
        .rows
        .iter()
        .find(|r| r.part_name == "word/document.xml")
        .unwrap();
    assert_eq!(
        doc_row.declared_mime,
        default_mime_for_role(OpcPartRole::MainDocument).map(str::to_string)
    );
}

#[test]
fn multistory_lazy_loaders_decode_headers_footers_footnotes_endnotes_and_comments() {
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
            String::from("word/_rels/document.xml.rels"),
            br#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rIdHdr1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/header" Target="header1.xml"/>
  <Relationship Id="rIdFtr1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/footer" Target="footer1.xml"/>
  <Relationship Id="rIdFn" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/footnotes" Target="footnotes.xml"/>
  <Relationship Id="rIdEn" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/endnotes" Target="endnotes.xml"/>
  <Relationship Id="rIdCm" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments" Target="comments.xml"/>
  <Relationship Id="rIdSet" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/settings" Target="settings.xml"/>
</Relationships>"#
                .to_vec(),
        ),
        (
            String::from("word/document.xml"),
            br#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>MultiStory Body</w:t></w:r></w:p></w:body></w:document>"#.to_vec(),
        ),
        (
            String::from("word/header1.xml"),
            br#"<w:hdr xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:p><w:r><w:t>Confidential Header</w:t></w:r></w:p></w:hdr>"#.to_vec(),
        ),
        (
            String::from("word/footer1.xml"),
            br#"<w:ftr xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:p><w:r><w:t>Page Footer</w:t></w:r></w:p></w:ftr>"#.to_vec(),
        ),
        (
            String::from("word/footnotes.xml"),
            br#"<w:footnotes xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:footnote w:id="1"><w:p><w:r><w:t>First Footnote</w:t></w:r></w:p></w:footnote></w:footnotes>"#.to_vec(),
        ),
        (
            String::from("word/endnotes.xml"),
            br#"<w:endnotes xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:endnote w:id="1"><w:p><w:r><w:t>First Endnote</w:t></w:r></w:p></w:endnote></w:endnotes>"#.to_vec(),
        ),
        (
            String::from("word/comments.xml"),
            br#"<w:comments xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:comment w:id="0" w:author="Reviewer"><w:p><w:r><w:t>Review Note</w:t></w:r></w:p></w:comment></w:comments>"#.to_vec(),
        ),
        (
            String::from("word/settings.xml"),
            br#"<w:settings xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:evenAndOddHeaders/><w:defaultTabStop w:val="720"/></w:settings>"#.to_vec(),
        ),
    ];

    let raw = build_deterministic_zip64_archive(&parts, false);
    let pkg = OpcPackage::open(&raw, &PackageLimits::default()).unwrap();
    let xl = XmlLimits::default();

    assert_eq!(pkg.main_document_part_name(), "word/document.xml");
    assert!(pkg.audit_relationships().is_ok());
    assert!(pkg.load_settings(&xl).unwrap().is_some());
    assert!(pkg
        .load_header_or_footer_by_rel("rIdHdr1", &xl)
        .unwrap()
        .is_some());
    assert!(pkg
        .load_header_or_footer_by_rel("rIdFtr1", &xl)
        .unwrap()
        .is_some());
    assert!(pkg.load_footnotes(&xl).unwrap().is_some());
    assert!(pkg.load_endnotes(&xl).unwrap().is_some());
    assert!(pkg.load_comments(&xl).unwrap().is_some());
}
