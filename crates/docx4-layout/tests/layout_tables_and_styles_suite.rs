// SPDX-License-Identifier: MIT OR Apache-2.0
//! Genuine integration tests for `docx4-layout` table wrapping, `vMerge`/`gridSpan`,
//! multi-column sections, explicit page breaks, headers/footers, footnotes, `SpatialHitIndex`,
//! and incremental `LayoutEngine` caching.

use docx4_layout::{DrawCmd, LayoutEngine, MultiStoryContext, TrueTypeFontRegistry};
use docx4_model::{
    parse_document_xml, Block, Body, ColumnLayoutSpec, HeaderFooterRef, HeaderFooterSlot,
    HeaderFooterStory, InlineNode, Justification, Paragraph, ParagraphProps, Run, RunItem,
    RunProps, SectPr, Table, TableCell, TableRow, VMergeState, WordDocument,
};
use docx4_style::StyleSheet;
use docx4_units::{HalfPt, Twip};
use docx4_xml::XmlLimits;

fn para_with_text(text: &str, props: ParagraphProps) -> Paragraph {
    let mut p = Paragraph {
        attrs: Vec::new(),
        props,
        inlines: vec![InlineNode::Run(Run {
            attrs: Vec::new(),
            props: RunProps {
                size_hps: Some(HalfPt(22)),
                ..RunProps::default()
            },
            items: vec![RunItem::Text(text.to_string())],
        })],
        summary_mask: docx4_units::BlockSummaryMask::default(),
        content_hash: 0,
    };
    p.recompute_summary_mask();
    p
}

fn wrap_blocks(blocks: Vec<Block>, sect: SectPr) -> WordDocument {
    WordDocument {
        declaration: None,
        root_qname: "w:document".to_string(),
        root_attrs: Vec::new(),
        namespaces: Default::default(),
        pre_body_elements: Vec::new(),
        body: Body {
            attrs: Vec::new(),
            blocks,
            final_sect_pr: Some(sect),
        },
        post_body_elements: Vec::new(),
    }
}

#[test]
fn table_layout_handles_gridspan_vmerge_and_long_cell_wrapping() {
    let tbl = Table {
        tbl_grid: vec![Twip(2800), Twip(2800), Twip(2800)],
        rows: vec![
            TableRow {
                is_header: true,
                cells: vec![
                    TableCell {
                        grid_span: 2,
                        blocks: vec![Block::Paragraph(para_with_text(
                            "Merged Header Spanning Two Columns",
                            ParagraphProps {
                                justification: Some(Justification::Center),
                                ..ParagraphProps::default()
                            },
                        ))],
                        ..TableCell::default()
                    },
                    TableCell {
                        v_merge: Some(VMergeState::Restart),
                        blocks: vec![Block::Paragraph(para_with_text(
                            "Tall Right Cell",
                            ParagraphProps::default(),
                        ))],
                        ..TableCell::default()
                    },
                ],
                ..TableRow::default()
            },
            TableRow {
                cells: vec![
                    TableCell {
                        blocks: vec![Block::Paragraph(para_with_text(
                            "Long wrapped content inside cell one that forces multiple wrapped visual lines inside the 2800-twip column.",
                            ParagraphProps::default(),
                        ))],
                        ..TableCell::default()
                    },
                    TableCell {
                        blocks: vec![Block::Paragraph(para_with_text(
                            "Cell 2",
                            ParagraphProps::default(),
                        ))],
                        ..TableCell::default()
                    },
                    TableCell {
                        v_merge: Some(VMergeState::Continue),
                        blocks: vec![Block::Paragraph(para_with_text("", ParagraphProps::default()))],
                        ..TableCell::default()
                    },
                ],
                ..TableRow::default()
            },
        ],
        ..Table::default()
    };

    let doc = wrap_blocks(vec![Block::Table(tbl)], SectPr::default());
    let fonts = TrueTypeFontRegistry::default();
    let mut engine = LayoutEngine::default();
    let pages = engine.layout_document(&doc, &StyleSheet::default(), &fonts);
    assert_eq!(pages.len(), 1);
    assert!(
        pages[0].placed_lines.len() >= 4,
        "expected wrapped table lines, got {}",
        pages[0].placed_lines.len()
    );
    assert!(!pages[0].commands.is_empty());
}

