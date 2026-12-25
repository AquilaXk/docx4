// SPDX-License-Identifier: MIT OR Apache-2.0
//! Integration tests for full UAX #9 BiDi (`bidi_full`) and Semitic shaping (`semitic_join`).

use docx4_shaping::bidi_data::BidiClass;
use docx4_shaping::bidi_full::{
    canonical_bracket_char, compute_isolate_pairs, reorder_line_full, resolve_bidi_with_trace,
    verify_bidi_invariants, BidiPhase,
};
use docx4_shaping::bidi_uax9::ParagraphDirection;
use docx4_shaping::semitic_join::{
    analyze_kashida_opportunities, best_kashida_per_word, detect_semitic_script,
    insert_kashidas_for_justification, reorder_semitic_marks, semitic_joining_type,
    shape_semitic_run, KashidaPriority, SemiticJoiningType, SemiticLigatureKind,
    SemiticPositionalForm, SemiticScript, SemiticShapingConfig,
};

#[test]
fn bidi_explicit_embeddings_and_overrides_x1_x8() {
    let text = "A\u{202E}abc\u{202C}Z";
    let res = resolve_bidi_with_trace(text, ParagraphDirection::LeftToRight);
    assert!(verify_bidi_invariants(&res).is_empty());
    assert_eq!(res.base_level, 0);
    let line = reorder_line_full(&res, 0..res.chars.len());
    assert_eq!(line.visual_text, "AcbaZ");
    assert!(res
        .trace
        .steps
        .iter()
        .any(|s| s.phase == BidiPhase::ExplicitLevels));
}

#[test]
fn bidi_isolates_lri_rli_fsi_pdi_and_bd9_pairs() {
    let text = "\u{2068}\u{05D0}\u{05D1}\u{2069} 123";
    let res = resolve_bidi_with_trace(text, ParagraphDirection::LeftToRight);
    assert!(verify_bidi_invariants(&res).is_empty());
    assert_eq!(res.isolate_pairs[0], Some(3));
    assert_eq!(res.isolate_pairs[3], Some(0));
    let line = reorder_line_full(&res, 0..res.chars.len());
    let chars: Vec<char> = line.visual_text.chars().collect();
    assert_eq!(chars[1], '\u{05D1}');
    assert_eq!(chars[2], '\u{05D0}');
    assert!(line.visual_text.ends_with("123"));
}

#[test]
fn bidi_isolating_run_sequence_bridges_outer_text_across_isolate() {
    let text = "a \u{2067}\u{05D0}\u{2069} b";
    let res = resolve_bidi_with_trace(text, ParagraphDirection::LeftToRight);
    assert!(verify_bidi_invariants(&res).is_empty());
    assert!(res.isolating_run_sequences.len() >= 2);
    let outer_seq = res
        .isolating_run_sequences
        .iter()
        .find(|s| s.indices.contains(&0) && s.indices.contains(&6));
    assert!(outer_seq.is_some());
}

#[test]
fn bidi_depth_125_overflow_preserves_invariants() {
    let mut text = String::new();
    for _ in 0..140 {
        text.push('\u{202B}');
    }
    text.push('X');
    for _ in 0..140 {
        text.push('\u{202C}');
    }
    let res = resolve_bidi_with_trace(&text, ParagraphDirection::LeftToRight);
    assert!(verify_bidi_invariants(&res).is_empty());
    let x_idx = res.chars.iter().position(|&c| c == 'X').unwrap_or(0);
    assert!(res.levels[x_idx] <= 127);
}

#[test]
fn bidi_weak_types_w1_to_w7_arabic_and_european_numbers() {
    let text = "\u{0627}\u{064E} 12,345 +50$";
    let res = resolve_bidi_with_trace(text, ParagraphDirection::Auto);
    assert_eq!(res.base_level, 1);
    assert!(verify_bidi_invariants(&res).is_empty());
    let digit_idx = res.chars.iter().position(|&c| c == '1').unwrap_or(0);
    assert_eq!(res.resolved_classes[digit_idx], BidiClass::AN);
    assert_eq!(res.resolved_classes[1], BidiClass::R);
}

