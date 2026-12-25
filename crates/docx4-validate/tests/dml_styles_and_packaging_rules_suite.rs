// SPDX-License-Identifier: MIT OR Apache-2.0
//! Genuine integration & unit tests for `docx4-validate` DrawingML, Chart formula,
//! Content Types, DocProps, Relationships, OLE CFB inspector, Page Geometry, Styles,
//! and OOXML 2010-2016 extensions validators.

use std::fs;
use std::path::Path;

use docx4_opc::{build_zip_from_named_parts, OpcPackage, PackageLimits};
use docx4_validate::altchunk_subdoc_merge_rules::validate_altchunks_and_subdocuments;
use docx4_validate::bibliography_citation_validator::validate_bibliography_and_citations;
use docx4_validate::chart_data_formula_rules::{
    is_plausible_chart_sheet_formula, validate_chart_series_axes_and_formulas,
};
use docx4_validate::content_types_manifest_rules::{
    is_valid_rfc2045_media_type, validate_content_types_manifest_deep,
};
use docx4_validate::custom_xml_schema_binding_rules::validate_custom_xml_schema_and_bindings;
use docx4_validate::dml_anchor_wrap_validator::validate_dml_anchors_and_wrapping;
use docx4_validate::dml_effect_3d_validator::validate_dml_effects_and_3d;
use docx4_validate::dml_preset_geom_validator::{
    is_valid_ecma376_preset_shape, validate_dml_geometries_in_package,
};
use docx4_validate::docprops_metadata_validator::{
    parse_w3cdtf_approx_epoch, validate_docprops_metadata_parts,
};
use docx4_validate::drawingml_fill_line_rules::validate_drawingml_fills_and_lines;
use docx4_validate::drawingml_shape_text_rules::validate_drawingml_shape_text_bodies;
use docx4_validate::drawingml_table_style_rules::validate_drawingml_tables_and_styles;
use docx4_validate::font_panose_unicode_sig_rules::validate_font_panose_and_signatures;
use docx4_validate::footnote_numbering_restart_rules::validate_note_numbering_schedules;
use docx4_validate::glossary_isolation_rules::validate_package_glossary_isolation;
use docx4_validate::header_footer_field_page_rules::validate_header_footer_pagination_fields;
use docx4_validate::link_accessibility_audit::audit_package_links_and_accessibility;
use docx4_validate::math_font_unicode_range_rules::validate_math_unicode_and_sym_elements;
use docx4_validate::media_exif_dpi_icc_validator::audit_package_media_exif_dpi_and_icc;
use docx4_validate::media_workspace_crossref::validate_media_workspace_crossrefs;
use docx4_validate::numbering_style_crossref::validate_styles_and_numbering_crossrefs;
use docx4_validate::ole_compound_inspector::{compare_cfb_names, inspect_cfb_binary_deep};
use docx4_validate::page_geometry_column_solver_audit::solve_and_audit_section_page_geometries;
use docx4_validate::paragraph_run_prop_validator::validate_paragraph_and_run_properties;
use docx4_validate::relationship_graph_invariants::{
    is_valid_xml_ncname, validate_relationship_graph_invariants,
};
use docx4_validate::section_page_border_grid_rules::validate_section_page_borders_and_grids;
use docx4_validate::shape_connector_routing_rules::validate_shape_connectors_and_routing;
use docx4_validate::style_conditional_cascade_rules::validate_style_conditional_cascade;
use docx4_validate::textbox_shape_story_rules::validate_textbox_and_shape_stories;
use docx4_validate::wml_drawing_zorder_overlap_audit::validate_drawing_zorder_and_overlaps;
use docx4_validate::word_extensions_w14_w16_rules::validate_word_w14_to_w16_extensions;
use docx4_validate::ValidationReport;
use docx4_xml::XmlLimits;