#[test]
fn explicit_page_break_before_splits_document_into_exact_pages() {
    let p1 = para_with_text("Page 1 content", ParagraphProps::default());
    let p2 = para_with_text(
        "Page 2 content",
        ParagraphProps {
            page_break_before: Some(true),
            ..ParagraphProps::default()
        },
    );
    let p3 = para_with_text(
        "Page 3 content",
        ParagraphProps {
            page_break_before: Some(true),
            ..ParagraphProps::default()
        },
    );
    let doc = wrap_blocks(
        vec![
            Block::Paragraph(p1),
            Block::Paragraph(p2),
            Block::Paragraph(p3),
        ],
        SectPr::default(),
    );
    let fonts = TrueTypeFontRegistry::default();
    let mut engine = LayoutEngine::default();
    let pages = engine.layout_document(&doc, &StyleSheet::default(), &fonts);
    assert_eq!(pages.len(), 3);
    for (idx, page) in pages.iter().enumerate() {
        assert_eq!(page.page_index, idx);
        assert!(!page.placed_lines.is_empty());
    }
}

#[test]
fn multi_column_section_places_lines_in_both_columns() {
    let mut blocks = Vec::new();
    for i in 0..55 {
        blocks.push(Block::Paragraph(para_with_text(
            &format!("Two-column newspaper paragraph line number {:02}.", i),
            ParagraphProps::default(),
        )));
    }
    let sect = SectPr {
        cols: ColumnLayoutSpec {
            num_cols: 2,
            space: Twip(720),
            equal_width: true,
            custom_cols: Vec::new(),
            draw_separator: true,
        },
        ..SectPr::default()
    };
    let doc = wrap_blocks(blocks, sect);
    let fonts = TrueTypeFontRegistry::default();
    let mut engine = LayoutEngine::default();
    let pages = engine.layout_document(&doc, &StyleSheet::default(), &fonts);
    assert!(!pages.is_empty());
    let p0 = &pages[0];
    let has_left_col = p0.placed_lines.iter().any(|l| l.origin_x.0 < 4000);
    let has_right_col = p0.placed_lines.iter().any(|l| l.origin_x.0 > 5500);
    assert!(
        has_left_col && has_right_col,
        "expected text in both columns on page 0"
    );
}

#[test]
fn multi_story_headers_footers_and_spatial_hit_index_work_together() {
    let sect = SectPr {
        header_footer_refs: vec![
            HeaderFooterRef {
                is_footer: false,
                slot: HeaderFooterSlot::Default,
                rel_id: "rIdHdr".to_string(),
            },
            HeaderFooterRef {
                is_footer: true,
                slot: HeaderFooterSlot::Default,
                rel_id: "rIdFtr".to_string(),
            },
        ],
        ..SectPr::default()
    };
    let body = wrap_blocks(
        vec![
            Block::Paragraph(para_with_text(
                "Main Body Line 1",
                ParagraphProps::default(),
            )),
            Block::Paragraph(para_with_text(
                "Main Body Line 2",
                ParagraphProps::default(),
            )),
        ],
        sect,
    );
    let mut stories = MultiStoryContext::default();
    stories.headers_by_rel.insert(
        "rIdHdr".to_string(),
        HeaderFooterStory {
            declaration: None,
            root_qname: "w:hdr".to_string(),
            root_attrs: Vec::new(),
            namespaces: Default::default(),
            blocks: vec![Block::Paragraph(para_with_text(
                "Running Header Banner",
                ParagraphProps::default(),
            ))],
            summary_mask: docx4_units::BlockSummaryMask::default(),
        },
    );
    stories.footers_by_rel.insert(
        "rIdFtr".to_string(),
        HeaderFooterStory {
            declaration: None,
            root_qname: "w:ftr".to_string(),
            root_attrs: Vec::new(),
            namespaces: Default::default(),
            blocks: vec![Block::Paragraph(para_with_text(
                "Confidential Footer",
                ParagraphProps::default(),
            ))],
            summary_mask: docx4_units::BlockSummaryMask::default(),
        },
    );

    let fonts = TrueTypeFontRegistry::default();
    let mut engine = LayoutEngine::default();
    let laid = engine.layout_document_with_stories(&body, &StyleSheet::default(), &fonts, &stories);
    assert_eq!(laid.pages.len(), 1);
    let page = &laid.pages[0];
    assert!(page.placed_lines.len() >= 2, "expected body lines");
    assert!(
        page.commands.len() >= 4,
        "expected header + body + footer draw commands"
    );

    let spatial = page.build_spatial_hit_index();
    let hit = spatial.band64.hit_test_twip(page, Twip(1600), Twip(1550));
    assert!(hit.is_some());
}

