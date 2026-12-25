// SPDX-License-Identifier: MIT OR Apache-2.0
//! Integration tests for Indic/SEA/Hangul shaping (`indic_complex`) and vertical layout (`vertical_layout`).

use docx4_shaping::indic_complex::{
    breakdown_hangul_syllable, classify_indic_char, compose_hangul_nfc, compose_hangul_parts,
    decompose_hangul_nfd, decompose_split_vowel, shape_complex_syllables, ComplexScript,
    IndicCategory, SyllableFeatureRole,
};
use docx4_shaping::vertical_layout::{
    classify_uax50_orientation, compute_tate_chu_yoko_metrics, compute_vertical_punctuation_shift,
    detect_tate_chu_yoko_len, layout_vertical_column, segment_vertical_runs, TateChuYokoPolicy,
    VerticalRunKind, VerticalWritingMode,
};
use docx4_shaping::vertical_uax50::VerticalOrientation;
use docx4_units::HalfPt;

#[test]
fn devanagari_reph_and_pre_base_matra_reordering() {
    let text = "\u{0930}\u{094D}\u{0915}\u{093F}";
    let syls = shape_complex_syllables(text);
    assert_eq!(syls.len(), 1);
    assert_eq!(syls[0].script, ComplexScript::Devanagari);
    assert!(syls[0].has_reph);
    assert_eq!(syls[0].visual_text(), "\u{093F}\u{0915}\u{0930}\u{094D}");
    assert_eq!(syls[0].glyphs[0].role, SyllableFeatureRole::PreBaseMatra);
    assert_eq!(syls[0].glyphs[1].role, SyllableFeatureRole::BaseConsonant);
    assert_eq!(syls[0].glyphs[2].role, SyllableFeatureRole::Reph);
}

#[test]
fn devanagari_halant_conjunct_and_nukta_preservation() {
    let text = "\u{0915}\u{093C}\u{094D}\u{0937}\u{093E}";
    let syls = shape_complex_syllables(text);
    assert_eq!(syls.len(), 1);
    assert!(!syls[0].has_reph);
    assert!(syls[0]
        .glyphs
        .iter()
        .any(|g| g.role == SyllableFeatureRole::Nukta));
    assert!(syls[0]
        .glyphs
        .iter()
        .any(|g| g.role == SyllableFeatureRole::HalfForm));
    assert!(syls[0]
        .glyphs
        .iter()
        .any(|g| g.role == SyllableFeatureRole::BaseConsonant));
    assert_eq!(classify_indic_char('\u{093C}'), IndicCategory::Nukta);
}

#[test]
fn bengali_two_part_vowel_decomposition_and_reph() {
    assert_eq!(
        decompose_split_vowel('\u{09CB}'),
        Some(('\u{09C7}', '\u{09BE}'))
    );
    let text = "\u{0995}\u{09CB}";
    let syls = shape_complex_syllables(text);
    assert_eq!(syls.len(), 1);
    assert_eq!(syls[0].script, ComplexScript::Bengali);
    assert_eq!(syls[0].visual_text(), "\u{09C7}\u{0995}\u{09BE}");
}

#[test]
fn tamil_split_vowel_and_dotted_circle_repair() {
    let valid = "\u{0B95}\u{0BCA}";
    let syls = shape_complex_syllables(valid);
    assert_eq!(syls.len(), 1);
    assert_eq!(syls[0].script, ComplexScript::Tamil);
    assert_eq!(syls[0].visual_text(), "\u{0BC6}\u{0B95}\u{0BBE}");

    let orphan_matra = "\u{0BC6}";
    let repaired = shape_complex_syllables(orphan_matra);
    assert_eq!(repaired.len(), 1);
    assert!(repaired[0].repaired_with_dotted_circle);
    assert_eq!(repaired[0].visual_text(), "\u{25CC}\u{0BC6}");
}