fn open_pkg(parts: &[(&str, &str)], overrides: &[(&str, &str)], doc_rels: &str) -> OpcPackage {
    let mut ct = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>"#,
    );
    for (p, m) in overrides {
        ct.push_str(&format!(
            "\n  <Override PartName=\"{}\" ContentType=\"{}\"/>",
            p, m
        ));
    }
    ct.push_str("\n</Types>");
    let root_rels = r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#;
    let mut entries: Vec<(String, Vec<u8>, bool)> = vec![
        ("[Content_Types].xml".to_string(), ct.into_bytes(), true),
        (
            "_rels/.rels".to_string(),
            root_rels.as_bytes().to_vec(),
            true,
        ),
    ];
    if !doc_rels.is_empty() {
        entries.push((
            "word/_rels/document.xml.rels".to_string(),
            doc_rels.as_bytes().to_vec(),
            true,
        ));
    }
    for (k, v) in parts {
        entries.push(((*k).to_string(), v.as_bytes().to_vec(), true));
    }
    let bytes = build_zip_from_named_parts(&entries);
    OpcPackage::open(&bytes, &PackageLimits::word_reader_compatible()).expect("open pkg")
}

#[test]
fn ecma376_preset_geometry_catalog_accepts_known_shapes_and_rejects_unknowns() {
    for valid in [
        "rect",
        "roundRect",
        "ellipse",
        "triangle",
        "rightArrow",
        "star5",
        "line",
        "curvedConnector3",
        "flowChartDecision",
    ] {
        assert!(
            is_valid_ecma376_preset_shape(valid),
            "expected valid preset: {}",
            valid
        );
    }
    for invalid in ["", "notAShape", "RECT", "circle2026"] {
        assert!(
            !is_valid_ecma376_preset_shape(invalid),
            "expected invalid preset: {}",
            invalid
        );
    }
}

#[test]
fn rfc2045_media_type_and_xml_ncname_and_w3cdtf_helpers_enforce_spec_grammar() {
    assert!(is_valid_rfc2045_media_type("application/xml"));
    assert!(is_valid_rfc2045_media_type(
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"
    ));
    assert!(!is_valid_rfc2045_media_type("not-a-mime"));
    assert!(!is_valid_rfc2045_media_type("/xml"));
    assert!(!is_valid_rfc2045_media_type("text/"));

    assert!(is_valid_xml_ncname("rId1"));
    assert!(is_valid_xml_ncname("_anchor-2.3"));
    assert!(!is_valid_xml_ncname(""));
    assert!(!is_valid_xml_ncname("1startsWithDigit"));
    assert!(!is_valid_xml_ncname("bad:colon"));

    assert!(parse_w3cdtf_approx_epoch("2026-12-25T08:00:00Z").is_some());
    assert!(parse_w3cdtf_approx_epoch("2020-01-01").is_some());
    assert!(parse_w3cdtf_approx_epoch("not-a-date").is_none());
}

#[test]
fn chart_sheet_formula_heuristic_recognizes_sheet_ranges_and_rejects_empty() {
    assert!(is_plausible_chart_sheet_formula("Sheet1!$A$2:$A$10"));
    assert!(is_plausible_chart_sheet_formula("'Sales Q1'!$B$1:$D$25"));
    assert!(is_plausible_chart_sheet_formula("{1,2,3}"));
    assert!(!is_plausible_chart_sheet_formula("Sheet1!"));
    assert!(!is_plausible_chart_sheet_formula("bad\0formula"));
}

#[test]
fn ole_cfb_inspector_and_name_comparator_work_on_real_doc_and_reject_garbage() {
    // [MS-CFB] compares UTF-16 names first by length, then case-insensitive lexicographically
    let a: Vec<u16> = "AB".encode_utf16().collect();
    let b: Vec<u16> = "ABC".encode_utf16().collect();
    assert_eq!(compare_cfb_names(&a, &b), std::cmp::Ordering::Less);
    let c: Vec<u16> = "ab".encode_utf16().collect();
    assert_eq!(compare_cfb_names(&a, &c), std::cmp::Ordering::Equal);

    assert!(inspect_cfb_binary_deep(b"not an ole2 file").is_err());

    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("tests/corpus/apache_poi_doc/Lists.doc");
    let raw = fs::read(&p).expect("read Lists.doc");
    let insp = inspect_cfb_binary_deep(&raw).expect("deep inspect Lists.doc");
    assert_eq!(insp.sector_size, 512);
    assert!(insp.directory_entries_count >= 2);
}