#[test]
fn bidi_n0_paired_brackets_and_canonical_equivalence() {
    assert_eq!(canonical_bracket_char('\u{2329}'), '\u{3008}');
    assert_eq!(canonical_bracket_char('\u{232A}'), '\u{3009}');

    let rtl_with_brackets = "\u{05D0} (\u{05D1})";
    let res = resolve_bidi_with_trace(rtl_with_brackets, ParagraphDirection::RightToLeft);
    assert!(verify_bidi_invariants(&res).is_empty());
    assert_eq!(res.bracket_pairs.len(), 1);
    let line = reorder_line_full(&res, 0..res.chars.len());
    assert!(line.mirrored_positions.len() >= 2);
    assert!(line.visual_text.contains('(') && line.visual_text.contains(')'));

    let canon_text = "\u{05D0} \u{2329}\u{05D1}\u{3009}";
    let canon_res = resolve_bidi_with_trace(canon_text, ParagraphDirection::RightToLeft);
    assert_eq!(canon_res.bracket_pairs.len(), 1);
}

#[test]
fn bidi_l1_resets_trailing_and_segment_separator_whitespace() {
    let text = "\u{05D0} \t\u{05D1}   ";
    let res = resolve_bidi_with_trace(text, ParagraphDirection::LeftToRight);
    assert!(verify_bidi_invariants(&res).is_empty());
    let line = reorder_line_full(&res, 0..res.chars.len());
    assert_eq!(line.visual_levels.last().copied(), Some(0));
    let tab_pos = line
        .visual_indices
        .iter()
        .position(|&i| res.chars[i] == '\t');
    assert!(tab_pos.is_some());
    if let Some(pos) = tab_pos {
        assert_eq!(line.visual_levels[pos], 0);
    }
    let pairs = compute_isolate_pairs(&res.original_classes);
    assert!(pairs.iter().all(|p| p.is_none()));
}

#[test]
fn bidi_n0_bracket_stack_capped_at_63_without_panic() {
    let mut deep = String::new();
    for _ in 0..70 {
        deep.push('(');
    }
    deep.push('\u{05D0}');
    for _ in 0..70 {
        deep.push(')');
    }
    let res = resolve_bidi_with_trace(&deep, ParagraphDirection::LeftToRight);
    assert!(verify_bidi_invariants(&res).is_empty());
    assert!(res.bracket_pairs.len() <= 63);
}

#[test]
fn arabic_contextual_joining_isol_init_medi_fina() {
    let word = "\u{0643}\u{062A}\u{0627}\u{0628}";
    let shaped = shape_semitic_run(word, SemiticShapingConfig::default());
    assert_eq!(shaped.len(), 4);
    assert_eq!(shaped[0].form, SemiticPositionalForm::Initial);
    assert_eq!(shaped[1].form, SemiticPositionalForm::Medial);
    assert_eq!(shaped[2].form, SemiticPositionalForm::Final);
    assert_eq!(shaped[3].form, SemiticPositionalForm::Isolated);
    assert_eq!(shaped[0].form.opentype_tag(), *b"init");
    assert_eq!(shaped[1].form.opentype_tag(), *b"medi");
    assert_eq!(shaped[2].form.opentype_tag(), *b"fina");
    assert_eq!(shaped[3].form.opentype_tag(), *b"isol");
}

#[test]
fn arabic_lam_alef_all_four_variants_isolated_and_final() {
    let cases = [
        ('\u{0622}', '\u{FEF5}', '\u{FEF6}'),
        ('\u{0623}', '\u{FEF7}', '\u{FEF8}'),
        ('\u{0625}', '\u{FEF9}', '\u{FEFA}'),
        ('\u{0627}', '\u{FEFB}', '\u{FEFC}'),
    ];
    let cfg = SemiticShapingConfig::default();
    for (alef, expected_isol, expected_fina) in cases {
        let isol_word = format!("\u{0644}{alef}");
        let isol_shaped = shape_semitic_run(&isol_word, cfg);
        assert_eq!(isol_shaped.len(), 1);
        assert_eq!(
            isol_shaped[0].ligature,
            SemiticLigatureKind::LamAlefMandatory
        );
        assert_eq!(isol_shaped[0].shaped_char, expected_isol);

        let fina_word = format!("\u{0628}\u{0644}{alef}");
        let fina_shaped = shape_semitic_run(&fina_word, cfg);
        assert_eq!(fina_shaped.len(), 2);
        assert_eq!(
            fina_shaped[1].ligature,
            SemiticLigatureKind::LamAlefMandatory
        );
        assert_eq!(fina_shaped[1].shaped_char, expected_fina);
    }
}

