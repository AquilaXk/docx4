// SPDX-License-Identifier: MIT OR Apache-2.0

use docx4_layout::bidi_layout::{
    compute_visual_table_column_x_offsets, layout_bidi_visual_line, KashidaScale,
};
use docx4_layout::columns_balance::{balance_items_across_columns, compute_section_column_regions};
use docx4_layout::drop_cap::{solve_drop_cap_box, DropCapPlacement, DropCapSpec};
use docx4_layout::footnote_flow::{
    paginate_body_with_split_footnotes, FootnoteInputBlock, FootnoteSeparatorKind,
};
use docx4_layout::hyphen_wrap::{find_best_hyphen_split, HyphenationConfig};
use docx4_layout::kinsoku::{
    cjk_autospace_gap_twip, resolve_kinsoku_break_index, KinsokuLocale, KinsokuPolicy,
    KinsokuResolution,
};
use docx4_layout::knuth_plass_optimal::{
    resolve_shared_table_border_winner, solve_knuth_plass_breaks, CellBorderCandidate, KpItem,
};
use docx4_layout::linebreak_uax14::{
    can_fit_with_word2013_space_shrink, compute_uax14_break_opportunities,
};
use docx4_layout::list_counter_formats::{
    expand_multilevel_pattern, format_list_counter, ListCounterFormat,
};
use docx4_layout::page_decor::{
    compute_page_border_rect, generate_margin_line_numbers, layout_page_watermark,
    LineNumberRestartMode, LineNumberingSpec, PageBorderDisplayScope, PageBorderOffsetBase,
    PageBorderSpec, WatermarkOverlaySpec,
};
use docx4_layout::ruby::{layout_ruby_annotation, RubyAlignKind, RubyAnnotationSpec};
use docx4_layout::table_autofit::{
    paginate_table_rows, solve_table_autofit_widths, AutoFitCellMetric, CellWidthPreference,
};
use docx4_layout::textbox_chain::{flow_story_lines_across_linked_frames, LinkedTextboxFrame};
use docx4_layout::vertical_tbrl::{
    layout_vertical_text_columns, VerticalFlowMode, VerticalGlyphPosture,
};
use docx4_layout::view_modes::{
    filter_outline_paragraph_visibility, resolve_view_mode_geometry, LayoutViewMode,
};
use docx4_layout::wrap_polygon::{
    available_text_segments_around_obstacle, compute_alpha_convex_hull_21600,
    polygon_band_horizontal_span, resolve_non_overlapping_anchor_box, WrapSidePolicy,
};
use docx4_proof::hyphen_liang::Hyphenator;
use docx4_units::{AabbTwip, HalfPt, Twip};

#[test]
fn uax14_kinsoku_space_shrink_and_hyphenation_work_end_to_end() {
    let opps = compute_uax14_break_opportunities("Hello (world)! 한글 조판.", true);
    assert!(!opps.is_empty());
    assert!(!opps.iter().any(|o| o.char_index == 7));

    let fitted = can_fit_with_word2013_space_shrink(Twip(8600), Twip(120), 10, Twip(9200));
    assert!(fitted.is_some());

    let chars: Vec<char> = "문단 끝(열림)마침.".chars().collect();
    let pol = KinsokuPolicy {
        locale: KinsokuLocale::JapaneseStrict,
        ..KinsokuPolicy::default()
    };
    let res = resolve_kinsoku_break_index(&chars, 0, 5, &pol);
    assert_eq!(res, KinsokuResolution::PushBackTo(4));
    assert!(cjk_autospace_gap_twip('한', 'A', Twip(240), &pol).0 > 0);

    let hyph = Hyphenator::english_us();
    let hcfg = HyphenationConfig {
        auto_hyphenation: true,
        ..HyphenationConfig::default()
    };
    let split =
        find_best_hyphen_split("extraordinary", Twip(750), Twip(80), 0, &hcfg, &hyph, |s| {
            Twip((s.len() as i32) * 110)
        });
    assert!(split.is_some());
    assert!(split.unwrap().prefix_text.ends_with('-'));
}

