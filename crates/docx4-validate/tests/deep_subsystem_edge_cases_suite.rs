// SPDX-License-Identifier: MIT OR Apache-2.0
//! Genuine integration tests for `docx4-validate` deep subsystem orchestrator, strict migration
//! readiness, canonical package fingerprinting & semantic diff, incremental round-trip fidelity
//! gate, pull-FSM story validator, transitional automaton, SmartArt graph rules, table rules,
//! field AST/formula rules, and multi-profile SARIF/JSON contract auditing.

use std::fs;
use std::path::Path;

use docx4_opc::{build_zip_from_named_parts, OpcPackage, PackageLimits};
use docx4_validate::field_rules::{
    audit_story_fields, is_known_word_field_keyword, parse_field_instruction,
    tokenize_field_tokens, validate_formula_expression,
};
use docx4_validate::smartart_diagram_graph_rules::validate_smartart_diagram_graphs;
use docx4_validate::strict_transitional_migration_auditor::audit_strict_migration_readiness;
use docx4_validate::table_rules::audit_story_tables;
use docx4_validate::transitional_wml_fsm::validate_transitional_wml_automaton;
use docx4_validate::{
    compare_roundtrip_docx, compute_canonical_package_fingerprint, diff_packages_semantically,
    format_report_json, format_report_sarif_json, full_audit_docx_bytes,
    run_all_deep_subsystem_validators, run_deep_bundle_from_bytes, validate_docx_with_profile,
    validate_wml_story_pull_fsm, verify_roundtrip_fidelity_gate, RoundTripFidelityGate,
    ValidationProfile, ValidationReport, WordConformanceTier,
};
use docx4_xml::{parse_xml_bytes, XmlLimits};

fn build_package_bytes(
    parts: &[(&str, &str)],
    extra_overrides: &[(&str, &str)],
    doc_rels: &str,
) -> Vec<u8> {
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
    build_zip_from_named_parts(&entries)
}

fn clean_sample_docx(body_text: &str) -> Vec<u8> {
    let doc = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p>
      <w:pPr><w:pStyle w:val="Normal"/></w:pPr>
      <w:r><w:t>{}</w:t></w:r>
    </w:p>
    <w:sectPr>
      <w:pgSz w:w="12240" w:h="15840"/>
      <w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440"/>
    </w:sectPr>
  </w:body>
</w:document>"#,
        body_text
    );
    let styles = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style>
</w:styles>"#;
    let rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rIdS" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>
</Relationships>"#;
    build_package_bytes(
        &[("word/document.xml", &doc), ("word/styles.xml", styles)],
        &[(
            "/word/styles.xml",
            "application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml",
        )],
        rels,
    )
}

#[test]
fn deep_suite_orchestrator_runs_all_profiles_on_clean_and_corrupt_packages() {
    let clean = clean_sample_docx("Orchestrator verification paragraph.");
    for profile in [
        ValidationProfile::WordDesktopEmpirical,
        ValidationProfile::IsoStrictConformance,
        ValidationProfile::SecurityHardened,
        ValidationProfile::AuthoringPreSave,
    ] {
        let (rep, bundle_opt) = run_deep_bundle_from_bytes(&clean, profile);
        let bundle = bundle_opt.expect("deep bundle produced for valid zip");
        assert!(bundle.budgets.zip_entries_counted >= 3 || rep.is_word_editable_clean());
    }

    let pkg = OpcPackage::open(&clean, &PackageLimits::word_reader_compatible()).expect("open");
    let mut rep = ValidationReport::default();
    let _b =
        run_all_deep_subsystem_validators(&pkg, ValidationProfile::WordDesktopEmpirical, &mut rep);
    assert!(
        rep.is_word_editable_clean(),
        "unexpected findings: {:?}",
        rep.findings
    );

    let (bad_rep, bad_bundle) =
        run_deep_bundle_from_bytes(b"NOT A ZIP", ValidationProfile::WordDesktopEmpirical);
    assert!(bad_bundle.is_none());
    assert_eq!(bad_rep.worst_tier, WordConformanceTier::OpenRefusedFatal);
}

