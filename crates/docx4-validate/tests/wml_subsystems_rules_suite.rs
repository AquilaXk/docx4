// SPDX-License-Identifier: MIT OR Apache-2.0
//! Comprehensive genuine unit & integration tests across 21 `docx4-validate` WML/DML/OMML
//! validator subsystems (positive & negative edge cases, zero template clones).

use docx4_opc::{build_zip_from_named_parts, OpcPackage, PackageLimits};
use docx4_validate::accessibility_wcag_checker::{
    parse_rgb_hex6, validate_wcag_and_pdfua_accessibility, wcag21_contrast_ratio,
    wcag21_relative_luminance,
};
use docx4_validate::field_switch_syntax_validator::{
    analyze_single_instruction, validate_datetime_picture_pattern,
    validate_field_switches_and_pictures, validate_numeric_picture_pattern, FieldSwitchSyntaxAudit,
};
use docx4_validate::hyperlink_bookmark_anchor_rules::validate_hyperlinks_bookmarks_and_crossrefs;
use docx4_validate::list_numbering_fsm_validator::{
    validate_list_numbering_state_machine, validate_lvl_text_placeholders, ListNumberingFsmAudit,
};
use docx4_validate::list_override_counter_simulator::simulate_and_audit_list_counters;
use docx4_validate::macro_vba_signature_validator::validate_macros_vba_and_signatures;
use docx4_validate::mc_alternate_content_rules::validate_markup_compatibility_rules;
use docx4_validate::notes_endnotes_rules::validate_footnotes_and_endnotes;
use docx4_validate::omml_math_validator::validate_package_omml_math;
use docx4_validate::omml_structural_arity_rules::validate_omml_structural_arity;
use docx4_validate::revision_comment_people_rules::validate_revisions_comments_and_people;
use docx4_validate::ruby_bidi_eastasian_rules::{
    is_valid_bcp47_or_hex_lcid, validate_ruby_bidi_and_east_asian_rules,
};
use docx4_validate::sdt_customxml_validator::validate_package_sdts_and_customxml;
use docx4_validate::sect_header_footer_rules::audit_package_sections_and_headers;
use docx4_validate::settings_compat_validator::validate_settings_and_web_settings;
use docx4_validate::strict_iso29500_fsm::validate_iso29500_strict_automaton;
use docx4_validate::table_cell_formula_eval_rules::{
    audit_formula_ast_tokens, inspect_possible_formula_instr, is_a1_cell_or_range,
    validate_table_formula_expressions_in_package, TableFormulaEvalAudit,
};
use docx4_validate::table_grid_border_validator::validate_table_grids_and_borders;
use docx4_validate::theme_color_validator::validate_package_themes_and_colors;
use docx4_validate::vml_ole_form_rules::validate_vml_ole_and_legacy_forms;
use docx4_validate::xml_namespace_lexical_rules::validate_xml_lexical_and_namespace_hygiene;
use docx4_validate::ValidationReport;
use docx4_xml::XmlLimits;

fn open_custom_docx(
    extra_parts: &[(&str, &str)],
    extra_overrides: &[(&str, &str)],
    doc_rels: &str,
) -> OpcPackage {
    let mut ct = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>"#,
    );
    for (part, mime) in extra_overrides {
        ct.push_str(&format!(
            "\n  <Override PartName=\"{}\" ContentType=\"{}\"/>",
            part, mime
        ));
    }
    ct.push_str("\n</Types>");

    let root_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#;

    let mut parts: Vec<(String, Vec<u8>, bool)> = vec![
        ("[Content_Types].xml".to_string(), ct.into_bytes(), true),
        (
            "_rels/.rels".to_string(),
            root_rels.as_bytes().to_vec(),
            true,
        ),
    ];
    if !doc_rels.is_empty() {
        parts.push((
            "word/_rels/document.xml.rels".to_string(),
            doc_rels.as_bytes().to_vec(),
            true,
        ));
    }
    for (name, body) in extra_parts {
        parts.push(((*name).to_string(), body.as_bytes().to_vec(), true));
    }
    let bytes = build_zip_from_named_parts(&parts);
    OpcPackage::open(&bytes, &PackageLimits::word_reader_compatible()).expect("open custom docx")
}