#[test]
fn thai_and_lao_sara_am_decomposition_and_invalid_mark_repair() {
    let thai = "\u{0E01}\u{0E33}";
    let syls = shape_complex_syllables(thai);
    assert_eq!(syls.len(), 1);
    assert_eq!(syls[0].script, ComplexScript::Thai);
    assert_eq!(syls[0].visual_text(), "\u{0E01}\u{0E4D}\u{0E32}");

    let lao_leading = "\u{0EC0}\u{0E81}\u{0EC8}";
    let lao_syls = shape_complex_syllables(lao_leading);
    assert_eq!(lao_syls.len(), 1);
    assert_eq!(lao_syls[0].script, ComplexScript::Lao);
    assert_eq!(
        lao_syls[0].glyphs[0].role,
        SyllableFeatureRole::PreBaseMatra
    );

    let orphan_tone = "\u{0E48}";
    let repaired = shape_complex_syllables(orphan_tone);
    assert!(repaired[0].repaired_with_dotted_circle);
}

#[test]
fn khmer_coeng_ro_and_split_vowel_reordering() {
    let text = "\u{1780}\u{17D2}\u{179A}\u{17C4}";
    let syls = shape_complex_syllables(text);
    assert_eq!(syls.len(), 1);
    assert_eq!(syls[0].script, ComplexScript::Khmer);
    assert_eq!(
        syls[0].visual_text(),
        "\u{17D2}\u{179A}\u{17C1}\u{1780}\u{17B6}"
    );
}

#[test]
fn myanmar_kinzi_medial_order_and_pre_base_e() {
    let text = "\u{1004}\u{103A}\u{1039}\u{1000}\u{103D}\u{103B}\u{1031}";
    let syls = shape_complex_syllables(text);
    assert_eq!(syls.len(), 1);
    assert_eq!(syls[0].script, ComplexScript::Myanmar);
    assert!(syls[0].has_kinzi);
    assert_eq!(syls[0].glyphs[0].ch, '\u{1031}');
    assert_eq!(syls[0].glyphs[1].ch, '\u{1000}');
    let medial_chars: Vec<char> = syls[0]
        .glyphs
        .iter()
        .filter(|g| g.role == SyllableFeatureRole::Medial)
        .map(|g| g.ch)
        .collect();
    assert_eq!(medial_chars, vec!['\u{103B}', '\u{103D}']);
}

#[test]
fn hangul_jamo_nfc_nfd_roundtrip_and_breakdown() {
    let parts = breakdown_hangul_syllable('한');
    assert!(parts.is_some());
    if let Some(p) = parts {
        assert_eq!(p.leading, '\u{1112}');
        assert_eq!(p.vowel, '\u{1161}');
        assert_eq!(p.trailing, Some('\u{11AB}'));
        assert_eq!(
            compose_hangul_parts(p.leading, p.vowel, p.trailing),
            Some('한')
        );
    }

    let sample = "한글ABC가나다";
    let nfd = decompose_hangul_nfd(sample);
    assert!(nfd.chars().count() > sample.chars().count());
    let nfc = compose_hangul_nfc(&nfd);
    assert_eq!(nfc, sample);
}

#[test]
fn uax50_vertical_orientation_four_classes() {
    assert_eq!(
        classify_uax50_orientation('漢'),
        VerticalOrientation::Upright
    );
    assert_eq!(
        classify_uax50_orientation('A'),
        VerticalOrientation::Rotated
    );
    assert_eq!(
        classify_uax50_orientation('。'),
        VerticalOrientation::TransformedUpright
    );
    assert_eq!(
        classify_uax50_orientation('ゃ'),
        VerticalOrientation::TransformedUpright
    );
    assert_eq!(
        classify_uax50_orientation('「'),
        VerticalOrientation::TransformedRotated
    );
    assert_eq!(
        classify_uax50_orientation('ー'),
        VerticalOrientation::TransformedRotated
    );
}

#[test]
fn tate_chu_yoko_detection_respects_policy_boundaries() {
    let policy = TateChuYokoPolicy::default();
    let chars_ok: Vec<char> = "令和12年".chars().collect();
    assert_eq!(detect_tate_chu_yoko_len(&chars_ok, 2, policy), Some(2));

    let chars_long: Vec<char> = "西暦2026年".chars().collect();
    assert_eq!(detect_tate_chu_yoko_len(&chars_long, 2, policy), None);

    let wide_policy = TateChuYokoPolicy {
        max_digits: 4,
        ..policy
    };
    assert_eq!(
        detect_tate_chu_yoko_len(&chars_long, 2, wide_policy),
        Some(4)
    );

    let chars_bang: Vec<char> = "驚?!終".chars().collect();
    assert_eq!(detect_tate_chu_yoko_len(&chars_bang, 1, policy), Some(2));
}

