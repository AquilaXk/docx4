// SPDX-License-Identifier: MIT OR Apache-2.0
//! Integration tests for UAX #29/#14 segmentation, font fallback/kerning/marks, and top-level APIs.

use docx4_shaping::bidi_uax9::ParagraphDirection;
use docx4_shaping::font_fallback::{
    apply_kerning_adjustments, classify_mark_anchor, compute_optical_size_metrics,
    compute_synthetic_style_metrics, kerning_pair_twip, kerning_pair_units,
    resolve_script_fallback_chain, solve_mark_attachments, CjkLocale, MarkAnchorClass,
    OpticalSizeTier, ScriptFallbackConfig, SyntheticStyleParams,
};
use docx4_shaping::metric_twins::FallbackListMemo;
use docx4_shaping::script_data::{ScriptTag, WordFontSlot};
use docx4_shaping::segmentation::{
    iter_grapheme_clusters, iter_line_break_opportunities, iter_sentence_segments,
    iter_word_segments, LineBreakKind,
};
use docx4_shaping::vertical_layout::{TateChuYokoPolicy, VerticalWritingMode};
use docx4_shaping::{
    analyze_vertical_runs, itemize_paragraph_runs, resolve_fallback_chain,
    segment_complex_indic_and_hangul, segment_text_boundaries, shape_line_visual,
    shape_paragraph_extended, ExtendedShapingOptions,
};
use docx4_units::{HalfPt, Twip};

#[test]
fn uax29_grapheme_clusters_crlf_marks_hangul_and_spacing() {
    let text = "a\r\ne\u{0301}\u{1100}\u{1161}\u{11A8}";
    let clusters: Vec<&str> = iter_grapheme_clusters(text).map(|g| g.text).collect();
    assert_eq!(
        clusters,
        vec!["a", "\r\n", "e\u{0301}", "\u{1100}\u{1161}\u{11A8}"]
    );
}

#[test]
fn uax29_grapheme_clusters_emoji_zwj_and_regional_indicator_pairs() {
    let family = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}";
    let flags = "\u{1F1F0}\u{1F1F7}\u{1F1FA}\u{1F1F8}";
    let text = format!("{family}{flags}");
    let clusters: Vec<&str> = iter_grapheme_clusters(&text).map(|g| g.text).collect();
    assert_eq!(clusters.len(), 3);
    assert_eq!(clusters[0], family);
    assert_eq!(clusters[1], "\u{1F1F0}\u{1F1F7}");
    assert_eq!(clusters[2], "\u{1F1FA}\u{1F1F8}");
}

#[test]
fn uax29_grapheme_clusters_gb9c_indic_conjuncts() {
    let kssa = "\u{0915}\u{094D}\u{0937}";
    let clusters: Vec<&str> = iter_grapheme_clusters(kssa).map(|g| g.text).collect();
    assert_eq!(clusters, vec![kssa]);
}

#[test]
fn uax29_word_boundaries_contractions_numbers_and_katakana() {
    let text = "don't pay 1,234.56 カタカナ_test";
    let words: Vec<&str> = iter_word_segments(text)
        .filter(|w| w.is_word_like)
        .map(|w| w.text)
        .collect();
    assert_eq!(words, vec!["don't", "pay", "1,234.56", "カタカナ_test"]);
}

#[test]
fn uax29_word_boundaries_hebrew_quotes_and_regional_indicators() {
    let text = "\u{05D0}\"\u{05D1} \u{05D2}' \u{1F1EF}\u{1F1F5}\u{1F1F0}\u{1F1F7}";
    let segs: Vec<&str> = iter_word_segments(text).map(|w| w.text).collect();
    assert_eq!(segs[0], "\u{05D0}\"\u{05D1}");
    assert_eq!(segs[2], "\u{05D2}'");
    assert_eq!(segs[4], "\u{1F1EF}\u{1F1F5}");
    assert_eq!(segs[5], "\u{1F1F0}\u{1F1F7}");
}

#[test]
fn uax29_sentence_boundaries_decimals_abbreviations_and_cjk() {
    let text = "Pi is 3.14 today. Next sentence! 日本語です。End.";
    let sents: Vec<&str> = iter_sentence_segments(text).map(|s| s.text).collect();
    assert_eq!(sents.len(), 4);
    assert_eq!(sents[0], "Pi is 3.14 today. ");
    assert_eq!(sents[1], "Next sentence! ");
    assert_eq!(sents[2], "日本語です。");
    assert_eq!(sents[3], "End.");
}

