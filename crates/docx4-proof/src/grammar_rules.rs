// SPDX-License-Identifier: MIT OR Apache-2.0
//! Deep English rule-based grammar engine: subject-verb agreement (pronouns, collective and
//! compound subjects), phonetic `a`/`an` article selection (silent-`h`, `/ju:/` glides, `one`,
//! acronyms, numbers), repeated-word detection with valid-repeat exceptions, passive-voice and
//! wordiness hints, paired punctuation/quote/bracket balance, and sentence capitalization checks.

use crate::tokenize_words;

/// Severity level for an English grammar or style diagnostic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GrammarSeverity {
    Error,
    Warning,
    Style,
}

/// Functional category of an English grammar diagnostic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GrammarCategory {
    SubjectVerbAgreement,
    ArticlePhonetics,
    RepeatedWord,
    PassiveVoice,
    Wordiness,
    PunctuationBalance,
    Capitalization,
    ConfusableWord,
    DoubleNegative,
}

/// Structured diagnostic produced by `check_grammar_rules`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrammarDiagnostic {
    pub category: GrammarCategory,
    pub severity: GrammarSeverity,
    pub byte_start: usize,
    pub byte_end: usize,
    pub rule_id: &'static str,
    pub message: String,
    pub suggestions: Vec<String>,
}

/// Toggleable configuration for the English rule-based grammar engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GrammarRuleConfig {
    pub check_sv_agreement: bool,
    pub check_articles: bool,
    pub check_repeated_words: bool,
    pub check_passive_voice: bool,
    pub check_wordiness: bool,
    pub check_punctuation_balance: bool,
    pub check_capitalization: bool,
    pub check_confusables: bool,
    pub check_double_negatives: bool,
}

impl Default for GrammarRuleConfig {
    fn default() -> Self {
        Self {
            check_sv_agreement: true,
            check_articles: true,
            check_repeated_words: true,
            check_passive_voice: true,
            check_wordiness: true,
            check_punctuation_balance: true,
            check_capitalization: true,
            check_confusables: true,
            check_double_negatives: true,
        }
    }
}

/// Runs all enabled English grammar and mechanics rules over `text`.
pub fn check_grammar_rules(text: &str, config: &GrammarRuleConfig) -> Vec<GrammarDiagnostic> {
    let tokens = tokenize_words(text);
    let mut out = Vec::new();
    if config.check_sv_agreement {
        check_subject_verb_agreement(text, &tokens, &mut out);
    }
    if config.check_articles {
        check_article_phonetics(text, &tokens, &mut out);
    }
    if config.check_repeated_words {
        check_repeated_words(text, &tokens, &mut out);
    }
    if config.check_passive_voice {
        check_passive_voice(text, &tokens, &mut out);
    }
    if config.check_wordiness {
        check_wordiness(text, &tokens, &mut out);
    }
    if config.check_punctuation_balance {
        check_punctuation_balance(text, &mut out);
    }
    if config.check_capitalization {
        check_sentence_capitalization(text, &tokens, &mut out);
    }
    if config.check_confusables {
        check_contextual_confusables(text, &tokens, &mut out);
    }
    if config.check_double_negatives {
        check_double_negatives(text, &tokens, &mut out);
    }
    out.sort_by_key(|d| (d.byte_start, d.byte_end));
    out
}

/// Selects `"a"` or `"an"` according to English phonetic onset rules.
pub fn select_indefinite_article(next_word: &str) -> &'static str {
    if has_vowel_phonetic_onset(next_word) {
        "an"
    } else {
        "a"
    }
}

/// Returns true when `word` begins with a vowel sound in standard English pronunciation.
pub fn has_vowel_phonetic_onset(word: &str) -> bool {
    let trimmed = word.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '-');
    if trimmed.is_empty() {
        return false;
    }
    if trimmed.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        return number_starts_with_vowel_sound(trimmed);
    }
    if let Some(acronym_vowel) = classify_acronym_onset(trimmed) {
        return acronym_vowel;
    }
    let low = trimmed.to_ascii_lowercase();
    if is_silent_h_word(&low) {
        return true;
    }
    if is_consonant_sound_vowel_letter(&low) {
        return false;
    }
    matches!(
        low.chars().next().unwrap_or('b'),
        'a' | 'e' | 'i' | 'o' | 'u'
    )
}

