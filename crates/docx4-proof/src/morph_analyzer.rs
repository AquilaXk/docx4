// SPDX-License-Identifier: MIT OR Apache-2.0
//! Full Hunspell-compatible morphological analyzer: prefix/suffix cross-product expansion,
//! two-fold suffix stripping, circumfix pairing validation, `FORBIDDENWORD`/`ONLYINCOMPOUND`/
//! `COMPOUNDBEGIN`/`COMPOUNDMIDDLE`/`COMPOUNDEND`/`CHECKCOMPOUNDDUP` semantics, stem extraction,
//! inflection generation, and morphological tag queries.

use crate::affix::{
    matches_prefix_condition, matches_suffix_condition, AffixRule, HunspellDictionary,
};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// Structured Hunspell morphological metadata (`po:`, `st:`, `is:`, `ds:`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MorphFeature {
    pub pos: Option<String>,
    pub stem_override: Option<String>,
    pub inflection_suffix: Option<String>,
    pub derivation_suffix: Option<String>,
    pub is_compound: bool,
    pub extra: BTreeMap<String, String>,
}

/// Single prefix or suffix transformation step recorded during morphological analysis.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AffixStep {
    pub flag: u32,
    pub is_prefix: bool,
    pub strip: String,
    pub add: String,
    pub cross_product: bool,
    pub cont_flags: Vec<u32>,
}

/// Complete morphological analysis of a surface word form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MorphAnalysis {
    pub surface: String,
    pub stem: String,
    pub prefixes: Vec<AffixStep>,
    pub suffixes: Vec<AffixStep>,
    pub stem_flags: Vec<u32>,
    pub features: MorphFeature,
    pub compound_parts: Vec<String>,
}

/// Compound validation directives and traversal bounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CompoundPolicy {
    pub check_compound_dup: bool,
    pub check_compound_case: bool,
    pub check_compound_triple: bool,
    pub max_parts: usize,
    pub max_visits: usize,
}

impl Default for CompoundPolicy {
    fn default() -> Self {
        Self {
            check_compound_dup: false,
            check_compound_case: false,
            check_compound_triple: false,
            max_parts: 5,
            max_visits: 512,
        }
    }
}

/// Targeted inflection filter for generating specific affixed surface forms.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InflectionSpec {
    pub prefix_flag: Option<u32>,
    pub suffix_flag: Option<u32>,
    pub second_suffix_flag: Option<u32>,
}

/// Summary of special Hunspell flags active on a dictionary stem.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StemFlagSummary {
    pub exists: bool,
    pub forbidden: bool,
    pub only_in_compound: bool,
    pub need_affix: bool,
    pub nosuggest: bool,
    pub keepcase: bool,
    pub compound_flag: bool,
    pub compound_begin: bool,
    pub compound_middle: bool,
    pub compound_end: bool,
    pub raw_flags: Vec<u32>,
}

/// Hunspell-compatible morphological analyzer, stemmer, and inflection generator.
#[derive(Debug, Clone)]
pub struct MorphAnalyzer {
    dict: HunspellDictionary,
    stem_features: HashMap<String, Vec<MorphFeature>>,
    policy: CompoundPolicy,
}

impl MorphAnalyzer {
    /// Builds an analyzer from an already parsed `HunspellDictionary`.
    pub(crate) fn from_dictionary(dict: HunspellDictionary) -> Self {
        let policy = CompoundPolicy {
            check_compound_triple: dict.check_compound_triple,
            ..Default::default()
        };
        Self {
            dict,
            stem_features: HashMap::new(),
            policy,
        }
    }

    /// Parses `.aff` and `.dic` texts, extracting extended compound directives and morph tags.
    pub fn from_aff_dic(aff_text: &str, dic_text: &str) -> Self {
        let dict = HunspellDictionary::parse(aff_text, dic_text);
        let mut policy = CompoundPolicy {
            check_compound_triple: dict.check_compound_triple,
            ..Default::default()
        };
        parse_extended_aff(aff_text, &mut policy);
        let stem_features = parse_dic_features(&dict, dic_text);
        Self {
            dict,
            stem_features,
            policy,
        }
    }

