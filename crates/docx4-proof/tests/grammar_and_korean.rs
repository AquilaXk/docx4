// SPDX-License-Identifier: MIT OR Apache-2.0

use docx4_proof::grammar_rules::{
    check_grammar_rules, select_indefinite_article, split_sentences, GrammarCategory,
    GrammarRuleConfig,
};
use docx4_proof::korean_linguistics::{
    analyze_korean_text, analyze_phonology, attach_josa, compose_hangul_nfc, decompose_hangul_nfd,
    decompose_to_compat_jamo, extract_chosung, matches_chosung, pronounce_korean, verify_josa,
    JosaPair, KoreanLinguisticKind, PhonologicalRuleKind,
};
use docx4_proof::ProofEngine;

#[test]
fn grammar_subject_verb_pronouns_collective_and_compound_subjects() {
    let cfg = GrammarRuleConfig::default();
    let diags = check_grammar_rules(
        "He are late. They was ready. I is here. The team are voting. Alice and Bob is arriving. Bread and butter is fine.",
        &cfg,
    );
    let sv: Vec<&str> = diags
        .iter()
        .filter(|d| d.category == GrammarCategory::SubjectVerbAgreement)
        .map(|d| d.rule_id)
        .collect();
    assert_eq!(
        sv,
        vec![
            "EN_SV_PRONOUN",
            "EN_SV_PRONOUN",
            "EN_SV_PRONOUN",
            "EN_SV_COLLECTIVE",
            "EN_SV_COMPOUND",
        ]
    );
}

#[test]
fn grammar_phonetic_a_an_covers_silent_h_glides_acronyms_and_numbers() {
    assert_eq!(select_indefinite_article("hour"), "an");
    assert_eq!(select_indefinite_article("honest"), "an");
    assert_eq!(select_indefinite_article("heir"), "an");
    assert_eq!(select_indefinite_article("university"), "a");
    assert_eq!(select_indefinite_article("European"), "a");
    assert_eq!(select_indefinite_article("one"), "a");
    assert_eq!(select_indefinite_article("once"), "a");
    assert_eq!(select_indefinite_article("umbrella"), "an");
    assert_eq!(select_indefinite_article("MBA"), "an");
    assert_eq!(select_indefinite_article("SQL"), "an");
    assert_eq!(select_indefinite_article("HTML"), "an");
    assert_eq!(select_indefinite_article("URL"), "a");
    assert_eq!(select_indefinite_article("USB"), "a");
    assert_eq!(select_indefinite_article("8"), "an");
    assert_eq!(select_indefinite_article("11"), "an");
    assert_eq!(select_indefinite_article("1"), "a");

    let cfg = GrammarRuleConfig::default();
    let diags = check_grammar_rules("A honest MBA student opened an URL in a hour.", &cfg);
    let art: Vec<&str> = diags
        .iter()
        .filter(|d| d.category == GrammarCategory::ArticlePhonetics)
        .filter_map(|d| d.suggestions.first().map(String::as_str))
        .collect();
    assert_eq!(art, vec!["An", "a", "an"]);
}

#[test]
fn grammar_repeated_words_respects_valid_repeat_exceptions() {
    let cfg = GrammarRuleConfig::default();
    let diags = check_grammar_rules(
        "She had had enough, and he knew that that works. The the error appeared.",
        &cfg,
    );
    let reps: Vec<&str> = diags
        .iter()
        .filter(|d| d.category == GrammarCategory::RepeatedWord)
        .filter_map(|d| d.suggestions.first().map(String::as_str))
        .collect();
    assert_eq!(reps, vec!["The"]);
}

#[test]
fn grammar_passive_voice_and_wordiness_hints() {
    let cfg = GrammarRuleConfig::default();
    let diags = check_grammar_rules(
        "The report was carefully written in order to explain the end result. She was tired.",
        &cfg,
    );
    assert!(diags
        .iter()
        .any(|d| d.category == GrammarCategory::PassiveVoice
            && d.message.contains("was carefully written")));
    assert!(!diags
        .iter()
        .any(|d| d.category == GrammarCategory::PassiveVoice && d.message.contains("was tired")));
    let wordy: Vec<&str> = diags
        .iter()
        .filter(|d| d.category == GrammarCategory::Wordiness)
        .filter_map(|d| d.suggestions.first().map(String::as_str))
        .collect();
    assert_eq!(wordy, vec!["to", "result"]);
}