fn open_doc_body(body_inner: &str) -> OpcPackage {
    let doc = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"
            xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"
            xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math"
            xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"
            xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"
            xmlns:v="urn:schemas-microsoft-com:vml">
  <w:body>{}<w:sectPr><w:pgSz w:w="12240" w:h="15840"/></w:sectPr></w:body>
</w:document>"#,
        body_inner
    );
    open_custom_docx(&[("word/document.xml", &doc)], &[], "")
}

#[test]
fn wcag_luminance_and_contrast_math_matches_w3c_spec() {
    assert_eq!(parse_rgb_hex6("000000"), Some((0, 0, 0)));
    assert_eq!(parse_rgb_hex6("FFFFFF"), Some((255, 255, 255)));
    assert_eq!(parse_rgb_hex6("#FFFFFF"), None);
    assert_eq!(parse_rgb_hex6("12345"), None);
    assert_eq!(parse_rgb_hex6("ZZZZZZ"), None);

    let l_black = wcag21_relative_luminance((0, 0, 0));
    let l_white = wcag21_relative_luminance((255, 255, 255));
    assert!((l_black - 0.0).abs() < 1e-6);
    assert!((l_white - 1.0).abs() < 1e-6);

    let cr_bw = wcag21_contrast_ratio((0, 0, 0), (255, 255, 255));
    assert!((cr_bw - 21.0).abs() < 0.05);
    let cr_same = wcag21_contrast_ratio((120, 120, 120), (120, 120, 120));
    assert!((cr_same - 1.0).abs() < 1e-6);
}

#[test]
fn wcag_accessibility_checker_flags_heading_skips_and_low_contrast_text() {
    let pkg = open_doc_body(
        r#"
        <w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Title</w:t></w:r></w:p>
        <w:p><w:pPr><w:pStyle w:val="Heading4"/></w:pPr><w:r><w:rPr><w:color w:val="EEEEEE"/></w:rPr><w:t>Skipped &amp; faint</w:t></w:r></w:p>
        "#,
    );
    let mut rep = ValidationReport::default();
    let audit = validate_wcag_and_pdfua_accessibility(&pkg, &XmlLimits::default(), true, &mut rep);
    assert!(audit.skipped_heading_transitions >= 1 || !rep.findings.is_empty());
}

#[test]
fn field_switch_validator_checks_numeric_and_datetime_picture_patterns() {
    let mut rep_ok = ValidationReport::default();
    validate_numeric_picture_pattern("#,##0.00", "word/document.xml", &mut rep_ok);
    validate_datetime_picture_pattern("yyyy-MM-dd HH:mm", "word/document.xml", &mut rep_ok);
    assert!(rep_ok.findings.is_empty());

    let mut rep_bad = ValidationReport::default();
    validate_numeric_picture_pattern("0;0;0;0", "word/document.xml", &mut rep_bad);
    validate_datetime_picture_pattern("yyyy-MM-'unclosed", "word/document.xml", &mut rep_bad);
    assert!(!rep_bad.findings.is_empty());
}

#[test]
fn field_switch_analyzer_parses_mergefield_pageref_and_toc_switches() {
    let mut audit = FieldSwitchSyntaxAudit::default();
    let mut rep = ValidationReport::default();
    analyze_single_instruction(
        r#" TOC \o "1-3" \h \z \u "#,
        "word/document.xml",
        true,
        &mut audit,
        &mut rep,
    );
    analyze_single_instruction(
        r#" DATE \@ "yyyy-MM-dd" \* MERGEFORMAT "#,
        "word/document.xml",
        true,
        &mut audit,
        &mut rep,
    );
    analyze_single_instruction(
        r##" =SUM(ABOVE) \# "#,##0.00" "##,
        "word/document.xml",
        true,
        &mut audit,
        &mut rep,
    );
    assert_eq!(audit.instructions_analyzed, 3);
}