#[test]
fn contracts_profiles_full_audit_json_and_sarif_outputs_are_well_formed() {
    let docx = clean_sample_docx("SARIF and JSON audit payload.");
    let rep_emp = validate_docx_with_profile(&docx, ValidationProfile::WordDesktopEmpirical);
    assert!(rep_emp.is_word_editable_clean());

    let full = full_audit_docx_bytes(&docx, ValidationProfile::WordDesktopEmpirical);
    assert!(full.report.is_word_editable_clean());

    let json = format_report_json(&full.report);
    assert!(json.contains("\"worst_tier\""));
    assert!(json.contains("\"findings\""));

    let sarif = format_report_sarif_json(&full.report, "file:///sample.docx");
    assert!(sarif.contains("\"version\": \"2.1.0\"") || sarif.contains("\"version\":\"2.1.0\""));
    assert!(sarif.contains("docx4-validate"));

    // Verify SARIF also renders error-tier findings cleanly
    let bad = validate_docx_with_profile(b"corrupt", ValidationProfile::WordDesktopEmpirical);
    let bad_sarif = format_report_sarif_json(&bad, "file:///corrupt.docx");
    assert!(bad_sarif.contains("ZIP_NOT_ARCHIVE"));
}

#[test]
fn canonical_package_fingerprint_and_semantic_diff_detect_identical_vs_modified_packages() {
    let doc_a = clean_sample_docx("Original quarterly forecast: $10M");
    let doc_a_copy = clean_sample_docx("Original quarterly forecast: $10M");
    let doc_b = clean_sample_docx("Revised quarterly forecast: $12M");

    let mut rep_a = ValidationReport::default();
    let fp_a = compute_canonical_package_fingerprint(&doc_a, &mut rep_a).expect("fp a");
    let mut rep_a2 = ValidationReport::default();
    let fp_a2 = compute_canonical_package_fingerprint(&doc_a_copy, &mut rep_a2).expect("fp a2");
    assert_eq!(
        fp_a.aggregate_package_digest,
        fp_a2.aggregate_package_digest
    );
    assert!(fp_a.part_digests.contains_key("word/document.xml"));

    let delta_same = diff_packages_semantically(&doc_a, &doc_a_copy).expect("same diff");
    assert!(delta_same.identical_canonical_fingerprint);
    assert!(delta_same.modified_xml_parts.is_empty());
    assert!(delta_same.only_in_left_parts.is_empty());
    assert!(delta_same.only_in_right_parts.is_empty());

    let delta_diff = diff_packages_semantically(&doc_a, &doc_b).expect("diff");
    assert!(
        delta_diff
            .modified_xml_parts
            .iter()
            .any(|p| p == "word/document.xml"),
        "expected word/document.xml in modified_xml_parts: {:?}",
        delta_diff.modified_xml_parts
    );

    let rt_same = compare_roundtrip_docx(&doc_a, &doc_a_copy);
    assert!(rt_same.text_preserved);
    assert_eq!(rt_same.before_tier, rt_same.after_tier);
}

#[test]
fn incremental_roundtrip_fidelity_gate_passes_lossless_and_blocks_regression() {
    let good = clean_sample_docx("Lossless roundtrip document body.");
    let gate = RoundTripFidelityGate::default();
    let verdict_ok = verify_roundtrip_fidelity_gate(&good, &good, &gate);
    assert!(verdict_ok.passed, "verdict_ok: {:?}", verdict_ok);

    // Corrupting the output bytes must fail the fidelity gate
    let verdict_bad = verify_roundtrip_fidelity_gate(&good, b"not a zip", &gate);
    assert!(!verdict_bad.passed);
}

#[test]
fn strict_migration_auditor_flags_transitional_vml_and_legacy_namespaces() {
    let trans_doc = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"
            xmlns:v="urn:schemas-microsoft-com:vml">
  <w:body>
    <w:p>
      <w:r>
        <w:pict><v:rect style="width:100pt;height:40pt" fillcolor="red"/></w:pict>
      </w:r>
    </w:p>
  </w:body>
</w:document>"#;
    let bytes = build_package_bytes(&[("word/document.xml", trans_doc)], &[], "");
    let pkg = OpcPackage::open(&bytes, &PackageLimits::word_reader_compatible()).expect("open");
    let mut rep = ValidationReport::default();
    let readiness = audit_strict_migration_readiness(&pkg, &XmlLimits::default(), &mut rep);
    assert!(
        !readiness.ready_for_lossless_strict_export
            || readiness.transitional_rel_uris_to_rewrite >= 1,
        "expected transitional migration blockers: {:?}",
        readiness
    );
}