fn number_starts_with_vowel_sound(tok: &str) -> bool {
    let digits: String = tok.chars().take_while(|c| c.is_ascii_digit()).collect();
    matches!(digits.as_str(), "8" | "11" | "18")
        || (digits.starts_with('8') && matches!(digits.len(), 2 | 3))
}

fn classify_acronym_onset(tok: &str) -> Option<bool> {
    let alpha: String = tok.chars().filter(|c| c.is_ascii_alphabetic()).collect();
    if alpha.len() < 2 || !alpha.chars().all(|c| c.is_ascii_uppercase()) {
        return None;
    }
    const CONSONANT_ACRONYMS: [&str; 12] = [
        "URL", "USB", "UUID", "USA", "UNI", "UEFA", "NASA", "NATO", "RAM", "ROM", "USER", "YAML",
    ];
    if CONSONANT_ACRONYMS.contains(&alpha.as_str()) {
        return Some(false);
    }
    let first = alpha.chars().next().unwrap_or('B');
    Some(matches!(
        first,
        'A' | 'E' | 'F' | 'H' | 'I' | 'L' | 'M' | 'N' | 'O' | 'R' | 'S' | 'X'
    ))
}

fn is_silent_h_word(low: &str) -> bool {
    const SILENT_H: [&str; 10] = [
        "hour", "honest", "honor", "honour", "heir", "herb", "homage", "hors", "haute", "heirloom",
    ];
    SILENT_H.iter().any(|&p| low.starts_with(p))
}

fn is_consonant_sound_vowel_letter(low: &str) -> bool {
    if low == "one" || low == "once" || low.starts_with("one-") || low.starts_with("ouija") {
        return true;
    }
    const YU_PREFIXES: [&str; 22] = [
        "univers", "uniqu", "unif", "union", "unit", "unilat", "unicorn", "unison", "usag", "use",
        "usual", "usurp", "utens", "uter", "util", "utop", "eul", "eup", "eur", "ukulele",
        "uranium", "urolog",
    ];
    low == "ewe" || low == "ewes" || YU_PREFIXES.iter().any(|&p| low.starts_with(p))
}

fn check_article_phonetics(
    text: &str,
    tokens: &[(usize, usize, &str)],
    out: &mut Vec<GrammarDiagnostic>,
) {
    for idx in 0..tokens.len().saturating_sub(1) {
        let ((s0, e0, w0), (s1, _, w1)) = (tokens[idx], tokens[idx + 1]);
        if !only_whitespace(&text[e0..s1]) {
            continue;
        }
        let l0 = w0.to_ascii_lowercase();
        if l0 != "a" && l0 != "an" {
            continue;
        }
        let expected = select_indefinite_article(w1);
        if l0 != expected {
            let suggestion = preserve_article_case(w0, expected);
            out.push(diag(
                GrammarCategory::ArticlePhonetics,
                GrammarSeverity::Error,
                s0,
                e0,
                "EN_PHONETIC_ARTICLE",
                format!(
                    "Use '{}' before '{}' based on pronunciation",
                    suggestion, w1
                ),
                vec![suggestion],
            ));
        }
    }
}

fn preserve_article_case(original: &str, expected: &str) -> String {
    if original.chars().next().is_some_and(|c| c.is_uppercase()) {
        let mut chars = expected.chars();
        chars
            .next()
            .map(|c| c.to_uppercase().collect::<String>() + chars.as_str())
            .unwrap_or_default()
    } else {
        expected.to_string()
    }
}

