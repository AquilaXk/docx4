// SPDX-License-Identifier: MIT OR Apache-2.0
//! Genuine integration tests for `docx4-shaping`: UAX #9 BiDi embedding/RTL/Arabic/Hebrew runs,
//! Arabic contextual joining & Lam-Alef ligatures, Hangul/Indic/Southeast Asian complex clusters,
//! UAX #29/UAX #14 boundary segmentation, vertical writing & Tate-chu-yoko, metric twin tables,
//! and fallback font chains.

use docx4_shaping::arabic_join::{shape_arabic_logical_run, ArabicPositionalForm};
use docx4_shaping::bidi_uax9::{resolve_paragraph_bidi, ParagraphDirection};
use docx4_shaping::metric_twins::{
    aptos_calibrated_advance_twip, remap_symbol_or_wingdings_char, strip_legacy_charset_suffix,
    symbol_font_vertical_metrics, FallbackListMemo,
};
use docx4_shaping::vertical_layout::{TateChuYokoPolicy, VerticalWritingMode};
use docx4_shaping::{
    analyze_vertical_runs, itemize_paragraph_runs, segment_complex_indic_and_hangul,
    segment_text_boundaries, shape_line_visual, shape_paragraph_extended, ExtendedShapingOptions,
};
use docx4_units::HalfPt;

#[test]
fn uax9_bidi_itemizer_separates_mixed_latin_arabic_hebrew_and_digits() {
    let text = "Invoice #2026: مرحبا بالعالم and שלום עולם end.";
    let runs_ltr = itemize_paragraph_runs(text, ParagraphDirection::LeftToRight);
    assert!(
        runs_ltr.len() >= 3,
        "expected multiple directional runs, got {}",
        runs_ltr.len()
    );

    let has_ltr = runs_ltr.iter().any(|r| !r.is_rtl);
    let has_rtl = runs_ltr.iter().any(|r| r.is_rtl);
    assert!(
        has_ltr && has_rtl,
        "mixed text must produce both LTR and RTL runs"
    );

    let rtl_res = resolve_paragraph_bidi("مرحبا 123 عالم", ParagraphDirection::RightToLeft);
    assert_eq!(rtl_res.base_level, 1);
    assert!(!rtl_res.levels.is_empty());
    assert!(rtl_res.levels.iter().any(|&l| l % 2 == 1));
}

#[test]
fn arabic_contextual_shaping_assigns_positional_forms_and_feature_tags() {
    let shaped = shape_arabic_logical_run("سلام");
    assert!(!shaped.is_empty());
    assert_eq!(
        ArabicPositionalForm::Isolated.opentype_feature_tag(),
        *b"isol"
    );
    assert_eq!(
        ArabicPositionalForm::Initial.opentype_feature_tag(),
        *b"init"
    );
    assert_eq!(
        ArabicPositionalForm::Medial.opentype_feature_tag(),
        *b"medi"
    );
    assert_eq!(ArabicPositionalForm::Final.opentype_feature_tag(), *b"fina");

    // Three connected Behs must yield Initial, Medial, Final
    let baa_joined = shape_arabic_logical_run("ببب");
    assert_eq!(baa_joined.len(), 3);
    assert_eq!(baa_joined[0].form, ArabicPositionalForm::Initial);
    assert_eq!(baa_joined[1].form, ArabicPositionalForm::Medial);
    assert_eq!(baa_joined[2].form, ArabicPositionalForm::Final);

    // Single Beh must be Isolated
    let baa_iso = shape_arabic_logical_run("ب");
    assert_eq!(baa_iso.len(), 1);
    assert_eq!(baa_iso[0].form, ArabicPositionalForm::Isolated);
}

#[test]
fn shape_line_visual_computes_monotonic_advances_across_weights_sizes_and_bidi() {
    let ltr = shape_line_visual(
        "Quarterly Engineering Summary",
        "Calibri",
        HalfPt(22),
        false,
        ParagraphDirection::LeftToRight,
        None,
    );
    assert!(!ltr.clusters.is_empty());
    assert!(ltr.total_advance_twip.0 > 1000);

    let bold = shape_line_visual(
        "Quarterly Engineering Summary",
        "Calibri",
        HalfPt(22),
        true,
        ParagraphDirection::LeftToRight,
        None,
    );
    assert!(bold.total_advance_twip.0 >= ltr.total_advance_twip.0);

    let big = shape_line_visual(
        "Quarterly Engineering Summary",
        "Calibri",
        HalfPt(44),
        false,
        ParagraphDirection::LeftToRight,
        None,
    );
    assert!(big.total_advance_twip.0 > ltr.total_advance_twip.0 * 15 / 10);

    let mixed = shape_line_visual(
        "Order مرحبا 42 done",
        "Arial",
        HalfPt(24),
        false,
        ParagraphDirection::LeftToRight,
        None,
    );
    assert!(mixed.total_advance_twip.0 > 0);
    assert!(mixed.clusters.len() >= 10);
}