#[test]
fn tate_chu_yoko_box_metrics_compress_wide_clusters() {
    let two_digits = compute_tate_chu_yoko_metrics("12", HalfPt(24), false);
    assert_eq!(two_digits.block_advance_twip.0, 240);
    assert!(two_digits.horizontal_scale_permille <= 1000);

    let four_wide = compute_tate_chu_yoko_metrics("MMMM", HalfPt(24), false);
    assert!(four_wide.horizontal_scale_permille < 1000);
    assert!(four_wide.fitted_width_twip.0 <= (240 * 110) / 100);
}

#[test]
fn vertical_run_segmentation_splits_upright_tcy_and_rotated() {
    let text = "令和12年Tokyo市";
    let runs = segment_vertical_runs(
        text,
        VerticalWritingMode::TbRl,
        HalfPt(22),
        false,
        TateChuYokoPolicy::default(),
    );
    assert_eq!(runs.len(), 5);
    assert_eq!(runs[0].kind, VerticalRunKind::Upright);
    assert_eq!(runs[1].kind, VerticalRunKind::TateChuYoko);
    assert_eq!(runs[1].text, "12");
    assert_eq!(runs[2].kind, VerticalRunKind::Upright);
    assert_eq!(runs[3].kind, VerticalRunKind::Rotated90Cw);
    assert_eq!(runs[3].text, "Tokyo");
    assert_eq!(runs[4].kind, VerticalRunKind::Upright);
}

#[test]
fn vertical_punctuation_shift_and_presentation_substitution() {
    let period = compute_vertical_punctuation_shift('。', HalfPt(24), VerticalWritingMode::TbRl);
    assert_eq!(period.substitute_char, Some('\u{FE12}'));
    assert!(period.shift_x_twip.0 > 0);
    assert!(period.shift_y_twip.0 < 0);
    assert!(period.hangs_margin);

    let bracket = compute_vertical_punctuation_shift('「', HalfPt(24), VerticalWritingMode::TbRl);
    assert_eq!(bracket.substitute_char, Some('\u{FE41}'));
    assert_eq!(bracket.rotation_deg, 0);
    assert!(!bracket.hangs_margin);
}

#[test]
fn vertical_sideways_modes_rotate_uniformly() {
    let rl = layout_vertical_column(
        "漢A",
        VerticalWritingMode::SidewaysRl,
        HalfPt(20),
        false,
        TateChuYokoPolicy::default(),
    );
    assert!(rl
        .runs
        .iter()
        .all(|r| r.kind == VerticalRunKind::Rotated90Cw));
    assert!(rl.placements.iter().all(|p| p.rotation_deg == 90));

    let lr = layout_vertical_column(
        "漢A",
        VerticalWritingMode::SidewaysLr,
        HalfPt(20),
        false,
        TateChuYokoPolicy::default(),
    );
    assert!(lr
        .runs
        .iter()
        .all(|r| r.kind == VerticalRunKind::Rotated90Ccw));
    assert!(lr.placements.iter().all(|p| p.rotation_deg == -90));
}

#[test]
fn vertical_column_layout_computes_total_advance_with_tcy() {
    let layout = layout_vertical_column(
        "第12章。",
        VerticalWritingMode::TbRl,
        HalfPt(24),
        false,
        TateChuYokoPolicy::default(),
    );
    assert_eq!(layout.placements.len(), 5);
    let tcy_advances: Vec<i32> = layout
        .placements
        .iter()
        .filter(|p| p.run_kind == VerticalRunKind::TateChuYoko)
        .map(|p| p.vertical_advance_twip.0)
        .collect();
    assert_eq!(tcy_advances, vec![240, 0]);
    assert!(layout.total_column_advance_twip.0 > 0);
}