    /// Returns a reference to the underlying `HunspellDictionary`.
    pub fn dictionary(&self) -> &HunspellDictionary {
        &self.dict
    }

    /// Returns the active compound validation policy.
    pub fn policy(&self) -> CompoundPolicy {
        self.policy
    }

    /// Overrides the compound validation policy.
    pub fn set_policy(&mut self, policy: CompoundPolicy) {
        self.policy = policy;
    }

    /// Inspects special Hunspell flags present on a stem.
    pub fn describe_stem_flags(&self, stem: &str) -> StemFlagSummary {
        let norm = self.dict.normalize_input(stem);
        let Some(flag_sets) = self.dict.stems.get(&norm) else {
            return StemFlagSummary::default();
        };
        let mut s = StemFlagSummary {
            exists: true,
            ..Default::default()
        };
        for flags in flag_sets {
            merge_flag_summary(&self.dict, flags, &mut s);
        }
        s
    }

    /// Returns true if `word` has at least one valid morphological or compound analysis.
    pub fn is_valid_word(&self, word: &str) -> bool {
        !self.analyze(word).is_empty()
    }

    /// Produces all valid morphological analyses for a surface word.
    pub fn analyze(&self, raw_word: &str) -> Vec<MorphAnalysis> {
        let norm = self.dict.normalize_input(raw_word);
        if norm.is_empty() {
            return Vec::new();
        }
        let mut results = Vec::new();
        self.analyze_exact(&norm, false, false, &mut results);
        if results.is_empty() {
            self.analyze_case_variants(&norm, &mut results);
        }
        dedup_analyses(results)
    }

    /// Extracts deduplicated candidate stems for `word`.
    pub fn extract_stems(&self, word: &str) -> Vec<String> {
        let mut seen = BTreeSet::new();
        self.analyze(word)
            .into_iter()
            .map(|a| a.features.stem_override.unwrap_or(a.stem))
            .filter(|r| seen.insert(r.clone()))
            .collect()
    }

    /// Queries deduplicated part-of-speech tags (`po:`) inferred for `word`.
    pub fn query_pos_tags(&self, word: &str) -> Vec<String> {
        let mut seen = BTreeSet::new();
        self.analyze(word)
            .into_iter()
            .filter_map(|a| a.features.pos)
            .filter(|p| seen.insert(p.clone()))
            .collect()
    }

    /// Splits a valid compound word into constituent stems enforcing compound flags.
    pub fn split_compound(&self, raw_word: &str) -> Option<Vec<String>> {
        let norm = self.dict.normalize_input(raw_word);
        let chars: Vec<char> = norm.chars().collect();
        if chars.len() < self.dict.compound_min.saturating_mul(2) {
            return None;
        }
        let (mut visits, mut acc) = (0usize, Vec::new());
        self.dfs_compound_split(&chars, 0, &mut acc, &mut visits)
            .then_some(acc)
    }

    /// Generates all valid inflected forms reachable from a dictionary stem.
    pub(crate) fn generate_inflections(&self, raw_stem: &str) -> Vec<MorphAnalysis> {
        let stem = self.dict.normalize_input(raw_stem);
        let Some(flag_sets) = self.dict.stems.get(&stem) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for (idx, flags) in flag_sets.iter().enumerate() {
            if !self.dict.is_forbidden(flags) && !self.dict.is_only_in_compound(flags) {
                let feat = self.lookup_feature(&stem, idx);
                self.collect_stem_inflections(&stem, flags, &feat, &mut out);
            }
        }
        dedup_analyses(out)
    }

    /// Generates surface forms matching a targeted prefix/suffix flag combination.
    pub fn generate_form(&self, raw_stem: &str, spec: &InflectionSpec) -> Vec<String> {
        let mut seen = BTreeSet::new();
        self.generate_inflections(raw_stem)
            .into_iter()
            .filter(|i| matches_inflection_spec(i, spec) && seen.insert(i.surface.clone()))
            .map(|i| i.surface)
            .collect()
    }