#[test]
fn grammar_punctuation_and_quote_balance_verifier() {
    let cfg = GrammarRuleConfig::default();
    assert!(
        check_grammar_rules("Valid (nested [brackets] and \"quotes\") work.", &cfg)
            .iter()
            .all(|d| d.category != GrammarCategory::PunctuationBalance)
    );
    let bad = check_grammar_rules("Broken ([crossing)] and \"unclosed quote", &cfg);
    let rules: Vec<&str> = bad
        .iter()
        .filter(|d| d.category == GrammarCategory::PunctuationBalance)
        .map(|d| d.rule_id)
        .collect();
    assert!(rules.contains(&"EN_MISMATCHED_DELIMITER"));
    assert!(rules.contains(&"EN_UNMATCHED_CLOSER"));
    assert!(rules.contains(&"EN_UNCLOSED_QUOTE"));
}

#[test]
fn grammar_capitalization_abbreviations_and_sentence_splitter() {
    let cfg = GrammarRuleConfig::default();
    let text = "hello world. Dr. Smith measured 3.14 meters. next sentence!Done.";
    let diags = check_grammar_rules(text, &cfg);
    let cap_sugs: Vec<&str> = diags
        .iter()
        .filter(|d| d.rule_id == "EN_SENTENCE_CAP")
        .filter_map(|d| d.suggestions.first().map(String::as_str))
        .collect();
    assert_eq!(cap_sugs, vec!["Hello", "Next"]);

    let sentences = split_sentences("Dr. Smith arrived at 3.14 p.m. Next sentence follows.");
    assert_eq!(sentences.len(), 2);
}

#[test]
fn grammar_confusables_and_double_negatives() {
    let cfg = GrammarRuleConfig::default();
    let diags = check_grammar_rules(
        "This is better then before. Their is a bug. Your welcome! It's own value. We don't know nothing.",
        &cfg,
    );
    assert!(diags.iter().any(|d| d.rule_id == "EN_CONF_THAN_THEN"));
    assert!(diags
        .iter()
        .any(|d| d.rule_id == "EN_CONF_HOMOPHONE" && d.suggestions == vec!["There"]));
    assert!(diags
        .iter()
        .any(|d| d.rule_id == "EN_CONF_HOMOPHONE" && d.suggestions == vec!["You're"]));
    assert!(diags
        .iter()
        .any(|d| d.rule_id == "EN_CONF_HOMOPHONE" && d.suggestions == vec!["Its"]));
    assert!(diags
        .iter()
        .any(|d| d.category == GrammarCategory::DoubleNegative));
}

#[test]
fn korean_jamo_nfd_nfc_roundtrip_and_chosung_search() {
    let original = "한글 문서 엔진 2026!";
    let nfd = decompose_hangul_nfd(original);
    assert!(nfd.chars().count() > original.chars().count());
    assert_eq!(compose_hangul_nfc(&nfd), original);

    assert_eq!(decompose_to_compat_jamo("한글"), "ㅎㅏㄴㄱㅡㄹ");
    assert_eq!(extract_chosung("대한민국 문서"), "ㄷㅎㅁㄱ ㅁㅅ");
    assert!(matches_chosung("대한민국 문서 편집기", "ㅁㅅ ㅍㅈㄱ"));
    assert!(!matches_chosung("대한민국", "ㅂㅈ"));
}

#[test]
fn korean_batchim_phonology_covers_all_six_assimilation_rules() {
    assert_eq!(pronounce_korean("굳이"), "구지");
    assert_eq!(pronounce_korean("같이"), "가치");
    assert!(analyze_phonology("굳이")
        .iter()
        .any(|e| e.rule == PhonologicalRuleKind::Palatalization));

    assert_eq!(pronounce_korean("신라"), "실라");
    assert_eq!(pronounce_korean("설날"), "설랄");
    assert!(analyze_phonology("신라")
        .iter()
        .any(|e| e.rule == PhonologicalRuleKind::Liquidization));

    assert_eq!(pronounce_korean("국물"), "궁물");
    assert_eq!(pronounce_korean("종로"), "종노");
    assert_eq!(pronounce_korean("협력"), "혐녁");
    assert!(analyze_phonology("국물")
        .iter()
        .any(|e| e.rule == PhonologicalRuleKind::Nasalization));

    assert_eq!(pronounce_korean("좋고"), "조코");
    assert_eq!(pronounce_korean("축하"), "추카");
    assert!(analyze_phonology("좋고")
        .iter()
        .any(|e| e.rule == PhonologicalRuleKind::Aspiration));

    assert_eq!(pronounce_korean("국밥"), "국빱");
    assert!(analyze_phonology("국밥")
        .iter()
        .any(|e| e.rule == PhonologicalRuleKind::Tensification));

    assert_eq!(pronounce_korean("음악"), "으막");
    assert!(analyze_phonology("음악")
        .iter()
        .any(|e| e.rule == PhonologicalRuleKind::Liaison));
}