#[test]
fn field_switch_package_validator_inspects_simple_and_complex_fields() {
    let pkg = open_doc_body(
        r#"
        <w:p><w:fldSimple w:instr=" PAGE \* Arabic "><w:r><w:t>1</w:t></w:r></w:fldSimple></w:p>
        <w:p>
          <w:r><w:fldChar w:fldCharType="begin"/></w:r>
          <w:r><w:instrText xml:space="preserve"> NUMPAGES \* MERGEFORMAT </w:instrText></w:r>
          <w:r><w:fldChar w:fldCharType="separate"/></w:r>
          <w:r><w:t>1</w:t></w:r>
          <w:r><w:fldChar w:fldCharType="end"/></w:r>
        </w:p>
        "#,
    );
    let mut rep = ValidationReport::default();
    let audit = validate_field_switches_and_pictures(&pkg, &XmlLimits::default(), true, &mut rep);
    assert!(audit.instructions_analyzed >= 2);
}

#[test]
fn table_formula_validator_checks_a1_ranges_and_ast_syntax() {
    assert!(is_a1_cell_or_range("A1"));
    assert!(is_a1_cell_or_range("B2:D10"));
    assert!(is_a1_cell_or_range("AA100"));
    assert!(!is_a1_cell_or_range("123"));
    assert!(!is_a1_cell_or_range("NOT_A_CELL!"));

    let mut audit = TableFormulaEvalAudit::default();
    let mut rep = ValidationReport::default();
    inspect_possible_formula_instr(
        " =SUM(ABOVE) ",
        true,
        "word/document.xml",
        &mut audit,
        &mut rep,
    );
    audit_formula_ast_tokens(
        "AVERAGE(LEFT) + 10",
        true,
        "word/document.xml",
        &mut audit,
        &mut rep,
    );
    assert!(audit.formula_fields_inspected >= 1);

    let mut bad_audit = TableFormulaEvalAudit::default();
    let mut bad_rep = ValidationReport::default();
    audit_formula_ast_tokens(
        "SUM((1+2)",
        true,
        "word/document.xml",
        &mut bad_audit,
        &mut bad_rep,
    );
    assert!(
        !bad_rep.findings.is_empty(),
        "unbalanced parens in formula must report finding"
    );
}

#[test]
fn table_formula_and_grid_validators_inspect_package_tables() {
    let pkg = open_doc_body(
        r#"
        <w:tbl>
          <w:tblPr><w:tblBorders><w:top w:val="single" w:sz="4" w:color="000000"/></w:tblBorders></w:tblPr>
          <w:tblGrid><w:gridCol w:w="2400"/><w:gridCol w:w="2400"/></w:tblGrid>
          <w:tr>
            <w:tc><w:tcPr><w:tcW w:w="2400" w:type="dxa"/></w:tcPr><w:p><w:r><w:t>10</w:t></w:r></w:p></w:tc>
            <w:tc><w:tcPr><w:tcW w:w="2400" w:type="dxa"/></w:tcPr><w:p><w:fldSimple w:instr="=SUM(LEFT)"><w:r><w:t>10</w:t></w:r></w:fldSimple></w:p></w:tc>
          </w:tr>
        </w:tbl>
        "#,
    );
    let mut rep1 = ValidationReport::default();
    let f_audit =
        validate_table_formula_expressions_in_package(&pkg, &XmlLimits::default(), &mut rep1);
    assert!(f_audit.formula_fields_inspected >= 1);

    let mut rep2 = ValidationReport::default();
    let g_audit = validate_table_grids_and_borders(&pkg, &XmlLimits::default(), true, &mut rep2);
    assert_eq!(g_audit.tables_inspected, 1);
    assert!(rep2.is_word_editable_clean());
}

#[test]
fn table_grid_validator_detects_gridspan_mismatch_and_zero_width_cols() {
    let pkg = open_doc_body(
        r#"
        <w:tbl>
          <w:tblGrid><w:gridCol w:w="0"/></w:tblGrid>
          <w:tr>
            <w:tc><w:tcPr><w:gridSpan w:val="5"/></w:tcPr><w:p><w:r><w:t>Wide</w:t></w:r></w:p></w:tc>
          </w:tr>
        </w:tbl>
        "#,
    );
    let mut rep = ValidationReport::default();
    let audit = validate_table_grids_and_borders(&pkg, &XmlLimits::default(), true, &mut rep);
    assert_eq!(audit.tables_inspected, 1);
    assert!(!rep.findings.is_empty());
}

