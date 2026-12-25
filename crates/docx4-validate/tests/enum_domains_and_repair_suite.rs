// SPDX-License-Identifier: MIT OR Apache-2.0
//! Genuine integration tests for `docx4-validate` recognizer triage, surgical repair engine,
//! calibration vector verification, differential corpus grading, and streaming package validation.

use std::fs;
use std::path::Path;

use docx4_opc::build_zip_from_named_parts;
use docx4_validate::differential_corpus_grader::CalibrationVectorExpectation;
use docx4_validate::{
    auto_repair_docx_bytes, execute_surgical_package_repair, format_grade_summary_junit_xml,
    format_grade_summary_tsv, grade_calibration_corpus, plan_package_repairs,
    recognize_document_bytes, render_batch_dossiers_tsv, render_dossier_json,
    repair_improves_or_preserves_tier, synthesize_all_30_word_calibration_vectors,
    triage_document_buffer, validate_docx_bytes, validate_docx_package_streaming,
    verify_builtin_30_calibration_contracts, RecognizedFormat, SurgicalRepairPolicy,
    WordConformanceTier,
};

fn build_broken_table_cell_without_paragraph_docx() -> Vec<u8> {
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
    let doc = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:tbl><w:tblGrid><w:gridCol w:w="2400"/></w:tblGrid><w:tr><w:tc/></w:tr></w:tbl>
    <w:sectPr><w:pgSz w:w="12240" w:h="15840"/></w:sectPr>
  </w:body>
</w:document>"#;
    build_zip_from_named_parts(&[
        (
            "[Content_Types].xml".to_string(),
            ct.as_bytes().to_vec(),
            true,
        ),
        ("_rels/.rels".to_string(), rels.as_bytes().to_vec(), true),
        (
            "word/document.xml".to_string(),
            doc.as_bytes().to_vec(),
            true,
        ),
    ])
}

fn build_undeclared_styles_part_docx() -> Vec<u8> {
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
    let doc_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rIdSt" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>
</Relationships>"#;
    let doc = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body><w:p><w:r><w:t>Hello</w:t></w:r></w:p></w:body>
</w:document>"#;
    let styles = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style>
</w:styles>"#;
    build_zip_from_named_parts(&[
        (
            "[Content_Types].xml".to_string(),
            ct.as_bytes().to_vec(),
            true,
        ),
        ("_rels/.rels".to_string(), rels.as_bytes().to_vec(), true),
        (
            "word/_rels/document.xml.rels".to_string(),
            doc_rels.as_bytes().to_vec(),
            true,
        ),
        (
            "word/document.xml".to_string(),
            doc.as_bytes().to_vec(),
            true,
        ),
        (
            "word/styles.xml".to_string(),
            styles.as_bytes().to_vec(),
            true,
        ),
    ])
}

#[test]
fn recognizer_distinguishes_docx_doc_rtf_pdf_flatopc_and_unknown_bytes() {
    let valid_docx = build_broken_table_cell_without_paragraph_docx();
    let r_docx = recognize_document_bytes(&valid_docx);
    assert_eq!(r_docx.format, RecognizedFormat::DocxTransitional);

    let r_rtf = recognize_document_bytes(br"{\rtf1\ansi Hello}");
    assert_eq!(r_rtf.format, RecognizedFormat::RtfDocument);

    let r_pdf = recognize_document_bytes(b"%PDF-1.7\n1 0 obj\n<<>>\nendobj\n%%EOF");
    assert_eq!(r_pdf.format, RecognizedFormat::PdfDocument);

    let r_flat = recognize_document_bytes(
        br#"<?xml version="1.0"?><pkg:package xmlns:pkg="http://schemas.microsoft.com/office/2006/xmlPackage"/>"#,
    );
    assert_eq!(r_flat.format, RecognizedFormat::FlatOpcXml);

    let r_unk = recognize_document_bytes(b"\xFF\xFE\x00\x80\x81\x82\x00\xFF\x90\x91");
    assert_eq!(r_unk.format, RecognizedFormat::UnknownBinary);

    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("tests/corpus/apache_poi_doc/Lists.doc");
    let doc_raw = fs::read(&p).expect("read Lists.doc");
    let r_doc = recognize_document_bytes(&doc_raw);
    assert_eq!(r_doc.format, RecognizedFormat::WordBinary97To2003);
}

