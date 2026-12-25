// SPDX-License-Identifier: MIT OR Apache-2.0
//! Dedicated tests for typed editing and order-preserving roundtrip serialization of
//! `<w:hyperlink>`, `<w:fldSimple>`, `<w:sdt>` (inline & block), and `<w:smartTag>`.

use docx4::prelude::*;
use docx4::{
    Block, BlockSdt, HyperlinkInline, InlineNode, InlineSdt, Paragraph, Run, RunItem, RunProps,
    SimpleFieldInline, SmartTagInline,
};
use docx4_model::{parse_document_xml, serialize_document_xml};
use docx4_xml::XmlLimits;

#[test]
fn typed_hyperlink_fldsimple_sdt_and_smarttag_parse_mutate_and_preserve_child_order() {
    let xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <w:body>
    <w:p>
      <w:hyperlink r:id="rId9" w:anchor="Sec1" w:tooltip="Open spec" w:history="1">
        <w:bookmarkStart w:id="10" w:name="InsideLink"/>
        <w:r><w:rPr><w:b/></w:rPr><w:t>Old Link Text</w:t></w:r>
        <w:bookmarkEnd w:id="10"/>
      </w:hyperlink>
      <w:fldSimple w:instr="PAGE \* Arabic" w:dirty="1">
        <w:bookmarkStart w:id="11" w:name="InsideField"/>
        <w:r><w:t>1</w:t></w:r>
        <w:bookmarkEnd w:id="11"/>
      </w:fldSimple>
      <w:sdt>
        <w:sdtPr><w:alias w:val="AuthorName"/><w:tag w:val="author_tag"/></w:sdtPr>
        <w:sdtContent>
          <w:bookmarkStart w:id="12" w:name="InsideSdt"/>
          <w:r><w:t>Draft Author</w:t></w:r>
          <w:bookmarkEnd w:id="12"/>
        </w:sdtContent>
      </w:sdt>
      <w:smartTag w:uri="urn:schemas-example:person" w:element="PersonName">
        <w:smartTagPr><w:attr w:name="role" w:val="lead"/></w:smartTagPr>
        <w:bookmarkStart w:id="13" w:name="InsideSmartTag"/>
        <w:r><w:t>Jane Doe</w:t></w:r>
        <w:bookmarkEnd w:id="13"/>
      </w:smartTag>
    </w:p>
    <w:sdt>
      <w:sdtPr><w:alias w:val="SummaryBlock"/><w:tag w:val="summary_block"/></w:sdtPr>
      <w:sdtContent>
        <w:p><w:r><w:t>Initial summary block</w:t></w:r></w:p>
      </w:sdtContent>
    </w:sdt>
  </w:body>
</w:document>"#;

    let mut doc = parse_document_xml(xml, &XmlLimits::default()).unwrap();
    assert_eq!(doc.body.blocks.len(), 2);

    // 1. Inspect and mutate inline typed nodes in paragraph 0
    let Block::Paragraph(p) = &mut doc.body.blocks[0] else {
        panic!("expected paragraph at block 0");
    };
    assert_eq!(p.inlines.len(), 4);

    // Hyperlink: verify exact child order [BookmarkStart, Run, BookmarkEnd] & mutate
    match &mut p.inlines[0] {
        InlineNode::Hyperlink(hl) => {
            assert_eq!(hl.r_id.as_deref(), Some("rId9"));
            assert_eq!(hl.anchor.as_deref(), Some("Sec1"));
            assert_eq!(hl.tooltip.as_deref(), Some("Open spec"));
            assert_eq!(hl.history, Some(true));
            assert_eq!(hl.plain_text(), "Old Link Text");
            assert!(matches!(hl.children[0], InlineNode::BookmarkStart { .. }));
            assert!(matches!(hl.children[1], InlineNode::Run(_)));
            assert!(matches!(hl.children[2], InlineNode::BookmarkEnd { .. }));

            hl.set_tooltip(Some("Updated tooltip".to_string()));
            hl.set_plain_text("New Link Text");
            // Order must remain [BookmarkStart, Run(bold), BookmarkEnd]
            assert!(matches!(hl.children[0], InlineNode::BookmarkStart { .. }));
            assert!(matches!(hl.children[1], InlineNode::Run(ref r) if r.props.bold == Some(true)));
            assert!(matches!(hl.children[2], InlineNode::BookmarkEnd { .. }));
        }
        other => panic!("expected Hyperlink, got {:?}", other),
    }

    // SimpleField: verify exact child order & mutate instruction + cached value
    match &mut p.inlines[1] {
        InlineNode::SimpleField(fld) => {
            assert_eq!(fld.instr, r"PAGE \* Arabic");
            assert_eq!(fld.dirty, Some(true));
            assert_eq!(fld.plain_text(), "1");
            fld.set_instr("NUMPAGES");
            fld.set_cached_text("42");
            assert!(matches!(fld.children[0], InlineNode::BookmarkStart { .. }));
            assert!(matches!(fld.children[2], InlineNode::BookmarkEnd { .. }));
        }
        other => panic!("expected SimpleField, got {:?}", other),
    }

    // InlineSdt: verify alias/tag & mutate
    match &mut p.inlines[2] {
        InlineNode::Sdt(sdt) => {
            assert_eq!(sdt.alias(), Some("AuthorName"));
            assert_eq!(sdt.tag(), Some("author_tag"));
            assert_eq!(sdt.plain_text(), "Draft Author");
            sdt.set_alias(Some("FinalAuthor"));
            sdt.set_tag(Some("final_author"));
            sdt.set_plain_text("Alice Engineer");
            assert!(matches!(sdt.children[0], InlineNode::BookmarkStart { .. }));
            assert!(matches!(sdt.children[2], InlineNode::BookmarkEnd { .. }));
        }
        other => panic!("expected InlineSdt, got {:?}", other),
    }

    // SmartTag: verify uri/element/smartTagPr & mutate
    match &mut p.inlines[3] {
        InlineNode::SmartTag(st) => {
            assert_eq!(st.uri.as_deref(), Some("urn:schemas-example:person"));
            assert_eq!(st.element, "PersonName");
            assert!(st.smart_tag_pr.is_some());
            assert_eq!(st.plain_text(), "Jane Doe");
            st.set_element("ReviewerName");
            st.set_plain_text("Bob Reviewer");
            assert!(matches!(st.children[0], InlineNode::BookmarkStart { .. }));
            assert!(matches!(st.children[2], InlineNode::BookmarkEnd { .. }));
        }
        other => panic!("expected SmartTag, got {:?}", other),
    }
    p.recompute_summary_mask();

    // 2. Inspect and mutate Block::Sdt at block 1
    match &mut doc.body.blocks[1] {
        Block::Sdt(bsdt) => {
            assert_eq!(bsdt.alias(), Some("SummaryBlock"));
            assert_eq!(bsdt.tag(), Some("summary_block"));
            assert_eq!(bsdt.plain_text(), "Initial summary block");
            bsdt.set_alias(Some("ExecutiveSummary"));
            bsdt.set_tag(Some("exec_summary"));
            if let Some(Block::Paragraph(inner_p)) = bsdt.blocks.first_mut() {
                inner_p.inlines = vec![InlineNode::Run(Run {
                    attrs: Vec::new(),
                    props: RunProps::default(),
                    items: vec![RunItem::Text("Updated summary block".to_string())],
                })];
                inner_p.recompute_summary_mask();
            }
            bsdt.recompute_summary_mask();
        }
        other => panic!("expected Block::Sdt, got {:?}", other),
    }

    // 3. Serialize, re-parse, and verify exact roundtrip + order preservation + idempotence
    let out1 = serialize_document_xml(&doc);
    let reparsed = parse_document_xml(&out1, &XmlLimits::default()).unwrap();
    let out2 = serialize_document_xml(&reparsed);
    assert_eq!(out1, out2, "serialization must be byte-idempotent");

    let Block::Paragraph(rp) = &reparsed.body.blocks[0] else {
        panic!("expected paragraph");
    };
    assert_eq!(rp.plain_text(), "New Link Text42Alice EngineerBob Reviewer");
    match &rp.inlines[0] {
        InlineNode::Hyperlink(hl) => {
            assert_eq!(hl.tooltip.as_deref(), Some("Updated tooltip"));
            assert!(matches!(hl.children[0], InlineNode::BookmarkStart { .. }));
            assert!(matches!(hl.children[1], InlineNode::Run(_)));
            assert!(matches!(hl.children[2], InlineNode::BookmarkEnd { .. }));
        }
        other => panic!("expected Hyperlink after roundtrip, got {:?}", other),
    }
    match &rp.inlines[1] {
        InlineNode::SimpleField(fld) => {
            assert_eq!(fld.instr, "NUMPAGES");
            assert_eq!(fld.plain_text(), "42");
        }
        other => panic!("expected SimpleField after roundtrip, got {:?}", other),
    }
    match &rp.inlines[2] {
        InlineNode::Sdt(sdt) => {
            assert_eq!(sdt.alias(), Some("FinalAuthor"));
            assert_eq!(sdt.tag(), Some("final_author"));
            assert_eq!(sdt.plain_text(), "Alice Engineer");
        }
        other => panic!("expected InlineSdt after roundtrip, got {:?}", other),
    }
    match &rp.inlines[3] {
        InlineNode::SmartTag(st) => {
            assert_eq!(st.element, "ReviewerName");
            assert!(st.smart_tag_pr.is_some());
            assert_eq!(st.plain_text(), "Bob Reviewer");
        }
        other => panic!("expected SmartTag after roundtrip, got {:?}", other),
    }
    match &reparsed.body.blocks[1] {
        Block::Sdt(bsdt) => {
            assert_eq!(bsdt.alias(), Some("ExecutiveSummary"));
            assert_eq!(bsdt.tag(), Some("exec_summary"));
            assert_eq!(bsdt.plain_text(), "Updated summary block");
        }
        other => panic!("expected Block::Sdt after roundtrip, got {:?}", other),
    }
}

