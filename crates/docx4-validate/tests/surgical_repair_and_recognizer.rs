use docx4_opc::zip64_preflight::build_deterministic_zip64_archive;
use docx4_validate::{
    compute_canonical_package_fingerprint, diff_packages_semantically,
    execute_surgical_package_repair, format_compact_terminal_summary,
    format_github_actions_annotations, format_markdown_evidence_report, recognize_document_bytes,
    repair_improves_or_preserves_tier, triage_document_buffer, validate_odf_archive_admission,
    validate_rtf_stream_admission, verify_roundtrip_fidelity_gate, RecognizedFormat,
    RoundTripFidelityGate, SurgicalRepairPolicy, ValidationReport, WordConformanceTier,
};

#[test]
fn surgical_repair_upgrades_corrupt_package_to_clean_idempotently() {
    let ct = "<?xml version=\"1.0\"?>\
<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
<Default Extension=\"xml\" ContentType=\"application/xml\"/>\
<Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/>\
<Override PartName=\"/word/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml\"/>\
</Types>";
    let root_rels = "<?xml version=\"1.0\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/>\
</Relationships>";
    let doc_rels = "<?xml version=\"1.0\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rIdDup\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/>\
<Relationship Id=\"rIdDup\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink\" Target=\"https://example.com\" TargetMode=\"External\"/>\
<Relationship Id=\"rIdGhost\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/image\" Target=\"media/ghost.png\"/>\
</Relationships>";
    let cyclic_styles = "<?xml version=\"1.0\"?>\
<w:styles xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\">\
<w:style w:type=\"paragraph\" w:styleId=\"A\"><w:basedOn w:val=\"B\"/></w:style>\
<w:style w:type=\"paragraph\" w:styleId=\"B\"><w:basedOn w:val=\"A\"/></w:style>\
</w:styles>";
    let corrupt_doc = "<?xml version=\"1.0\"?>\
<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\">\
<w:body>\
<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w=\"2400\"/></w:tblGrid><w:tr><w:tc/></w:tr></w:tbl>\
<w:p><w:del w:id=\"1\" w:author=\"Ed\"><w:r><w:t>deleted</w:t></w:r></w:del>\
<w:r><w:fldChar w:fldCharType=\"begin\"/></w:r>\
<w:r><w:drawing><wp:inline><wp:extent cx=\"91440.5\" cy=\"-100\"/><wp:docPr id=\"1\" name=\"P\"/><a:graphic/></wp:inline></w:drawing></w:r>\
</w:p></w:body></w:document>";

    let broken_zip = build_deterministic_zip64_archive(
        &[
            ("[Content_Types].xml".to_string(), ct.as_bytes().to_vec()),
            ("_rels/.rels".to_string(), root_rels.as_bytes().to_vec()),
            (
                "word/document.xml".to_string(),
                corrupt_doc.as_bytes().to_vec(),
            ),
            (
                "word/_rels/document.xml.rels".to_string(),
                doc_rels.as_bytes().to_vec(),
            ),
            (
                "word/styles.xml".to_string(),
                cyclic_styles.as_bytes().to_vec(),
            ),
        ],
        false,
    );

    let res = execute_surgical_package_repair(&broken_zip, &SurgicalRepairPolicy::default())
        .expect("repair succeeded");
    assert_eq!(
        res.before_report.worst_tier,
        WordConformanceTier::EditRefusedCorrupt
    );
    assert_eq!(res.after_report.worst_tier, WordConformanceTier::Clean);
    assert!(res.idempotent_verified);
    assert!(repair_improves_or_preserves_tier(&res));

    let gate = RoundTripFidelityGate::default();
    let verdict = verify_roundtrip_fidelity_gate(&res.repaired_bytes, &res.repaired_bytes, &gate);
    assert!(verdict.passed);

    let mut scratch = ValidationReport {
        worst_tier: WordConformanceTier::Clean,
        findings: Vec::new(),
    };
    let fp = compute_canonical_package_fingerprint(&res.repaired_bytes, &mut scratch).expect("fp");
    assert!(fp.content_types_at_front);
    let delta = diff_packages_semantically(&res.repaired_bytes, &res.repaired_bytes).expect("diff");
    assert!(delta.identical_canonical_fingerprint);

    let md = format_markdown_evidence_report("Before Repair", &res.before_report);
    assert!(md.contains("Annotated Findings"));
    let gha = format_github_actions_annotations("broken.docx", &res.before_report);
    assert!(gha.contains("::error file=broken.docx"));
    let term = format_compact_terminal_summary("repaired.docx", &res.after_report);
    assert!(term.contains("tier=Clean"));
}

#[test]
fn recognizer_and_foreign_admissions_classify_rtf_pdf_odf_and_docx() {
    let rtf = b"{\\rtf1\\ansi\\deff0{\\fonttbl{\\f0 Arial;}}\\pard Hello RTF\\par}";
    let r_verdict = recognize_document_bytes(rtf);
    assert_eq!(r_verdict.format, RecognizedFormat::RtfDocument);
    let r_adm = validate_rtf_stream_admission(rtf);
    assert!(r_adm.structurally_admissible);

    let bad_rtf = b"{\\rtf1\\ansi unclosed group";
    assert!(!validate_rtf_stream_admission(bad_rtf).structurally_admissible);

    let pdf = b"%PDF-1.7\n1 0 obj\n<< /Type /Catalog >>\nendobj\n%%EOF";
    assert_eq!(
        recognize_document_bytes(pdf).format,
        RecognizedFormat::PdfDocument
    );

    let odf_zip = build_deterministic_zip64_archive(&[
        ("mimetype".to_string(), b"application/vnd.oasis.opendocument.text".to_vec()),
        ("META-INF/manifest.xml".to_string(), b"<?xml version=\"1.0\"?><manifest:manifest xmlns:manifest=\"urn:oasis:names:tc:opendocument:xmlns:manifest:1.0\"/>".to_vec()),
        ("content.xml".to_string(), b"<?xml version=\"1.0\"?><office:document-content xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\"/>".to_vec()),
    ], false);
    let odf_adm = validate_odf_archive_admission(&odf_zip);
    assert!(odf_adm.structurally_admissible);
    let dossier = triage_document_buffer("sample.odt", &odf_zip, false);
    assert_eq!(
        dossier.recognition.format,
        RecognizedFormat::OdtOpenDocumentText
    );
}
