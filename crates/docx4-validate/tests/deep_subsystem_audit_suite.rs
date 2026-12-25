// SPDX-License-Identifier: MIT OR Apache-2.0

use std::fs;
use std::path::Path;

use docx4_opc::build_zip_from_named_parts;
use docx4_validate::{
    compare_packages_canonical_delta, compare_roundtrip_docx, enforce_roundtrip_conservation_gate,
    fingerprint_package_determinism, full_audit_docx_bytes, validate_docx_bytes,
    validate_docx_with_profile, validate_story_xml_pull_stream_detailed, ValidationProfile,
    WordConformanceTier,
};

fn build_minimal_docx(doc_xml: &str) -> Vec<u8> {
    let ct = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
</Types>"#;
    let rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#;
    build_zip_from_named_parts(&[
        (
            "[Content_Types].xml".to_string(),
            ct.as_bytes().to_vec(),
            true,
        ),
        ("_rels/.rels".to_string(), rels.as_bytes().to_vec(), true),
        (
            "word/document.xml".to_string(),
            doc_xml.as_bytes().to_vec(),
            true,
        ),
    ])
}

#[test]
fn full_audit_populates_deep_bundle_and_subsystems() {
    let doc_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p><w:r><w:t>Audit test paragraph</w:t></w:r></w:p>
    <w:tbl>
      <w:tblGrid><w:gridCol w:w="2400"/></w:tblGrid>
      <w:tr><w:tc><w:p><w:r><w:t>Cell</w:t></w:r></w:p></w:tc></w:tr>
    </w:tbl>
    <w:sectPr><w:pgSz w:w="11906" w:h="16838"/></w:sectPr>
  </w:body>
</w:document>"#;
    let bytes = build_minimal_docx(doc_xml);

    let audit = full_audit_docx_bytes(&bytes, ValidationProfile::IsoStrictConformance);
    assert!(audit.part_graph.is_some());
    assert!(audit.conformance.is_some());
    assert!(audit.id_spaces.is_some());
    assert!(audit.prop_constraints.is_some());
    assert!(audit.deep_bundle.is_some());
    assert!(audit.wml_stats.contains_key("word/document.xml"));
    assert!(audit.tables.contains_key("word/document.xml"));
}

#[test]
fn streaming_pull_fsm_counts_elements_and_rejects_dtd() {
    let good_xml = br#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p><w:r><w:t>One</w:t></w:r></w:p>
    <w:tbl><w:tr><w:tc><w:p><w:r><w:t>Two</w:t></w:r></w:p></w:tc></w:tr></w:tbl>
  </w:body>
</w:document>"#;
    let (rep, stats) = validate_story_xml_pull_stream_detailed("word/document.xml", good_xml);
    assert!(rep.is_word_editable_clean(), "findings: {:?}", rep.findings);
    assert_eq!(stats.paragraphs_seen, 2);
    assert_eq!(stats.tables_seen, 1);
    assert_eq!(stats.cells_seen, 1);
    assert!(stats.total_events > 10);

    let dtd_xml =
        br#"<?xml version="1.0"?><!DOCTYPE w:document [<!ENTITY xxe "bad">]><w:document/>"#;
    let (bad_rep, _) = validate_story_xml_pull_stream_detailed("word/document.xml", dtd_xml);
    assert_eq!(bad_rep.worst_tier, WordConformanceTier::OpenRefusedFatal);
}

#[test]
fn sarif_json_and_profiles_handle_corrupt_table_and_field_inputs() {
    let bad_table_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:tbl><w:tr/></w:tbl>
    <w:sectPr><w:pgSz w:w="11906" w:h="16838"/></w:sectPr>
  </w:body>
</w:document>"#;
    let bytes = build_minimal_docx(bad_table_xml);
    let rep = validate_docx_bytes(&bytes);
    assert!(
        rep.findings.iter().any(|f| f.code == "TABLE_EMPTY_ROW"),
        "expected TABLE_EMPTY_ROW, got {:?}",
        rep.findings
    );

    let sarif = rep.to_sarif_json("bad_table.docx");
    assert!(sarif.contains("\"version\":\"2.1.0\"") || sarif.contains("2.1.0"));
    assert!(sarif.contains("TABLE_EMPTY_ROW"));

    let json = rep.to_json();
    assert!(json.contains("TABLE_EMPTY_ROW"));

    let sec = validate_docx_with_profile(&bytes, ValidationProfile::SecurityHardened);
    assert!(!sec.findings.is_empty());
}

#[test]
fn canonical_fingerprint_delta_and_roundtrip_conservation_gate() {
    let doc_a = build_minimal_docx(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body><w:p><w:r><w:t>Alpha</w:t></w:r></w:p></w:body>
</w:document>"#,
    );
    let doc_b = build_minimal_docx(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body><w:p><w:r><w:t>Beta</w:t></w:r></w:p></w:body>
</w:document>"#,
    );

    let fp_a = fingerprint_package_determinism(&doc_a).expect("fingerprint A");
    let fp_a2 = fingerprint_package_determinism(&doc_a).expect("fingerprint A2");
    assert_eq!(fp_a, fp_a2);

    let diff_same = compare_roundtrip_docx(&doc_a, &doc_a);
    assert!(diff_same.is_lossless());

    let diff_changed = compare_roundtrip_docx(&doc_a, &doc_b);
    assert!(!diff_changed.text_preserved);

    let delta = compare_packages_canonical_delta(&doc_a, &doc_b).expect("semantic delta");
    assert!(delta
        .modified_xml_parts
        .iter()
        .any(|p| p == "word/document.xml"));

    let verdict = enforce_roundtrip_conservation_gate(&doc_a, &doc_a);
    assert!(verdict.passed);
}

#[test]
fn real_corpus_sample_passes_authoring_and_empirical_audits() {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("tests/corpus/wordcraft_calibration/00-control.docx");
    let bytes = fs::read(&p).expect("read 00-control.docx");
    let audit = full_audit_docx_bytes(&bytes, ValidationProfile::AuthoringPreSave);
    assert!(audit.deep_bundle.is_some());
    assert!(audit.report.is_word_editable_clean());
}