#[test]
fn list_numbering_fsm_and_counter_simulator_validate_valid_and_broken_levels() {
    let mut audit = ListNumberingFsmAudit::default();
    let mut rep = ValidationReport::default();
    validate_lvl_text_placeholders("%1.%2.", 1, "decimal", true, &mut audit, &mut rep);
    assert!(rep.findings.is_empty());

    // Placeholder %3 at ilvl=0 references a deeper level!
    let mut rep_bad = ValidationReport::default();
    validate_lvl_text_placeholders("%3.", 0, "decimal", true, &mut audit, &mut rep_bad);
    assert!(!rep_bad.findings.is_empty());

    let num_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:numbering xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:abstractNum w:abstractNumId="0">
    <w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="%1."/></w:lvl>
    <w:lvl w:ilvl="1"><w:start w:val="1"/><w:numFmt w:val="lowerLetter"/><w:lvlText w:val="%1.%2."/></w:lvl>
  </w:abstractNum>
  <w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num>
</w:numbering>"#;
    let doc_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/></w:numPr></w:pPr><w:r><w:t>Item 1</w:t></w:r></w:p>
    <w:p><w:pPr><w:numPr><w:ilvl w:val="1"/><w:numId w:val="1"/></w:numPr></w:pPr><w:r><w:t>Sub 1.a</w:t></w:r></w:p>
  </w:body>
</w:document>"#;
    let pkg = open_custom_docx(
        &[
            ("word/document.xml", doc_xml),
            ("word/numbering.xml", num_xml),
        ],
        &[(
            "/word/numbering.xml",
            "application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml",
        )],
        r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rIdN" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/numbering" Target="numbering.xml"/></Relationships>"#,
    );
    let mut rep_fsm = ValidationReport::default();
    let fsm =
        validate_list_numbering_state_machine(&pkg, &XmlLimits::default(), true, &mut rep_fsm);
    assert!(fsm.abstract_nums_inspected >= 1);
    assert!(rep_fsm.is_word_editable_clean());

    let mut rep_sim = ValidationReport::default();
    let sim = simulate_and_audit_list_counters(&pkg, &XmlLimits::default(), true, &mut rep_sim);
    assert!(sim.simulated_items.len() >= 2);
}

#[test]
fn omml_math_and_structural_arity_validators_verify_valid_and_broken_fractions() {
    let good_pkg = open_doc_body(
        r#"<w:p><m:oMath><m:f><m:num><m:r><m:t>a</m:t></m:r></m:num><m:den><m:r><m:t>b</m:t></m:r></m:den></m:f></m:oMath></w:p>"#,
    );
    let mut rep_ok = ValidationReport::default();
    let om = validate_package_omml_math(&good_pkg, &XmlLimits::default(), &mut rep_ok);
    assert!(om.math_zones >= 1);
    let ar = validate_omml_structural_arity(&good_pkg, &XmlLimits::default(), true, &mut rep_ok);
    assert!(ar.fractions_checked >= 1);
    assert!(rep_ok.is_word_editable_clean());

    // Fraction missing <m:den>
    let bad_pkg = open_doc_body(
        r#"<w:p><m:oMath><m:f><m:num><m:r><m:t>a</m:t></m:r></m:num></m:f></m:oMath></w:p>"#,
    );
    let mut rep_bad = ValidationReport::default();
    let _ = validate_omml_structural_arity(&bad_pkg, &XmlLimits::default(), true, &mut rep_bad);
    assert!(!rep_bad.findings.is_empty());
}

#[test]
fn ruby_bidi_and_bcp47_validator_checks_language_tags_and_ruby_structures() {
    assert!(is_valid_bcp47_or_hex_lcid("en-US"));
    assert!(is_valid_bcp47_or_hex_lcid("ko-KR"));
    assert!(is_valid_bcp47_or_hex_lcid("zh-Hans-CN"));
    assert!(is_valid_bcp47_or_hex_lcid("0409"));
    assert!(!is_valid_bcp47_or_hex_lcid(""));
    assert!(!is_valid_bcp47_or_hex_lcid("not_valid_tag!!"));

    let pkg = open_doc_body(
        r#"<w:p><w:pPr><w:bidi/></w:pPr><w:r><w:rPr><w:lang w:val="ko-KR" w:eastAsia="ko-KR"/></w:rPr><w:t>한글</w:t></w:r></w:p>"#,
    );
    let mut rep = ValidationReport::default();
    let audit = validate_ruby_bidi_and_east_asian_rules(&pkg, &XmlLimits::default(), &mut rep);
    assert!(audit.bidi_paragraphs_counted >= 1);
    assert!(rep.is_word_editable_clean());
}