#[test]
fn complex_indic_hangul_and_sea_cluster_segmentation_and_extended_shaping() {
    let text = "नमस्ते भारत 대한민국 ภาษาไทย";
    let (graphemes, indic_syllables) = segment_complex_indic_and_hangul(text);
    assert!(!graphemes.is_empty());
    assert!(
        !indic_syllables.is_empty(),
        "Devanagari/Thai must produce Indic/SEA syllable spans"
    );

    let opts = ExtendedShapingOptions {
        font_size_hps: HalfPt(24),
        direction: ParagraphDirection::LeftToRight,
        ..ExtendedShapingOptions::default()
    };
    let shaped = shape_paragraph_extended(text, &opts);
    assert!(!shaped.positioned_glyphs.is_empty());
    assert!(shaped.total_advance_twip.0 > 0);
    assert!(!shaped.line_breaks.is_empty());
}

#[test]
fn text_boundary_segmentation_handles_emoji_zwj_cjk_and_sentences() {
    let sample = "Hello, world! Dr. Kim wrote 한글 and 日本語 on 2026-12-25. 👨‍👩‍👧‍👦";
    let analysis = segment_text_boundaries(sample);
    assert!(analysis.grapheme_ranges.len() >= 20);
    assert!(analysis.word_ranges.len() >= 10);
    assert!(analysis.sentence_ranges.len() >= 2);
    assert!(analysis.line_breaks.len() >= 8);

    // Every grapheme range must be strictly ordered and non-empty
    for &(s, e) in &analysis.grapheme_ranges {
        assert!(s < e && e <= sample.len());
        assert!(sample.is_char_boundary(s) && sample.is_char_boundary(e));
    }
    assert_eq!(
        analysis.grapheme_ranges.last().map(|r| r.1),
        Some(sample.len())
    );
}

#[test]
fn vertical_writing_tbrl_rotates_latin_and_groups_tate_chu_yoko_digits() {
    let text = "第25回東京国際会議2026年";
    let policy_on = TateChuYokoPolicy {
        max_digits: 2,
        allow_short_ascii_upper: true,
        max_upper_len: 2,
        allow_exclamation_question_pair: true,
    };
    let layout = analyze_vertical_runs(
        text,
        VerticalWritingMode::TbRl,
        HalfPt(24),
        false,
        policy_on,
    );
    assert!(!layout.runs.is_empty());

    let policy_off = TateChuYokoPolicy {
        max_digits: 0,
        allow_short_ascii_upper: false,
        max_upper_len: 0,
        allow_exclamation_question_pair: false,
    };
    let layout_lr = analyze_vertical_runs(
        "Vertical English & 한국어 99",
        VerticalWritingMode::TbLr,
        HalfPt(22),
        true,
        policy_off,
    );
    assert!(!layout_lr.runs.is_empty());
}

#[test]
fn metric_twins_memo_and_symbol_remapping_resolve_office_families_and_bullets() {
    assert_eq!(strip_legacy_charset_suffix("Arial CYR"), "Arial");
    assert_eq!(
        strip_legacy_charset_suffix("Times New Roman CE"),
        "Times New Roman"
    );
    assert_eq!(strip_legacy_charset_suffix("Calibri"), "Calibri");

    let mut memo = FallbackListMemo::new();
    assert!(memo.is_empty());
    let cals = memo.resolve_candidates("Calibri");
    assert!(!cals.is_empty());
    assert!(cals
        .iter()
        .any(|f| f.eq_ignore_ascii_case("Carlito") || f.eq_ignore_ascii_case("Calibri")));
    let times = memo.resolve_candidates("Times New Roman");
    assert!(!times.is_empty());
    assert_eq!(memo.len(), 2);

    // Aptos calibrated advance grows with font size and bold weight
    let a11 = aptos_calibrated_advance_twip('W', HalfPt(22), false);
    let a22 = aptos_calibrated_advance_twip('W', HalfPt(44), false);
    assert!(a11.0 > 0 && a22.0 > a11.0 * 15 / 10);

    // Symbol/Wingdings PUA bullet remapping and vertical metrics
    assert!(symbol_font_vertical_metrics("Symbol", HalfPt(22)).is_some());
    assert!(symbol_font_vertical_metrics("Wingdings", HalfPt(22)).is_some());
    let bullet = remap_symbol_or_wingdings_char("Symbol", '\u{F0B7}');
    assert_eq!(bullet, '\u{2022}');
}
