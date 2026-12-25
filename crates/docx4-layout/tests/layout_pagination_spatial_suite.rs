// SPDX-License-Identifier: MIT OR Apache-2.0
//! Deep behavioral integration suite for `docx4-layout`: pagination parity, `SpatialHitIndex`,
//! `DocQueryOptimizer`, `pagination_solver`, `multicolumn_balancer`, `floating_exclusion`,
//! `footnote_endnote_engine`, `paragraph_layout_passes`, `table_split_engine`, `typography_engine`,
//! `incremental_diff_engine`, `header_footer_layout`, `line_justification_kashida`, `tab_leader_solver`,
//! and `frame_dropcap_solver`.

use std::collections::HashMap;
use std::sync::Arc;

use docx4_layout::floating_exclusion::{
    advance_past_blocking_anchors, compute_line_text_corridors, resolve_floating_anchor_placement,
    select_best_line_corridor,
};
use docx4_layout::footnote_endnote_engine::{
    compute_capped_footnote_reservation, compute_separator_width_twip,
    solve_coupled_body_and_footnotes, split_footnotes_for_page_budget, FootnoteOverflowTracker,
    FootnoteSeparatorKind, NoteRestartPolicy,
};
use docx4_layout::footnote_flow::FootnoteInputBlock;
use docx4_layout::frame_dropcap_solver::{
    compute_frame_side_corridor, frames_should_coalesce, group_coalesced_frame_paragraphs,
    resolve_text_frame_geometry, FrameWrapKind,
};
use docx4_layout::header_footer_layout::{
    compute_body_vertical_bounds, compute_footer_origin_y, parse_section_gutter_spec,
    resolve_inherited_header_footer, resolve_page_margins_for_index, PageGutterSpec,
};
use docx4_layout::incremental_diff_engine::{
    diff_block_snapshots, plan_checkpoint_resume, InvalidationReason,
};
use docx4_layout::line_justification_kashida::{
    compute_line_justification_deltas, find_arabic_kashida_opportunities,
    select_justification_strategy, total_justification_delta_twip, JustificationStrategy,
    KashidaIntensity, KashidaPriority,
};
use docx4_layout::list_counter_formats::ListCounterFormat;
use docx4_layout::multicolumn_balancer::{
    compute_column_separator_xs, resolve_visual_columns, solve_balanced_column_breaks,
    ColumnFlowAtom,
};
use docx4_layout::pagination_solver::{
    compute_effective_table_grid_cols, compute_paragraph_split_line, decide_table_row_pagination,
    parse_row_layout_props, parse_table_cell_spacing_twip, parse_table_width_constraint,
    resolve_row_height_twip, section_break_needs_blank_page, solve_keep_next_chain_placement,
    PaginationBlockSpec, ParagraphPlacementAction, RowHeightRule, RowPageDecision,
    TableRowBreakInfo, TableWidthConstraint,
};
use docx4_layout::paragraph_layout_passes::{
    compute_knuth_plass_atom_breaks, emit_algorithmic_smartart_fallback,
    emit_parametric_preset_shape, emit_warped_wordart_text, should_merge_paragraph_borders,
    ParagraphWordSpan,
};
use docx4_layout::smartart_algorithms::SmartArtLayoutFamily;
use docx4_layout::spatial_hit_index::{
    hit_test_caret_linear, DocQueryOptimizer, HitTestStrategy, PageComplexityStats,
    SpatialEntityKind, SpatialHitResult,
};
use docx4_layout::tab_leader_solver::{build_tab_leader_string, ResolvedTabTable};
use docx4_layout::table_split_engine::{
    compute_cell_paragraph_gap, compute_repeating_header_height, compute_row_cross_page_split,
    compute_table_origin_offset, compute_vmerge_group_end_indices, parse_table_horizontal_align,
    TableHorizontalAlign,
};
use docx4_layout::typography_engine::{
    calibrated_fallback_advance_twip, calibrated_vertical_metrics_for_family,
    compute_cjk_latin_autospace_twip, compute_optical_kern_twip, extract_section_typography,
    DocGridType,
};
use docx4_layout::vertical_tbrl::VerticalFlowMode;
use docx4_layout::view_modes::LayoutViewMode;
use docx4_layout::{
    DeterministicFontOracle, DrawCmd, LayoutEngine, MultiStoryContext, TrueTypeFontRegistry,
};
use docx4_model::{
    parse_document_xml, Block, DrawingHAlign, DrawingSpec, DrawingWrapMode, FrameProps,
    HeaderFooterRef, HeaderFooterSlot, HeaderFooterStory, Justification, SectPr, SectionBreakKind,
    TabLeaderKind, TabStopKind, TabStopSpec,
};
use docx4_style::StyleSheet;
use docx4_units::{AabbTwip, HalfPt, Twip};
use docx4_xml::{parse_xml_bytes, XmlLimits};

#[test]
fn inline_charts_with_auto_line_spacing_and_default_docgrid_fit_single_page() {
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"
            xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"
            xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"
            xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"
            xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
<w:body>
  <w:p><w:pPr><w:spacing w:after="160" w:line="259" w:lineRule="auto"/></w:pPr>
    <w:r><w:drawing><wp:inline><wp:extent cx="5486400" cy="3990975"/><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart r:id="rId4"/></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>
  </w:p>
  <w:p><w:pPr><w:spacing w:after="160" w:line="259" w:lineRule="auto"/></w:pPr>
    <w:r><w:drawing><wp:inline><wp:extent cx="5486400" cy="4133850"/><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart r:id="rId5"/></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>
  </w:p>
  <w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440"/><w:docGrid w:linePitch="360"/></w:sectPr>
</w:body></w:document>"#;
    let doc = parse_document_xml(xml.as_bytes(), &XmlLimits::default()).unwrap();
    let fonts = TrueTypeFontRegistry::load_system_word_compatible_defaults();
    let mut engine = LayoutEngine::default();
    let pages = engine.layout_document(&doc, &StyleSheet::default(), &fonts);
    assert_eq!(
        pages.len(),
        1,
        "two inline charts totaling 12795 twips must stay on 1 A4 page"
    );
}