#[test]
fn typed_constructors_roundtrip_and_validate_inside_docx_package() {
    let mut doc = Docx::builder().build().unwrap();
    let mut p = Paragraph::default();
    p.inlines
        .push(InlineNode::Hyperlink(HyperlinkInline::new_anchor(
            "TargetBm",
            "Jump to Target",
        )));
    p.inlines
        .push(InlineNode::SimpleField(SimpleFieldInline::new("PAGE", "1")));
    p.inlines.push(InlineNode::Sdt(InlineSdt::new(
        Some("TitleField"),
        Some("doc_title"),
        "Typed SDT Title",
    )));
    p.inlines.push(InlineNode::SmartTag(SmartTagInline::new(
        Some("urn:example:tag".to_string()),
        "Ticker",
        "DOCX",
    )));
    p.recompute_summary_mask();
    doc.document.body.blocks.push(Block::Paragraph(p));

    let mut inner_p = Paragraph::default();
    inner_p.inlines.push(InlineNode::Run(Run {
        attrs: Vec::new(),
        props: RunProps::default(),
        items: vec![RunItem::Text("Block SDT content".to_string())],
    }));
    inner_p.recompute_summary_mask();
    doc.document.body.blocks.push(Block::Sdt(BlockSdt::new(
        Some("Abstract"),
        Some("abstract"),
        vec![Block::Paragraph(inner_p)],
    )));

    let saved = doc.save_bytes().unwrap();
    let rep = Docx::validate_bytes(&saved);
    assert!(
        rep.is_word_editable_clean(),
        "typed AST package validation failed: {:?}",
        rep.findings
    );

    let reopened = Docx::open_bytes(&saved).unwrap();
    assert!(reopened.plain_text_body().contains("Jump to Target"));
    assert!(reopened.plain_text_body().contains("Typed SDT Title"));
    assert!(reopened.plain_text_body().contains("Block SDT content"));
}

#[test]
fn deeply_nested_sdt_exceeding_depth_cap_falls_back_safely_without_stack_overflow() {
    let mut xml = String::from(
        r#"<?xml version="1.0" encoding="UTF-8"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>"#,
    );
    for _ in 0..40 {
        xml.push_str("<w:sdt><w:sdtContent>");
    }
    xml.push_str("<w:p><w:r><w:t>Deep leaf</w:t></w:r></w:p>");
    for _ in 0..40 {
        xml.push_str("</w:sdtContent></w:sdt>");
    }
    xml.push_str("</w:body></w:document>");

    let doc = parse_document_xml(xml.as_bytes(), &XmlLimits::default()).unwrap();
    assert_eq!(doc.body.blocks.len(), 1);
    let out = serialize_document_xml(&doc);
    let out_str = String::from_utf8(out).unwrap();
    assert!(out_str.contains("Deep leaf"));
}