#[test]
fn incremental_relayout_reuses_unchanged_prefix_when_editing_tail() {
    let mut blocks = Vec::new();
    for i in 0..85 {
        blocks.push(Block::Paragraph(para_with_text(
            &format!(
                "Paragraph {:02} unchanged body text for incremental reuse.",
                i
            ),
            ParagraphProps::default(),
        )));
    }
    let mut doc = wrap_blocks(blocks, SectPr::default());
    let fonts = TrueTypeFontRegistry::default();
    let styles = StyleSheet::default();
    let stories = MultiStoryContext::default();
    let mut engine = LayoutEngine::default();
    let first = engine.layout_document_incremental(&doc, &styles, &fonts, &stories);
    assert!(first.pages.len() >= 2);

    // Mutate only the last paragraph on the tail page
    if let Some(Block::Paragraph(last)) = doc.body.blocks.last_mut() {
        *last = para_with_text("Edited tail paragraph text!", ParagraphProps::default());
    }
    let second = engine.layout_document_incremental(&doc, &styles, &fonts, &stories);
    assert!(second.pages.len() >= 2);
    assert!(
        second.reused_prefix_pages >= 1 || engine.cache_hits > 0,
        "expected incremental reuse: prefix={} hits={}",
        second.reused_prefix_pages,
        engine.cache_hits
    );
}