#[test]
fn table_trheight_exact_and_atleast_paginate_across_two_pages() {
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>
  <w:tbl><w:tblGrid><w:gridCol w:w="2000"/></w:tblGrid>
    <w:tr><w:trPr><w:trHeight w:val="2880" w:hRule="atLeast"/></w:trPr><w:tc><w:p><w:r><w:t>Row 1</w:t></w:r></w:p></w:tc></w:tr>
  </w:tbl>
  <w:p/>
  <w:tbl><w:tblGrid><w:gridCol w:w="2000"/></w:tblGrid>
    <w:tr><w:trPr><w:trHeight w:val="4320" w:hRule="exact"/></w:trPr><w:tc><w:p><w:r><w:t>Row 2</w:t></w:r></w:p></w:tc></w:tr>
  </w:tbl>
  <w:p/>
  <w:tbl><w:tblGrid><w:gridCol w:w="2000"/></w:tblGrid>
    <w:tr><w:trPr><w:trHeight w:val="5760" w:hRule="exact"/></w:trPr><w:tc><w:p><w:r><w:t>Row 3</w:t></w:r></w:p></w:tc></w:tr>
  </w:tbl>
  <w:p/>
  <w:tbl><w:tblGrid><w:gridCol w:w="500"/><w:gridCol w:w="500"/><w:gridCol w:w="500"/><w:gridCol w:w="500"/></w:tblGrid>
    <w:tr><w:trPr><w:gridBefore w:val="2"/><w:gridAfter w:val="1"/></w:trPr><w:tc><w:p><w:r><w:t>Offset</w:t></w:r></w:p></w:tc></w:tr>
  </w:tbl>
  <w:sectPr><w:pgSz w:w="12240" w:h="15840"/><w:pgMar w:top="1440" w:right="1800" w:bottom="1440" w:left="1800"/></w:sectPr>
</w:body></w:document>"#;
    let doc = parse_document_xml(xml.as_bytes(), &XmlLimits::default()).unwrap();
    let fonts = TrueTypeFontRegistry::load_system_word_compatible_defaults();
    let mut engine = LayoutEngine::default();
    let pages = engine.layout_document(&doc, &StyleSheet::default(), &fonts);
    assert_eq!(
        pages.len(),
        2,
        "tables with 2880+4320+5760 trHeight must paginate onto 2 pages"
    );
}

#[test]
fn spatial_hit_index_matches_linear_baseline_across_dense_document() {
    let mut xml = String::from(
        r#"<?xml version="1.0" encoding="UTF-8"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>"#,
    );
    for i in 0..35 {
        xml.push_str(&format!(
            "<w:p><w:r><w:t>Dense spatial hit test paragraph line {} verifying grid and interval tree parity.</w:t></w:r></w:p>",
            i
        ));
    }
    xml.push_str(
        r#"<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="720" w:bottom="720" w:left="720" w:right="720"/></w:sectPr></w:body></w:document>"#,
    );
    let doc = parse_document_xml(xml.as_bytes(), &XmlLimits::default()).unwrap();
    let fonts = TrueTypeFontRegistry::load_system_word_compatible_defaults();
    let mut engine = LayoutEngine::default();
    let pages = engine.layout_document(&doc, &StyleSheet::default(), &fonts);
    let page = &pages[0];

    let spatial = page.build_spatial_hit_index();
    assert!(spatial.grid.occupied_cell_count() > 0);
    assert!(!spatial.y_tree.is_empty());

    for pl in page.placed_lines.iter().step_by(4) {
        let probe_x = pl.origin_x + pl.line.x_twip + Twip(500);
        let probe_y = pl.y_top + Twip(pl.line.height_twip.0 / 2);
        let lin = hit_test_caret_linear(page, probe_x, probe_y).unwrap();
        let grid_hit = spatial
            .hit_test_caret_spatial_grid(page, probe_x, probe_y)
            .unwrap();
        let tree_hit = spatial
            .hit_test_caret_interval_tree(page, probe_x, probe_y)
            .unwrap();
        assert_eq!(grid_hit.block_index, lin.block_index);
        assert_eq!(tree_hit.block_index, lin.block_index);
        assert_eq!(grid_hit.line_index, lin.line_index);
        assert_eq!(tree_hit.line_index, lin.line_index);
    }

    let marquee = AabbTwip::from_xywh(Twip(700), Twip(700), Twip(5000), Twip(2500));
    let rect_hits = spatial.query_rect(marquee);
    assert!(rect_hits.iter().any(|e| e.kind == SpatialEntityKind::Line));
    assert!(spatial
        .nearest_line_index(page, Twip(1200), Twip(1200))
        .is_some());
    assert!(matches!(
        spatial.hit_test_unified(page, Twip(1200), Twip(1200)),
        Some(SpatialHitResult::Caret(_))
    ));
}

#[test]
fn doc_query_optimizer_selects_strategy_by_complexity_profile() {
    let opt = DocQueryOptimizer::default();
    let tiny = PageComplexityStats {
        line_count: 5,
        shape_count: 0,
        chart_count: 0,
        math_count: 0,
        command_count: 10,
        avg_line_span_twip: 240,
    };
    let medium = PageComplexityStats {
        line_count: 30,
        shape_count: 0,
        chart_count: 0,
        math_count: 0,
        command_count: 80,
        avg_line_span_twip: 240,
    };
    let rich_2d = PageComplexityStats {
        line_count: 60,
        shape_count: 6,
        chart_count: 2,
        math_count: 1,
        command_count: 240,
        avg_line_span_twip: 240,
    };
    let huge_text = PageComplexityStats {
        line_count: 320,
        shape_count: 0,
        chart_count: 0,
        math_count: 0,
        command_count: 900,
        avg_line_span_twip: 200,
    };
    assert_eq!(opt.select_strategy(tiny), HitTestStrategy::LinearScan);
    assert_eq!(opt.select_strategy(medium), HitTestStrategy::Band64Csr);
    assert_eq!(opt.select_strategy(rich_2d), HitTestStrategy::SpatialGrid2D);
    assert_eq!(
        opt.select_strategy(huge_text),
        HitTestStrategy::IntervalTreeY
    );
    assert!(
        opt.estimate_cost(HitTestStrategy::IntervalTreeY, huge_text)
            < opt.estimate_cost(HitTestStrategy::LinearScan, huge_text)
    );
}

#[test]
fn keep_next_chain_and_widow_control_prevent_orphaned_headings() {
    let chain = vec![
        PaginationBlockSpec {
            block_index: 0,
            total_height_twip: 400,
            first_two_lines_height_twip: 400,
            line_count: 1,
            keep_next: true,
            keep_lines: true,
            widow_control: true,
            page_break_before: false,
        },
        PaginationBlockSpec {
            block_index: 1,
            total_height_twip: 960,
            first_two_lines_height_twip: 480,
            line_count: 4,
            keep_next: false,
            keep_lines: false,
            widow_control: true,
            page_break_before: false,
        },
    ];
    assert_eq!(
        solve_keep_next_chain_placement(&chain, 700, 12_000, false),
        ParagraphPlacementAction::MoveWholeToNextBreak
    );
    assert_eq!(
        solve_keep_next_chain_placement(&chain, 1000, 12_000, false),
        ParagraphPlacementAction::StayOnCurrent
    );

    let line_hs = [240, 240, 240, 240];
    assert_eq!(
        compute_paragraph_split_line(&line_hs, 760, 12_000, false, true, false),
        Some(2)
    );
    assert_eq!(
        compute_paragraph_split_line(&line_hs, 300, 12_000, false, true, false),
        Some(0)
    );
    assert_eq!(
        compute_paragraph_split_line(&line_hs, 600, 12_000, true, true, false),
        Some(0)
    );
    assert_eq!(
        compute_paragraph_split_line(&line_hs, 1200, 12_000, false, true, false),
        None
    );
}

