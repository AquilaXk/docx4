// SPDX-License-Identifier: MIT OR Apache-2.0
//! Clean-room `#![forbid(unsafe_code)]` Offline Multi-Language Spellcheck, Hunspell Morphological
//! Affix & Compound Engine, Ranked Suggestions, `CUSTOM.DIC`, Frank Liang TeX Hyphenation,
//! English Grammar, and Korean Hangul Batchim Josa & Spacing Proofing (`docx4-proof`).

#![forbid(unsafe_code)]

pub mod affix;
pub mod compound;
pub mod custom_dic;
pub mod embedded_en_us;
pub mod fuzzy_suggest;
pub mod grammar_en;
pub mod grammar_rules;
pub mod hyphen_liang;
pub mod hyphen_trie;
pub mod korean;
pub mod korean_linguistics;
pub mod morph_analyzer;
pub mod pack_codec;
pub mod pack_store;
pub mod suggest;

use crate::custom_dic::CustomDictionary;
use crate::fuzzy_suggest::{FuzzySuggester, RankedSuggestion};
use crate::grammar_en::check_english_grammar;
use crate::grammar_rules::{check_grammar_rules, GrammarDiagnostic, GrammarRuleConfig};
use crate::hyphen_liang::Hyphenator;
use crate::hyphen_trie::{CompactHyphenTrie, SOFT_HYPHEN};
use crate::korean::{check_korean_paragraph, KoreanIssueKind};
use crate::korean_linguistics::{analyze_korean_text, KoreanLinguisticIssue};
use crate::morph_analyzer::{MorphAnalysis, MorphAnalyzer};
use crate::pack_codec::{
    apply_delta_patch_to_custom_dic, decode_pack_binary, CodecError, DeltaApplyReport,
    DictionaryDeltaPatch, DictionaryPack,
};
use crate::pack_store::LanguagePackStore;
use crate::suggest::suggest_corrections;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProofDiagnosticKind {
    Spelling,
    Grammar,
    KoreanJosa,
    KoreanSpacing,
    KoreanOrthography,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProofDiagnostic {
    pub kind: ProofDiagnosticKind,
    pub byte_start: usize,
    pub byte_end: usize,
    pub token: String,
    pub rule_id: &'static str,
    pub message: String,
    pub suggestions: Vec<String>,
}

pub struct ProofEngine {
    pub store: LanguagePackStore,
    pub custom_dic: CustomDictionary,
    pub hyphenator: Hyphenator,
    pub max_suggestions: usize,
    pub check_grammar: bool,
    pub check_korean: bool,
}

impl Default for ProofEngine {
    fn default() -> Self {
        Self {
            store: LanguagePackStore::default(),
            custom_dic: CustomDictionary::new(),
            hyphenator: Hyphenator::english_us(),
            max_suggestions: 5,
            check_grammar: true,
            check_korean: true,
        }
    }
}

impl ProofEngine {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn check_paragraph(&mut self, text: &str, locale: &str) -> Vec<ProofDiagnostic> {
        let mut out = Vec::new();
        let tokens = tokenize_words(text);
        let lid = locale_to_lcid(locale);

        if let Some(dict) = self.store.get_or_load(locale) {
            for &(b0, b1, tok) in &tokens {
                if should_skip_spell_token(text, b0, b1, tok) {
                    continue;
                }
                if self.custom_dic.contains(tok, Some(lid)) {
                    continue;
                }
                if !dict.check_word(tok) {
                    let suggestions = suggest_corrections(&dict, tok, self.max_suggestions);
                    out.push(ProofDiagnostic {
                        kind: ProofDiagnosticKind::Spelling,
                        byte_start: b0,
                        byte_end: b1,
                        token: tok.to_string(),
                        rule_id: "HUNSPELL_MISSPELL",
                        message: format!("Unknown or misspelled word '{}'", tok),
                        suggestions,
                    });
                }
            }
        }

        if self.check_grammar && locale.to_ascii_lowercase().starts_with("en") {
            for g in check_english_grammar(text, &tokens) {
                out.push(ProofDiagnostic {
                    kind: ProofDiagnosticKind::Grammar,
                    byte_start: g.byte_start,
                    byte_end: g.byte_end,
                    token: text[g.byte_start..g.byte_end].to_string(),
                    rule_id: g.rule_id,
                    message: g.message,
                    suggestions: vec![g.replacement],
                });
            }
        }

        if self.check_korean {
            for k in check_korean_paragraph(text) {
                let kind = match k.kind {
                    KoreanIssueKind::JosaHarmony => ProofDiagnosticKind::KoreanJosa,
                    KoreanIssueKind::BoundNounSpacing => ProofDiagnosticKind::KoreanSpacing,
                    KoreanIssueKind::Orthography => ProofDiagnosticKind::KoreanOrthography,
                };
                out.push(ProofDiagnostic {
                    kind,
                    byte_start: k.byte_start,
                    byte_end: k.byte_end,
                    token: text[k.byte_start..k.byte_end].to_string(),
                    rule_id: k.rule_id,
                    message: k.message,
                    suggestions: vec![k.replacement],
                });
            }
        }

        out.sort_by_key(|d| (d.byte_start, d.byte_end));
        out
    }

    pub fn hyphenate_word(&self, word: &str) -> Vec<usize> {
        self.hyphenator.hyphenate_byte_offsets(word)
    }

    /// Inserts Unicode soft hyphens (`\u{00AD}`) into `word` using the compressed radix trie.
    pub fn hyphenate_soft(&self, word: &str) -> String {
        CompactHyphenTrie::english_us().insert_soft_hyphens(word)
    }

    /// Inserts a custom delimiter into `word` using the active `Hyphenator`.
    pub fn hyphenate_with_delimiter(&self, word: &str, delimiter: &str) -> String {
        self.hyphenator.hyphenate_joined(word, delimiter)
    }

    /// Runs Hunspell morphological analysis (stems, affixes, compound parts) for `word`.
    pub fn analyze_morphology(&mut self, word: &str, locale: &str) -> Vec<MorphAnalysis> {
        let Some(dict) = self.store.get_or_load(locale) else {
            return Vec::new();
        };
        let analyzer = MorphAnalyzer::from_dictionary((*dict).clone());
        analyzer.analyze(word)
    }

    /// Produces BK-tree + phonetic + QWERTY-adjacency ranked spelling suggestions.
    pub fn suggest_ranked(
        &mut self,
        word: &str,
        locale: &str,
        max_edit_distance: usize,
    ) -> Vec<RankedSuggestion> {
        let Some(dict) = self.store.get_or_load(locale) else {
            return Vec::new();
        };
        let suggester = FuzzySuggester::from_dictionary(&dict);
        suggester.suggest(word, max_edit_distance, self.max_suggestions)
    }

    /// Runs the deep English rule-based grammar and mechanics checker on `text`.
    pub fn check_english_rules(
        &self,
        text: &str,
        config: &GrammarRuleConfig,
    ) -> Vec<GrammarDiagnostic> {
        check_grammar_rules(text, config)
    }

    /// Runs the deep Korean Jamo, Josa harmony, bound-noun, and confusable checker on `text`.
    pub fn check_korean_deep(&self, text: &str) -> Vec<KoreanLinguisticIssue> {
        analyze_korean_text(text)
    }

    /// Applies a locale-tagged delta dictionary patch to `self.custom_dic`.
    pub fn apply_delta_patch(&mut self, patch: &DictionaryDeltaPatch) -> DeltaApplyReport {
        apply_delta_patch_to_custom_dic(patch, &mut self.custom_dic)
    }

    /// Decodes a verified binary `D4PK` dictionary pack and registers it into `self.store`.
    pub fn load_binary_pack(&mut self, bytes: &[u8]) -> Result<DictionaryPack, CodecError> {
        let pack = decode_pack_binary(bytes)?;
        self.store
            .register_pack(&pack.locale, &pack.aff_text, &pack.dic_text);
        Ok(pack)
    }

    /// Returns the Unicode soft-hyphen constant used by `hyphenate_soft`.
    pub const fn soft_hyphen_str() -> &'static str {
        SOFT_HYPHEN
    }
}