#[test]
fn balanced_columns_vertical_tbrl_ruby_and_bidi_kashida_work() {
    let regs = compute_section_column_regions(
        Twip(1440),
        Twip(9000),
        3,
        true,
        Twip(360),
        &[],
        true,
        false,
    );
    assert_eq!(regs.len(), 3);
    assert!(regs[0].separator_x.is_some());

    let heights = vec![Twip(240); 10];
    let kwn = vec![false; 10];
    let bal = balance_items_across_columns(&heights, &kwn, 3, Twip(10_000));
    assert_eq!(bal.target_height, Twip(960));

    let vlay = layout_vertical_text_columns(
        "大韓民國24年ABC",
        VerticalFlowMode::EastAsianTbRl,
        Twip(0),
        Twip(0),
        Twip(3000),
        Twip(1200),
        Twip(240),
        Twip(360),
        true,
        |s| Twip((s.len() as i32) * 120),
    );
    assert!(vlay.columns_used >= 2);
    assert!(vlay
        .atoms
        .iter()
        .any(|a| matches!(a.posture, VerticalGlyphPosture::TateChuYoko(_))));
    assert!(vlay
        .atoms
        .iter()
        .any(|a| matches!(a.posture, VerticalGlyphPosture::Rotated90Clockwise(_))));

    let rbox = layout_ruby_annotation(
        &RubyAnnotationSpec {
            base_text: "漢字".to_string(),
            guide_text: "かんじ".to_string(),
            align: RubyAlignKind::DistributeSpace,
            guide_size_hps: HalfPt(10),
            base_size_hps: HalfPt(20),
            raise_hps: HalfPt(18),
        },
        |_, hps| Twip(hps.0 * 10),
    );
    assert_eq!(rbox.base_glyphs.len(), 2);
    assert_eq!(rbox.guide_glyphs.len(), 3);

    let clusters = vec![
        ("مرحبا".to_string(), Twip(600)),
        (" ".to_string(), Twip(100)),
        ("ABC".to_string(), Twip(400)),
    ];
    let vis = layout_bidi_visual_line(
        &clusters,
        Some(true),
        Twip(0),
        Some(Twip(1500)),
        KashidaScale::High,
    );
    assert_eq!(vis[0].text, "ABC");
    assert!(vis.iter().any(|c| c.kashida_elongation_twip.0 > 0));

    let rtl_cols =
        compute_visual_table_column_x_offsets(&[Twip(1000), Twip(2000)], Twip(500), true);
    assert_eq!(rtl_cols, vec![Twip(2500), Twip(500)]);
}