#[test]
fn streaming_pull_fsm_and_transitional_automaton_validate_element_ordering() {
    let ordered_xml = br#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p>
      <w:pPr><w:pStyle w:val="Normal"/><w:spacing w:after="120"/><w:ind w:left="720"/><w:jc w:val="left"/></w:pPr>
      <w:r><w:rPr><w:b/><w:i/><w:sz w:val="22"/></w:rPr><w:t>Ordered WML</w:t></w:r>
    </w:p>
    <w:sectPr><w:pgSz w:w="12240" w:h="15840"/></w:sectPr>
  </w:body>
</w:document>"#;
    let mut rep_fsm = ValidationReport::default();
    let fsm_rep = validate_wml_story_pull_fsm(
        "word/document.xml",
        ordered_xml,
        &XmlLimits::default(),
        &mut rep_fsm,
    );
    assert!(fsm_rep.total_events >= 10);
    assert!(
        rep_fsm.is_word_editable_clean(),
        "findings: {:?}",
        rep_fsm.findings
    );

    let pkg_bytes = build_package_bytes(
        &[(
            "word/document.xml",
            std::str::from_utf8(ordered_xml).unwrap(),
        )],
        &[],
        "",
    );
    let pkg = OpcPackage::open(&pkg_bytes, &PackageLimits::word_reader_compatible()).expect("open");
    let mut rep_auto = ValidationReport::default();
    let auto_audit =
        validate_transitional_wml_automaton(&pkg, &XmlLimits::default(), true, &mut rep_auto);
    assert!(auto_audit.elements_transitioned >= 5);
    assert!(
        rep_auto.is_word_editable_clean(),
        "findings: {:?}",
        rep_auto.findings
    );

    // Out-of-order <w:p> children (<w:pPr> after <w:r>) must trigger sequence violation
    let bad_order = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p>
      <w:r><w:t>Run before pPr</w:t></w:r>
      <w:pPr><w:pStyle w:val="Heading1"/></w:pPr>
    </w:p>
  </w:body>
</w:document>"#;
    let bad_bytes = build_package_bytes(&[("word/document.xml", bad_order)], &[], "");
    let bad_pkg =
        OpcPackage::open(&bad_bytes, &PackageLimits::word_reader_compatible()).expect("open");
    let mut rep_bad = ValidationReport::default();
    let bad_audit =
        validate_transitional_wml_automaton(&bad_pkg, &XmlLimits::default(), true, &mut rep_bad);
    assert!(
        bad_audit.sequence_order_anomalies >= 1 || !rep_bad.findings.is_empty(),
        "out-of-order pPr children must be detected"
    );
}

#[test]
fn table_rules_auditor_checks_valid_merged_grid_and_flags_empty_tc_and_bad_vmerge() {
    let valid_xml = br#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:tbl>
      <w:tblGrid><w:gridCol w:w="2400"/><w:gridCol w:w="2400"/></w:tblGrid>
      <w:tr>
        <w:tc><w:tcPr><w:vMerge w:val="restart"/></w:tcPr><w:p><w:r><w:t>Top</w:t></w:r></w:p></w:tc>
        <w:tc><w:p><w:r><w:t>Right 1</w:t></w:r></w:p></w:tc>
      </w:tr>
      <w:tr>
        <w:tc><w:tcPr><w:vMerge/></w:tcPr><w:p/></w:tc>
        <w:tc><w:p><w:r><w:t>Right 2</w:t></w:r></w:p></w:tc>
      </w:tr>
    </w:tbl>
  </w:body>
</w:document>"#;
    let parsed_ok = parse_xml_bytes(valid_xml, &XmlLimits::default()).expect("parse valid tbl");
    let mut rep_ok = ValidationReport::default();
    let sum_ok = audit_story_tables(
        &parsed_ok.root,
        "word/document.xml",
        true,
        true,
        &mut rep_ok,
    );
    assert_eq!(sum_ok.tables.len(), 1);
    assert!(
        rep_ok.is_word_editable_clean(),
        "findings: {:?}",
        rep_ok.findings
    );

    // Table with empty <w:tc/> (no trailing <w:p>) and orphan vMerge continue on row 0
    let bad_xml = br#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:tbl>
      <w:tblGrid><w:gridCol w:w="2400"/></w:tblGrid>
      <w:tr>
        <w:tc><w:tcPr><w:vMerge/></w:tcPr></w:tc>
      </w:tr>
    </w:tbl>
  </w:body>
</w:document>"#;
    let parsed_bad = parse_xml_bytes(bad_xml, &XmlLimits::default()).expect("parse bad tbl");
    let mut rep_bad = ValidationReport::default();
    let _sum_bad = audit_story_tables(
        &parsed_bad.root,
        "word/document.xml",
        true,
        true,
        &mut rep_bad,
    );
    assert!(
        !rep_bad.findings.is_empty(),
        "empty tc & orphan vMerge must emit findings"
    );
}