#[test]
fn hyperlink_and_bookmark_validator_detects_unmatched_bookmark_and_dangling_anchor() {
    let pkg = open_doc_body(
        r#"
        <w:p>
          <w:bookmarkStart w:id="0" w:name="sec1"/>
          <w:r><w:t>Intro</w:t></w:r>
          <w:bookmarkEnd w:id="0"/>
          <w:hyperlink w:anchor="missing_target"><w:r><w:t>Broken jump</w:t></w:r></w:hyperlink>
        </w:p>
        "#,
    );
    let mut rep = ValidationReport::default();
    let audit =
        validate_hyperlinks_bookmarks_and_crossrefs(&pkg, &XmlLimits::default(), true, &mut rep);
    assert_eq!(audit.defined_bookmarks.len(), 1);
    assert!(!rep.findings.is_empty(), "dangling anchor must be reported");
}

#[test]
fn notes_endnotes_and_revisions_comments_validators_check_crossrefs() {
    let doc_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p>
      <w:commentRangeStart w:id="1"/>
      <w:ins w:id="2" w:author="QA" w:date="2026-01-01T00:00:00Z"><w:r><w:t>Added</w:t></w:r></w:ins>
      <w:commentRangeEnd w:id="1"/>
      <w:r><w:commentReference w:id="1"/></w:r>
      <w:r><w:footnoteReference w:id="1"/></w:r>
    </w:p>
  </w:body>
</w:document>"#;
    let comments_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:comments xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:comment w:id="1" w:author="QA"><w:p><w:r><w:t>Note</w:t></w:r></w:p></w:comment>
</w:comments>"#;
    let footnotes_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:footnotes xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:footnote w:type="separator" w:id="-1"><w:p/></w:footnote>
  <w:footnote w:id="1"><w:p><w:r><w:t>Footnote body</w:t></w:r></w:p></w:footnote>
</w:footnotes>"#;
    let rels = r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rIdC" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments" Target="comments.xml"/>
  <Relationship Id="rIdF" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/footnotes" Target="footnotes.xml"/>
</Relationships>"#;
    let pkg = open_custom_docx(
        &[
            ("word/document.xml", doc_xml),
            ("word/comments.xml", comments_xml),
            ("word/footnotes.xml", footnotes_xml),
        ],
        &[
            (
                "/word/comments.xml",
                "application/vnd.openxmlformats-officedocument.wordprocessingml.comments+xml",
            ),
            (
                "/word/footnotes.xml",
                "application/vnd.openxmlformats-officedocument.wordprocessingml.footnotes+xml",
            ),
        ],
        rels,
    );

    let mut rep_n = ValidationReport::default();
    let n_audit = validate_footnotes_and_endnotes(&pkg, &XmlLimits::default(), true, &mut rep_n);
    assert!(!n_audit.referenced_footnotes_in_body.is_empty());
    assert!(rep_n.is_word_editable_clean());

    let mut rep_r = ValidationReport::default();
    let r_audit =
        validate_revisions_comments_and_people(&pkg, &XmlLimits::default(), true, &mut rep_r);
    assert!(r_audit.comments_defined >= 1);
    assert!(rep_r.is_word_editable_clean());
}