fn check_subject_verb_agreement(
    text: &str,
    tokens: &[(usize, usize, &str)],
    out: &mut Vec<GrammarDiagnostic>,
) {
    for idx in 0..tokens.len().saturating_sub(1) {
        let ((_, e0, w0), (s1, e1, w1)) = (tokens[idx], tokens[idx + 1]);
        if !only_whitespace(&text[e0..s1]) {
            continue;
        }
        let (l0, l1) = (w0.to_ascii_lowercase(), w1.to_ascii_lowercase());
        if let Some((msg, repl)) = check_pronoun_verb_pair(&l0, &l1) {
            out.push(diag(
                GrammarCategory::SubjectVerbAgreement,
                GrammarSeverity::Error,
                s1,
                e1,
                "EN_SV_PRONOUN",
                msg.to_string(),
                vec![repl.to_string()],
            ));
            continue;
        }
        check_collective_noun(tokens, idx, &l0, &l1, out);
        check_compound_subject(text, tokens, idx, &l0, &l1, out);
    }
}

fn check_pronoun_verb_pair(subj: &str, verb: &str) -> Option<(&'static str, &'static str)> {
    const SINGULAR: [&str; 12] = [
        "he",
        "she",
        "it",
        "everyone",
        "everybody",
        "someone",
        "somebody",
        "anyone",
        "anybody",
        "nobody",
        "each",
        "neither",
    ];
    const PLURAL: [&str; 6] = ["we", "they", "you", "both", "few", "several"];
    if SINGULAR.contains(&subj) {
        return match verb {
            "are" => Some(("Singular subject requires 'is'", "is")),
            "were" => Some(("Singular subject requires 'was'", "was")),
            "have" => Some(("Singular subject requires 'has'", "has")),
            "do" => Some(("Singular subject requires 'does'", "does")),
            "don't" => Some(("Singular subject requires 'doesn't'", "doesn't")),
            "go" => Some(("Singular subject requires 'goes'", "goes")),
            _ => None,
        };
    }
    if PLURAL.contains(&subj) {
        return match verb {
            "is" => Some(("Plural subject requires 'are'", "are")),
            "was" => Some(("Plural subject requires 'were'", "were")),
            "has" => Some(("Plural subject requires 'have'", "have")),
            "does" => Some(("Plural subject requires 'do'", "do")),
            "doesn't" => Some(("Plural subject requires 'don't'", "don't")),
            "goes" => Some(("Plural subject requires 'go'", "go")),
            _ => None,
        };
    }
    if subj == "i" {
        return match verb {
            "is" | "are" => Some(("First-person singular 'I' requires 'am'", "am")),
            "has" => Some(("First-person singular 'I' requires 'have'", "have")),
            "does" => Some(("First-person singular 'I' requires 'do'", "do")),
            "doesn't" => Some(("First-person singular 'I' requires 'don't'", "don't")),
            _ => None,
        };
    }
    None
}

fn check_collective_noun(
    tokens: &[(usize, usize, &str)],
    idx: usize,
    l0: &str,
    l1: &str,
    out: &mut Vec<GrammarDiagnostic>,
) {
    const COLLECTIVES: [&str; 10] = [
        "team",
        "committee",
        "family",
        "group",
        "jury",
        "audience",
        "crowd",
        "council",
        "board",
        "company",
    ];
    let has_det = idx.checked_sub(1).is_some_and(|p| {
        matches!(
            tokens[p].2.to_ascii_lowercase().as_str(),
            "the" | "this" | "our" | "my" | "a"
        )
    });
    if !COLLECTIVES.contains(&l0) || !has_det {
        return;
    }
    let fix = match l1 {
        "are" => Some("is"),
        "were" => Some("was"),
        "have" => Some("has"),
        _ => None,
    };
    if let Some(repl) = fix {
        let (s1, e1, _) = tokens[idx + 1];
        out.push(diag(
            GrammarCategory::SubjectVerbAgreement,
            GrammarSeverity::Warning,
            s1,
            e1,
            "EN_SV_COLLECTIVE",
            format!(
                "Collective noun '{}' typically takes singular '{}'",
                tokens[idx].2, repl
            ),
            vec![repl.to_string()],
        ));
    }
}