#[test]
fn korean_complete_josa_harmony_including_rieul_exception_and_acronyms() {
    assert_eq!(attach_josa("서울", JosaPair::EuroRo), "서울로");
    assert_eq!(attach_josa("파일", JosaPair::EuroRo), "파일로");
    assert_eq!(attach_josa("집", JosaPair::EuroRo), "집으로");
    assert_eq!(attach_josa("사과", JosaPair::EuroRo), "사과로");
    assert_eq!(attach_josa("HTML", JosaPair::EuroRo), "HTML로");
    assert_eq!(attach_josa("JSON", JosaPair::EulReul), "JSON을");
    assert_eq!(attach_josa("API", JosaPair::EunNeun), "API는");
    assert_eq!(attach_josa("민수", JosaPair::AYa), "민수야");
    assert_eq!(attach_josa("철수", JosaPair::IrangRang), "철수랑");
    assert_eq!(attach_josa("학생", JosaPair::IraRa), "학생이라");
    assert_eq!(attach_josa("사과", JosaPair::IeyoYeyo), "사과예요");
    assert_eq!(attach_josa("책", JosaPair::IeyoYeyo), "책이에요");

    let bad = verify_josa("서울", "으로");
    assert!(bad
        .as_ref()
        .is_some_and(|v| !v.is_valid && v.expected == "로"));
    let ok = verify_josa("서울", "로");
    assert!(ok.as_ref().is_some_and(|v| v.is_valid));
}

#[test]
fn korean_bound_noun_and_auxiliary_verb_spacing_analyzer() {
    let text = "할수있다 갈때 알줄 먹을뿐 한만큼 하는대로 한지 가는데 알바 할따름 먹을것 해야한다 먹어보다 그때 이것 그대로 할수록";
    let issues = analyze_korean_text(text);
    let bound_repls: Vec<&str> = issues
        .iter()
        .filter(|i| i.kind == KoreanLinguisticKind::BoundNounSpacing)
        .map(|i| i.replacement.as_str())
        .collect();
    for expected in [
        "할 수있다",
        "갈 때",
        "알 줄",
        "먹을 뿐",
        "한 만큼",
        "하는 대로",
        "한 지",
        "가는 데",
        "알 바",
        "할 따름",
        "먹을 것",
    ] {
        assert!(
            bound_repls.contains(&expected),
            "missing bound noun spacing {}",
            expected
        );
    }
    assert!(!bound_repls.iter().any(|r| r.contains("그 때")
        || r.contains("이 것")
        || r.contains("그 대로")
        || r.contains("할 수록")));
    assert!(issues
        .iter()
        .any(|i| i.kind == KoreanLinguisticKind::AuxiliaryVerbSpacing
            && i.replacement == "해야 한다"));
    assert!(issues
        .iter()
        .any(|i| i.kind == KoreanLinguisticKind::AuxiliaryVerbSpacing
            && i.replacement == "먹어 보다"));
}

#[test]
fn korean_confusable_orthography_covers_all_seven_pairs() {
    let text = "안되요. 않 가고 먹지 안다. 무엇이던지 학생으로써 도구로서 정답을 맞추다 시간을 맞히다 어떡해 해? 이제 어떻게? 왠일 웬지";
    let issues = analyze_korean_text(text);
    let ids: Vec<&str> = issues.iter().map(|i| i.rule_id).collect();
    for expected_id in [
        "KO_CONF_DOE_DWAE",
        "KO_CONF_AN_ANH",
        "KO_CONF_DEUN_DEON",
        "KO_CONF_ROSEO_ROSSEO",
        "KO_CONF_MATCHU_MATHI",
        "KO_CONF_EOTTEOK",
        "KO_CONF_WEN_WAEN",
    ] {
        assert!(
            ids.contains(&expected_id),
            "missing confusable rule {}",
            expected_id
        );
    }
}

#[test]
fn proof_engine_bridges_deep_english_and_korean_analyzers() {
    let engine = ProofEngine::new();
    let en = engine.check_english_rules("A hour passed.", &GrammarRuleConfig::default());
    assert!(en.iter().any(|d| d.rule_id == "EN_PHONETIC_ARTICLE"));

    let ko = engine.check_korean_deep("서울으로 출발해야한다.");
    assert!(ko
        .iter()
        .any(|i| i.kind == KoreanLinguisticKind::JosaHarmony && i.replacement == "로"));
    assert!(ko
        .iter()
        .any(|i| i.kind == KoreanLinguisticKind::AuxiliaryVerbSpacing));
}