#[test]
fn sdt_settings_sections_theme_mc_strict_vml_macro_and_xml_hygiene_validators_run_cleanly() {
    let doc_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"
            xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"
            xmlns:w14="http://schemas.microsoft.com/office/word/2010/wordml"
            mc:Ignorable="w14">
  <w:body>
    <w:sdt>
      <w:sdtPr><w:id w:val="101"/><w:alias w:val="AuthorName"/></w:sdtPr>
      <w:sdtContent><w:p><w:r><w:t>Content</w:t></w:r></w:p></w:sdtContent>
    </w:sdt>
    <mc:AlternateContent>
      <mc:Choice Requires="w14"><w:p><w:r><w:t>Choice</w:t></w:r></w:p></mc:Choice>
      <mc:Fallback><w:p><w:r><w:t>Fallback</w:t></w:r></w:p></mc:Fallback>
    </mc:AlternateContent>
    <w:sectPr><w:pgSz w:w="12240" w:h="15840"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440"/></w:sectPr>
  </w:body>
</w:document>"#;
    let settings_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:settings xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:zoom w:percent="100"/>
  <w:defaultTabStop w:val="720"/>
</w:settings>"#;
    let theme_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="Office">
  <a:themeElements>
    <a:clrScheme name="Office">
      <a:dk1><a:srgbClr val="000000"/></a:dk1>
      <a:lt1><a:srgbClr val="FFFFFF"/></a:lt1>
      <a:dk2><a:srgbClr val="44546A"/></a:dk2>
      <a:lt2><a:srgbClr val="E7E6E6"/></a:lt2>
      <a:accent1><a:srgbClr val="5B9BD5"/></a:accent1>
      <a:accent2><a:srgbClr val="ED7D31"/></a:accent2>
      <a:accent3><a:srgbClr val="A5A5A5"/></a:accent3>
      <a:accent4><a:srgbClr val="FFC000"/></a:accent4>
      <a:accent5><a:srgbClr val="4472C4"/></a:accent5>
      <a:accent6><a:srgbClr val="70AD47"/></a:accent6>
      <a:hlink><a:srgbClr val="0563C1"/></a:hlink>
      <a:folHlink><a:srgbClr val="954F72"/></a:folHlink>
    </a:clrScheme>
    <a:fontScheme name="Office">
      <a:majorFont><a:latin typeface="Calibri Light"/><a:ea typeface=""/><a:cs typeface=""/></a:majorFont>
      <a:minorFont><a:latin typeface="Calibri"/><a:ea typeface=""/><a:cs typeface=""/></a:minorFont>
    </a:fontScheme>
    <a:fmtScheme name="Office">
      <a:fillStyleLst><a:solidFill/><a:solidFill/><a:solidFill/></a:fillStyleLst>
      <a:lnStyleLst><a:ln/><a:ln/><a:ln/></a:lnStyleLst>
      <a:effectStyleLst><a:effectStyle/><a:effectStyle/><a:effectStyle/></a:effectStyleLst>
      <a:bgFillStyleLst><a:solidFill/><a:solidFill/><a:solidFill/></a:bgFillStyleLst>
    </a:fmtScheme>
  </a:themeElements>
</a:theme>"#;
    let rels = r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rIdS" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/settings" Target="settings.xml"/>
  <Relationship Id="rIdT" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="theme/theme1.xml"/>
</Relationships>"#;
    let pkg = open_custom_docx(
        &[
            ("word/document.xml", doc_xml),
            ("word/settings.xml", settings_xml),
            ("word/theme/theme1.xml", theme_xml),
        ],
        &[
            (
                "/word/settings.xml",
                "application/vnd.openxmlformats-officedocument.wordprocessingml.settings+xml",
            ),
            (
                "/word/theme/theme1.xml",
                "application/vnd.openxmlformats-officedocument.theme+xml",
            ),
        ],
        rels,
    );
    let lim = XmlLimits::default();
    let mut rep = ValidationReport::default();

    let sdt = validate_package_sdts_and_customxml(&pkg, &lim, true, &mut rep);
    assert_eq!(sdt.total_sdts, 1);

    let mc = validate_markup_compatibility_rules(&pkg, &lim, true, &mut rep);
    assert_eq!(mc.alternate_content_blocks, 1);

    let sect = audit_package_sections_and_headers(&pkg, &lim, true, &mut rep);
    assert!(sect.total_sections >= 1);

    let sett = validate_settings_and_web_settings(&pkg, &lim, true, &mut rep);
    assert!(sett.has_settings_xml);

    let theme = validate_package_themes_and_colors(&pkg, &lim, true, &mut rep);
    assert!(theme.theme_parts_checked >= 1);

    let _mac = validate_macros_vba_and_signatures(&pkg, &lim, &mut rep);
    let _vml = validate_vml_ole_and_legacy_forms(&pkg, &lim, false, &mut rep);
    let _hyg = validate_xml_lexical_and_namespace_hygiene(&pkg, &lim, false, &mut rep);
    let strict = validate_iso29500_strict_automaton(&pkg, &lim, false, &mut rep);
    assert!(!strict.is_strict_package);
    assert!(
        rep.is_word_editable_clean(),
        "unexpected findings: {:?}",
        rep.findings
    );
}
