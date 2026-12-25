use docx4_opc::{zip64_preflight::build_deterministic_zip64_archive, OpcPackage, PackageLimits};
use docx4_validate::budget_tracker::{audit_package_candidate_budgets, CandidateBudgetLimits};
use docx4_validate::{
    validate_docx_package_streaming, validate_wml_story_pull_fsm, ValidationReport,
    WordConformanceTier,
};
use docx4_xml::XmlLimits;

fn build_minimal_docx(doc_xml: &str) -> Vec<u8> {
    let ct = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
<Default Extension=\"xml\" ContentType=\"application/xml\"/>\
<Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/>\
</Types>";
    let rels = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/>\
</Relationships>";
    build_deterministic_zip64_archive(
        &[
            ("[Content_Types].xml".to_string(), ct.as_bytes().to_vec()),
            ("_rels/.rels".to_string(), rels.as_bytes().to_vec()),
            ("word/document.xml".to_string(), doc_xml.as_bytes().to_vec()),
        ],
        false,
    )
}

#[test]
fn streaming_package_scanner_validates_clean_document_zero_dom() {
    let doc = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\">\
<w:body><w:p><w:r><w:t>Streaming clean text</w:t></w:r></w:p></w:body></w:document>";
    let zip = build_minimal_docx(doc);
    let (rep, metrics) = validate_docx_package_streaming(&zip, false);
    assert_eq!(rep.worst_tier, WordConformanceTier::Clean);
    assert!(metrics.scanned_xml_events >= 5);
    assert!(metrics.scanned_parts >= 2);
}

#[test]
fn pull_fsm_catches_empty_table_cells_and_unbalanced_fields_without_dom() {
    let xml = b"<?xml version=\"1.0\"?>\
<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\">\
<w:body><w:tbl><w:tr><w:tc/></w:tr></w:tbl>\
<w:p><w:r><w:fldChar w:fldCharType=\"begin\"/></w:r></w:p></w:body></w:document>";
    let mut rep = ValidationReport {
        worst_tier: WordConformanceTier::Clean,
        findings: Vec::new(),
    };
    let stats =
        validate_wml_story_pull_fsm("word/document.xml", xml, &XmlLimits::default(), &mut rep);
    assert_eq!(stats.tables_seen, 1);
    assert_eq!(stats.cells_seen, 1);
    assert!(rep
        .findings
        .iter()
        .any(|f| f.code == "TABLE_TC_NO_PARAGRAPH"));
    assert!(rep
        .findings
        .iter()
        .any(|f| f.code == "FIELD_UNBALANCED_BEGIN"));
}

#[test]
fn candidate_budget_tracker_enforces_textbox_and_table_nesting_ceilings() {
    let mut nested_tbl = String::from("<w:p><w:r><w:t>leaf</w:t></w:r></w:p>");
    for _ in 0..6 {
        nested_tbl = format!(
            "<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w=\"2000\"/></w:tblGrid><w:tr><w:tc>{}</w:tc></w:tr></w:tbl>",
            nested_tbl
        );
    }
    let doc = format!(
        "<?xml version=\"1.0\"?><w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:body>{}</w:body></w:document>",
        nested_tbl
    );
    let zip = build_minimal_docx(&doc);
    let pkg = OpcPackage::open(&zip, &PackageLimits::word_reader_compatible()).expect("open");

    let mut tight = CandidateBudgetLimits::constrained_memory_profile();
    tight.max_table_nesting_depth = 4;

    let mut rep = ValidationReport {
        worst_tier: WordConformanceTier::Clean,
        findings: Vec::new(),
    };
    let acc = audit_package_candidate_budgets(&pkg, &XmlLimits::default(), &tight, &mut rep);
    assert_eq!(acc.peak_table_nesting_depth, 6);
    assert!(!acc.within_all_budgets());
    assert!(rep
        .findings
        .iter()
        .any(|f| f.code == "BUDGET_TABLE_NESTING_DEPTH"));
}