    /// Expands dictionary stems into a bounded list of valid surface forms.
    pub fn expand_dictionary_forms(&self, max_forms: usize) -> Vec<String> {
        let (mut out, mut seen) = (Vec::new(), HashSet::new());
        let mut stems: Vec<&String> = self.dict.stems.keys().collect();
        stems.sort();
        for stem in stems {
            for item in self.generate_inflections(stem) {
                if out.len() >= max_forms {
                    return out;
                }
                if seen.insert(item.surface.clone()) {
                    out.push(item.surface);
                }
            }
        }
        out
    }

    fn analyze_case_variants(&self, norm: &str, out: &mut Vec<MorphAnalysis>) {
        let chars: Vec<char> = norm.chars().collect();
        if !chars.iter().any(|c| c.is_alphabetic()) {
            return;
        }
        let all_upper = chars
            .iter()
            .filter(|c| c.is_alphabetic())
            .all(|c| c.is_uppercase());
        let is_title = chars.first().is_some_and(|c| c.is_uppercase())
            && chars[1..]
                .iter()
                .filter(|c| c.is_alphabetic())
                .all(|c| c.is_lowercase());
        if all_upper || is_title {
            self.analyze_exact(&norm.to_lowercase(), false, true, out);
        }
        if all_upper && out.is_empty() {
            if let Some(&first) = chars.first() {
                let title: String = std::iter::once(first)
                    .chain(chars[1..].iter().flat_map(|c| c.to_lowercase()))
                    .collect();
                self.analyze_exact(&title, false, true, out);
            }
        }
    }

    fn analyze_exact(&self, word: &str, in_cmp: bool, no_kc: bool, out: &mut Vec<MorphAnalysis>) {
        if self.is_word_forbidden(word) {
            return;
        }
        self.collect_direct_stem(word, in_cmp, no_kc, out);
        self.collect_suffixes(word, None, in_cmp, no_kc, out);
        self.collect_prefixes(word, in_cmp, no_kc, out);
        if !in_cmp && out.is_empty() {
            if let Some(parts) = self.split_compound(word) {
                let feat = MorphFeature {
                    is_compound: true,
                    ..Default::default()
                };
                out.push(MorphAnalysis {
                    surface: self.dict.normalize_output(word),
                    stem: parts.join("+"),
                    prefixes: Vec::new(),
                    suffixes: Vec::new(),
                    stem_flags: Vec::new(),
                    features: feat,
                    compound_parts: parts,
                });
            }
        }
    }

    fn is_word_forbidden(&self, word: &str) -> bool {
        self.dict
            .stems
            .get(word)
            .is_some_and(|sets| sets.iter().any(|f| self.dict.is_forbidden(f)))
    }

    fn collect_direct_stem(
        &self,
        w: &str,
        in_cmp: bool,
        no_kc: bool,
        out: &mut Vec<MorphAnalysis>,
    ) {
        let Some(flag_sets) = self.dict.stems.get(w) else {
            return;
        };
        for (idx, flags) in flag_sets.iter().enumerate() {
            if self.flags_usable(flags, in_cmp, no_kc, true) {
                let feat = self.lookup_feature(w, idx);
                out.push(build_analysis(
                    &self.dict,
                    w,
                    w,
                    flags,
                    &feat,
                    vec![],
                    vec![],
                ));
            }
        }
    }

    fn collect_prefixes(
        &self,
        word: &str,
        in_cmp: bool,
        no_kc: bool,
        out: &mut Vec<MorphAnalysis>,
    ) {
        for grp in &self.dict.prefixes {
            for rule in &grp.rules {
                let Some(rem) = word.strip_prefix(&rule.add) else {
                    continue;
                };
                let cand = format!("{}{}", rule.strip, rem);
                if !matches_prefix_condition(&cand, &rule.condition) {
                    continue;
                }
                self.match_stem(word, &cand, Some(rule), &[], in_cmp, no_kc, out);
                if rule.cross_product {
                    self.collect_suffixes(&cand, Some((word, rule)), in_cmp, no_kc, out);
                }
            }
        }
    }

