// SPDX-License-Identifier: MIT OR Apache-2.0
//! Offline English grammar & mechanics checker: immediate repeated words, phonetic `a`/`an`
//! onset validation (silent-`h`, `u-` `/ju:/` glides, `one-`, acronyms), modal+`of`, and agreement.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnglishGrammarIssue {
    pub byte_start: usize,
    pub byte_end: usize,
    pub rule_id: &'static str,
    pub message: String,
    pub replacement: String,
}

pub(crate) fn check_english_grammar(
    text: &str,
    tokens: &[(usize, usize, &str)],
) -> Vec<EnglishGrammarIssue> {
    let mut issues = Vec::new();
    if tokens.is_empty() {
        return issues;
    }

    for idx in 0..tokens.len().saturating_sub(1) {
        let (s0, e0, w0) = tokens[idx];
        let (s1, e1, w1) = tokens[idx + 1];
        let between = &text[e0..s1];
        if !between.chars().all(|c| c.is_whitespace()) {
            continue;
        }
        let l0 = w0.to_ascii_lowercase();
        let l1 = w1.to_ascii_lowercase();

        if l0 == l1
            && l0.chars().all(|c| c.is_ascii_alphabetic())
            && !matches!(l0.as_str(), "had" | "that")
        {
            issues.push(EnglishGrammarIssue {
                byte_start: s0,
                byte_end: e1,
                rule_id: "EN_REPEATED_WORD",
                message: format!("Repeated word '{}'", w1),
                replacement: w0.to_string(),
            });
            continue;
        }

        if (l0 == "a" || l0 == "an")
            && w1
                .chars()
                .next()
                .map(|c| c.is_ascii_alphabetic())
                .unwrap_or(false)
        {
            let needs_an = word_has_vowel_sound_onset(w1);
            if l0 == "a" && needs_an {
                let rep = if w0 == "A" { "An" } else { "an" };
                issues.push(EnglishGrammarIssue {
                    byte_start: s0,
                    byte_end: e0,
                    rule_id: "EN_ARTICLE_A_AN",
                    message: format!("Use '{}' before vowel-sound word '{}'", rep, w1),
                    replacement: rep.to_string(),
                });
            } else if l0 == "an" && !needs_an {
                let rep = if w0 == "An" || w0 == "AN" { "A" } else { "a" };
                issues.push(EnglishGrammarIssue {
                    byte_start: s0,
                    byte_end: e0,
                    rule_id: "EN_ARTICLE_A_AN",
                    message: format!("Use '{}' before consonant-sound word '{}'", rep, w1),
                    replacement: rep.to_string(),
                });
            }
        }

        if matches!(l0.as_str(), "could" | "should" | "would" | "must" | "might") && l1 == "of" {
            let next_is_verb = tokens
                .get(idx + 2)
                .map(|(_, _, w2)| {
                    let l2 = w2.to_ascii_lowercase();
                    l2 == "been"
                        || l2 == "had"
                        || l2 == "done"
                        || l2 == "gone"
                        || l2.ends_with("ed")
                        || l2.ends_with("en")
                })
                .unwrap_or(true);
            if next_is_verb {
                issues.push(EnglishGrammarIssue {
                    byte_start: s0,
                    byte_end: e1,
                    rule_id: "EN_MODAL_OF",
                    message: format!("Replace '{} of' with '{} have'", w0, w0),
                    replacement: format!("{} have", w0),
                });
            }
        }

        if matches!(l0.as_str(), "he" | "she" | "it") && l1 == "don't" {
            issues.push(EnglishGrammarIssue {
                byte_start: s1,
                byte_end: e1,
                rule_id: "EN_SV_AGREEMENT",
                message: "Third-person singular subject requires 'doesn't'".to_string(),
                replacement: "doesn't".to_string(),
            });
        } else if matches!(l0.as_str(), "they" | "we" | "you") && l1 == "was" {
            issues.push(EnglishGrammarIssue {
                byte_start: s1,
                byte_end: e1,
                rule_id: "EN_SV_AGREEMENT",
                message: "Plural/second-person subject requires 'were'".to_string(),
                replacement: "were".to_string(),
            });
        } else if l0 == "alot" {
            issues.push(EnglishGrammarIssue {
                byte_start: s0,
                byte_end: e0,
                rule_id: "EN_ALOT",
                message: "'alot' should be written as two words 'a lot'".to_string(),
                replacement: if w0.starts_with('A') {
                    "A lot".to_string()
                } else {
                    "a lot".to_string()
                },
            });
        }
    }
    issues
}

pub(crate) fn word_has_vowel_sound_onset(word: &str) -> bool {
    let clean: String = word
        .chars()
        .take_while(|c| c.is_ascii_alphabetic())
        .collect();
    if clean.is_empty() {
        return false;
    }
    let is_acronym = clean.len() >= 2 && clean.chars().all(|c| c.is_ascii_uppercase());
    if is_acronym
        && !matches!(
            clean.as_str(),
            "URL" | "UNI" | "USA" | "USB" | "UUID" | "USER"
        )
    {
        let first = clean.chars().next().unwrap_or(' ');
        return matches!(
            first,
            'A' | 'E' | 'F' | 'H' | 'I' | 'L' | 'M' | 'N' | 'O' | 'R' | 'S' | 'X'
        );
    }

    let low = clean.to_ascii_lowercase();
    for silent_h in ["hour", "honest", "honor", "honour", "heir", "herb"] {
        if low.starts_with(silent_h) {
            return true;
        }
    }
    if low == "one" || low.starts_with("one-") || low == "once" {
        return false;
    }
    for ju_glide in [
        "uni", "use", "usa", "usu", "util", "utens", "uter", "utop", "eul", "eup", "eur", "ewe",
    ] {
        if low.starts_with(ju_glide)
            && !low.starts_with("unim")
            && !low.starts_with("unin")
            && !low.starts_with("unid")
            && !low.starts_with("unif")
            || low.starts_with("uniform")
            || low.starts_with("unify")
            || low.starts_with("unifi")
        {
            return false;
        }
    }
    matches!(
        low.chars().next().unwrap_or('b'),
        'a' | 'e' | 'i' | 'o' | 'u'
    )
}