pub fn tokenize_words(text: &str) -> Vec<(usize, usize, &str)> {
    let mut out = Vec::new();
    let mut start: Option<usize> = None;

    for (idx, ch) in text.char_indices() {
        let is_word_ch = ch.is_alphabetic()
            || ch.is_ascii_digit()
            || (matches!(ch, '\'' | '’') && start.is_some());
        if is_word_ch {
            if start.is_none() {
                start = Some(idx);
            }
        } else if let Some(s) = start.take() {
            let trimmed = text[s..idx].trim_end_matches(['\'', '’']);
            if !trimmed.is_empty() {
                out.push((s, s + trimmed.len(), trimmed));
            }
        }
    }
    if let Some(s) = start {
        let trimmed = text[s..].trim_end_matches(['\'', '’']);
        if !trimmed.is_empty() {
            out.push((s, s + trimmed.len(), trimmed));
        }
    }
    out
}

fn should_skip_spell_token(full_text: &str, b0: usize, b1: usize, tok: &str) -> bool {
    if tok.chars().any(|c| c.is_ascii_digit()) {
        return true;
    }
    if !tok
        .chars()
        .all(|c| c.is_ascii_alphabetic() || matches!(c, '\'' | '’'))
    {
        return true;
    }
    if tok.len() >= 2 && tok.chars().all(|c| c.is_ascii_uppercase()) {
        return true;
    }
    let before = &full_text[..b0];
    let after = &full_text[b1..];
    if before.ends_with("://")
        || before.ends_with('@')
        || before.ends_with('.')
        || after.starts_with("://")
        || after.starts_with('@')
    {
        return true;
    }
    false
}

fn locale_to_lcid(locale: &str) -> u16 {
    let low = locale.to_ascii_lowercase();
    if low.starts_with("ko") {
        1042
    } else if low.starts_with("en_gb") || low.starts_with("en-gb") {
        2057
    } else {
        1033
    }
}
