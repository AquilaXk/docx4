// SPDX-License-Identifier: MIT OR Apache-2.0
//! End-to-end tests for ECMA-376 `customXml` `b:Sources` parsing/serialization,
//! `CITATION` & `BIBLIOGRAPHY` updates (APA/MLA/Chicago/IEEE), and tabular
//! mail-merge (`MERGEFIELD`/`IF`/`NEXT`/`SKIPIF`) in the core `docx4` facade.

use std::collections::BTreeMap;

use docx4::{
    parse_ooxml_sources_xml, serialize_ooxml_sources_xml, BibliographyCatalog, BibliographyError,
    BibliographyLimits, BibliographyPerson, BibliographySource, BibliographyStyle, Docx,
    FieldEvalContext, FieldKind, ParsedField, DEFAULT_MAX_MAIL_MERGE_RECORDS,
};

fn sample_catalog(style: BibliographyStyle) -> BibliographyCatalog {
    let mut f1 = BTreeMap::new();
    f1.insert("Title".into(), "Pure-Rust Document Engines".into());
    f1.insert("Year".into(), "2026".into());
    f1.insert("JournalName".into(), "Systems Journal".into());
    f1.insert("Volume".into(), "14".into());
    f1.insert("Issue".into(), "2".into());
    f1.insert("Pages".into(), "45-62".into());

    let mut f2 = BTreeMap::new();
    f2.insert("Title".into(), "Layout Algorithms".into());
    f2.insert("Year".into(), "2024".into());
    f2.insert("Publisher".into(), "Open Press".into());
    f2.insert("City".into(), "Busan".into());

    BibliographyCatalog {
        style,
        sources: vec![
            BibliographySource {
                tag: "Kim2026".into(),
                source_type: "JournalArticle".into(),
                authors: vec![
                    BibliographyPerson {
                        last: "Kim".into(),
                        first: "Minji".into(),
                        middle: String::new(),
                    },
                    BibliographyPerson {
                        last: "Lee".into(),
                        first: "Joon".into(),
                        middle: String::new(),
                    },
                ],
                corporate: None,
                fields: f1,
            },
            BibliographySource {
                tag: "Alpha2024".into(),
                source_type: "Book".into(),
                authors: Vec::new(),
                corporate: Some("Open Standards Group".into()),
                fields: f2,
            },
        ],
        dropped_sources: 0,
        dropped_fields: 0,
    }
}

#[test]
fn bibliography_sources_xml_roundtrip_and_fail_closed_limits() {
    let cat = sample_catalog(BibliographyStyle::Apa);
    let xml = serialize_ooxml_sources_xml(&cat);
    let parsed = parse_ooxml_sources_xml(&xml, &BibliographyLimits::default()).expect("parse");
    assert_eq!(parsed.style, BibliographyStyle::Apa);
    assert_eq!(parsed.sources.len(), 2);
    assert_eq!(parsed.sources[0].authors.len(), 2);
    assert_eq!(
        parsed.sources[1].corporate.as_deref(),
        Some("Open Standards Group")
    );

    // Fail-closed XML byte cap
    let tiny = BibliographyLimits::new().with_max_xml_bytes(16);
    assert!(matches!(
        parse_ooxml_sources_xml(&xml, &tiny),
        Err(BibliographyError::XmlSizeExceeded { .. })
    ));

    // Fail-closed max_sources cap
    let one_only = BibliographyLimits::new().with_max_sources(1);
    let capped = parse_ooxml_sources_xml(&xml, &one_only).expect("capped parse");
    assert_eq!(capped.sources.len(), 1);
    assert_eq!(capped.dropped_sources, 1);

    // Rejects non-Sources root
    assert!(matches!(
        parse_ooxml_sources_xml(b"<other/>", &BibliographyLimits::default()),
        Err(BibliographyError::NotSourcesRoot(_))
    ));
}