fn check_compound_subject(
    text: &str,
    tokens: &[(usize, usize, &str)],
    idx: usize,
    l0: &str,
    l1: &str,
    out: &mut Vec<GrammarDiagnostic>,
) {
    if l1 != "and" || idx + 3 >= tokens.len() {
        return;
    }
    let ((_, e0, w0), (s1, e1, _), (s2, e2, w2), (s3, e3, w3)) = (
        tokens[idx],
        tokens[idx + 1],
        tokens[idx + 2],
        tokens[idx + 3],
    );
    let l2 = w2.to_ascii_lowercase();
    if !only_whitespace(&text[e0..s1])
        || !only_whitespace(&text[e1..s2])
        || !only_whitespace(&text[e2..s3])
        || is_idiomatic_singular_pair(l0, &l2)
        || is_non_subject_word(l0)
        || is_non_subject_word(&l2)
    {
        return;
    }
    let fix = match w3.to_ascii_lowercase().as_str() {
        "is" => Some("are"),
        "was" => Some("were"),
        "has" => Some("have"),
        "does" => Some("do"),
        _ => None,
    };
    if let Some(repl) = fix {
        out.push(diag(
            GrammarCategory::SubjectVerbAgreement,
            GrammarSeverity::Error,
            s3,
            e3,
            "EN_SV_COMPOUND",
            format!(
                "Compound subject '{} and {}' requires plural '{}'",
                w0, w2, repl
            ),
            vec![repl.to_string()],
        ));
    }
}

fn is_idiomatic_singular_pair(a: &str, b: &str) -> bool {
    matches!(
        (a, b),
        ("bread", "butter")
            | ("mac", "cheese")
            | ("salt", "pepper")
            | ("research", "development")
            | ("supply", "demand")
            | ("trial", "error")
            | ("bacon", "eggs")
    )
}

fn is_non_subject_word(w: &str) -> bool {
    matches!(
        w,
        "a" | "an"
            | "the"
            | "in"
            | "on"
            | "at"
            | "to"
            | "for"
            | "of"
            | "with"
            | "by"
            | "from"
            | "or"
            | "but"
            | "if"
            | "that"
            | "which"
            | "who"
            | "when"
            | "where"
            | "as"
    )
}

fn check_repeated_words(
    text: &str,
    tokens: &[(usize, usize, &str)],
    out: &mut Vec<GrammarDiagnostic>,
) {
    const VALID_REPEATS: [&str; 9] = [
        "had", "that", "can", "very", "ha", "bye", "so", "no", "buffalo",
    ];
    for idx in 0..tokens.len().saturating_sub(1) {
        let ((s0, e0, w0), (s1, e1, w1)) = (tokens[idx], tokens[idx + 1]);
        if !only_whitespace(&text[e0..s1]) {
            continue;
        }
        let l0 = w0.to_ascii_lowercase();
        if l0 == w1.to_ascii_lowercase()
            && l0.chars().all(|c| c.is_ascii_alphabetic())
            && !VALID_REPEATS.contains(&l0.as_str())
        {
            out.push(diag(
                GrammarCategory::RepeatedWord,
                GrammarSeverity::Warning,
                s0,
                e1,
                "EN_REPEATED_WORD",
                format!("Duplicate consecutive word '{}'", w1),
                vec![w0.to_string()],
            ));
        }
    }
}

fn check_passive_voice(
    text: &str,
    tokens: &[(usize, usize, &str)],
    out: &mut Vec<GrammarDiagnostic>,
) {
    for idx in 0..tokens.len().saturating_sub(1) {
        let (s0, e0, w0) = tokens[idx];
        if !matches!(
            w0.to_ascii_lowercase().as_str(),
            "am" | "is" | "are" | "was" | "were" | "be" | "been" | "being"
        ) {
            continue;
        }
        let (mut prev_end, mut cand, mut p_idx) = (e0, tokens[idx + 1], idx + 1);
        if !only_whitespace(&text[prev_end..cand.0]) {
            continue;
        }
        if is_passive_adverb(&cand.2.to_ascii_lowercase()) && p_idx + 1 < tokens.len() {
            prev_end = cand.1;
            p_idx += 1;
            cand = tokens[p_idx];
            if !only_whitespace(&text[prev_end..cand.0]) {
                continue;
            }
        }
        if is_past_participle(&cand.2.to_ascii_lowercase()) {
            out.push(diag(
                GrammarCategory::PassiveVoice,
                GrammarSeverity::Style,
                s0,
                cand.1,
                "EN_PASSIVE_VOICE",
                format!(
                    "Passive voice ('{}'); consider active phrasing",
                    &text[s0..cand.1]
                ),
                Vec::new(),
            ));
        }
    }
}

