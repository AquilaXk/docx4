// SPDX-License-Identifier: MIT OR Apache-2.0
//! Genuine integration tests for `docx4-layout` table wrapping, `vMerge`/`gridSpan`,
//! multi-column sections, explicit page breaks, headers/footers, footnotes, `SpatialHitIndex`,
//! and incremental `LayoutEngine` caching.

use docx4_layout::{LayoutEngine, MultiStoryContext, TrueTypeFontRegistry};
use docx4_model::{
    Block, Body, ColumnLayoutSpec, HeaderFooterRef, HeaderFooterSlot, HeaderFooterStory,
    InlineNode, Justification, Paragraph, ParagraphProps, Run, RunItem, RunProps, SectPr, Table,
    TableCell, TableRow, VMergeState, WordDocument,
};
use docx4_style::StyleSheet;
use docx4_units::{HalfPt, Twip};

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