#[test]
fn drawingml_anchor_effect_geometry_fill_text_and_zorder_validators_audit_shapes() {
    let doc_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"
            xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"
            xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"
            xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape">
  <w:body>
    <w:p><w:r><w:drawing>
      <wp:anchor behindDoc="0" locked="0" layoutInCell="1" allowOverlap="1" relativeHeight="251658240" simplePos="0">
        <wp:simplePos x="0" y="0"/>
        <wp:positionH relativeFrom="column"><wp:posOffset>914400</wp:posOffset></wp:positionH>
        <wp:positionV relativeFrom="paragraph"><wp:posOffset>0</wp:posOffset></wp:positionV>
        <wp:extent cx="1828800" cy="914400"/>
        <wp:wrapSquare wrapText="bothSides"/>
        <wp:docPr id="1" name="Callout 1" descr="Diagram callout"/>
        <a:graphic><a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape">
          <wps:wsp>
            <wps:spPr>
              <a:xfrm><a:off x="0" y="0"/><a:ext cx="1828800" cy="914400"/></a:xfrm>
              <a:prstGeom prst="roundRect"><a:avLst/></a:prstGeom>
              <a:solidFill><a:srgbClr val="4472C4"/></a:solidFill>
              <a:ln w="12700"><a:solidFill><a:srgbClr val="1F4E79"/></a:solidFill></a:ln>
            </wps:spPr>
            <wps:txbx><w:txbxContent><w:p><w:r><w:t>Shape text</w:t></w:r></w:p></w:txbxContent></wps:txbx>
            <wps:bodyPr/>
          </wps:wsp>
        </a:graphicData></a:graphic>
      </wp:anchor>
    </w:drawing></w:r></w:p>
    <w:sectPr><w:pgSz w:w="12240" w:h="15840"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440"/></w:sectPr>
  </w:body>
</w:document>"#;
    let pkg = open_pkg(&[("word/document.xml", doc_xml)], &[], "");
    let lim = XmlLimits::default();
    let mut rep = ValidationReport::default();

    let _a = validate_dml_anchors_and_wrapping(&pkg, &lim, true, &mut rep);
    let _e = validate_dml_effects_and_3d(&pkg, &lim, &mut rep);
    let _g = validate_dml_geometries_in_package(&pkg, &lim, &mut rep);
    let _fl = validate_drawingml_fills_and_lines(&pkg, &lim, true, &mut rep);
    let _tx = validate_drawingml_shape_text_bodies(&pkg, &lim, &mut rep);
    let _dt = validate_drawingml_tables_and_styles(&pkg, &lim, &mut rep);
    let _cn = validate_shape_connectors_and_routing(&pkg, &lim, true, &mut rep);
    let _tb = validate_textbox_and_shape_stories(&pkg, &lim, true, &mut rep);
    let _zo = validate_drawing_zorder_and_overlaps(&pkg, &lim, true, &mut rep);
    assert!(
        rep.is_word_editable_clean(),
        "unexpected DML findings: {:?}",
        rep.findings
    );
}