    fn collect_suffixes(
        &self,
        target: &str,
        pfx: Option<(&str, &AffixRule)>,
        in_cmp: bool,
        no_kc: bool,
        out: &mut Vec<MorphAnalysis>,
    ) {
        let surface = pfx.map(|(w, _)| w).unwrap_or(target);
        let p_rule = pfx.map(|(_, r)| r);
        for grp in self
            .dict
            .suffixes
            .iter()
            .filter(|g| p_rule.is_none() || g.cross_product)
        {
            for rule in &grp.rules {
                let Some(base) = target.strip_suffix(&rule.add) else {
                    continue;
                };
                let cand = format!("{}{}", base, rule.strip);
                if matches_suffix_condition(&cand, &rule.condition) {
                    self.match_stem(surface, &cand, p_rule, &[rule], in_cmp, no_kc, out);
                    self.collect_inner_suffix(surface, &cand, p_rule, rule, in_cmp, no_kc, out);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn collect_inner_suffix(
        &self,
        surface: &str,
        inner: &str,
        p_rule: Option<&AffixRule>,
        outer: &AffixRule,
        in_cmp: bool,
        no_kc: bool,
        out: &mut Vec<MorphAnalysis>,
    ) {
        for grp in &self.dict.suffixes {
            for s2 in grp
                .rules
                .iter()
                .filter(|r| r.add_flags.contains(&outer.flag))
            {
                let Some(base) = inner.strip_suffix(&s2.add) else {
                    continue;
                };
                let stem2 = format!("{}{}", base, s2.strip);
                if matches_suffix_condition(&stem2, &s2.condition) {
                    self.match_stem(surface, &stem2, p_rule, &[s2, outer], in_cmp, no_kc, out);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn match_stem(
        &self,
        surface: &str,
        stem: &str,
        p_rule: Option<&AffixRule>,
        s_rules: &[&AffixRule],
        in_cmp: bool,
        no_kc: bool,
        out: &mut Vec<MorphAnalysis>,
    ) {
        let Some(flag_sets) = self.dict.stems.get(stem) else {
            return;
        };
        for (idx, flags) in flag_sets.iter().enumerate() {
            if self.flags_usable(flags, in_cmp, no_kc, false)
                && self.validate_affix_chain(flags, p_rule, s_rules)
            {
                let feat = self.lookup_feature(stem, idx);
                out.push(build_analysis(
                    &self.dict,
                    surface,
                    stem,
                    flags,
                    &feat,
                    p_rule.into_iter().collect(),
                    s_rules.to_vec(),
                ));
            }
        }
    }

    fn validate_affix_chain(
        &self,
        stem_flags: &[u32],
        p_rule: Option<&AffixRule>,
        s_rules: &[&AffixRule],
    ) -> bool {
        let inner_s = s_rules.first().copied();
        if let Some(p) = p_rule {
            if !stem_flags.contains(&p.flag)
                && !inner_s.is_some_and(|s| s.add_flags.contains(&p.flag))
            {
                return false;
            }
        }
        if let Some(s) = inner_s {
            if !stem_flags.contains(&s.flag)
                && !p_rule.is_some_and(|p| p.add_flags.contains(&s.flag))
            {
                return false;
            }
        }
        self.validate_circumfix(p_rule, s_rules)
    }

    fn validate_circumfix(&self, p_rule: Option<&AffixRule>, s_rules: &[&AffixRule]) -> bool {
        let Some(cf) = self.dict.circumfix_flag else {
            return true;
        };
        p_rule.is_some_and(|p| p.add_flags.contains(&cf))
            == s_rules.iter().any(|s| s.add_flags.contains(&cf))
    }

    fn flags_usable(&self, flags: &[u32], in_cmp: bool, no_kc: bool, bare: bool) -> bool {
        if self.dict.is_forbidden(flags) || (!in_cmp && self.dict.is_only_in_compound(flags)) {
            return false;
        }
        !(bare && self.dict.needs_affix(flags))
            && !(no_kc
                && self
                    .dict
                    .keepcase_flag
                    .is_some_and(|kc| flags.contains(&kc)))
    }

    fn collect_stem_inflections(
        &self,
        stem: &str,
        flags: &[u32],
        feat: &MorphFeature,
        out: &mut Vec<MorphAnalysis>,
    ) {
        if !self.dict.needs_affix(flags) {
            out.push(build_analysis(
                &self.dict,
                stem,
                stem,
                flags,
                feat,
                vec![],
                vec![],
            ));
        }
        let pfxs: Vec<&AffixRule> = self
            .dict
            .prefixes
            .iter()
            .filter(|g| flags.contains(&g.flag))
            .flat_map(|g| g.rules.iter())
            .filter(|r| stem.starts_with(&r.strip) && matches_prefix_condition(stem, &r.condition))
            .collect();
        let sfxs: Vec<&AffixRule> = self
            .dict
            .suffixes
            .iter()
            .filter(|g| flags.contains(&g.flag))
            .flat_map(|g| g.rules.iter())
            .filter(|r| stem.ends_with(&r.strip) && matches_suffix_condition(stem, &r.condition))
            .collect();
        self.emit_singles(stem, flags, feat, &pfxs, &sfxs, out);
        self.emit_cross_product(stem, flags, feat, &pfxs, &sfxs, out);
        self.emit_twofold_suffixes(stem, flags, feat, &sfxs, out);
    }

    fn emit_singles(
        &self,
        stem: &str,
        flags: &[u32],
        feat: &MorphFeature,
        pfxs: &[&AffixRule],
        sfxs: &[&AffixRule],
        out: &mut Vec<MorphAnalysis>,
    ) {
        for &p in pfxs {
            let surf = apply_prefix(stem, p);
            if self.validate_circumfix(Some(p), &[]) && !self.is_word_forbidden(&surf) {
                out.push(build_analysis(
                    &self.dict,
                    &surf,
                    stem,
                    flags,
                    feat,
                    vec![p],
                    vec![],
                ));
            }
        }
        for &s in sfxs {
            let surf = apply_suffix(stem, s);
            if self.validate_circumfix(None, &[s]) && !self.is_word_forbidden(&surf) {
                out.push(build_analysis(
                    &self.dict,
                    &surf,
                    stem,
                    flags,
                    feat,
                    vec![],
                    vec![s],
                ));
            }
        }
    }

    fn emit_cross_product(
        &self,
        stem: &str,
        flags: &[u32],
        feat: &MorphFeature,
        pfxs: &[&AffixRule],
        sfxs: &[&AffixRule],
        out: &mut Vec<MorphAnalysis>,
    ) {
        for &p in pfxs.iter().filter(|r| r.cross_product) {
            let mid = apply_prefix(stem, p);
            for &s in sfxs.iter().filter(|r| r.cross_product) {
                if self.validate_circumfix(Some(p), &[s])
                    && mid.ends_with(&s.strip)
                    && matches_suffix_condition(&mid, &s.condition)
                {
                    let surf = apply_suffix(&mid, s);
                    if !self.is_word_forbidden(&surf) {
                        out.push(build_analysis(
                            &self.dict,
                            &surf,
                            stem,
                            flags,
                            feat,
                            vec![p],
                            vec![s],
                        ));
                    }
                }
            }
        }
    }

    fn emit_twofold_suffixes(
        &self,
        stem: &str,
        flags: &[u32],
        feat: &MorphFeature,
        sfxs: &[&AffixRule],
        out: &mut Vec<MorphAnalysis>,
    ) {
        for &s1 in sfxs.iter().filter(|r| !r.add_flags.is_empty()) {
            let mid = apply_suffix(stem, s1);
            for grp in self
                .dict
                .suffixes
                .iter()
                .filter(|g| s1.add_flags.contains(&g.flag))
            {
                for s2 in &grp.rules {
                    if self.validate_circumfix(None, &[s1, s2])
                        && mid.ends_with(&s2.strip)
                        && matches_suffix_condition(&mid, &s2.condition)
                    {
                        let surf = apply_suffix(&mid, s2);
                        if !self.is_word_forbidden(&surf) {
                            out.push(build_analysis(
                                &self.dict,
                                &surf,
                                stem,
                                flags,
                                feat,
                                vec![],
                                vec![s1, s2],
                            ));
                        }
                    }
                }
            }
        }
    }

    fn dfs_compound_split(
        &self,
        chars: &[char],
        start: usize,
        acc: &mut Vec<String>,
        visits: &mut usize,
    ) -> bool {
        if acc.len() >= self.policy.max_parts || *visits >= self.policy.max_visits {
            return false;
        }
        let (min_step, rem) = (self.dict.compound_min.max(1), chars.len() - start);
        if !acc.is_empty() && rem >= min_step && self.try_compound_tail(chars, start, acc) {
            return true;
        }
        if rem < min_step.saturating_mul(2) {
            return false;
        }
        for split in (start + min_step)..=(chars.len() - min_step) {
            *visits += 1;
            if *visits >= self.policy.max_visits {
                return false;
            }
            if self.violates_boundary(chars, split) {
                continue;
            }
            let piece: String = chars[start..split].iter().collect();
            if self.part_allowed(&piece, acc.len(), false) && !self.violates_dup(acc, &piece) {
                acc.push(piece);
                if self.dfs_compound_split(chars, split, acc, visits) {
                    return true;
                }
                acc.pop();
            }
        }
        false
    }

    fn try_compound_tail(&self, chars: &[char], start: usize, acc: &mut Vec<String>) -> bool {
        let tail: String = chars[start..].iter().collect();
        if self.part_allowed(&tail, acc.len(), true) && !self.violates_dup(acc, &tail) {
            acc.push(tail);
            return true;
        }
        false
    }

    fn violates_boundary(&self, chars: &[char], split: usize) -> bool {
        if self.policy.check_compound_triple && has_triple_at_split(chars, split) {
            return true;
        }
        self.policy.check_compound_case
            && split > 0
            && split < chars.len()
            && chars[split - 1].is_uppercase()
            && chars[split].is_uppercase()
    }

    fn violates_dup(&self, acc: &[String], next: &str) -> bool {
        self.policy.check_compound_dup && acc.last().is_some_and(|p| p.eq_ignore_ascii_case(next))
    }

    fn part_allowed(&self, piece: &str, part_idx: usize, is_last: bool) -> bool {
        self.dict.stems.get(piece).is_some_and(|sets| {
            sets.iter().any(|flags| {
                !self.dict.is_forbidden(flags)
                    && !self.dict.needs_affix(flags)
                    && self.position_flag_ok(flags, part_idx, is_last)
            })
        })
    }

    fn position_flag_ok(&self, flags: &[u32], part_idx: usize, is_last: bool) -> bool {
        if self
            .dict
            .compound_flag
            .is_some_and(|cf| flags.contains(&cf))
        {
            return true;
        }
        let target = if part_idx == 0 {
            self.dict.compound_begin_flag
        } else if is_last {
            self.dict.compound_end_flag
        } else {
            self.dict.compound_middle_flag
        };
        target.is_some_and(|f| flags.contains(&f))
    }

    fn lookup_feature(&self, stem: &str, idx: usize) -> MorphFeature {
        self.stem_features
            .get(stem)
            .and_then(|l| l.get(idx))
            .cloned()
            .unwrap_or_default()
    }
}

/// Parses Hunspell morphological key-value fields (`po:noun st:root is:pl ...`).
pub(crate) fn parse_morph_fields(fields_str: &str) -> MorphFeature {
    let mut feat = MorphFeature::default();
    for tok in fields_str.split_whitespace() {
        let Some((k, v)) = tok.split_once(':') else {
            continue;
        };
        match k {
            "po" => feat.pos = Some(v.to_string()),
            "st" => feat.stem_override = Some(v.to_string()),
            "is" => feat.inflection_suffix = Some(v.to_string()),
            "ds" => feat.derivation_suffix = Some(v.to_string()),
            _ => {
                feat.extra.insert(k.to_string(), v.to_string());
            }
        }
    }
    feat
}

fn parse_extended_aff(aff_text: &str, policy: &mut CompoundPolicy) {
    for line in aff_text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        match line.split_whitespace().next().unwrap_or("") {
            "CHECKCOMPOUNDDUP" => policy.check_compound_dup = true,
            "CHECKCOMPOUNDCASE" => policy.check_compound_case = true,
            "CHECKCOMPOUNDTRIPLE" => policy.check_compound_triple = true,
            _ => {}
        }
    }
}

fn parse_dic_features(
    dict: &HunspellDictionary,
    dic_text: &str,
) -> HashMap<String, Vec<MorphFeature>> {
    let mut map: HashMap<String, Vec<MorphFeature>> = HashMap::new();
    for (idx, raw) in dic_text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty()
            || line.starts_with('#')
            || (idx == 0 && line.chars().all(|c| c.is_ascii_digit()))
        {
            continue;
        }
        let mut parts = line.splitn(2, |c: char| c.is_whitespace());
        let head = parts.next().unwrap_or("");
        let rest = parts.next().unwrap_or("");
        let stem = dict.normalize_input(head.split_once('/').map(|(w, _)| w).unwrap_or(head));
        if !stem.is_empty() {
            map.entry(stem).or_default().push(parse_morph_fields(rest));
        }
    }
    map
}

fn merge_flag_summary(dict: &HunspellDictionary, flags: &[u32], s: &mut StemFlagSummary) {
    s.forbidden |= dict.is_forbidden(flags);
    s.only_in_compound |= dict.is_only_in_compound(flags);
    s.need_affix |= dict.needs_affix(flags);
    s.nosuggest |= dict.is_nosuggest(flags);
    s.keepcase |= dict.keepcase_flag.is_some_and(|f| flags.contains(&f));
    s.compound_flag |= dict.compound_flag.is_some_and(|f| flags.contains(&f));
    s.compound_begin |= dict.compound_begin_flag.is_some_and(|f| flags.contains(&f));
    s.compound_middle |= dict
        .compound_middle_flag
        .is_some_and(|f| flags.contains(&f));
    s.compound_end |= dict.compound_end_flag.is_some_and(|f| flags.contains(&f));
    for &f in flags {
        if !s.raw_flags.contains(&f) {
            s.raw_flags.push(f);
        }
    }
}

fn rule_to_step(r: &AffixRule, is_prefix: bool) -> AffixStep {
    AffixStep {
        flag: r.flag,
        is_prefix,
        strip: r.strip.clone(),
        add: r.add.clone(),
        cross_product: r.cross_product,
        cont_flags: r.add_flags.clone(),
    }
}

fn apply_prefix(stem: &str, rule: &AffixRule) -> String {
    format!(
        "{}{}",
        rule.add,
        stem.strip_prefix(&rule.strip).unwrap_or(stem)
    )
}

fn apply_suffix(stem: &str, rule: &AffixRule) -> String {
    format!(
        "{}{}",
        stem.strip_suffix(&rule.strip).unwrap_or(stem),
        rule.add
    )
}

fn build_analysis(
    dict: &HunspellDictionary,
    surface: &str,
    stem: &str,
    flags: &[u32],
    feat: &MorphFeature,
    pfxs: Vec<&AffixRule>,
    sfxs: Vec<&AffixRule>,
) -> MorphAnalysis {
    MorphAnalysis {
        surface: dict.normalize_output(surface),
        stem: stem.to_string(),
        prefixes: pfxs.into_iter().map(|r| rule_to_step(r, true)).collect(),
        suffixes: sfxs.into_iter().map(|r| rule_to_step(r, false)).collect(),
        stem_flags: flags.to_vec(),
        features: feat.clone(),
        compound_parts: Vec::new(),
    }
}

fn matches_inflection_spec(item: &MorphAnalysis, spec: &InflectionSpec) -> bool {
    spec.prefix_flag.map_or(item.prefixes.is_empty(), |f| {
        item.prefixes.first().is_some_and(|p| p.flag == f)
    }) && spec.suffix_flag.map_or(item.suffixes.is_empty(), |f| {
        item.suffixes.first().is_some_and(|s| s.flag == f)
    }) && spec
        .second_suffix_flag
        .map_or(item.suffixes.len() <= 1, |f| {
            item.suffixes.get(1).is_some_and(|s| s.flag == f)
        })
}

fn has_triple_at_split(chars: &[char], split: usize) -> bool {
    if split == 0 || split >= chars.len() {
        return false;
    }
    let ch = chars[split];
    (split >= 2 && chars[split - 1] == ch && chars[split - 2] == ch)
        || (split + 1 < chars.len() && chars[split - 1] == ch && chars[split + 1] == ch)
}

fn dedup_analyses(items: Vec<MorphAnalysis>) -> Vec<MorphAnalysis> {
    let mut out = Vec::new();
    for item in items {
        if !out.contains(&item) {
            out.push(item);
        }
    }
    out
}