#[test]
fn arabic_allah_and_optional_ligatures() {
    let allah = "\u{0627}\u{0644}\u{0644}\u{0647}";
    let shaped = shape_semitic_run(allah, SemiticShapingConfig::default());
    assert_eq!(shaped.len(), 1);
    assert_eq!(shaped[0].ligature, SemiticLigatureKind::AllahLigature);
    assert_eq!(shaped[0].shaped_char, '\u{FDF2}');

    let opt_cfg = SemiticShapingConfig {
        enable_optional_ligatures: true,
        enable_allah_ligature: true,
        canonical_mark_reorder: true,
    };
    let beh_yeh = "\u{0628}\u{064A}";
    let opt_shaped = shape_semitic_run(beh_yeh, opt_cfg);
    assert_eq!(opt_shaped.len(), 1);
    assert_eq!(
        opt_shaped[0].ligature,
        SemiticLigatureKind::YehAlefMaksuraOptional
    );
    assert_eq!(opt_shaped[0].shaped_char, '\u{FC09}');
}

#[test]
fn arabic_shadda_and_vowel_canonical_mark_reordering() {
    let mut marks = ['\u{064E}', '\u{0651}'];
    reorder_semitic_marks(&mut marks);
    assert_eq!(marks, ['\u{0651}', '\u{064E}']);

    let word = "\u{0645}\u{064E}\u{0651}\u{062D}";
    let shaped = shape_semitic_run(word, SemiticShapingConfig::default());
    assert_eq!(shaped.len(), 2);
    assert_eq!(shaped[0].attached_marks, vec!['\u{0651}', '\u{064E}']);
}

#[test]
fn syriac_joining_and_alaph_fin2_fin3_variants() {
    assert_eq!(detect_semitic_script('\u{0710}'), SemiticScript::Syriac);
    assert_eq!(
        semitic_joining_type('\u{0710}'),
        SemiticJoiningType::RightJoining
    );
    assert_eq!(
        semitic_joining_type('\u{0712}'),
        SemiticJoiningType::DualJoining
    );

    let dalath_alaph = "\u{0715}\u{0710}";
    let shaped_fin2 = shape_semitic_run(dalath_alaph, SemiticShapingConfig::default());
    assert_eq!(shaped_fin2[1].form, SemiticPositionalForm::SyriacFinal2);
    assert_eq!(shaped_fin2[1].form.opentype_tag(), *b"fin2");

    let he_alaph = "\u{0717}\u{0710}";
    let shaped_fin3 = shape_semitic_run(he_alaph, SemiticShapingConfig::default());
    assert_eq!(shaped_fin3[1].form, SemiticPositionalForm::SyriacFinal3);
    assert_eq!(shaped_fin3[1].form.opentype_tag(), *b"fin3");
}

#[test]
fn nko_contextual_joining_and_transparent_tone_marks() {
    assert_eq!(detect_semitic_script('\u{07CA}'), SemiticScript::NKo);
    assert_eq!(
        semitic_joining_type('\u{07CA}'),
        SemiticJoiningType::DualJoining
    );
    assert_eq!(
        semitic_joining_type('\u{07EB}'),
        SemiticJoiningType::Transparent
    );

    let word = "\u{07CA}\u{07EB}\u{07CB}\u{07CC}";
    let shaped = shape_semitic_run(word, SemiticShapingConfig::default());
    assert_eq!(shaped.len(), 3);
    assert_eq!(shaped[0].form, SemiticPositionalForm::Initial);
    assert_eq!(shaped[0].attached_marks, vec!['\u{07EB}']);
    assert_eq!(shaped[1].form, SemiticPositionalForm::Medial);
    assert_eq!(shaped[2].form, SemiticPositionalForm::Final);
}

#[test]
fn arabic_kashida_priority_and_justification_insertion() {
    let sentence = "\u{0633}\u{0644}\u{0627}\u{0645} \u{0643}\u{062A}\u{0627}\u{0628}";
    let cfg = SemiticShapingConfig::default();
    let shaped = shape_semitic_run(sentence, cfg);
    let opps = analyze_kashida_opportunities(&shaped);
    assert!(!opps.is_empty());
    let best = best_kashida_per_word(&shaped);
    assert_eq!(best.len(), 1);
    assert_eq!(best[0].priority, KashidaPriority::AfterSeenSadTahKaf);

    let elongated = insert_kashidas_for_justification(sentence, 2, cfg);
    assert_eq!(elongated.chars().filter(|&c| c == '\u{0640}').count(), 2);
}

#[test]
fn arabic_kashida_forbids_insertion_before_lam_alef() {
    let word = "\u{0633}\u{0644}\u{0627}";
    let shaped = shape_semitic_run(word, SemiticShapingConfig::default());
    let opps = analyze_kashida_opportunities(&shaped);
    assert!(opps.is_empty());
}