#[test]
fn drop_cap_wrap_polygon_table_autofit_footnotes_linked_txbx_and_decor_work() {
    let dc = solve_drop_cap_box(
        &DropCapSpec {
            placement: DropCapPlacement::DroppedInBody,
            span_lines: 3,
            h_space_twip: Twip(120),
            v_space_twip: Twip(40),
            initial_text: "W".to_string(),
            body_line_height_twip: Twip(280),
            cap_height_ratio_permille: 700,
        },
        Twip(1440),
        Twip(1440),
        |_, hps| Twip(hps.0 * 9),
    );
    assert!(dc.exclusion_aabb.is_some());
    assert_eq!(dc.affected_lines, 3);

    let mut rgba = vec![0u8; 32 * 32 * 4];
    for y in 8..24 {
        for x in 8..24 {
            let o = (y * 32 + x) * 4;
            rgba[o + 3] = 255;
        }
    }
    let hull = compute_alpha_convex_hull_21600(&rgba, 32, 32, 128);
    let page_poly = hull.to_page_twips(AabbTwip {
        min_x: Twip(2000),
        min_y: Twip(1000),
        max_x: Twip(4000),
        max_y: Twip(3000),
    });
    let span = polygon_band_horizontal_span(&page_poly, Twip(1600), Twip(1900), Twip(60), Twip(60))
        .unwrap();
    let segs = available_text_segments_around_obstacle(
        Twip(1000),
        Twip(6000),
        span.0,
        span.1,
        WrapSidePolicy::BothSides,
        Twip(300),
    );
    assert_eq!(segs.len(), 2);

    let shifted = resolve_non_overlapping_anchor_box(
        AabbTwip {
            min_x: Twip(1000),
            min_y: Twip(1000),
            max_x: Twip(2000),
            max_y: Twip(2000),
        },
        false,
        &[AabbTwip {
            min_x: Twip(1200),
            min_y: Twip(1200),
            max_x: Twip(2200),
            max_y: Twip(2400),
        }],
        Twip(12_000),
    );
    assert!(shifted.min_y.0 >= 2420);

    let widths = solve_table_autofit_widths(
        3,
        &[Twip(1000), Twip(1000), Twip(1000)],
        &[
            AutoFitCellMetric {
                col_start: 0,
                grid_span: 1,
                pref: CellWidthPreference::Auto,
                min_word_twip: Twip(800),
                max_line_twip: Twip(1600),
                h_padding_twip: Twip(200),
            },
            AutoFitCellMetric {
                col_start: 1,
                grid_span: 2,
                pref: CellWidthPreference::Auto,
                min_word_twip: Twip(2000),
                max_line_twip: Twip(6000),
                h_padding_twip: Twip(200),
            },
        ],
        Twip(6000),
        false,
    );
    assert_eq!(widths.iter().map(|w| w.0).sum::<i32>(), 6000);

    let t_slices = paginate_table_rows(
        &[Twip(400), Twip(800), Twip(800), Twip(800)],
        &[true, false, false, false],
        &[true; 4],
        Twip(1300),
        Twip(2000),
    );
    assert_eq!(t_slices.len(), 2);
    assert_eq!(t_slices[1].repeated_header_rows, vec![0]);

    let fn_pages = paginate_body_with_split_footnotes(
        &[Twip(300); 8],
        &[FootnoteInputBlock {
            note_id: 1,
            anchor_body_line_index: 2,
            line_heights_twip: vec![Twip(240); 14],
        }],
        Twip(2400),
        Twip(160),
        Twip(120),
    );
    assert!(fn_pages.len() >= 2);
    assert_eq!(
        fn_pages[0].separator,
        Some(FootnoteSeparatorKind::NormalSeparator)
    );
    assert_eq!(
        fn_pages[1].separator,
        Some(FootnoteSeparatorKind::ContinuationSeparator)
    );

    let flowed = flow_story_lines_across_linked_frames(
        7,
        &[
            LinkedTextboxFrame {
                chain_id: 7,
                seq: 1,
                page_index: 1,
                content_box: AabbTwip {
                    min_x: Twip(0),
                    min_y: Twip(0),
                    max_x: Twip(2000),
                    max_y: Twip(600),
                },
            },
            LinkedTextboxFrame {
                chain_id: 7,
                seq: 0,
                page_index: 0,
                content_box: AabbTwip {
                    min_x: Twip(0),
                    min_y: Twip(0),
                    max_x: Twip(2000),
                    max_y: Twip(600),
                },
            },
        ],
        &[Twip(250); 5],
    );
    assert_eq!(flowed[0].seq, 0);
    assert_eq!(flowed[0].line_range, (0, 2));
    assert_eq!(flowed[1].line_range, (2, 4));
    assert_eq!(flowed[1].overflowed_tail_lines, 1);

    let pbr = compute_page_border_rect(
        &PageBorderSpec {
            offset_from: PageBorderOffsetBase::PageEdge,
            display: PageBorderDisplayScope::FirstPageOnly,
            top_space_pt: 24,
            bottom_space_pt: 24,
            left_space_pt: 24,
            right_space_pt: 24,
            stroke_width_eighth_pt: 12,
            color_hex: "1F4E79".to_string(),
            double_line: true,
        },
        true,
        Twip(12240),
        Twip(15840),
        (Twip(1440), Twip(1440), Twip(1440), Twip(1440)),
    );
    assert!(pbr.is_some());

    let (nums, next_c) = generate_margin_line_numbers(
        &LineNumberingSpec {
            start: 1,
            count_by: 5,
            distance_twip: Twip(360),
            restart: LineNumberRestartMode::Continuous,
        },
        1,
        Twip(1440),
        &[
            (Twip(1800), false),
            (Twip(2100), false),
            (Twip(2400), false),
            (Twip(2700), false),
            (Twip(3000), false),
        ],
    );
    assert_eq!(nums.len(), 1);
    assert_eq!(nums[0].line_number, 5);
    assert_eq!(next_c, 6);

    let wm = layout_page_watermark(
        &WatermarkOverlaySpec {
            text: "CONFIDENTIAL".to_string(),
            diagonal_45_deg: true,
            color_hex: "C0C0C0".to_string(),
            semitransparent: true,
            font_size_hps: HalfPt(0),
        },
        Twip(12240),
        Twip(15840),
    );
    assert_eq!(wm.alpha_pct, 35);
    assert!(wm.font_size_hps.0 >= 48);

    let vg = resolve_view_mode_geometry(
        LayoutViewMode::WebLayout {
            viewport_width_twip: Twip(18000),
        },
        Twip(12240),
        Twip(1440),
        Twip(1440),
    );
    assert!(vg.continuous_single_canvas);
    let (vis_body, _, _) = filter_outline_paragraph_visibility(
        None,
        LayoutViewMode::OutlineLayout {
            max_heading_level: 2,
            first_line_only: true,
        },
    );
    assert!(!vis_body);

    assert_eq!(
        format_list_counter(ListCounterFormat::UpperRoman, 14),
        "XIV"
    );
    assert_eq!(
        format_list_counter(ListCounterFormat::KoreanGanada, 3),
        "다"
    );
    assert_eq!(
        format_list_counter(ListCounterFormat::KoreanCounting, 25),
        "이십오"
    );
    assert_eq!(
        format_list_counter(ListCounterFormat::OrdinalText, 21),
        "twenty-first"
    );
    let exp = expand_multilevel_pattern(
        "%1.%2.",
        &[2, 3, 1, 1, 1, 1, 1, 1, 1],
        &[
            ListCounterFormat::UpperRoman,
            ListCounterFormat::LowerLetter,
            ListCounterFormat::Decimal,
            ListCounterFormat::Decimal,
            ListCounterFormat::Decimal,
            ListCounterFormat::Decimal,
            ListCounterFormat::Decimal,
            ListCounterFormat::Decimal,
            ListCounterFormat::Decimal,
        ],
        1,
        true,
    );
    assert_eq!(exp, "2.c.");

    let kp = solve_knuth_plass_breaks(
        &[
            KpItem::Box {
                width: Twip(1200),
                token_index: 0,
            },
            KpItem::Glue {
                width: Twip(120),
                stretch: Twip(80),
                shrink: Twip(40),
            },
            KpItem::Box {
                width: Twip(1400),
                token_index: 1,
            },
            KpItem::Glue {
                width: Twip(120),
                stretch: Twip(80),
                shrink: Twip(40),
            },
            KpItem::Box {
                width: Twip(1300),
                token_index: 2,
            },
        ],
        &[Twip(2800)],
        100,
    );
    assert!(kp.break_item_indices.len() >= 2);

    let b1 = CellBorderCandidate {
        is_nil: false,
        is_none: false,
        width_eighth_pt: 4,
        style_priority: 1,
        origin_priority: 2,
        color_hex: "000000".to_string(),
    };
    let b2 = CellBorderCandidate {
        is_nil: false,
        is_none: false,
        width_eighth_pt: 12,
        style_priority: 1,
        origin_priority: 1,
        color_hex: "FF0000".to_string(),
    };
    assert_eq!(
        resolve_shared_table_border_winner(&b1, &b2).color_hex,
        "FF0000"
    );
}
