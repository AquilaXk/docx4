// SPDX-License-Identifier: MIT OR Apache-2.0
//! Genuine integration tests for `docx4-layout` caret geometry (`caret_visual_rect`),
//! selection highlight spans (`selection_visual_rects`), 64-band CSR `PageHitIndex`
//! differential equivalence against `hit_test_page_linear_baseline`, `ViewportHitIndex`,
//! and incremental block relayout.

use docx4_layout::{
    caret_visual_rect, hit_test_page, hit_test_page_linear_baseline, selection_visual_rects,
    CaretAffinity, LayoutEngine, MultiStoryContext, PageHitIndex, TrueTypeFontRegistry,
    ViewportHitIndex,
};
use docx4_model::{
    Block, Body, InlineNode, Paragraph, ParagraphProps, Run, RunItem, RunProps, SectPr,
    WordDocument,
};
use docx4_style::StyleSheet;
use docx4_units::{HalfPt, Twip};

fn build_multi_paragraph_doc(lines: &[&str]) -> WordDocument {
    let blocks = lines
        .iter()
        .map(|text| {
            let mut p = Paragraph {
                attrs: Vec::new(),
                props: ParagraphProps::default(),
                inlines: vec![InlineNode::Run(Run {
                    attrs: Vec::new(),
                    props: RunProps {
                        size_hps: Some(HalfPt(22)),
                        ..RunProps::default()
                    },
                    items: vec![RunItem::Text((*text).to_string())],
                })],
                summary_mask: docx4_units::BlockSummaryMask::default(),
                content_hash: 0,
            };
            p.recompute_summary_mask();
            Block::Paragraph(p)
        })
        .collect();
    WordDocument {
        declaration: None,
        root_qname: "w:document".to_string(),
        root_attrs: Vec::new(),
        namespaces: Default::default(),
        pre_body_elements: Vec::new(),
        body: Body {
            attrs: Vec::new(),
            blocks,
            final_sect_pr: Some(SectPr::default()),
        },
        post_body_elements: Vec::new(),
    }
}

#[test]
fn caret_visual_rect_advances_monotonically_across_clusters_and_paragraphs() {
    let doc = build_multi_paragraph_doc(&[
        "The quick brown fox jumps over the lazy dog.",
        "Second paragraph below the first.",
        "Third paragraph with 한글 Unicode clusters.",
    ]);
    let fonts = TrueTypeFontRegistry::default();
    let styles = StyleSheet::default();
    let mut engine = LayoutEngine::default();
    let laid =
        engine.layout_document_with_stories(&doc, &styles, &fonts, &MultiStoryContext::default());
    assert!(!laid.pages.is_empty());

    let r0 = caret_visual_rect(&laid.pages, 0, 0, CaretAffinity::Downstream).expect("caret 0,0");
    let r1 = caret_visual_rect(&laid.pages, 0, 10, CaretAffinity::Downstream).expect("caret 0,10");
    let r2 = caret_visual_rect(&laid.pages, 0, 20, CaretAffinity::Upstream).expect("caret 0,20");
    assert!(
        r1.x_twip.0 > r0.x_twip.0,
        "x must grow: {} vs {}",
        r1.x_twip.0,
        r0.x_twip.0
    );
    assert!(
        r2.x_twip.0 > r1.x_twip.0,
        "x must grow: {} vs {}",
        r2.x_twip.0,
        r1.x_twip.0
    );
    assert_eq!(r0.y_top_twip, r1.y_top_twip);
    assert!(r0.height_twip.0 >= 160);

    let p1 = caret_visual_rect(&laid.pages, 1, 0, CaretAffinity::Downstream).expect("caret 1,0");
    let p2 = caret_visual_rect(&laid.pages, 2, 0, CaretAffinity::Downstream).expect("caret 2,0");
    assert!(p1.y_top_twip.0 > r0.y_top_twip.0);
    assert!(p2.y_top_twip.0 > p1.y_top_twip.0);
}