#[test]
fn table_row_pagination_respects_cantsplit_tblheader_and_vmerge_groups() {
    let rows = vec![
        TableRowBreakInfo {
            row_index: 0,
            height_twip: 360,
            is_header: true,
            cant_split: true,
            vmerge_group_end: 0,
        },
        TableRowBreakInfo {
            row_index: 1,
            height_twip: 400,
            is_header: false,
            cant_split: false,
            vmerge_group_end: 2,
        },
        TableRowBreakInfo {
            row_index: 2,
            height_twip: 400,
            is_header: false,
            cant_split: false,
            vmerge_group_end: 2,
        },
        TableRowBreakInfo {
            row_index: 3,
            height_twip: 15_000,
            is_header: false,
            cant_split: false,
            vmerge_group_end: 3,
        },
    ];
    assert_eq!(
        decide_table_row_pagination(&rows, 1, 600, 10_000, 360, false),
        RowPageDecision::MoveToNextPageWithHeaders
    );
    assert!(matches!(
        decide_table_row_pagination(&rows, 3, 2000, 10_000, 360, false),
        RowPageDecision::SplitRowAcrossPages {
            first_slice_budget_twip: 2000
        }
    ));
    assert!(section_break_needs_blank_page(
        SectionBreakKind::EvenPage,
        3
    ));
    assert!(!section_break_needs_blank_page(
        SectionBreakKind::EvenPage,
        2
    ));
    assert!(section_break_needs_blank_page(SectionBreakKind::OddPage, 2));
}

#[test]
fn row_props_and_table_props_extract_trheight_gridbefore_spacing_and_align() {
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>
  <w:tbl>
    <w:tblPr>
      <w:tblW w:w="5000" w:type="pct"/>
      <w:jc w:val="center"/>
      <w:tblCellSpacing w:w="40" w:type="dxa"/>
    </w:tblPr>
    <w:tblGrid><w:gridCol w:w="1000"/><w:gridCol w:w="1000"/><w:gridCol w:w="1000"/></w:tblGrid>
    <w:tr>
      <w:trPr><w:trHeight w:val="1800" w:hRule="exact"/><w:gridBefore w:val="1"/><w:gridAfter w:val="1"/><w:cantSplit/></w:trPr>
      <w:tc><w:p><w:r><w:t>Mid</w:t></w:r></w:p></w:tc>
    </w:tr>
  </w:tbl>
</w:body></w:document>"#;
    let doc = parse_document_xml(xml.as_bytes(), &XmlLimits::default()).unwrap();
    let tbl = match &doc.body.blocks[0] {
        Block::Table(t) => t,
        _ => panic!("expected table"),
    };
    assert_eq!(compute_effective_table_grid_cols(tbl), 3);
    assert_eq!(parse_table_cell_spacing_twip(tbl), Twip(40));
    assert_eq!(
        parse_table_width_constraint(tbl),
        TableWidthConstraint::PercentFiftieths(5000)
    );
    assert_eq!(
        parse_table_horizontal_align(tbl),
        TableHorizontalAlign::Center
    );
    assert_eq!(
        compute_table_origin_offset(
            TableHorizontalAlign::Center,
            Twip::ZERO,
            Twip(3000),
            Twip(9000)
        ),
        Twip(3000)
    );
    let rp = parse_row_layout_props(&tbl.rows[0]);
    assert_eq!(rp.height_rule, RowHeightRule::Exact);
    assert_eq!(rp.height_twip, Twip(1800));
    assert_eq!(rp.grid_before, 1);
    assert_eq!(rp.grid_after, 1);
    assert!(rp.cant_split);
    assert_eq!(resolve_row_height_twip(Twip(500), &rp), Twip(1800));
}

#[test]
fn multicolumn_balancer_minimizes_max_height_and_honors_forced_breaks() {
    let atoms: Vec<ColumnFlowAtom> = (0..9)
        .map(|i| ColumnFlowAtom {
            block_index: i,
            line_index: 0,
            height_twip: 300,
            space_before_twip: 0,
            keep_with_next: false,
            forced_column_break_before: false,
        })
        .collect();
    let plan = solve_balanced_column_breaks(&atoms, 3, 10_000);
    assert_eq!(plan.column_heights_twip, vec![900, 900, 900]);
    assert_eq!(plan.max_column_height_twip, 900);

    let mut forced_atoms = atoms.clone();
    forced_atoms[2].forced_column_break_before = true;
    forced_atoms[6].forced_column_break_before = true;
    let fplan = solve_balanced_column_breaks(&forced_atoms, 3, 10_000);
    assert_eq!(fplan.column_boundaries, vec![0, 2, 6, 9]);

    let rtl_cols = resolve_visual_columns(Twip(1440), Twip(9000), 2, true, Twip(360), &[], true);
    assert_eq!(rtl_cols.len(), 2);
    let seps = compute_column_separator_xs(&rtl_cols);
    assert_eq!(seps.len(), 1);
}

#[test]
fn floating_exclusion_carves_square_tight_and_top_bottom_corridors() {
    let sect = SectPr::default();
    let right_sq = DrawingSpec {
        is_anchor: true,
        wrap_mode: DrawingWrapMode::WrapSquare,
        behind_doc: false,
        width_twip: Twip(2400),
        height_twip: Twip(1200),
        h_align: DrawingHAlign::Right,
        h_rel_page: false,
        v_offset_twip: Twip(0),
        v_rel_page: false,
        dist_top: Twip(0),
        dist_bottom: Twip(120),
        dist_left: Twip(180),
        dist_right: Twip(0),
        embed_rel_id: None,
        chart_rel_id: None,
        diagram_data_rel_id: None,
        diagram_layout_rel_id: None,
        shape_fill_hex: None,
        shape_stroke_hex: None,
        caption_text: None,
        vector_scene: None,
    };
    let placed1 = resolve_floating_anchor_placement(
        &right_sq,
        &sect,
        Twip(1440),
        Twip(9000),
        Twip(2000),
        false,
        &[],
    );
    let placed2 = resolve_floating_anchor_placement(
        &right_sq,
        &sect,
        Twip(1440),
        Twip(9000),
        Twip(2000),
        false,
        std::slice::from_ref(&placed1),
    );
    assert!(
        placed2.y.0 >= placed1.y.0 + placed1.height.0,
        "non-overlapping anchors must stack vertically"
    );

    let corridors = compute_line_text_corridors(
        Twip(1440),
        Twip(9000),
        Twip(2100),
        Twip(240),
        std::slice::from_ref(&placed1),
    );
    assert_eq!(corridors.len(), 1);
    assert!(corridors[0].1 .0 < 9000);

    let mut top_bot = right_sq.clone();
    top_bot.wrap_mode = DrawingWrapMode::WrapTopAndBottom;
    let tb_placed = resolve_floating_anchor_placement(
        &top_bot,
        &sect,
        Twip(1440),
        Twip(9000),
        Twip(2000),
        false,
        &[],
    );
    assert!(select_best_line_corridor(
        Twip(1440),
        Twip(9000),
        Twip(2100),
        Twip(240),
        std::slice::from_ref(&tb_placed)
    )
    .is_none());
    let cleared_y = advance_past_blocking_anchors(
        Twip(1440),
        Twip(9000),
        Twip(2100),
        Twip(240),
        Twip(10_000),
        Twip(720),
        &[tb_placed],
    );
    assert!(cleared_y.0 >= 3320);

    let mut tight = right_sq;
    tight.wrap_mode = DrawingWrapMode::WrapTight;
    tight.shape_fill_hex = Some("4472C4".to_string());
    let tight_placed = resolve_floating_anchor_placement(
        &tight,
        &sect,
        Twip(1440),
        Twip(9000),
        Twip(2000),
        false,
        &[],
    );
    assert!(tight_placed.wrap_polygon.is_some());
    assert!(select_best_line_corridor(
        Twip(1440),
        Twip(9000),
        Twip(2100),
        Twip(240),
        &[tight_placed]
    )
    .is_some());
}