fn is_passive_adverb(word: &str) -> bool {
    matches!(
        word,
        "not" | "never" | "always" | "often" | "already" | "still" | "just"
    ) || (word.len() > 4 && word.ends_with("ly"))
}

fn is_past_participle(word: &str) -> bool {
    const ADJECTIVES: [&str; 16] = [
        "tired",
        "excited",
        "interested",
        "pleased",
        "worried",
        "bored",
        "married",
        "located",
        "based",
        "related",
        "prepared",
        "finished",
        "closed",
        "crowded",
        "confused",
        "scared",
    ];
    if ADJECTIVES.contains(&word) {
        return false;
    }
    const IRREGULAR: [&str; 36] = [
        "written",
        "done",
        "made",
        "taken",
        "given",
        "seen",
        "known",
        "shown",
        "built",
        "sent",
        "found",
        "held",
        "kept",
        "left",
        "told",
        "brought",
        "caught",
        "taught",
        "thought",
        "bought",
        "chosen",
        "broken",
        "spoken",
        "driven",
        "eaten",
        "fallen",
        "forgotten",
        "frozen",
        "hidden",
        "ridden",
        "risen",
        "shaken",
        "stolen",
        "drawn",
        "grown",
        "thrown",
    ];
    IRREGULAR.contains(&word)
        || (word.len() >= 5
            && word.ends_with("ed")
            && word.chars().all(|c| c.is_ascii_alphabetic()))
}

fn check_wordiness(text: &str, tokens: &[(usize, usize, &str)], out: &mut Vec<GrammarDiagnostic>) {
    const WORDY: [(&[&str], &str); 14] = [
        (&["due", "to", "the", "fact", "that"], "because"),
        (&["at", "this", "point", "in", "time"], "now"),
        (&["for", "the", "purpose", "of"], "for"),
        (&["in", "the", "event", "that"], "if"),
        (&["a", "large", "number", "of"], "many"),
        (&["has", "the", "ability", "to"], "can"),
        (&["in", "close", "proximity", "to"], "near"),
        (&["take", "into", "consideration"], "consider"),
        (&["in", "order", "to"], "to"),
        (&["with", "regard", "to"], "about"),
        (&["each", "and", "every"], "each"),
        (&["prior", "to"], "before"),
        (&["past", "history"], "history"),
        (&["end", "result"], "result"),
    ];
    for idx in 0..tokens.len() {
        for &(phrase, concise) in &WORDY {
            if matches_phrase(text, tokens, idx, phrase) {
                let (b0, b1) = (tokens[idx].0, tokens[idx + phrase.len() - 1].1);
                out.push(diag(
                    GrammarCategory::Wordiness,
                    GrammarSeverity::Style,
                    b0,
                    b1,
                    "EN_WORDINESS",
                    format!("Wordy phrase '{}'; consider '{}'", &text[b0..b1], concise),
                    vec![concise.to_string()],
                ));
                break;
            }
        }
    }
}

fn matches_phrase(
    text: &str,
    tokens: &[(usize, usize, &str)],
    start: usize,
    phrase: &[&str],
) -> bool {
    if start + phrase.len() > tokens.len() {
        return false;
    }
    for (o, &exp) in phrase.iter().enumerate() {
        if !tokens[start + o].2.eq_ignore_ascii_case(exp) {
            return false;
        }
        if o > 0 && !only_whitespace(&text[tokens[start + o - 1].1..tokens[start + o].0]) {
            return false;
        }
    }
    true
}