#[test]
fn citation_and_bibliography_update_across_apa_mla_chicago_ieee() {
    let mut doc = Docx::builder().paragraph("Intro").build().expect("build");
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p>
      <w:r><w:t xml:space="preserve">First cite </w:t></w:r>
      <w:fldSimple w:instr=" CITATION Kim2026 \l 1042 \p 48 "><w:r><w:t>(old)</w:t></w:r></w:fldSimple>
      <w:r><w:t xml:space="preserve"> and second </w:t></w:r>
      <w:r><w:fldChar w:fldCharType="begin"/></w:r>
      <w:r><w:instrText xml:space="preserve"> CITATION Alpha2024 \l 1042 </w:instrText></w:r>
      <w:r><w:fldChar w:fldCharType="separate"/></w:r>
      <w:r><w:t>(old2)</w:t></w:r>
      <w:r><w:fldChar w:fldCharType="end"/></w:r>
    </w:p>
    <w:p>
      <w:fldSimple w:instr=" BIBLIOGRAPHY \l 1042 "><w:r><w:t>placeholder</w:t></w:r></w:fldSimple>
    </w:p>
    <w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440"/></w:sectPr>
  </w:body>
</w:document>"#;
    doc.document = docx4_model::parse_document_xml(xml.as_bytes(), &Default::default()).unwrap();
    doc.set_bibliography(&sample_catalog(BibliographyStyle::Apa))
        .expect("set bib");
    let saved = doc.save_bytes().expect("save with b:Sources");
    let mut reopened = Docx::open_bytes(&saved).expect("reopen");

    // 1. APA
    let n_apa = reopened
        .update_citations_and_bibliography(Some(BibliographyStyle::Apa))
        .expect("update APA");
    assert_eq!(n_apa, 3);
    let txt_apa = reopened.plain_text_body();
    assert!(
        txt_apa.contains("(Kim & Lee, 2026, p. 48)"),
        "APA={txt_apa}"
    );
    assert!(
        txt_apa.contains("(Open Standards Group, 2024)"),
        "APA={txt_apa}"
    );
    assert!(
        txt_apa.contains("Kim, M., & Lee, J. (2026)."),
        "APA={txt_apa}"
    );

    // 2. MLA
    reopened
        .update_citations_and_bibliography(Some(BibliographyStyle::Mla))
        .expect("update MLA");
    let txt_mla = reopened.plain_text_body();
    assert!(txt_mla.contains("(Kim and Lee 48)"), "MLA={txt_mla}");
    assert!(
        txt_mla.contains("Kim, Minji, and Joon Lee."),
        "MLA={txt_mla}"
    );

    // 3. Chicago
    reopened
        .update_citations_and_bibliography(Some(BibliographyStyle::Chicago))
        .expect("update Chicago");
    let txt_chi = reopened.plain_text_body();
    assert!(
        txt_chi.contains("(Kim and Lee 2026, 48)"),
        "Chicago={txt_chi}"
    );
    assert!(txt_chi.contains("Busan: Open Press."), "Chicago={txt_chi}");

    // 4. IEEE (preserves citation order: Kim2026=[1], Alpha2024=[2])
    reopened
        .update_citations_and_bibliography(Some(BibliographyStyle::Ieee))
        .expect("update IEEE");
    let txt_ieee = reopened.plain_text_body();
    assert!(txt_ieee.contains("[1, p. 48]"), "IEEE={txt_ieee}");
    assert!(txt_ieee.contains("[2]"), "IEEE={txt_ieee}");
    let pos1 = txt_ieee.find("[1] M. Kim and J. Lee").expect("IEEE [1]");
    let pos2 = txt_ieee.find("[2] Open Standards Group").expect("IEEE [2]");
    assert!(pos1 < pos2, "IEEE must sort by citation order");

    // Ensure saved package validates cleanly.
    let final_bytes = reopened.save_bytes().expect("save updated");
    let rep = Docx::validate_bytes(&final_bytes);
    assert!(rep.is_word_editable_clean(), "findings={:?}", rep.findings);
}