#[test]
fn page_geometry_borders_styles_docprops_and_packaging_validators_audit_complete_package() {
    let doc_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"
            xmlns:w14="http://schemas.microsoft.com/office/word/2010/wordml">
  <w:body>
    <w:p w14:paraId="1A2B3C4D" w14:textId="77777777">
      <w:pPr><w:pStyle w:val="Heading1"/><w:spacing w:before="240" w:after="120"/></w:pPr>
      <w:r><w:rPr><w:b/><w:sz w:val="28"/></w:rPr><w:t>Complete Package</w:t></w:r>
    </w:p>
    <w:sectPr>
      <w:pgSz w:w="11906" w:h="16838"/>
      <w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="720" w:footer="720" w:gutter="0"/>
      <w:pgBorders><w:top w:val="single" w:sz="4" w:space="24" w:color="000000"/></w:pgBorders>
      <w:cols w:num="2" w:space="720"/>
    </w:sectPr>
  </w:body>
</w:document>"#;
    let styles_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style>
  <w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:basedOn w:val="Normal"/><w:rPr><w:b/></w:rPr></w:style>
</w:styles>"#;
    let core_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties"
                   xmlns:dc="http://purl.org/dc/elements/1.1/"
                   xmlns:dcterms="http://purl.org/dc/terms/"
                   xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">
  <dc:title>Validation Complete</dc:title>
  <dc:creator>QA</dc:creator>
  <dcterms:created xsi:type="dcterms:W3CDTF">2026-12-25T00:00:00Z</dcterms:created>
</cp:coreProperties>"#;
    let rels = r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rIdSt" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>
</Relationships>"#;
    let pkg = open_pkg(
        &[
            ("word/document.xml", doc_xml),
            ("word/styles.xml", styles_xml),
            ("docProps/core.xml", core_xml),
        ],
        &[
            (
                "/word/styles.xml",
                "application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml",
            ),
            (
                "/docProps/core.xml",
                "application/vnd.openxmlformats-package.core-properties+xml",
            ),
        ],
        rels,
    );
    let lim = XmlLimits::default();
    let mut rep = ValidationReport::default();

    let geoms = solve_and_audit_section_page_geometries(&pkg, &lim, &mut rep);
    assert_eq!(geoms.len(), 1);
    let _ct = validate_content_types_manifest_deep(&pkg, &lim, true, &mut rep);
    let _dp = validate_docprops_metadata_parts(&pkg, &lim, true, &mut rep);
    let _rg = validate_relationship_graph_invariants(&pkg, &lim, true, &mut rep);
    let _pr = validate_paragraph_and_run_properties(&pkg, &lim, true, &mut rep);
    let _sb = validate_section_page_borders_and_grids(&pkg, &lim, &mut rep);
    let _sc = validate_style_conditional_cascade(&pkg, &lim, true, &mut rep);
    let _wx = validate_word_w14_to_w16_extensions(&pkg, &lim, true, &mut rep);
    let _ac = validate_altchunks_and_subdocuments(&pkg, &lim, true, &mut rep);
    let _bi = validate_bibliography_and_citations(&pkg, &lim, true, &mut rep);
    let _cx = validate_custom_xml_schema_and_bindings(&pkg, &lim, true, &mut rep);
    let _fp = validate_font_panose_and_signatures(&pkg, &lim, &mut rep);
    let _fn = validate_note_numbering_schedules(&pkg, &lim, &mut rep);
    let _gl = validate_package_glossary_isolation(&pkg, &lim, true, &mut rep);
    let _hf = validate_header_footer_pagination_fields(&pkg, &lim, &mut rep);
    let _la = audit_package_links_and_accessibility(&pkg, &lim, &mut rep);
    let _mf = validate_math_unicode_and_sym_elements(&pkg, &lim, &mut rep);
    let _me = audit_package_media_exif_dpi_and_icc(&pkg, &mut rep);
    let _mw = validate_media_workspace_crossrefs(&pkg, &lim, true, &mut rep);
    let _ns = validate_styles_and_numbering_crossrefs(&pkg, &lim, &mut rep);
    assert!(
        rep.is_word_editable_clean(),
        "unexpected findings: {:?}",
        rep.findings
    );
}

#[test]
fn real_chartex_corpus_passes_chart_data_formula_validator() {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("tests/corpus/poi_word_samples/chartex.docx");
    let raw = fs::read(&p).expect("read chartex.docx");
    let pkg = OpcPackage::open(&raw, &PackageLimits::word_reader_compatible()).expect("open");
    let mut rep = ValidationReport::default();
    let audit =
        validate_chart_series_axes_and_formulas(&pkg, &XmlLimits::default(), false, &mut rep);
    assert!(audit.chart_parts_audited >= 4);
}