fn check_punctuation_balance(text: &str, out: &mut Vec<GrammarDiagnostic>) {
    let (mut stack, mut open_quote): (Vec<(char, usize)>, Option<usize>) = (Vec::new(), None);
    for (idx, ch) in text.char_indices() {
        if ch == '"' {
            open_quote = if open_quote.is_some() {
                None
            } else {
                Some(idx)
            };
        } else if matches!(ch, '(' | '[' | '{' | '“' | '«') {
            stack.push((ch, idx));
        } else if let Some(exp) = matching_opener(ch) {
            handle_closer(&mut stack, ch, exp, idx, out);
        }
    }
    for (open_ch, pos) in stack {
        out.push(diag(
            GrammarCategory::PunctuationBalance,
            GrammarSeverity::Error,
            pos,
            pos + open_ch.len_utf8(),
            "EN_UNCLOSED_DELIMITER",
            format!("Unclosed delimiter '{}'", open_ch),
            vec![matching_closer(open_ch).to_string()],
        ));
    }
    if let Some(pos) = open_quote {
        out.push(diag(
            GrammarCategory::PunctuationBalance,
            GrammarSeverity::Error,
            pos,
            pos + 1,
            "EN_UNCLOSED_QUOTE",
            "Unclosed double quotation mark '\"'".to_string(),
            vec!["\"".to_string()],
        ));
    }
}

fn handle_closer(
    stack: &mut Vec<(char, usize)>,
    close_ch: char,
    exp: char,
    byte_idx: usize,
    out: &mut Vec<GrammarDiagnostic>,
) {
    if stack.last().is_some_and(|&(c, _)| c == exp) {
        stack.pop();
        return;
    }
    if let Some(pos) = stack.iter().rposition(|&(c, _)| c == exp) {
        let (uc, up) = stack[stack.len() - 1];
        out.push(diag(
            GrammarCategory::PunctuationBalance,
            GrammarSeverity::Error,
            up,
            up + uc.len_utf8(),
            "EN_MISMATCHED_DELIMITER",
            format!("Mismatched delimiter '{}' closed before '{}'", close_ch, uc),
            vec![matching_closer(uc).to_string()],
        ));
        stack.truncate(pos);
        return;
    }
    out.push(diag(
        GrammarCategory::PunctuationBalance,
        GrammarSeverity::Error,
        byte_idx,
        byte_idx + close_ch.len_utf8(),
        "EN_UNMATCHED_CLOSER",
        format!("Unexpected closing delimiter '{}'", close_ch),
        Vec::new(),
    ));
}

fn matching_opener(c: char) -> Option<char> {
    match c {
        ')' => Some('('),
        ']' => Some('['),
        '}' => Some('{'),
        '”' => Some('“'),
        '»' => Some('«'),
        _ => None,
    }
}

fn matching_closer(o: char) -> char {
    match o {
        '(' => ')',
        '[' => ']',
        '{' => '}',
        '“' => '”',
        '«' => '»',
        _ => o,
    }
}

fn check_sentence_capitalization(
    text: &str,
    tokens: &[(usize, usize, &str)],
    out: &mut Vec<GrammarDiagnostic>,
) {
    if tokens.is_empty() {
        return;
    }
    flag_lowercase_start(tokens[0], out);
    for idx in 0..tokens.len().saturating_sub(1) {
        let ((_, e0, w0), (s1, _, _)) = (tokens[idx], tokens[idx + 1]);
        let between = &text[e0..s1];
        if !has_terminal_boundary(between, w0) {
            continue;
        }
        if !between.chars().any(|c| c.is_whitespace()) && between.starts_with('.') {
            out.push(diag(
                GrammarCategory::Capitalization,
                GrammarSeverity::Warning,
                e0,
                s1,
                "EN_SENTENCE_SPACE",
                "Missing space after sentence-ending punctuation".to_string(),
                vec![format!("{} ", between)],
            ));
        }
        flag_lowercase_start(tokens[idx + 1], out);
    }
}

