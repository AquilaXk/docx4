// SPDX-License-Identifier: MIT OR Apache-2.0
//! Round-trip, formatting, table, corpus, and Fail-Closed limit tests for the
//! legacy `[MS-DOC]` binary `.doc` writer (`docx4_docbin::writer`).

use std::path::PathBuf;

use docx4_docbin::cfb::{CfbContainer, CfbLimits};
use docx4_docbin::{
    convert_docx_to_doc_bytes, open_doc_bytes_with_password, write_doc_bytes, DocBinError,
    DocWriteLimits,
};
use docx4_model::parse_document_xml;
use docx4_xml::XmlLimits;

#[test]
fn doc_writer_roundtrips_headings_char_and_para_formatting_and_tables() {
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p>
      <w:pPr>
        <w:pStyle w:val="Heading1"/>
        <w:jc w:val="center"/>
        <w:spacing w:after="240"/>
      </w:pPr>
      <w:r>
        <w:rPr>
          <w:b/>
          <w:sz w:val="32"/>
          <w:color w:val="1F4E79"/>
        </w:rPr>
        <w:t>Quarterly Report 한글 제목</w:t>
      </w:r>
    </w:p>
    <w:p>
      <w:pPr>
        <w:ind w:left="720" w:firstLine="360"/>
        <w:spacing w:before="120"/>
      </w:pPr>
      <w:r>
        <w:rPr>
          <w:rFonts w:ascii="Georgia"/>
          <w:b/>
        </w:rPr>
        <w:t xml:space="preserve">Bold </w:t>
      </w:r>
      <w:r>
        <w:rPr>
          <w:i/>
          <w:u w:val="single"/>
        </w:rPr>
        <w:t xml:space="preserve">Italic </w:t>
      </w:r>
      <w:r>
        <w:rPr>
          <w:strike/>
          <w:sz w:val="24"/>
          <w:color w:val="C00000"/>
        </w:rPr>
        <w:t>Strike 한국어 본문</w:t>
      </w:r>
    </w:p>
    <w:tbl>
      <w:tblGrid>
        <w:gridCol w:w="3000"/>
        <w:gridCol w:w="3000"/>
        <w:gridCol w:w="3000"/>
      </w:tblGrid>
      <w:tr>
        <w:trPr><w:tblHeader/></w:trPr>
        <w:tc><w:p><w:r><w:t>Item</w:t></w:r></w:p></w:tc>
        <w:tc><w:p><w:r><w:t>Region</w:t></w:r></w:p></w:tc>
        <w:tc><w:p><w:r><w:t>Status</w:t></w:r></w:p></w:tc>
      </w:tr>
      <w:tr>
        <w:tc><w:p><w:r><w:t>Engine</w:t></w:r></w:p></w:tc>
        <w:tc><w:p><w:r><w:t>서울</w:t></w:r></w:p></w:tc>
        <w:tc><w:p><w:r><w:t>Pass</w:t></w:r></w:p></w:tc>
      </w:tr>
    </w:tbl>
    <w:sectPr>
      <w:pgSz w:w="11906" w:h="16838"/>
      <w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440"/>
    </w:sectPr>
  </w:body>
</w:document>"#;

    let doc = parse_document_xml(xml.as_bytes(), &XmlLimits::default()).expect("parse xml");
    let doc_bytes = write_doc_bytes(&doc, &DocWriteLimits::default()).expect("write .doc");
    assert!(CfbContainer::is_cfb(&doc_bytes));

    // Container passes strict host CFB limits (4096 dir cap + cross-stream sector scan).
    let host_cfb_limits = CfbLimits::default().with_max_directory_entries(4_096);
    let cfb = CfbContainer::open(doc_bytes.clone(), host_cfb_limits).expect("valid CFB");
    assert!(cfb.has_stream("WordDocument"));
    assert!(cfb.has_stream("1Table"));

    // Reopen through docx4-docbin's own reader.
    let parsed = open_doc_bytes_with_password(&doc_bytes, None, host_cfb_limits).expect("reopen");
    let plain = parsed.plain_text();
    assert!(
        plain.contains("Quarterly Report 한글 제목"),
        "plain={plain}"
    );
    assert!(
        plain.contains("Bold Italic Strike 한국어 본문"),
        "plain={plain}"
    );
    assert!(plain.contains("Engine"), "plain={plain}");
    assert!(plain.contains("서울"), "plain={plain}");
    assert!(
        parsed.fonts.iter().any(|f| f == "Georgia"),
        "expected Georgia in SttbfFfn, got {:?}",
        parsed.fonts
    );
    assert_eq!(parsed.section.page_width_twip, 11_906);
    assert_eq!(parsed.section.page_height_twip, 16_838);

    // Lower back to .docx and check structure + docx4-validate cleanliness.
    let relowered_docx = parsed.to_docx_bytes().expect("lower back to docx");
    let report = docx4_validate::validate_docx_bytes(&relowered_docx);
    assert!(
        report.is_word_editable_clean(),
        "expected clean validation report, got {:?}",
        report.findings
    );

    let tables = docx4_docbin::doc_inspector::extract_tables_as_grids(&parsed);
    assert_eq!(tables.len(), 1, "expected 1 reconstructed table");
    assert_eq!(tables[0].len(), 2, "expected 2 table rows");
    assert_eq!(tables[0][0], vec!["Item", "Region", "Status"]);
    assert_eq!(tables[0][1], vec!["Engine", "서울", "Pass"]);

    // Verify paragraph and run formatting survived the binary CHPX/PAPX FKP round-trip.
    let re_pkg = docx4_opc::OpcPackage::open(
        &relowered_docx,
        &docx4_opc::PackageLimits::word_reader_compatible(),
    )
    .expect("open relowered docx");
    let doc_xml = std::str::from_utf8(re_pkg.part_bytes("word/document.xml").unwrap()).unwrap();
    assert!(
        doc_xml.contains("w:b/>") || doc_xml.contains("<w:b"),
        "bold missing: {doc_xml}"
    );
    assert!(
        doc_xml.contains("w:i/>") || doc_xml.contains("<w:i"),
        "italic missing: {doc_xml}"
    );
    assert!(doc_xml.contains("w:u "), "underline missing: {doc_xml}");
    assert!(doc_xml.contains("w:strike"), "strike missing: {doc_xml}");
    assert!(
        doc_xml.contains("1F4E79"),
        "heading color missing: {doc_xml}"
    );
    assert!(doc_xml.contains("C00000"), "run color missing: {doc_xml}");
    assert!(
        doc_xml.contains("w:jc w:val=\"center\""),
        "center align missing: {doc_xml}"
    );
}