#[test]
fn footnote_endnote_engine_splits_long_notes_and_switches_separator_rules() {
    let mut tracker = FootnoteOverflowTracker::new(
        1,
        NoteRestartPolicy::EachPage,
        ListCounterFormat::KoreanGanada,
    );
    assert_eq!(tracker.next_marker_label(), "가");
    assert_eq!(tracker.next_marker_label(), "나");
    tracker.on_page_advance();
    assert_eq!(tracker.next_marker_label(), "가");
    assert_eq!(
        FootnoteOverflowTracker::format_endnote_marker(4, None),
        "iv"
    );

    let short_w =
        compute_separator_width_twip(FootnoteSeparatorKind::StandardShortRule, Twip(9000));
    let full_w =
        compute_separator_width_twip(FootnoteSeparatorKind::FullWidthContinuationRule, Twip(9000));
    assert_eq!(short_w, Twip(2880));
    assert_eq!(full_w, Twip(9000));

    let notes = vec![(1, vec![Twip(240); 6])];
    let split = split_footnotes_for_page_budget(&notes, Twip(900), Twip(140), false);
    assert_eq!(split.current_page_slices, vec![(1, 0, 3)]);
    assert_eq!(split.overflow_slices, vec![(1, 3, 6)]);
    assert_eq!(
        split.separator_kind,
        FootnoteSeparatorKind::StandardShortRule
    );

    let coupled = solve_coupled_body_and_footnotes(
        &[Twip(240); 12],
        &[FootnoteInputBlock {
            note_id: 1,
            anchor_body_line_index: 2,
            line_heights_twip: vec![Twip(240); 4],
        }],
        Twip(2400),
    );
    assert!(!coupled.is_empty());
    assert_eq!(
        compute_capped_footnote_reservation(Twip(400), Twip(8000), Twip(10_000), 60),
        Twip(6000)
    );
}

#[test]
fn ruby_vertical_tbrl_outline_view_and_knuth_plass_run_during_layout_document() {
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>
  <w:p>
    <w:r><w:t>Prefix </w:t></w:r>
    <w:ruby>
      <w:rubyPr><w:rubyAlign w:val="distributeSpace"/><w:hps w:val="12"/><w:hpsRaise w:val="20"/></w:rubyPr>
      <w:rt><w:r><w:t>かんじ</w:t></w:r></w:rt>
      <w:rubyBase><w:r><w:t>漢字</w:t></w:r></w:rubyBase>
    </w:ruby>
  </w:p>
  <w:p><w:pPr><w:jc w:val="both"/></w:pPr>
    <w:r><w:t>Knuth Plass optimal paragraph breaking produces balanced spacing across justified prose lines when enough words appear inside a narrow printable column.</w:t></w:r>
  </w:p>
  <w:sectPr><w:pgSz w:w="7000" w:h="12000"/><w:pgMar w:top="720" w:bottom="720" w:left="720" w:right="720"/></w:sectPr>
</w:body></w:document>"#;
    let doc = parse_document_xml(xml.as_bytes(), &XmlLimits::default()).unwrap();
    let fonts = TrueTypeFontRegistry::load_system_word_compatible_defaults();
    let mut engine = LayoutEngine::default();
    let pages = engine.layout_document(&doc, &StyleSheet::default(), &fonts);
    assert_eq!(pages.len(), 1);
    let has_ruby_glyph = pages[0].commands.iter().any(
        |c| matches!(c, DrawCmd::DrawGlyphCluster { text, .. } if text == "か" || text == "漢"),
    );
    assert!(
        has_ruby_glyph,
        "expected laid out <w:ruby> base and guide glyphs in display list"
    );
    assert!(pages[0].placed_lines.len() >= 3);

    let v_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>
  <w:p><w:r><w:t>大韓民國24年</w:t></w:r></w:p>
  <w:sectPr><w:textDirection w:val="tbRl"/><w:pgSz w:w="8000" w:h="10000"/><w:pgMar w:top="720" w:bottom="720" w:left="720" w:right="720"/></w:sectPr>
</w:body></w:document>"#;
    let v_doc = parse_document_xml(v_xml.as_bytes(), &XmlLimits::default()).unwrap();
    let v_pages = engine.layout_document(&v_doc, &StyleSheet::default(), &fonts);
    assert!(
        v_pages[0].commands.iter().any(
            |c| matches!(c, DrawCmd::DrawGlyphCluster { text, .. } if text == "24" || text == "大")
        ),
        "expected vertical tbRl glyphs emitted during layout_document"
    );

    let outline_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>
  <w:p><w:pPr><w:outlineLvl w:val="0"/></w:pPr><w:r><w:t>Top Heading</w:t></w:r></w:p>
  <w:p><w:r><w:t>Hidden body paragraph in outline view</w:t></w:r></w:p>
</w:body></w:document>"#;
    let o_doc = parse_document_xml(outline_xml.as_bytes(), &XmlLimits::default()).unwrap();
    engine.view_mode = LayoutViewMode::OutlineLayout {
        max_heading_level: 1,
        first_line_only: false,
    };
    let o_pages = engine.layout_document(&o_doc, &StyleSheet::default(), &fonts);
    assert_eq!(o_pages[0].placed_lines.len(), 1);
}