fn flag_lowercase_start(
    (start, end, word): (usize, usize, &str),
    out: &mut Vec<GrammarDiagnostic>,
) {
    if word.chars().next().is_some_and(|c| c.is_ascii_lowercase()) {
        let mut chars = word.chars();
        let cap = chars
            .next()
            .map(|c| c.to_ascii_uppercase().to_string() + chars.as_str())
            .unwrap_or_else(|| word.to_string());
        out.push(diag(
            GrammarCategory::Capitalization,
            GrammarSeverity::Error,
            start,
            end,
            "EN_SENTENCE_CAP",
            format!("Sentence should begin with a capital letter ('{}')", cap),
            vec![cap],
        ));
    }
}

fn has_terminal_boundary(between: &str, prev_word: &str) -> bool {
    const ABBREVS: [&str; 17] = [
        "mr", "mrs", "ms", "dr", "prof", "sr", "jr", "inc", "ltd", "corp", "vs", "etc", "fig",
        "no", "st", "e", "i",
    ];
    if between.contains("...")
        || !(between.contains('.') || between.contains('!') || between.contains('?'))
    {
        return false;
    }
    if between.contains('.') && ABBREVS.contains(&prev_word.to_ascii_lowercase().as_str()) {
        return false;
    }
    if between == "." && prev_word.len() == 1 {
        return false;
    }
    !(prev_word.chars().all(|c| c.is_ascii_digit()) && between == ".")
}

fn only_whitespace(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_whitespace())
}

/// Splits `text` into sentence byte spans `(start, end, slice)` respecting abbreviations.
pub fn split_sentences(text: &str) -> Vec<(usize, usize, &str)> {
    let tokens = tokenize_words(text);
    if tokens.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut sent_start = tokens[0].0;
    for idx in 0..tokens.len().saturating_sub(1) {
        let ((_, e0, w0), (s1, _, _)) = (tokens[idx], tokens[idx + 1]);
        let between = &text[e0..s1];
        if has_terminal_boundary(between, w0) {
            let sent_end = e0 + terminal_punct_end(between);
            out.push((sent_start, sent_end, text[sent_start..sent_end].trim()));
            sent_start = s1;
        }
    }
    let tail_end = text.trim_end().len();
    if sent_start < tail_end {
        out.push((sent_start, tail_end, text[sent_start..tail_end].trim()));
    }
    out
}

fn terminal_punct_end(between: &str) -> usize {
    for (idx, ch) in between.char_indices() {
        if matches!(ch, '.' | '!' | '?') {
            return idx + ch.len_utf8();
        }
    }
    between.len()
}

fn check_contextual_confusables(
    text: &str,
    tokens: &[(usize, usize, &str)],
    out: &mut Vec<GrammarDiagnostic>,
) {
    for idx in 0..tokens.len().saturating_sub(1) {
        let ((s0, e0, w0), (s1, e1, w1)) = (tokens[idx], tokens[idx + 1]);
        if !only_whitespace(&text[e0..s1]) {
            continue;
        }
        let (l0, l1) = (w0.to_ascii_lowercase(), w1.to_ascii_lowercase());
        check_comparative_then(&l0, &l1, (s1, e1), out);
        check_possessive_contraction(&l0, &l1, (s0, e0, w0), out);
        check_affect_effect(&l0, &l1, (s1, e1), out);
    }
}

fn check_comparative_then(
    l0: &str,
    l1: &str,
    (s1, e1): (usize, usize),
    out: &mut Vec<GrammarDiagnostic>,
) {
    const COMPARATIVES: [&str; 16] = [
        "more", "less", "better", "worse", "rather", "other", "greater", "smaller", "larger",
        "faster", "slower", "higher", "lower", "older", "newer", "easier",
    ];
    if l1 == "then" && COMPARATIVES.contains(&l0) {
        out.push(diag(
            GrammarCategory::ConfusableWord,
            GrammarSeverity::Error,
            s1,
            e1,
            "EN_CONF_THAN_THEN",
            format!("Use comparative 'than' after '{}'", l0),
            vec!["than".to_string()],
        ));
    }
}