#[test]
fn bibliography_field_parses_switches_in_docx4_fields() {
    let pf = ParsedField::parse(r#" BIBLIOGRAPHY \l 1042 \s IEEE "#);
    assert!(matches!(
        pf.kind,
        FieldKind::Bibliography {
            locale: Some(ref l),
            style: Some(ref s),
            ..
        } if l == "1042" && s == "IEEE"
    ));
    let mut ctx = FieldEvalContext::new();
    ctx.bibliography = Some(sample_catalog(BibliographyStyle::Apa));
    let rendered = ctx.evaluate(&pf, None);
    assert!(
        rendered.contains("[1] M. Kim and J. Lee"),
        "rendered={rendered}"
    );
}

#[test]
fn tabular_mail_merge_evaluates_mergefield_if_next_skipif_and_caps() {
    let mut doc = Docx::builder().paragraph("stub").build().expect("build");
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p>
      <w:fldSimple w:instr=" SKIPIF { MERGEFIELD Status } = &quot;Inactive&quot; "/>
      <w:r><w:t xml:space="preserve">Hello </w:t></w:r>
      <w:fldSimple w:instr=" MERGEFIELD Name "><w:r><w:t>«Name»</w:t></w:r></w:fldSimple>
      <w:r><w:t xml:space="preserve"> - </w:t></w:r>
      <w:r><w:fldChar w:fldCharType="begin"/></w:r>
      <w:r><w:instrText xml:space="preserve"> IF </w:instrText></w:r>
      <w:r><w:fldChar w:fldCharType="begin"/></w:r>
      <w:r><w:instrText xml:space="preserve"> MERGEFIELD Tier </w:instrText></w:r>
      <w:r><w:fldChar w:fldCharType="end"/></w:r>
      <w:r><w:instrText xml:space="preserve"> = "VIP" "Priority" "Standard" </w:instrText></w:r>
      <w:r><w:fldChar w:fldCharType="separate"/></w:r>
      <w:r><w:t>Standard</w:t></w:r>
      <w:r><w:fldChar w:fldCharType="end"/></w:r>
    </w:p>
    <w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440"/></w:sectPr>
  </w:body>
</w:document>"#;
    doc.document = docx4_model::parse_document_xml(xml.as_bytes(), &Default::default()).unwrap();

    let row = |name: &str, tier: &str, status: &str| {
        let mut m = BTreeMap::new();
        m.insert("Name".into(), name.into());
        m.insert("Tier".into(), tier.into());
        m.insert("Status".into(), status.into());
        m
    };
    let rows = vec![
        row("Alice", "VIP", "Active"),
        row("Bob", "Regular", "Inactive"),
        row("지수", "Regular", "Active"),
    ];

    let res = doc
        .execute_tabular_mail_merge(&rows, DEFAULT_MAX_MAIL_MERGE_RECORDS)
        .expect("mail merge");
    assert_eq!(res.records_emitted, 2);
    assert_eq!(res.records_skipped, 1);
    assert_eq!(res.per_record_documents.len(), 2);

    let text0 = docx4_model::serialize_document_xml(&res.per_record_documents[0]);
    let s0 = String::from_utf8_lossy(&text0);
    assert!(
        s0.contains("Hello ") && s0.contains("Alice") && s0.contains("Priority"),
        "s0={s0}"
    );
    let text1 = docx4_model::serialize_document_xml(&res.per_record_documents[1]);
    let s1 = String::from_utf8_lossy(&text1);
    assert!(s1.contains("지수") && s1.contains("Standard"), "s1={s1}");

    // NEXT advances inside one template (e.g. 2-up label sheet)
    let next_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p>
      <w:fldSimple w:instr=" MERGEFIELD Name "/>
      <w:fldSimple w:instr=" NEXT "/>
      <w:r><w:t xml:space="preserve"> | </w:t></w:r>
      <w:fldSimple w:instr=" MERGEFIELD Name "/>
    </w:p>
  </w:body>
</w:document>"#;
    doc.document =
        docx4_model::parse_document_xml(next_xml.as_bytes(), &Default::default()).unwrap();
    let next_rows = vec![row("Row1", "A", "Active"), row("Row2", "B", "Active")];
    let next_res = doc
        .execute_tabular_mail_merge(&next_rows, 10)
        .expect("next merge");
    assert_eq!(next_res.records_emitted, 1);
    let nxml = String::from_utf8_lossy(&docx4_model::serialize_document_xml(
        &next_res.merged_document,
    ))
    .into_owned();
    assert!(
        nxml.contains("Row1") && nxml.contains("Row2"),
        "nxml={nxml}"
    );

    // Fail-Closed row cap
    assert!(doc.execute_tabular_mail_merge(&rows, 2).is_err());
}