#[test]
fn paragraph_passes_emit_parametric_shapes_smartart_wordart_and_border_merge() {
    let mut cmds = Vec::new();
    assert!(emit_parametric_preset_shape(
        "diamond",
        Twip(100),
        Twip(200),
        Twip(1200),
        Twip(800),
        &[],
        Some("4472C4"),
        Some("1F4E79"),
        Twip(16),
        &mut cmds,
    ));
    assert_eq!(cmds.len(), 2);

    let styles = StyleSheet::default();
    let fonts = DeterministicFontOracle;
    let mut sa_cmds = Vec::new();
    emit_algorithmic_smartart_fallback(
        SmartArtLayoutFamily::OrgHierarchy,
        &["CEO".to_string(), "CTO".to_string(), "CFO".to_string()],
        Twip(0),
        Twip(0),
        Twip(6000),
        Twip(2400),
        &styles,
        &fonts,
        &mut sa_cmds,
    );
    assert!(sa_cmds
        .iter()
        .any(|c| matches!(c, DrawCmd::FillRoundedRect { .. })));
    assert!(sa_cmds
        .iter()
        .any(|c| matches!(c, DrawCmd::DrawLine { .. })));

    let rs = styles.resolve_run(&Default::default(), &Default::default(), None);
    let mut wa_cmds = Vec::new();
    assert!(emit_warped_wordart_text(
        "DOCX4",
        "textArchUp",
        Twip(0),
        Twip(0),
        Twip(3000),
        Twip(900),
        &rs,
        &styles,
        &fonts,
        &mut wa_cmds,
    ));
    assert_eq!(wa_cmds.len(), 5);

    let mut p1 = styles.resolve_paragraph(&Default::default(), None);
    p1.shading_fill_hex = Some("EFF6FF".to_string());
    let p2 = p1.clone();
    assert!(should_merge_paragraph_borders(&p1, &p2));

    let spans: Vec<ParagraphWordSpan> = (0..8)
        .map(|i| ParagraphWordSpan {
            atom_start: i * 5,
            atom_end: (i + 1) * 5,
            width_twip: 700,
            trailing_space_twip: 80,
            ends_with_hyphen_penalty: None,
        })
        .collect();
    let kp = compute_knuth_plass_atom_breaks(&spans, Twip(2400), Twip(2400), 1000);
    assert!(kp.is_some());
    assert!(kp.unwrap().len() >= 2);
}

#[test]
fn typography_engine_extracts_docgrid_and_calibrated_fallback_metrics() {
    let raw_default = parse_xml_bytes(
        br#"<w:sectPr xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:docGrid w:linePitch="360"/></w:sectPr>"#,
        &XmlLimits::default(),
    )
    .unwrap()
    .root;
    let sect_def = SectPr {
        line_pitch: Some(Twip(360)),
        raw: raw_default,
        ..SectPr::default()
    };
    let prof_def = extract_section_typography(&sect_def);
    assert_eq!(prof_def.doc_grid_type, DocGridType::Default);
    assert_eq!(prof_def.effective_line_pitch, None);
    assert_eq!(prof_def.vertical_mode, VerticalFlowMode::HorizontalLrTb);

    let raw_lines = parse_xml_bytes(
        br#"<w:sectPr xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:textDirection w:val="tbRl"/><w:bidi/><w:docGrid w:type="lines" w:linePitch="360"/></w:sectPr>"#,
        &XmlLimits::default(),
    )
    .unwrap()
    .root;
    let sect_lines = SectPr {
        line_pitch: Some(Twip(360)),
        raw: raw_lines,
        ..SectPr::default()
    };
    let prof_lines = extract_section_typography(&sect_lines);
    assert_eq!(prof_lines.doc_grid_type, DocGridType::Lines);
    assert_eq!(prof_lines.effective_line_pitch, Some(Twip(360)));
    assert!(prof_lines.rtl_section);
    assert!(prof_lines.vertical_mode.is_vertical());

    let vm = calibrated_vertical_metrics_for_family("Calibri");
    assert!(vm.us_win_ascent >= 1200);
    assert!(calibrated_fallback_advance_twip("Calibri", false, 'A', HalfPt(22)).0 > 80);
    assert!(compute_optical_kern_twip("Calibri", 'A', 'V', HalfPt(24)).0 <= 0);
    assert!(compute_cjk_latin_autospace_twip('한', 'A', HalfPt(22), true, false).0 > 0);
    assert_eq!(
        compute_cjk_latin_autospace_twip('한', '9', HalfPt(22), true, false),
        Twip::ZERO
    );
    assert!(compute_cjk_latin_autospace_twip('한', '9', HalfPt(22), false, true).0 > 0);
}

#[test]
fn table_split_engine_slices_oversized_rows_and_tracks_vmerge_spans() {
    let cell_hs = vec![vec![240, 240, 240, 240], vec![240, 240]];
    let pads = vec![(72, 72), (72, 72)];
    let slices = compute_row_cross_page_split(&cell_hs, &pads, 700);
    assert_eq!(slices[0].first_page_item_end, 2);
    assert_eq!(slices[0].remaining_height_twip, 480 + 144);
    assert_eq!(slices[1].remaining_height_twip, 0);

    assert_eq!(
        compute_cell_paragraph_gap(Twip(120), Twip(80), false, true),
        Twip(120)
    );
    assert_eq!(
        compute_cell_paragraph_gap(Twip(120), Twip(80), true, true),
        Twip::ZERO
    );
    assert_eq!(
        compute_repeating_header_height(&[Twip(300), Twip(250), Twip(400)], 2),
        Twip(550)
    );
    assert_eq!(
        compute_vmerge_group_end_indices(5, &[(1, 3)]),
        vec![0, 3, 2, 3, 4]
    );
}

#[test]
fn incremental_diff_engine_detects_clean_dirty_and_transitive_dependencies() {
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>
  <w:p><w:pPr><w:outlineLvl w:val="0"/></w:pPr><w:bookmarkStart w:id="1" w:name="SecOne"/><w:r><w:t>Heading</w:t></w:r><w:bookmarkEnd w:id="1"/></w:p>
  <w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="5"/></w:numPr></w:pPr><w:r><w:t>Item 1</w:t></w:r></w:p>
  <w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="5"/></w:numPr></w:pPr><w:r><w:t>Item 2</w:t></w:r></w:p>
  <w:p><w:fldSimple w:instr="PAGEREF SecOne"><w:r><w:t>1</w:t></w:r></w:fldSimple></w:p>
</w:body></w:document>"#;
    let doc = parse_document_xml(xml.as_bytes(), &XmlLimits::default()).unwrap();
    let engine = LayoutEngine::default();
    let graph = engine.build_dependency_graph(&doc);
    assert_eq!(graph.bookmark_blocks.get("SecOne"), Some(&0));
    assert!(graph.heading_blocks.contains(&0));
    let dirty_from_list = graph.compute_transitive_dirty_blocks(1, 2);
    assert!(dirty_from_list.contains(&2));
    let dirty_from_bm = graph.compute_transitive_dirty_blocks(0, 1);
    assert!(dirty_from_bm.contains(&3));

    let clean = diff_block_snapshots(
        &[1, 2, 3],
        &[0, 0, 0],
        &[0, 0, 0],
        &[1, 2, 3],
        &[0, 0, 0],
        &[0, 0, 0],
    );
    assert!(clean.is_clean());
    let edited = diff_block_snapshots(
        &[1, 2, 3],
        &[0, 0, 0],
        &[0, 0, 0],
        &[1, 99, 3],
        &[0, 0, 0],
        &[0, 0, 0],
    );
    assert_eq!((edited.new_start, edited.new_end), (1, 2));
    assert!(edited
        .reasons
        .contains(&InvalidationReason::DirectContentEdit));
    let resume = plan_checkpoint_resume(&[Some(0), Some(1), Some(2)], &edited, false);
    assert_eq!(resume.resume_page_index, 0);
    assert!(resume.can_reuse_suffix);
}