fn check_possessive_contraction(
    l0: &str,
    l1: &str,
    (s0, e0, w0): (usize, usize, &str),
    out: &mut Vec<GrammarDiagnostic>,
) {
    let replacement = match (l0, l1) {
        ("their", "is" | "are" | "was" | "were") => {
            Some(("there", "Use existential 'there' before 'be'"))
        }
        ("your", "welcome" | "going" | "not" | "right" | "wrong") => {
            Some(("you're", "Use contraction 'you're' ('you are')"))
        }
        ("you're", "house" | "car" | "book" | "name" | "team" | "work" | "document") => {
            Some(("your", "Use possessive 'your' before a noun"))
        }
        ("it's", "own") => Some(("its", "Use possessive 'its' before 'own'")),
        ("its", "been" | "not" | "going" | "clear" | "important") => {
            Some(("it's", "Use contraction 'it's' ('it is' / 'it has')"))
        }
        _ => None,
    };
    if let Some((repl, msg)) = replacement {
        let cased = preserve_article_case(w0, repl);
        out.push(diag(
            GrammarCategory::ConfusableWord,
            GrammarSeverity::Error,
            s0,
            e0,
            "EN_CONF_HOMOPHONE",
            msg.to_string(),
            vec![cased],
        ));
    }
}

fn check_affect_effect(
    l0: &str,
    l1: &str,
    (s1, e1): (usize, usize),
    out: &mut Vec<GrammarDiagnostic>,
) {
    if matches!(l0, "the" | "an" | "side" | "positive" | "negative") && l1 == "affect" {
        out.push(diag(
            GrammarCategory::ConfusableWord,
            GrammarSeverity::Warning,
            s1,
            e1,
            "EN_CONF_AFFECT_EFFECT",
            "Use noun 'effect' rather than verb 'affect' after a determiner/modifier".to_string(),
            vec!["effect".to_string()],
        ));
    } else if matches!(l0, "will" | "may" | "might" | "could" | "can" | "would") && l1 == "effect" {
        out.push(diag(
            GrammarCategory::ConfusableWord,
            GrammarSeverity::Warning,
            s1,
            e1,
            "EN_CONF_AFFECT_EFFECT",
            "Use verb 'affect' after modal auxiliary unless meaning 'bring about'".to_string(),
            vec!["affect".to_string()],
        ));
    }
}

fn check_double_negatives(
    text: &str,
    tokens: &[(usize, usize, &str)],
    out: &mut Vec<GrammarDiagnostic>,
) {
    const NEG_AUX: [&str; 12] = [
        "don't", "doesn't", "didn't", "can't", "cannot", "won't", "isn't", "aren't", "wasn't",
        "weren't", "haven't", "hasn't",
    ];
    const NEG_WORDS: [&str; 7] = [
        "nothing", "nobody", "nowhere", "neither", "none", "never", "no",
    ];
    for idx in 0..tokens.len() {
        let (s0, _, w0) = tokens[idx];
        if !NEG_AUX.contains(&w0.to_ascii_lowercase().as_str()) {
            continue;
        }
        let max_j = (idx + 3).min(tokens.len());
        for j in (idx + 1)..max_j {
            let between = &text[tokens[j - 1].1..tokens[j].0];
            if !only_whitespace(between) {
                break;
            }
            let lw = tokens[j].2.to_ascii_lowercase();
            if NEG_WORDS.contains(&lw.as_str()) {
                let sug = match lw.as_str() {
                    "nothing" => "anything",
                    "nobody" => "anybody",
                    "nowhere" => "anywhere",
                    "never" => "ever",
                    _ => "any",
                };
                out.push(diag(
                    GrammarCategory::DoubleNegative,
                    GrammarSeverity::Warning,
                    s0,
                    tokens[j].1,
                    "EN_DOUBLE_NEGATIVE",
                    format!(
                        "Double negative '{} ... {}'; consider '{}'",
                        w0, tokens[j].2, sug
                    ),
                    vec![sug.to_string()],
                ));
                break;
            }
        }
    }
}

fn diag(
    category: GrammarCategory,
    severity: GrammarSeverity,
    byte_start: usize,
    byte_end: usize,
    rule_id: &'static str,
    message: String,
    suggestions: Vec<String>,
) -> GrammarDiagnostic {
    GrammarDiagnostic {
        category,
        severity,
        byte_start,
        byte_end,
        rule_id,
        message,
        suggestions,
    }
}