#[test]
fn section_two_inherits_headers_via_link_to_previous_with_title_pg() {
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"
            xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <w:body>
    <w:p><w:r><w:t>Section 1 body</w:t></w:r></w:p>
    <w:p><w:pPr><w:sectPr>
      <w:headerReference w:type="default" r:id="rIdDef"/>
      <w:headerReference w:type="first" r:id="rIdFirst"/>
      <w:pgSz w:w="12240" w:h="15840"/>
      <w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="720" w:footer="720"/>
    </w:sectPr></w:pPr></w:p>
    <w:p><w:r><w:t>Section 2 first page</w:t></w:r></w:p>
    <w:p><w:r><w:br w:type="page"/></w:r></w:p>
    <w:p><w:r><w:t>Section 2 second page</w:t></w:r></w:p>
    <w:sectPr>
      <w:pgSz w:w="12240" w:h="15840"/>
      <w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="720" w:footer="720"/>
      <w:titlePg/>
    </w:sectPr>
  </w:body>
</w:document>"#;
    let doc = parse_document_xml(xml.as_bytes(), &XmlLimits::default()).expect("parse doc");
    let mut stories = MultiStoryContext::default();
    stories.headers_by_rel.insert(
        "rIdDef".to_string(),
        HeaderFooterStory::new_header(vec![Block::Paragraph(para_with_text(
            "DEFAULT_HDR",
            ParagraphProps::default(),
        ))]),
    );
    stories.headers_by_rel.insert(
        "rIdFirst".to_string(),
        HeaderFooterStory::new_header(vec![Block::Paragraph(para_with_text(
            "FIRST_HDR",
            ParagraphProps::default(),
        ))]),
    );
    let fonts = TrueTypeFontRegistry::load_system_word_compatible_defaults();
    let mut engine = LayoutEngine::default();
    let laid = engine.layout_document_with_stories(&doc, &StyleSheet::default(), &fonts, &stories);
    assert_eq!(laid.pages.len(), 3);
    let page_texts = |idx: usize| -> String {
        laid.pages[idx]
            .commands
            .iter()
            .filter_map(|c| match c {
                DrawCmd::DrawGlyphCluster { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("")
    };
    assert!(page_texts(0).contains("DEFAULT_HDR"));
    assert!(
        page_texts(1).contains("FIRST_HDR"),
        "Section 2 page 1 with titlePg must inherit first header"
    );
    assert!(
        page_texts(2).contains("DEFAULT_HDR"),
        "Section 2 page 2 must inherit default header"
    );
}

#[test]
fn char_spacing_is_preserved_in_draw_glyph_clusters_without_coalescing_collapse() {
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p><w:r><w:rPr><w:spacing w:val="120"/></w:rPr><w:t>WIDE</w:t></w:r></w:p>
    <w:sectPr><w:pgSz w:w="12240" w:h="15840"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440"/></w:sectPr>
  </w:body>
</w:document>"#;
    let doc = parse_document_xml(xml.as_bytes(), &XmlLimits::default()).expect("parse doc");
    let fonts = TrueTypeFontRegistry::load_system_word_compatible_defaults();
    let mut engine = LayoutEngine::default();
    let pages = engine.layout_document(&doc, &StyleSheet::default(), &fonts);
    let glyph_xs: Vec<(String, i32)> = pages[0]
        .commands
        .iter()
        .filter_map(|c| match c {
            DrawCmd::DrawGlyphCluster { text, x, .. } => Some((text.clone(), x.0)),
            _ => None,
        })
        .collect();
    assert_eq!(
        glyph_xs.len(),
        4,
        "expanded w:spacing must emit separate positioned glyph clusters, got {:?}",
        glyph_xs
    );
    assert!(
        glyph_xs[3].1 - glyph_xs[0].1 > 500,
        "expanded character positions must span extra spacing: {:?}",
        glyph_xs
    );
}

#[test]
fn tbl_style_pr_first_row_and_dark_fill_auto_contrast_apply_in_table_layout() {
    let styles_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:style w:type="table" w:styleId="CustomTable">
    <w:name w:val="Custom Table"/>
    <w:tblStylePr w:type="firstRow">
      <w:rPr><w:b/><w:color w:val="ABCDEF"/></w:rPr>
    </w:tblStylePr>
  </w:style>
</w:styles>"#;
    let doc_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:tbl>
      <w:tblPr>
        <w:tblStyle w:val="CustomTable"/>
        <w:tblLook w:val="04A0" w:firstRow="1"/>
      </w:tblPr>
      <w:tblGrid><w:gridCol w:w="3000"/></w:tblGrid>
      <w:tr><w:tc><w:p><w:r><w:t>Hdr</w:t></w:r></w:p></w:tc></w:tr>
      <w:tr><w:tc><w:tcPr><w:shd w:val="clear" w:fill="1F4E79"/></w:tcPr><w:p><w:r><w:t>Dark</w:t></w:r></w:p></w:tc></w:tr>
      <w:tr><w:tc><w:tcPr><w:shd w:val="clear" w:fill="E97132"/></w:tcPr><w:p><w:r><w:t>Warm</w:t></w:r></w:p></w:tc></w:tr>
    </w:tbl>
    <w:sectPr><w:pgSz w:w="12240" w:h="15840"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440"/></w:sectPr>
  </w:body>
</w:document>"#;
    let styles =
        StyleSheet::parse_styles_xml(styles_xml.as_bytes(), &XmlLimits::default()).expect("styles");
    let doc = parse_document_xml(doc_xml.as_bytes(), &XmlLimits::default()).expect("doc");
    let fonts = TrueTypeFontRegistry::load_system_word_compatible_defaults();
    let mut engine = LayoutEngine::default();
    let pages = engine.layout_document(&doc, &styles, &fonts);
    let hdr_cmd = pages[0].commands.iter().find(|c| {
        matches!(c, DrawCmd::DrawGlyphCluster { text, bold, color_hex, .. }
            if text.contains("Hdr") && *bold && color_hex.eq_ignore_ascii_case("ABCDEF"))
    });
    assert!(
        hdr_cmd.is_some(),
        "firstRow w:tblStylePr bold and color must apply"
    );
    let dark_cmd = pages[0].commands.iter().find(|c| {
        matches!(c, DrawCmd::DrawGlyphCluster { text, color_hex, .. }
            if text.contains("Dark") && color_hex.eq_ignore_ascii_case("FFFFFF"))
    });
    assert!(
        dark_cmd.is_some(),
        "auto text color over dark shading must contrast to FFFFFF"
    );
    let warm_cmd = pages[0].commands.iter().find(|c| {
        matches!(c, DrawCmd::DrawGlyphCluster { text, color_hex, .. }
            if text.contains("Warm") && color_hex.eq_ignore_ascii_case("000000"))
    });
    assert!(
        warm_cmd.is_some(),
        "auto text color over bright shading must remain 000000"
    );
}

#[test]
fn floating_table_tblp_pr_and_partial_grid_col_widths_are_honored() {
    let doc_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:tbl>
      <w:tblPr>
        <w:tblStyle w:val="TableGrid"/>
        <w:tblpPr w:horzAnchor="margin" w:tblpY="1000"/>
      </w:tblPr>
      <w:tblGrid><w:gridCol/><w:gridCol w:w="1440"/></w:tblGrid>
      <w:tr>
        <w:tc><w:tcPr><w:tcW w:w="4428" w:type="dxa"/></w:tcPr><w:p/></w:tc>
        <w:tc><w:tcPr><w:tcW w:w="4428" w:type="dxa"/></w:tcPr><w:p/></w:tc>
      </w:tr>
    </w:tbl>
    <w:sectPr><w:pgSz w:w="12240" w:h="15840"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440"/></w:sectPr>
  </w:body>
</w:document>"#;
    let doc = parse_document_xml(doc_xml.as_bytes(), &XmlLimits::default()).expect("doc");
    let fonts = TrueTypeFontRegistry::load_system_word_compatible_defaults();
    let mut engine = LayoutEngine::default();
    let pages = engine.layout_document(&doc, &StyleSheet::default(), &fonts);
    let mut min_y = i32::MAX;
    let mut max_x = i32::MIN;
    let mut min_x = i32::MAX;
    for cmd in &pages[0].commands {
        if let DrawCmd::DrawLine { x0, y0, x1, y1, .. } = cmd {
            min_y = min_y.min(y0.0).min(y1.0);
            min_x = min_x.min(x0.0).min(x1.0);
            max_x = max_x.max(x0.0).max(x1.0);
        }
    }
    assert_eq!(
        min_y, 2440,
        "floating table with tblpY=1000 relative to margin_top=1440 must start at y=2440"
    );
    assert!(
        max_x - min_x <= 1600,
        "partial tblGrid with omitted col0 and explicit col1=1440 must stay compact, got width={}",
        max_x - min_x
    );
}