#[test]
fn uax14_line_breaks_mandatory_and_prohibited_gl_wj() {
    let text = "Hello\u{00A0}World\u{2060}Now\nNext";
    let breaks: Vec<(usize, LineBreakKind)> = iter_line_break_opportunities(text)
        .map(|b| (b.byte_offset, b.kind))
        .collect();
    let nbsp_after = "Hello\u{00A0}".len();
    assert!(!breaks.iter().any(|&(off, _)| off == nbsp_after));
    let after_nl = text.find('\n').map(|i| i + 1).unwrap_or(0);
    assert!(breaks.contains(&(after_nl, LineBreakKind::Mandatory)));
    assert_eq!(
        breaks.last().copied(),
        Some((text.len(), LineBreakKind::Mandatory))
    );
}

#[test]
fn uax14_line_breaks_cjk_kinsoku_prohibitions() {
    let text = "（日本語。次）";
    let offsets: Vec<usize> = iter_line_break_opportunities(text)
        .map(|b| b.byte_offset)
        .collect();
    let after_open = "（".len();
    let before_period = "（日本語".len();
    let before_close = "（日本語。次".len();
    assert!(!offsets.contains(&after_open));
    assert!(!offsets.contains(&before_period));
    assert!(!offsets.contains(&before_close));
    let between_kanji = "（日".len();
    assert!(offsets.contains(&between_kanji));
}

#[test]
fn font_fallback_per_script_and_cjk_locale_chains() {
    let mut memo = FallbackListMemo::new();
    let jp_cfg = ScriptFallbackConfig {
        east_asia_family: "MS Gothic".to_string(),
        cjk_locale: CjkLocale::JaJp,
        ..ScriptFallbackConfig::default()
    };
    let han_chain = resolve_script_fallback_chain('漢', &jp_cfg, &mut memo);
    assert_eq!(han_chain.script, ScriptTag::Han);
    assert_eq!(han_chain.slot, WordFontSlot::EastAsia);
    assert!(han_chain.candidates.iter().any(|c| c.contains("CJK JP")));

    let arab_chain = resolve_script_fallback_chain('\u{0633}', &jp_cfg, &mut memo);
    assert_eq!(arab_chain.script, ScriptTag::Arabic);
    assert_eq!(arab_chain.slot, WordFontSlot::ComplexScript);
    assert!(arab_chain.candidates.iter().any(|c| c == "Amiri"));
}

#[test]
fn optical_size_curve_tiers_and_monotonic_tracking() {
    let micro = compute_optical_size_metrics(HalfPt(10));
    let caption = compute_optical_size_metrics(HalfPt(16));
    let text = compute_optical_size_metrics(HalfPt(22));
    let subhead = compute_optical_size_metrics(HalfPt(36));
    let display = compute_optical_size_metrics(HalfPt(72));

    assert_eq!(micro.tier, OpticalSizeTier::Micro);
    assert_eq!(caption.tier, OpticalSizeTier::Caption);
    assert_eq!(text.tier, OpticalSizeTier::Text);
    assert_eq!(subhead.tier, OpticalSizeTier::Subhead);
    assert_eq!(display.tier, OpticalSizeTier::Display);
    assert!(micro.tracking_twip.0 > text.tracking_twip.0);
    assert!(display.tracking_twip.0 < text.tracking_twip.0);
    assert!(micro.advance_scale_permille > display.advance_scale_permille);
}

#[test]
fn synthetic_bold_and_oblique_calibration() {
    let plain = compute_synthetic_style_metrics('A', HalfPt(24), SyntheticStyleParams::default());
    assert_eq!(plain.bold_extra_twip.0, 0);
    assert_eq!(plain.oblique_overhang_twip.0, 0);

    let styled = compute_synthetic_style_metrics(
        'A',
        HalfPt(24),
        SyntheticStyleParams {
            synthetic_bold: true,
            synthetic_oblique: true,
            bold_strength_permille: 60,
            oblique_shear_permille: 212,
        },
    );
    assert!(styled.bold_extra_twip.0 > 0);
    assert_eq!(
        styled.adjusted_advance_twip.0,
        styled.base_advance_twip.0 + styled.bold_extra_twip.0
    );
    assert!(styled.oblique_overhang_twip.0 > 0);
    assert_eq!(styled.shear_permille, 212);
}

#[test]
fn kerning_pair_table_and_advance_adjustment() {
    assert!(kerning_pair_units('A', 'V') < 0);
    assert!(kerning_pair_units('f', '"') > 0);
    assert_eq!(kerning_pair_units('a', 'b'), 0);

    let chars = ['A', 'V', 'a', 'T', 'o'];
    let mut adv = vec![Twip(120); chars.len()];
    let delta = apply_kerning_adjustments(&chars, &mut adv, HalfPt(24));
    assert!(delta.0 < 0);
    assert!(adv[0].0 < 120);
    assert_eq!(adv[2].0, 120);
    assert!(kerning_pair_twip('T', 'o', HalfPt(24)).0 < 0);
}