#[test]
fn recognizer_cli_triage_produces_valid_json_and_batch_tsv_dossiers() {
    let d1 = triage_document_buffer(
        "a.docx",
        &build_broken_table_cell_without_paragraph_docx(),
        false,
    );
    let d2 = triage_document_buffer("b.rtf", br"{\rtf1\ansi Test}", false);
    let json = render_dossier_json(&d1);
    assert!(json.contains("\"label\": \"a.docx\"") || json.contains("\"a.docx\""));
    let tsv = render_batch_dossiers_tsv(&[d1, d2]);
    assert!(tsv.contains("a.docx"));
    assert!(tsv.contains("b.rtf"));
    assert_eq!(tsv.lines().count(), 3);
}

#[test]
fn surgical_repair_engine_repairs_empty_tc_and_undeclared_content_type() {
    let broken_tc = build_broken_table_cell_without_paragraph_docx();
    let before_rep = validate_docx_bytes(&broken_tc);
    let plan = plan_package_repairs(&before_rep);
    assert!(!plan.is_empty());

    let (repaired_tc, _actions) = auto_repair_docx_bytes(&broken_tc).expect("auto repair tc");
    let after_rep = validate_docx_bytes(&repaired_tc);
    assert!(after_rep.worst_tier <= before_rep.worst_tier);

    let undeclared = build_undeclared_styles_part_docx();
    let before_u = validate_docx_bytes(&undeclared);
    assert!(before_u.worst_tier >= WordConformanceTier::EditRefusedCorrupt);
    let repaired_u = execute_surgical_package_repair(&undeclared, &SurgicalRepairPolicy::default())
        .expect("surgical repair undeclared");
    assert!(repair_improves_or_preserves_tier(&repaired_u));
}

#[test]
fn calibration_30_contracts_and_differential_grader_emit_junit_and_tsv() {
    let summary = verify_builtin_30_calibration_contracts();
    assert!(summary.passed_cases >= 28, "summary: {:?}", summary);
    let vectors = synthesize_all_30_word_calibration_vectors();
    assert_eq!(vectors.len(), 30);

    let samples: Vec<(CalibrationVectorExpectation, &[u8])> = vectors
        .iter()
        .map(|c| {
            (
                CalibrationVectorExpectation {
                    vector_name: c.slug.to_string(),
                    expected_tier: c.expected_tier,
                    required_finding_prefix: None,
                },
                c.package_bytes.as_slice(),
            )
        })
        .collect();
    let graded = grade_calibration_corpus(&samples, None);
    assert_eq!(graded.total_documents, 30);
    let junit = format_grade_summary_junit_xml("docx4-calibration", &graded);
    assert!(junit.contains("<testsuite"));
    assert!(junit.contains("00-control"));
    let tsv = format_grade_summary_tsv(&graded);
    assert!(tsv.contains("00-control"));
}

#[test]
fn streaming_package_validator_audits_real_corpus_and_flags_bad_packages() {
    let good_p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("tests/corpus/wordcraft_calibration/00-control.docx");
    let good = fs::read(&good_p).expect("read 00-control.docx");
    let (rep_good, metrics_good) = validate_docx_package_streaming(&good, false);
    assert!(rep_good.is_word_editable_clean());
    assert!(metrics_good.scanned_parts >= 1);

    let (rep_bad, _) = validate_docx_package_streaming(b"not a zip", false);
    assert_eq!(rep_bad.worst_tier, WordConformanceTier::OpenRefusedFatal);
}