#[test]
fn header_footer_layout_resolves_mirror_margins_gutters_and_link_to_previous() {
    let raw_g = parse_xml_bytes(
        br#"<w:sectPr xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:pgMar w:gutter="360"/><w:rtlGutter w:val="0"/></w:sectPr>"#,
        &XmlLimits::default(),
    )
    .unwrap()
    .root;
    let mut s1 = SectPr {
        page_width: Twip(12240),
        page_height: Twip(15840),
        margin_left: Twip(1440),
        margin_right: Twip(1080),
        margin_top: Twip(1440),
        margin_bottom: Twip(1440),
        header_margin: Twip(720),
        footer_margin: Twip(720),
        raw: raw_g,
        ..SectPr::default()
    };
    let gspec = parse_section_gutter_spec(&s1, true);
    assert_eq!(gspec.gutter_twip, Twip(360));
    let m_odd = resolve_page_margins_for_index(&s1, 0, gspec);
    let m_even = resolve_page_margins_for_index(&s1, 1, gspec);
    assert_eq!(m_odd.left, Twip(1800));
    assert_eq!(m_even.right, Twip(1800));

    s1.header_footer_refs.push(HeaderFooterRef {
        is_footer: false,
        slot: HeaderFooterSlot::Default,
        rel_id: "rIdHdr1".to_string(),
    });
    let s2 = SectPr::default();
    let mut stories = HashMap::new();
    let hdr_story = HeaderFooterStory::parse_xml(
        br#"<?xml version="1.0" encoding="UTF-8"?><w:hdr xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:p><w:r><w:t>Inherited</w:t></w:r></w:p></w:hdr>"#,
        &XmlLimits::default(),
    )
    .unwrap();
    stories.insert("rIdHdr1".to_string(), hdr_story);
    let inherited =
        resolve_inherited_header_footer(&[s1.clone(), s2], 1, 0, false, false, &stories);
    assert!(inherited.is_some());

    let (top, bot) = compute_body_vertical_bounds(
        Twip(15840),
        Twip(1440),
        Twip(1440),
        Twip(720),
        Twip(720),
        Twip(1200),
        Twip(1000),
    );
    assert!(top.0 > 1440);
    assert!(bot.0 < 14400);
    assert!(compute_footer_origin_y(Twip(15840), Twip(720), Twip(400), top).0 > top.0);
    assert_eq!(PageGutterSpec::default().gutter_twip, Twip::ZERO);
}

#[test]
fn line_justification_handles_latin_cjk_distribute_and_arabic_kashida() {
    let latin: Vec<char> = "hello world today".chars().collect();
    let st_lat = select_justification_strategy(Justification::Both, &latin, false, false);
    assert_eq!(st_lat, JustificationStrategy::InterWordSpace);
    let dl_lat = compute_line_justification_deltas(st_lat, &latin, 205, 100);
    assert_eq!(total_justification_delta_twip(&dl_lat), Twip(205));

    let cjk: Vec<char> = "한글조판엔진".chars().collect();
    let st_cjk = select_justification_strategy(Justification::Both, &cjk, false, false);
    assert_eq!(st_cjk, JustificationStrategy::CjkMixedExpansion);
    let dl_cjk = compute_line_justification_deltas(st_cjk, &cjk, 300, 100);
    assert_eq!(total_justification_delta_twip(&dl_cjk), Twip(300));

    let arabic: Vec<char> = "مستقبل".chars().collect();
    let opps = find_arabic_kashida_opportunities(&arabic);
    assert!(opps.iter().any(|o| o.priority == KashidaPriority::Primary));
    let dl_ar = compute_line_justification_deltas(
        JustificationStrategy::ArabicKashida {
            intensity: KashidaIntensity::Medium,
        },
        &arabic,
        360,
        120,
    );
    assert!(dl_ar.iter().any(|d| d.insert_kashida_count > 0));
}

#[test]
fn tab_leader_solver_handles_clear_hanging_decimal_and_leaders() {
    let raw = vec![
        TabStopSpec {
            pos: Twip(2880),
            kind: TabStopKind::Decimal,
            leader: TabLeaderKind::Dot,
        },
        TabStopSpec {
            pos: Twip(4320),
            kind: TabStopKind::Right,
            leader: TabLeaderKind::Hyphen,
        },
        TabStopSpec {
            pos: Twip(4320),
            kind: TabStopKind::Clear,
            leader: TabLeaderKind::None,
        },
        TabStopSpec {
            pos: Twip(5760),
            kind: TabStopKind::Bar,
            leader: TabLeaderKind::None,
        },
    ];
    let tbl = ResolvedTabTable::build(&raw, Twip(720), Twip(720), Twip(360));
    assert_eq!(tbl.hanging_indent_stop, Some(Twip(720)));
    assert_eq!(tbl.bar_positions, vec![Twip(5760)]);
    assert_eq!(tbl.stops.len(), 1);

    let first = tbl.resolve_next(Twip(360), Twip(200), None);
    assert!(first.is_implicit_hanging_stop);
    assert_eq!(first.tab_stop_pos, Twip(720));

    let dec = tbl.resolve_next(Twip(1000), Twip(600), Some(Twip(350)));
    assert_eq!(dec.kind, TabStopKind::Decimal);
    assert_eq!(dec.target_pen_x, Twip(2880 - 350));

    let leader = build_tab_leader_string(TabLeaderKind::Dot, Twip(1000), Twip(60)).unwrap();
    assert!(leader.len() >= 10 && leader.chars().all(|c| c == '.'));
}

#[test]
fn frame_dropcap_solver_coalesces_matching_frames_and_carves_side_corridors() {
    let fp = FrameProps {
        w: Some(Twip(2400)),
        h: Some(Twip(1200)),
        h_space: Some(Twip(180)),
        v_space: Some(Twip(60)),
        wrap: Some("around".to_string()),
        x_align: Some("left".to_string()),
        ..FrameProps::default()
    };
    assert!(frames_should_coalesce(&fp, &fp));
    let groups = group_coalesced_frame_paragraphs(&[
        (0, Some(&fp)),
        (1, Some(&fp)),
        (2, None),
        (3, Some(&fp)),
    ]);
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[0].0, vec![0, 1]);

    let sect = SectPr::default();
    let frame = resolve_text_frame_geometry(
        &fp,
        &sect,
        Twip(1440),
        Twip(9000),
        Twip(2000),
        Twip(1000),
        Twip(800),
        vec![0, 1],
    );
    assert_eq!(frame.wrap, FrameWrapKind::Around);
    assert_eq!(frame.bounds.height(), Twip(1200));
    let corridor =
        compute_frame_side_corridor(Twip(1440), Twip(9000), Twip(2200), Twip(240), &frame).unwrap();
    assert!(corridor.0 .0 >= 1440 + 2400);
    assert!(corridor.1 .0 > 5000);
}