#[test]
fn mark_to_base_and_mark_to_mark_stacking_solver() {
    assert_eq!(classify_mark_anchor('\u{0301}'), MarkAnchorClass::Above);
    assert_eq!(classify_mark_anchor('\u{0323}'), MarkAnchorClass::Below);
    assert_eq!(
        classify_mark_anchor('\u{0335}'),
        MarkAnchorClass::CenterOverlay
    );

    let text = "a\u{0302}\u{0301}\u{0323}";
    let positioned = solve_mark_attachments(text, HalfPt(24), false);
    assert_eq!(positioned.len(), 4);
    assert_eq!(positioned[0].anchor_class, MarkAnchorClass::Base);
    assert!(positioned[0].x_advance_twip.0 > 0);
    assert_eq!(positioned[1].base_index, Some(0));
    assert_eq!(positioned[1].stack_depth, 0);
    assert_eq!(positioned[2].base_index, Some(0));
    assert_eq!(positioned[2].stack_depth, 1);
    assert!(positioned[2].y_offset_twip.0 > positioned[1].y_offset_twip.0);
    assert_eq!(positioned[3].stack_depth, 0);
    assert!(positioned[3].y_offset_twip.0 < 0);
}

#[test]
fn top_level_shape_paragraph_extended_integrates_all_stages() {
    let text = "AV To \u{0633}\u{0644}\u{0627}\u{0645}";
    let opts = ExtendedShapingOptions::default();
    let shaped = shape_paragraph_extended(text, &opts);
    assert!(shaped.kerning_delta_twip.0 < 0);
    assert!(shaped.total_advance_twip.0 > 0);
    assert!(!shaped.line_breaks.is_empty());
    assert!(!shaped.bidi.trace.steps.is_empty());
    assert!(!shaped.positioned_glyphs.is_empty());
}

#[test]
fn top_level_vertical_and_boundary_and_fallback_orchestrators() {
    let vert = analyze_vertical_runs(
        "令和12年。",
        VerticalWritingMode::TbRl,
        HalfPt(22),
        false,
        TateChuYokoPolicy::default(),
    );
    assert_eq!(vert.runs.len(), 3);
    assert!(vert.total_column_advance_twip.0 > 0);

    let bounds = segment_text_boundaries("Hello world. Next!");
    assert_eq!(bounds.sentence_ranges.len(), 2);
    assert!(bounds.word_ranges.iter().filter(|w| w.2).count() == 3);
    assert_eq!(bounds.grapheme_ranges.len(), "Hello world. Next!".len());

    let mut memo = FallbackListMemo::new();
    let chain = resolve_fallback_chain('한', &ScriptFallbackConfig::default(), &mut memo);
    assert_eq!(chain.script, ScriptTag::Hangul);
    assert!(chain.candidates.iter().any(|c| c == "Malgun Gothic"));
}

#[test]
fn legacy_public_apis_remain_backward_compatible() {
    let runs = itemize_paragraph_runs("Hello 한글 \u{05D0}\u{05D1}", ParagraphDirection::Auto);
    assert!(runs.len() >= 3);
    assert!(runs.iter().any(|r| r.is_rtl));

    let line = shape_line_visual(
        "Hello",
        "Aptos",
        HalfPt(22),
        false,
        ParagraphDirection::LeftToRight,
        None,
    );
    assert_eq!(line.visual_text, "Hello");
    assert_eq!(line.clusters.len(), 5);
    assert!(line.total_advance_twip.0 > 0);

    let (graphemes, syllables) = segment_complex_indic_and_hangul("\u{0915}\u{093F}");
    assert!(!graphemes.is_empty());
    assert_eq!(syllables.len(), 1);
    assert_eq!(syllables[0].visual_chars, vec!['\u{093F}', '\u{0915}']);
}

#[test]
fn shape_paragraph_extended_handles_indic_hangul_nfd_and_marks() {
    let text = "\u{1112}\u{1161}\u{11AB} \u{0930}\u{094D}\u{0915}\u{093F} e\u{0301}";
    let shaped = shape_paragraph_extended(text, &ExtendedShapingOptions::default());
    assert!(shaped.reordered.visual_text.contains('한'));
    assert!(shaped
        .reordered
        .visual_text
        .contains("\u{093F}\u{0915}\u{0930}\u{094D}"));
    assert!(shaped
        .positioned_glyphs
        .iter()
        .any(|g| g.anchor_class == MarkAnchorClass::Above));
}