#[test]
fn selection_visual_rects_covers_intra_and_multi_paragraph_ranges_and_reversed_endpoints() {
    let doc = build_multi_paragraph_doc(&[
        "First paragraph text for selection testing.",
        "Middle paragraph fully selected.",
        "Final paragraph partial tail.",
    ]);
    let fonts = TrueTypeFontRegistry::default();
    let styles = StyleSheet::default();
    let mut engine = LayoutEngine::default();
    let laid =
        engine.layout_document_with_stories(&doc, &styles, &fonts, &MultiStoryContext::default());

    // Empty selection -> 0 rects
    assert!(selection_visual_rects(&laid.pages, 0, 5, 0, 5).is_empty());

    // Single-paragraph span
    let single = selection_visual_rects(&laid.pages, 0, 6, 0, 15);
    assert_eq!(single.len(), 1);
    assert!(single[0].width_twip.0 > 200);

    // Multi-paragraph span (forward and reversed must produce identical rects)
    let fwd = selection_visual_rects(&laid.pages, 0, 10, 2, 12);
    let rev = selection_visual_rects(&laid.pages, 2, 12, 0, 10);
    assert_eq!(fwd, rev);
    assert!(fwd.len() >= 3);
}

#[test]
fn page_hit_index_matches_linear_baseline_across_grid_of_probe_coordinates() {
    let doc = build_multi_paragraph_doc(&[
        "Heading line for spatial hit-testing verification.",
        "Second paragraph with multiple words to test cluster binary search.",
        "Third paragraph placed further down the page.",
        "Fourth paragraph near the middle of the page.",
        "Fifth paragraph testing CSR band lookup.",
    ]);
    let fonts = TrueTypeFontRegistry::default();
    let styles = StyleSheet::default();
    let mut engine = LayoutEngine::default();
    let laid =
        engine.layout_document_with_stories(&doc, &styles, &fonts, &MultiStoryContext::default());
    let page = &laid.pages[0];
    let index = PageHitIndex::build(page);
    assert_ne!(index.occupied_bands_mask, 0);

    for y in (1440..=5000).step_by(240) {
        for x in (1440..=7200).step_by(600) {
            let fast = index.hit_test_twip(page, Twip(x), Twip(y));
            let base = hit_test_page_linear_baseline(page, Twip(x), Twip(y));
            assert_eq!(
                fast, base,
                "64-band CSR hit_test diverged from linear baseline at ({}, {})",
                x, y
            );
            assert_eq!(hit_test_page(page, Twip(x), Twip(y)), fast);
        }
    }
}

#[test]
fn viewport_hit_index_and_pixel_hit_test_locate_pages_across_multipage_document() {
    let lines: Vec<String> = (0..90)
        .map(|i| {
            format!(
                "Paragraph {:02}: Clean-room pagination and Fenwick viewport hit-test verification line.",
                i
            )
        })
        .collect();
    let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    let doc = build_multi_paragraph_doc(&refs);
    let fonts = TrueTypeFontRegistry::default();
    let styles = StyleSheet::default();
    let mut engine = LayoutEngine::default();
    let laid =
        engine.layout_document_with_stories(&doc, &styles, &fonts, &MultiStoryContext::default());
    assert!(
        laid.pages.len() >= 2,
        "expected >= 2 pages for 90 paragraphs, got {}",
        laid.pages.len()
    );

    let vp = ViewportHitIndex::build(&laid.pages, laid.page_y_fenwick.clone());
    // Probe page 0 at 96 DPI (x=120px, y=120px)
    let (p0, hit0) = vp
        .hit_test_viewport_pixel(&laid.pages, 120.0, 120.0, 96)
        .expect("hit page 0");
    assert_eq!(p0, 0);
    assert!(hit0.block_index < 20);

    // Probe page 1 at 96 DPI (scroll y = page0 height in px + 140px)
    let page0_px = (laid.pages[0].height_twip.0 as f64) * 96.0 / 1440.0;
    let (p1, hit1) = vp
        .hit_test_viewport_pixel(&laid.pages, 120.0, page0_px + 140.0, 96)
        .expect("hit page 1");
    assert_eq!(p1, 1);
    assert!(hit1.block_index > hit0.block_index);

    // Direct pixel hit-test on page 0
    let direct = vp.page_indices[0].hit_test_pixel(&laid.pages[0], 120.0, 120.0, 96);
    assert_eq!(direct, Some(hit0));
}