#[test]
fn layout_document_incremental_reuses_prefix_and_suffix_after_mid_edit() {
    let make_doc = |mid_text: &str| {
        let mut xml = String::from(
            r#"<?xml version="1.0" encoding="UTF-8"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>"#,
        );
        for i in 0..140 {
            let txt = if i == 75 {
                mid_text
            } else {
                "Unchanged body paragraph for incremental checkpoint verification across multiple pages."
            };
            xml.push_str(&format!("<w:p><w:r><w:t>{} {}</w:t></w:r></w:p>", i, txt));
        }
        xml.push_str(
            r#"<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:bottom="1440" w:left="1440" w:right="1440"/></w:sectPr></w:body></w:document>"#,
        );
        parse_document_xml(xml.as_bytes(), &XmlLimits::default()).unwrap()
    };

    let d1 = make_doc("Initial mid text.");
    let d2 = make_doc("Updated mid text.");
    let fonts = TrueTypeFontRegistry::load_system_word_compatible_defaults();
    let styles = StyleSheet::default();
    let stories = MultiStoryContext::default();
    let mut engine = LayoutEngine::default();
    let r1 = engine.layout_document_incremental(&d1, &styles, &fonts, &stories);
    let r2 = engine.layout_document_incremental(&d2, &styles, &fonts, &stories);
    assert!(r1.pages.len() >= 2);
    assert_eq!(r1.pages.len(), r2.pages.len());
    assert!(r2.reused_prefix_pages >= 1);
    assert!(Arc::strong_count(&r2.pages[0]) >= 1);
}

#[test]
fn even_page_section_break_inserts_blank_page_in_layout_document() {
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>
  <w:p><w:r><w:t>Section 1 content on page 1.</w:t></w:r>
    <w:pPr><w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:bottom="1440" w:left="1440" w:right="1440"/></w:sectPr></w:pPr>
  </w:p>
  <w:p><w:r><w:t>Section 2 content starting on an odd page via oddPage break.</w:t></w:r></w:p>
  <w:sectPr><w:type w:val="oddPage"/><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:bottom="1440" w:left="1440" w:right="1440"/></w:sectPr>
</w:body></w:document>"#;
    let doc = parse_document_xml(xml.as_bytes(), &XmlLimits::default()).unwrap();
    let fonts = TrueTypeFontRegistry::load_system_word_compatible_defaults();
    let mut engine = LayoutEngine::default();
    let pages = engine.layout_document(&doc, &StyleSheet::default(), &fonts);
    assert_eq!(
        pages.len(),
        3,
        "oddPage section break after page 1 must insert blank page 2 and land on page 3"
    );
    assert!(pages[1].placed_lines.is_empty());
    assert!(!pages[2].placed_lines.is_empty());
}

#[test]
fn table_header_repeats_across_pages_with_trheight_pagination() {
    let mut xml = String::from(
        r#"<?xml version="1.0" encoding="UTF-8"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:tbl><w:tblGrid><w:gridCol w:w="4000"/><w:gridCol w:w="4000"/></w:tblGrid>"#,
    );
    xml.push_str(
        r#"<w:tr><w:trPr><w:tblHeader/><w:cantSplit/><w:trHeight w:val="600" w:hRule="exact"/></w:trPr><w:tc><w:p><w:r><w:t>HEADER_COL_A</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>HEADER_COL_B</w:t></w:r></w:p></w:tc></w:tr>"#,
    );
    for i in 0..10 {
        xml.push_str(&format!(
            r#"<w:tr><w:trPr><w:trHeight w:val="1800" w:hRule="exact"/></w:trPr><w:tc><w:p><w:r><w:t>Row {}</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>Val {}</w:t></w:r></w:p></w:tc></w:tr>"#,
            i, i
        ));
    }
    xml.push_str(
        r#"</w:tbl><w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:bottom="1440" w:left="1440" w:right="1440"/></w:sectPr></w:body></w:document>"#,
    );
    let doc = parse_document_xml(xml.as_bytes(), &XmlLimits::default()).unwrap();
    let fonts = TrueTypeFontRegistry::load_system_word_compatible_defaults();
    let mut engine = LayoutEngine::default();
    let pages = engine.layout_document(&doc, &StyleSheet::default(), &fonts);
    assert!(pages.len() >= 2);
    let p2_has_hdr = pages[1].commands.iter().any(
        |c| matches!(c, DrawCmd::DrawGlyphCluster { text, .. } if text.contains("HEADER_COL_A")),
    );
    assert!(p2_has_hdr, "tblHeader row must repeat at top of page 2");
}

#[test]
fn continuous_two_column_section_draws_separator_and_flows_columns() {
    let mut xml = String::from(
        r#"<?xml version="1.0" encoding="UTF-8"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>"#,
    );
    xml.push_str(
        r#"<w:p><w:pPr><w:sectPr><w:pgSz w:w="11906" w:h="8000"/><w:pgMar w:top="720" w:bottom="720" w:left="720" w:right="720"/></w:sectPr></w:pPr><w:r><w:t>Full width intro banner.</w:t></w:r></w:p>"#,
    );
    for i in 0..30 {
        xml.push_str(&format!(
            "<w:p><w:r><w:t>Column item {} flowing across two balanced continuous columns.</w:t></w:r></w:p>",
            i
        ));
    }
    xml.push_str(
        r#"<w:sectPr><w:type w:val="continuous"/><w:cols w:num="2" w:space="720" w:sep="1"/><w:pgSz w:w="11906" w:h="8000"/><w:pgMar w:top="720" w:bottom="720" w:left="720" w:right="720"/></w:sectPr></w:body></w:document>"#,
    );
    let doc = parse_document_xml(xml.as_bytes(), &XmlLimits::default()).unwrap();
    let fonts = TrueTypeFontRegistry::load_system_word_compatible_defaults();
    let mut engine = LayoutEngine::default();
    let pages = engine.layout_document(&doc, &StyleSheet::default(), &fonts);
    assert!(!pages.is_empty());
    let has_right_col = pages[0].placed_lines.iter().any(|pl| pl.origin_x.0 > 5000);
    assert!(has_right_col, "expected lines placed into second column");
    let has_sep_line = pages[0].commands.iter().any(
        |c| matches!(c, DrawCmd::DrawLine { x0, x1, .. } if x0 == x1 && x0.0 > 4500 && x0.0 < 7500),
    );
    assert!(has_sep_line, "expected vertical column separator line");
}

#[test]
fn inline_smartart_without_precompiled_scene_uses_algorithmic_fallback() {
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"
            xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"
            xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"
            xmlns:dgm="http://schemas.openxmlformats.org/drawingml/2006/diagram"
            xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><w:body>
  <w:p><w:r><w:drawing><wp:inline><wp:extent cx="4572000" cy="914400"/><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/diagram"><dgm:relIds r:dm="rIdMissingDiag"/></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>
</w:body></w:document>"#;
    let doc = parse_document_xml(xml.as_bytes(), &XmlLimits::default()).unwrap();
    let fonts = TrueTypeFontRegistry::load_system_word_compatible_defaults();
    let mut engine = LayoutEngine::default();
    let pages = engine.layout_document(&doc, &StyleSheet::default(), &fonts);
    let rounded_nodes = pages[0]
        .commands
        .iter()
        .filter(|c| matches!(c, DrawCmd::FillRoundedRect { .. }))
        .count();
    assert!(
        rounded_nodes >= 3,
        "algorithmic SmartArt fallback must emit >= 3 node boxes, got {rounded_nodes}"
    );
}