#[test]
fn doc_writer_enforces_fail_closed_limits() {
    let mut xml = String::from(
        r#"<?xml version="1.0" encoding="UTF-8"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>"#,
    );
    for i in 0..10 {
        xml.push_str(&format!("<w:p><w:r><w:t>Paragraph {i}</w:t></w:r></w:p>"));
    }
    xml.push_str("</w:body></w:document>");
    let doc = parse_document_xml(xml.as_bytes(), &XmlLimits::default()).expect("parse xml");

    let lim_p = DocWriteLimits::new().with_max_paragraphs(5);
    assert!(matches!(
        write_doc_bytes(&doc, &lim_p),
        Err(DocBinError::WriteLimitExceeded(_))
    ));

    let lim_u = DocWriteLimits::new().with_max_text_units(20);
    assert!(matches!(
        write_doc_bytes(&doc, &lim_u),
        Err(DocBinError::WriteLimitExceeded(_))
    ));

    let lim_b = DocWriteLimits::new().with_max_output_bytes(1024);
    assert!(matches!(
        write_doc_bytes(&doc, &lim_b),
        Err(DocBinError::WriteLimitExceeded(_))
    ));
}

#[test]
fn doc_writer_roundtrips_real_docx_corpus_samples() {
    let corpus_dir =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus/docx4_cleanroom");
    let mut paths: Vec<PathBuf> = std::fs::read_dir(&corpus_dir)
        .expect("read cleanroom corpus")
        .filter_map(|e| e.ok().map(|x| x.path()))
        .filter(|p| p.extension().is_some_and(|ext| ext == "docx"))
        .collect();
    paths.sort();
    assert!(!paths.is_empty());

    let host_cfb = CfbLimits::default().with_max_directory_entries(4_096);
    for path in &paths {
        let docx_bytes = std::fs::read(path).expect("read fixture");
        let doc_bytes = convert_docx_to_doc_bytes(&docx_bytes)
            .unwrap_or_else(|e| panic!("write .doc failed for {}: {e}", path.display()));
        let reopened = open_doc_bytes_with_password(&doc_bytes, None, host_cfb)
            .unwrap_or_else(|e| panic!("reopen .doc failed for {}: {e}", path.display()));
        let relowered = reopened
            .to_docx_bytes()
            .unwrap_or_else(|e| panic!("relower .docx failed for {}: {e}", path.display()));
        assert!(relowered.starts_with(b"PK"));
    }
}