#[test]
fn field_rules_tokenize_parse_formula_and_detect_unbalanced_fldchar() {
    let tokens =
        tokenize_field_tokens(r#" HYPERLINK "https://example.org/a b" \l "sec1" \t "_blank" "#);
    assert_eq!(tokens[0], "HYPERLINK");
    assert_eq!(tokens[1], "https://example.org/a b");

    let parsed = parse_field_instruction(r#" TOC \o "1-3" \h \z "#).expect("parse TOC");
    assert_eq!(parsed.keyword, "TOC");
    assert!(is_known_word_field_keyword("TOC"));
    assert!(is_known_word_field_keyword("MERGEFIELD"));
    assert!(is_known_word_field_keyword("REF"));
    assert!(!is_known_word_field_keyword("NOT_A_REAL_WORD_FIELD_XYZ"));

    assert!(validate_formula_expression("SUM(ABOVE) * 1.15").is_ok());
    assert!(validate_formula_expression("(10 + 20) / 2").is_ok());
    assert!(validate_formula_expression("SUM((1+2)").is_err());
    assert!(validate_formula_expression("").is_err());

    // Unbalanced fldChar (begin without end) must report EditRefusedCorrupt finding
    let unbalanced = br#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p>
      <w:r><w:fldChar w:fldCharType="begin"/></w:r>
      <w:r><w:instrText> PAGE </w:instrText></w:r>
      <w:r><w:fldChar w:fldCharType="separate"/></w:r>
      <w:r><w:t>1</w:t></w:r>
    </w:p>
  </w:body>
</w:document>"#;
    let parsed_xml = parse_xml_bytes(unbalanced, &XmlLimits::default()).expect("parse");
    let mut rep = ValidationReport::default();
    let audit = audit_story_fields(&parsed_xml.root, "word/document.xml", true, true, &mut rep);
    assert!(audit.total_complex_fields >= 1 || !rep.findings.is_empty());
    assert!(rep.worst_tier >= WordConformanceTier::EditRefusedCorrupt);
}

#[test]
fn smartart_diagram_graph_validator_checks_valid_dag_and_flags_dangling_connection() {
    let data_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<dgm:dataModel xmlns:dgm="http://schemas.openxmlformats.org/drawingml/2006/diagram">
  <dgm:ptLst>
    <dgm:pt modelId="0" type="doc"/>
    <dgm:pt modelId="1" type="node"/>
    <dgm:pt modelId="2" type="node"/>
  </dgm:ptLst>
  <dgm:cxnLst>
    <dgm:cxn modelId="10" srcId="0" destId="1" srcOrd="0" destOrd="0"/>
    <dgm:cxn modelId="11" srcId="0" destId="999" srcOrd="1" destOrd="0"/>
  </dgm:cxnLst>
</dgm:dataModel>"#;
    let doc_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body><w:p><w:r><w:t>SmartArt host</w:t></w:r></w:p></w:body>
</w:document>"#;
    let rels = r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rIdD" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/diagramData" Target="diagrams/data1.xml"/>
</Relationships>"#;
    let bytes = build_package_bytes(
        &[
            ("word/document.xml", doc_xml),
            ("word/diagrams/data1.xml", data_xml),
        ],
        &[(
            "/word/diagrams/data1.xml",
            "application/vnd.openxmlformats-officedocument.drawingml.diagramData+xml",
        )],
        rels,
    );
    let pkg = OpcPackage::open(&bytes, &PackageLimits::word_reader_compatible()).expect("open");
    let mut rep = ValidationReport::default();
    let audit = validate_smartart_diagram_graphs(&pkg, &XmlLimits::default(), true, &mut rep);
    assert_eq!(audit.data_models_checked, 1);
    assert!(
        !rep.findings.is_empty(),
        "dangling destId=999 must be flagged"
    );
}

#[test]
fn real_corpus_docx_passes_deep_bundle_and_canonical_fingerprint_deterministically() {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("tests/corpus/poi_word_samples/chartex.docx");
    let bytes = fs::read(&p).expect("read chartex.docx");
    let (rep, bundle_opt) =
        run_deep_bundle_from_bytes(&bytes, ValidationProfile::WordDesktopEmpirical);
    assert!(bundle_opt.is_some());
    assert!(
        rep.is_word_editable_clean(),
        "chartex findings: {:?}",
        rep.findings
    );

    let mut r1 = ValidationReport::default();
    let mut r2 = ValidationReport::default();
    let fp1 = compute_canonical_package_fingerprint(&bytes, &mut r1).expect("fp1");
    let fp2 = compute_canonical_package_fingerprint(&bytes, &mut r2).expect("fp2");
    assert_eq!(fp1.aggregate_package_digest, fp2.aggregate_package_digest);
    assert!(fp1.part_digests.len() >= 10);
}