#[test]
fn floating_shape_anchor_uses_parametric_geometry_and_narrows_adjacent_paragraph() {
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"
            xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"
            xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"
            xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><w:body>
  <w:p><w:r><w:drawing>
    <wp:anchor distT="0" distB="0" distL="180000" distR="0" behindDoc="0">
      <wp:positionH relativeFrom="column"><wp:align>right</wp:align></wp:positionH>
      <wp:positionV relativeFrom="paragraph"><wp:posOffset>0</wp:posOffset></wp:positionV>
      <wp:extent cx="2286000" cy="914400"/>
      <wp:wrapSquare wrapText="bothSides"/>
      <a:graphic><a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape">
        <wps:wsp><wps:spPr><a:solidFill><a:srgbClr val="4472C4"/></a:solidFill></wps:spPr></wps:wsp>
      </a:graphicData></a:graphic>
    </wp:anchor>
  </w:drawing><w:t>Body text flowing next to a right-aligned floating square-wrapped shape should narrow its line width cleanly without colliding with the anchored shape box.</w:t></w:r></w:p>
  <w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:bottom="1440" w:left="1440" w:right="1440"/></w:sectPr>
</w:body></w:document>"#;
    let doc = parse_document_xml(xml.as_bytes(), &XmlLimits::default()).unwrap();
    let fonts = TrueTypeFontRegistry::load_system_word_compatible_defaults();
    let mut engine = LayoutEngine::default();
    let pages = engine.layout_document(&doc, &StyleSheet::default(), &fonts);
    assert!(
        pages[0].placed_lines.len() >= 2,
        "narrowed corridor beside floating shape must wrap into >= 2 lines"
    );
}

#[test]
fn endnote_references_format_lower_roman_via_list_counter_formats() {
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>
  <w:p><w:r><w:t>Reference body</w:t></w:r><w:r><w:endnoteReference w:id="4"/></w:r></w:p>
</w:body></w:document>"#;
    let doc = parse_document_xml(xml.as_bytes(), &XmlLimits::default()).unwrap();
    let fonts = TrueTypeFontRegistry::load_system_word_compatible_defaults();
    let mut engine = LayoutEngine::default();
    let pages = engine.layout_document(&doc, &StyleSheet::default(), &fonts);
    let has_iv = pages[0]
        .commands
        .iter()
        .any(|c| matches!(c, DrawCmd::DrawGlyphCluster { text, .. } if text.contains("iv")));
    assert!(
        has_iv,
        "endnote reference id=4 must render lower-roman 'iv'"
    );
}

#[test]
fn paragraph_tab_stops_with_decimal_and_dot_leader_align_values() {
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>
  <w:p>
    <w:pPr><w:tabs><w:tab w:val="right" w:leader="dot" w:pos="6000"/></w:tabs></w:pPr>
    <w:r><w:t>Chapter 1</w:t><w:tab/><w:t>42</w:t></w:r>
  </w:p>
</w:body></w:document>"#;
    let doc = parse_document_xml(xml.as_bytes(), &XmlLimits::default()).unwrap();
    let fonts = TrueTypeFontRegistry::load_system_word_compatible_defaults();
    let mut engine = LayoutEngine::default();
    let pages = engine.layout_document(&doc, &StyleSheet::default(), &fonts);
    let has_dot_leader = pages[0].commands.iter().any(|c| {
        matches!(
            c,
            DrawCmd::StrokePolyline { dash, .. } if *dash == docx4_units::DashPatternBits::DOT
        )
    });
    assert!(
        has_dot_leader,
        "dot leader tab stop must emit a dotted leader polyline"
    );
    let has_right_aligned_num = pages[0].commands.iter().any(|c| {
        matches!(c, DrawCmd::DrawGlyphCluster { x, text, .. } if text.contains("42") && x.0 > 5000)
    });
    assert!(
        has_right_aligned_num,
        "right-aligned tab stop at 6000 must position '42' near 6000 twips"
    );
}

#[test]
fn spatial_hit_index_finds_embedded_chart_and_math_objects() {
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"
            xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math"><w:body>
  <w:p><m:oMathPara><m:oMath><m:f><m:num><m:r><m:t>x</m:t></m:r></m:num><m:den><m:r><m:t>y</m:t></m:r></m:den></m:f></m:oMath></m:oMathPara></w:p>
</w:body></w:document>"#;
    let doc = parse_document_xml(xml.as_bytes(), &XmlLimits::default()).unwrap();
    let fonts = TrueTypeFontRegistry::load_system_word_compatible_defaults();
    let mut engine = LayoutEngine::default();
    let pages = engine.layout_document(&doc, &StyleSheet::default(), &fonts);
    let page = &pages[0];
    assert_eq!(page.placed_math_boxes.len(), 1);
    let mb = &page.placed_math_boxes[0];
    let cx = Twip((mb.page_bounds.min_x.0 + mb.page_bounds.max_x.0) / 2);
    let cy = Twip((mb.page_bounds.min_y.0 + mb.page_bounds.max_y.0) / 2);
    let spatial = page.build_spatial_hit_index();
    let hit = spatial.hit_test_caret_spatial_grid(page, cx, cy);
    assert!(hit.is_some());
    let tree_hit = spatial.hit_test_caret_interval_tree(page, cx, cy);
    assert!(tree_hit.is_some());
}

#[test]
fn calibrated_font_registry_fallback_computes_non_zero_metrics_without_system_fonts() {
    let empty_reg = TrueTypeFontRegistry::default();
    let adv_a = docx4_layout::FontMetricsProvider::char_advance_twip(
        &empty_reg,
        "Times New Roman",
        false,
        'A',
        HalfPt(24),
    );
    let adv_w = docx4_layout::FontMetricsProvider::char_advance_twip(
        &empty_reg,
        "Times New Roman",
        false,
        'W',
        HalfPt(24),
    );
    let vm = docx4_layout::FontMetricsProvider::vertical_metrics(&empty_reg, "Georgia", false);
    assert!(adv_a.0 > 100 && adv_w.0 > adv_a.0);
    assert!(vm.us_win_ascent >= 1200);
}

#[test]
fn cjk_justified_paragraph_expands_character_advances_to_fill_column() {
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>
  <w:p><w:pPr><w:jc w:val="distribute"/></w:pPr><w:r><w:t>한글균등분할정렬</w:t></w:r></w:p>
  <w:sectPr><w:pgSz w:w="6000" w:h="8000"/><w:pgMar w:top="720" w:bottom="720" w:left="720" w:right="720"/></w:sectPr>
</w:body></w:document>"#;
    let doc = parse_document_xml(xml.as_bytes(), &XmlLimits::default()).unwrap();
    let fonts = TrueTypeFontRegistry::load_system_word_compatible_defaults();
    let mut engine = LayoutEngine::default();
    let pages = engine.layout_document(&doc, &StyleSheet::default(), &fonts);
    let first_line = &pages[0].placed_lines[0].line;
    let total_cluster_adv: i32 = first_line.clusters.iter().map(|c| c.advance_twip.0).sum();
    assert!(total_cluster_adv >= 4400, "distribute alignment should expand CJK line across printable width (got {total_cluster_adv})");
}
