// SPDX-License-Identifier: MIT OR Apache-2.0
//! `#![forbid(unsafe_code)]` Hunspell `.aff` and `.dic` morphological analyzer (`PFX`/`SFX`,
//! `FLAG` modes `ASCII`/`long`/`num`/`UTF-8`, `AF` aliases, `ICONV`/`OCONV`, `REP`/`MAP`/`KEY`,
//! cross-product prefix+suffix & two-fold suffix stripping, `NEEDAFFIX`, `CIRCUMFIX`, `FORBIDDENWORD`).

use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlagMode {
    AsciiSingle,
    Utf8Char,
    TwoCharLong,
    Numeric,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CondAtom {
    Any,
    Exact(char),
    OneOf(Vec<char>),
    NoneOf(Vec<char>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AffixRule {
    pub flag: u32,
    pub cross_product: bool,
    pub strip: String,
    pub add: String,
    pub add_flags: Vec<u32>,
    pub condition: Vec<CondAtom>,
}

#[derive(Debug, Clone)]
pub struct AffixGroup {
    pub flag: u32,
    pub is_prefix: bool,
    pub cross_product: bool,
    pub rules: Vec<AffixRule>,
}

#[derive(Debug, Clone)]
pub struct HunspellDictionary {
    pub flag_mode: FlagMode,
    pub flag_aliases: Vec<Vec<u32>>,
    pub try_chars: Vec<char>,
    pub key_groups: Vec<Vec<char>>,
    pub rep_table: Vec<(String, String)>,
    pub map_classes: Vec<Vec<char>>,
    pub iconv: Vec<(String, String)>,
    pub oconv: Vec<(String, String)>,
    pub ignore_chars: HashSet<char>,
    pub wordchars: HashSet<char>,
    pub forbidden_flag: Option<u32>,
    pub nosuggest_flag: Option<u32>,
    pub needaffix_flag: Option<u32>,
    pub keepcase_flag: Option<u32>,
    pub circumfix_flag: Option<u32>,
    pub compound_min: usize,
    pub compound_flag: Option<u32>,
    pub compound_begin_flag: Option<u32>,
    pub compound_middle_flag: Option<u32>,
    pub compound_end_flag: Option<u32>,
    pub only_in_compound_flag: Option<u32>,
    pub check_compound_triple: bool,
    pub simplified_triple: bool,
    pub compound_rules: Vec<Vec<(u32, char)>>,
    pub prefixes: Vec<AffixGroup>,
    pub suffixes: Vec<AffixGroup>,
    pub stems: HashMap<String, Vec<Vec<u32>>>,
    pub lower_to_exact: HashMap<String, Vec<String>>,
}

impl HunspellDictionary {
    pub fn parse(aff_text: &str, dic_text: &str) -> Self {
        let mut dict = Self {
            flag_mode: FlagMode::AsciiSingle,
            flag_aliases: Vec::new(),
            try_chars: "esianrtolcdugmphbyfvkwzjxq'".chars().collect(),
            key_groups: vec![
                "qwertyuiop".chars().collect(),
                "asdfghjkl".chars().collect(),
                "zxcvbnm".chars().collect(),
            ],
            rep_table: Vec::new(),
            map_classes: Vec::new(),
            iconv: Vec::new(),
            oconv: Vec::new(),
            ignore_chars: HashSet::new(),
            wordchars: HashSet::new(),
            forbidden_flag: None,
            nosuggest_flag: None,
            needaffix_flag: None,
            keepcase_flag: None,
            circumfix_flag: None,
            compound_min: 3,
            compound_flag: None,
            compound_begin_flag: None,
            compound_middle_flag: None,
            compound_end_flag: None,
            only_in_compound_flag: None,
            check_compound_triple: false,
            simplified_triple: false,
            compound_rules: Vec::new(),
            prefixes: Vec::new(),
            suffixes: Vec::new(),
            stems: HashMap::new(),
            lower_to_exact: HashMap::new(),
        };
        dict.parse_aff(aff_text);
        dict.parse_dic(dic_text);
        dict
    }

    pub(crate) fn parse_single_flag(&self, token: &str) -> Option<u32> {
        let t = token.trim();
        if t.is_empty() {
            return None;
        }
        match self.flag_mode {
            FlagMode::AsciiSingle | FlagMode::Utf8Char => t.chars().next().map(|c| c as u32),
            FlagMode::TwoCharLong => {
                let mut it = t.chars();
                let c0 = it.next()? as u32;
                let c1 = it.next().unwrap_or('\0') as u32;
                Some((c0 << 16) | c1)
            }
            FlagMode::Numeric => t.parse::<u32>().ok(),
        }
    }

    pub(crate) fn decode_flag_set(&self, spec: &str) -> Vec<u32> {
        let s = spec.trim();
        if s.is_empty() {
            return Vec::new();
        }
        if !self.flag_aliases.is_empty() {
            if let Ok(alias_idx) = s.parse::<usize>() {
                if alias_idx >= 1 && alias_idx <= self.flag_aliases.len() {
                    return self.flag_aliases[alias_idx - 1].clone();
                }
            }
        }
        match self.flag_mode {
            FlagMode::AsciiSingle | FlagMode::Utf8Char => s.chars().map(|c| c as u32).collect(),
            FlagMode::TwoCharLong => {
                let chars: Vec<char> = s.chars().collect();
                let mut out = Vec::with_capacity(chars.len().div_ceil(2));
                let mut i = 0;
                while i < chars.len() {
                    let c0 = chars[i] as u32;
                    let c1 = chars.get(i + 1).copied().unwrap_or('\0') as u32;
                    out.push((c0 << 16) | c1);
                    i += 2;
                }
                out
            }
            FlagMode::Numeric => s
                .split(',')
                .filter_map(|p| p.trim().parse::<u32>().ok())
                .collect(),
        }
    }

    fn parse_aff(&mut self, aff_text: &str) {
        let mut pfx_map: HashMap<u32, usize> = HashMap::new();
        let mut sfx_map: HashMap<u32, usize> = HashMap::new();

        for raw_line in aff_text.lines() {
            let line = strip_aff_comment(raw_line).trim();
            if line.is_empty() {
                continue;
            }
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() < 2 {
                if parts[0] == "CHECKCOMPOUNDTRIPLE" {
                    self.check_compound_triple = true;
                } else if parts[0] == "SIMPLIFIEDTRIPLE" {
                    self.simplified_triple = true;
                }
                continue;
            }

            match parts[0] {
                "FLAG" => {
                    self.flag_mode = match parts[1] {
                        "UTF-8" | "utf-8" => FlagMode::Utf8Char,
                        "long" => FlagMode::TwoCharLong,
                        "num" => FlagMode::Numeric,
                        _ => FlagMode::AsciiSingle,
                    };
                }
                "AF" => {
                    if parts[1].chars().all(|c| c.is_ascii_digit()) && self.flag_aliases.is_empty()
                    {
                        continue;
                    }
                    let flags = self.decode_flag_set(parts[1]);
                    self.flag_aliases.push(flags);
                }
                "TRY" => {
                    self.try_chars = parts[1].chars().collect();
                }
                "KEY" => {
                    self.key_groups = parts[1].split('|').map(|g| g.chars().collect()).collect();
                }
                "WORDCHARS" => {
                    for ch in parts[1].chars() {
                        self.wordchars.insert(ch);
                    }
                }
                "IGNORE" => {
                    for ch in parts[1].chars() {
                        self.ignore_chars.insert(ch);
                    }
                }
                "ICONV" if parts.len() >= 3 => {
                    self.iconv
                        .push((parts[1].replace('_', " "), parts[2].replace('_', " ")));
                }
                "OCONV" if parts.len() >= 3 => {
                    self.oconv
                        .push((parts[1].replace('_', " "), parts[2].replace('_', " ")));
                }
                "REP" if parts.len() >= 3 => {
                    self.rep_table
                        .push((parts[1].replace('_', " "), parts[2].replace('_', " ")));
                }
                "MAP" => {
                    if !parts[1].chars().all(|c| c.is_ascii_digit()) {
                        self.map_classes.push(parts[1].chars().collect());
                    }
                }
                "FORBIDDENWORD" => self.forbidden_flag = self.parse_single_flag(parts[1]),
                "NOSUGGEST" => self.nosuggest_flag = self.parse_single_flag(parts[1]),
                "NEEDAFFIX" | "PSEUDOROOT" => {
                    self.needaffix_flag = self.parse_single_flag(parts[1])
                }
                "KEEPCASE" => self.keepcase_flag = self.parse_single_flag(parts[1]),
                "CIRCUMFIX" => self.circumfix_flag = self.parse_single_flag(parts[1]),
                "COMPOUNDMIN" => {
                    if let Ok(n) = parts[1].parse::<usize>() {
                        self.compound_min = n.max(1);
                    }
                }
                "COMPOUNDFLAG" => self.compound_flag = self.parse_single_flag(parts[1]),
                "COMPOUNDBEGIN" => self.compound_begin_flag = self.parse_single_flag(parts[1]),
                "COMPOUNDMIDDLE" => self.compound_middle_flag = self.parse_single_flag(parts[1]),
                "COMPOUNDEND" => self.compound_end_flag = self.parse_single_flag(parts[1]),
                "ONLYINCOMPOUND" => self.only_in_compound_flag = self.parse_single_flag(parts[1]),
                "COMPOUNDRULE" => {
                    if !parts[1].chars().all(|c| c.is_ascii_digit()) {
                        let pat = parse_compound_rule_pattern(parts[1], self.flag_mode);
                        if !pat.is_empty() {
                            self.compound_rules.push(pat);
                        }
                    }
                }
                "PFX" | "SFX" => {
                    let is_pfx = parts[0] == "PFX";
                    let flag = match self.parse_single_flag(parts[1]) {
                        Some(f) => f,
                        None => continue,
                    };
                    if parts.len() == 4 && matches!(parts[2], "Y" | "N") {
                        let cross = parts[2] == "Y";
                        let grp = AffixGroup {
                            flag,
                            is_prefix: is_pfx,
                            cross_product: cross,
                            rules: Vec::new(),
                        };
                        if is_pfx {
                            pfx_map.insert(flag, self.prefixes.len());
                            self.prefixes.push(grp);
                        } else {
                            sfx_map.insert(flag, self.suffixes.len());
                            self.suffixes.push(grp);
                        }
                    } else if parts.len() >= 4 {
                        let strip_raw = parts[2];
                        let add_raw = parts[3];
                        let cond_raw = parts.get(4).copied().unwrap_or(".");
                        let strip = if strip_raw == "0" {
                            String::new()
                        } else {
                            strip_raw.to_string()
                        };
                        let (add_part, cont_flags) = match add_raw.split_once('/') {
                            Some((a, f)) => (a, self.decode_flag_set(f)),
                            None => (add_raw, Vec::new()),
                        };
                        let add = if add_part == "0" {
                            String::new()
                        } else {
                            add_part.to_string()
                        };
                        let condition = compile_condition(cond_raw);
                        if is_pfx {
                            if let Some(&g_idx) = pfx_map.get(&flag) {
                                let cross = self.prefixes[g_idx].cross_product;
                                self.prefixes[g_idx].rules.push(AffixRule {
                                    flag,
                                    cross_product: cross,
                                    strip,
                                    add,
                                    add_flags: cont_flags,
                                    condition,
                                });
                            }
                        } else if let Some(&g_idx) = sfx_map.get(&flag) {
                            let cross = self.suffixes[g_idx].cross_product;
                            self.suffixes[g_idx].rules.push(AffixRule {
                                flag,
                                cross_product: cross,
                                strip,
                                add,
                                add_flags: cont_flags,
                                condition,
                            });
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn parse_dic(&mut self, dic_text: &str) {
        let mut lines = dic_text.lines();
        if let Some(first) = lines.next() {
            let trimmed = first.trim();
            if !trimmed.chars().all(|c| c.is_ascii_digit()) {
                self.insert_dic_line(trimmed);
            }
        }
        for raw in lines {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            self.insert_dic_line(line);
        }
    }

    fn insert_dic_line(&mut self, line: &str) {
        let word_and_flags = line.split_whitespace().next().unwrap_or(line);
        let (raw_stem, flags) = match word_and_flags.split_once('/') {
            Some((w, f)) => (w, self.decode_flag_set(f)),
            None => (word_and_flags, Vec::new()),
        };
        let stem = self.normalize_input(raw_stem);
        if stem.is_empty() {
            return;
        }
        let low = stem.to_lowercase();
        let entry_list = self.lower_to_exact.entry(low).or_default();
        if !entry_list.iter().any(|x| x == &stem) {
            entry_list.push(stem.clone());
        }
        self.stems.entry(stem).or_default().push(flags);
    }

    pub(crate) fn normalize_input(&self, text: &str) -> String {
        let mut s = text.to_string();
        for (from, to) in &self.iconv {
            if !from.is_empty() && s.contains(from.as_str()) {
                s = s.replace(from.as_str(), to.as_str());
            }
        }
        if !self.ignore_chars.is_empty() {
            s = s
                .chars()
                .filter(|c| !self.ignore_chars.contains(c))
                .collect();
        }
        s
    }

    pub(crate) fn normalize_output(&self, text: &str) -> String {
        let mut s = text.to_string();
        for (from, to) in &self.oconv {
            if !from.is_empty() && s.contains(from.as_str()) {
                s = s.replace(from.as_str(), to.as_str());
            }
        }
        s
    }

    pub fn check_word(&self, raw_word: &str) -> bool {
        let norm = self.normalize_input(raw_word);
        if norm.is_empty() {
            return true;
        }
        if self.check_exact_case(&norm, false) {
            return true;
        }
        let chars: Vec<char> = norm.chars().collect();
        let is_all_upper = chars.iter().any(|c| c.is_alphabetic())
            && chars
                .iter()
                .filter(|c| c.is_alphabetic())
                .all(|c| c.is_uppercase());
        let is_title = chars.first().map(|c| c.is_uppercase()).unwrap_or(false)
            && chars[1..]
                .iter()
                .filter(|c| c.is_alphabetic())
                .all(|c| c.is_lowercase());

        if is_all_upper || is_title {
            let lower = norm.to_lowercase();
            if self.check_exact_case_respecting_keepcase(&lower) {
                return true;
            }
        }
        if is_all_upper {
            if let Some(first) = chars.first() {
                let title: String = std::iter::once(*first)
                    .chain(chars[1..].iter().flat_map(|c| c.to_lowercase()))
                    .collect();
                if self.check_exact_case_respecting_keepcase(&title) {
                    return true;
                }
            }
        }
        false
    }

    fn check_exact_case_respecting_keepcase(&self, candidate: &str) -> bool {
        if let Some(flag_sets) = self.stems.get(candidate) {
            for flags in flag_sets {
                if self.is_forbidden(flags)
                    || self.is_only_in_compound(flags)
                    || self.needs_affix(flags)
                {
                    continue;
                }
                if let Some(kc) = self.keepcase_flag {
                    if flags.contains(&kc) {
                        continue;
                    }
                }
                return true;
            }
        }
        self.check_affixed_or_compound(candidate, false, true)
    }

    pub(crate) fn check_exact_case(&self, word: &str, in_compound: bool) -> bool {
        if let Some(flag_sets) = self.stems.get(word) {
            for flags in flag_sets {
                if self.is_forbidden(flags) {
                    return false;
                }
                if !in_compound && self.is_only_in_compound(flags) {
                    continue;
                }
                if self.needs_affix(flags) {
                    continue;
                }
                return true;
            }
        }
        self.check_affixed_or_compound(word, in_compound, false)
    }

    fn check_affixed_or_compound(
        &self,
        word: &str,
        in_compound: bool,
        reject_keepcase: bool,
    ) -> bool {
        if self.try_suffix_strip(word, None, in_compound, reject_keepcase, 0) {
            return true;
        }
        for p_grp in &self.prefixes {
            for p_rule in &p_grp.rules {
                if !word.starts_with(&p_rule.add) {
                    continue;
                }
                let rem = &word[p_rule.add.len()..];
                let candidate_stem = format!("{}{}", p_rule.strip, rem);
                if !matches_prefix_condition(&candidate_stem, &p_rule.condition) {
                    continue;
                }
                if self.stem_accepts_affix(
                    &candidate_stem,
                    p_rule.flag,
                    None,
                    &p_rule.add_flags,
                    in_compound,
                    reject_keepcase,
                ) {
                    return true;
                }
                if p_rule.cross_product
                    && self.try_suffix_strip(
                        &candidate_stem,
                        Some(p_rule),
                        in_compound,
                        reject_keepcase,
                        0,
                    )
                {
                    return true;
                }
            }
        }
        if !in_compound {
            return crate::compound::check_compound_word(self, word);
        }
        false
    }

    fn try_suffix_strip(
        &self,
        word: &str,
        applied_pfx: Option<&AffixRule>,
        in_compound: bool,
        reject_keepcase: bool,
        depth: u8,
    ) -> bool {
        if depth >= 2 {
            return false;
        }
        for s_grp in &self.suffixes {
            if applied_pfx.is_some() && !s_grp.cross_product {
                continue;
            }
            for s_rule in &s_grp.rules {
                if !word.ends_with(&s_rule.add) {
                    continue;
                }
                let base_len = word.len() - s_rule.add.len();
                let candidate_stem = format!("{}{}", &word[..base_len], s_rule.strip);
                if !matches_suffix_condition(&candidate_stem, &s_rule.condition) {
                    continue;
                }
                if self.stem_accepts_affix(
                    &candidate_stem,
                    s_rule.flag,
                    applied_pfx,
                    &s_rule.add_flags,
                    in_compound,
                    reject_keepcase,
                ) {
                    return true;
                }
                if depth == 0 {
                    for s2_grp in &self.suffixes {
                        for s2_rule in &s2_grp.rules {
                            if !candidate_stem.ends_with(&s2_rule.add) {
                                continue;
                            }
                            let b2 = candidate_stem.len() - s2_rule.add.len();
                            let stem2 = format!("{}{}", &candidate_stem[..b2], s2_rule.strip);
                            if !matches_suffix_condition(&stem2, &s2_rule.condition) {
                                continue;
                            }
                            if s2_rule.add_flags.contains(&s_rule.flag)
                                && self.stem_accepts_affix(
                                    &stem2,
                                    s2_rule.flag,
                                    applied_pfx,
                                    &s2_rule.add_flags,
                                    in_compound,
                                    reject_keepcase,
                                )
                            {
                                return true;
                            }
                        }
                    }
                }
            }
        }
        false
    }

    fn stem_accepts_affix(
        &self,
        stem: &str,
        required_flag: u32,
        applied_pfx: Option<&AffixRule>,
        this_affix_cont_flags: &[u32],
        in_compound: bool,
        reject_keepcase: bool,
    ) -> bool {
        let flag_sets = match self.stems.get(stem) {
            Some(fs) => fs,
            None => return false,
        };
        for flags in flag_sets {
            if self.is_forbidden(flags) {
                continue;
            }
            if !in_compound && self.is_only_in_compound(flags) {
                continue;
            }
            if reject_keepcase {
                if let Some(kc) = self.keepcase_flag {
                    if flags.contains(&kc) {
                        continue;
                    }
                }
            }

            let has_req = flags.contains(&required_flag)
                || applied_pfx
                    .map(|p| p.add_flags.contains(&required_flag))
                    .unwrap_or(false);
            if !has_req {
                continue;
            }

            if let Some(p_rule) = applied_pfx {
                if !flags.contains(&p_rule.flag) && !this_affix_cont_flags.contains(&p_rule.flag) {
                    continue;
                }
            }

            if let Some(cf) = self.circumfix_flag {
                let sfx_circ = this_affix_cont_flags.contains(&cf);
                let pfx_circ = applied_pfx
                    .map(|p| p.add_flags.contains(&cf))
                    .unwrap_or(false);
                if applied_pfx.is_some() {
                    if sfx_circ != pfx_circ {
                        continue;
                    }
                } else if sfx_circ {
                    continue;
                }
            }
            return true;
        }
        false
    }

    pub(crate) fn is_forbidden(&self, flags: &[u32]) -> bool {
        self.forbidden_flag
            .map(|f| flags.contains(&f))
            .unwrap_or(false)
    }

    pub(crate) fn is_nosuggest(&self, flags: &[u32]) -> bool {
        self.nosuggest_flag
            .map(|f| flags.contains(&f))
            .unwrap_or(false)
    }

    pub(crate) fn is_only_in_compound(&self, flags: &[u32]) -> bool {
        self.only_in_compound_flag
            .map(|f| flags.contains(&f))
            .unwrap_or(false)
    }

    pub(crate) fn needs_affix(&self, flags: &[u32]) -> bool {
        self.needaffix_flag
            .map(|f| flags.contains(&f))
            .unwrap_or(false)
    }
}

fn strip_aff_comment(line: &str) -> &str {
    if line.trim_start().starts_with('#') {
        return "";
    }
    match line.find(" #") {
        Some(idx) => &line[..idx],
        None => line,
    }
}

fn compile_condition(cond: &str) -> Vec<CondAtom> {
    if cond == "." || cond.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let chars: Vec<char> = cond.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        match chars[i] {
            '.' => {
                out.push(CondAtom::Any);
                i += 1;
            }
            '[' => {
                i += 1;
                let neg = if i < chars.len() && chars[i] == '^' {
                    i += 1;
                    true
                } else {
                    false
                };
                let mut set = Vec::new();
                while i < chars.len() && chars[i] != ']' {
                    set.push(chars[i]);
                    i += 1;
                }
                if i < chars.len() && chars[i] == ']' {
                    i += 1;
                }
                if neg {
                    out.push(CondAtom::NoneOf(set));
                } else {
                    out.push(CondAtom::OneOf(set));
                }
            }
            ch => {
                out.push(CondAtom::Exact(ch));
                i += 1;
            }
        }
    }
    out
}

fn atom_matches(atom: &CondAtom, ch: char) -> bool {
    match atom {
        CondAtom::Any => true,
        CondAtom::Exact(c) => *c == ch,
        CondAtom::OneOf(v) => v.contains(&ch),
        CondAtom::NoneOf(v) => !v.contains(&ch),
    }
}

pub(crate) fn matches_prefix_condition(stem: &str, cond: &[CondAtom]) -> bool {
    if cond.is_empty() {
        return true;
    }
    let chars: Vec<char> = stem.chars().collect();
    if chars.len() < cond.len() {
        return false;
    }
    for (idx, atom) in cond.iter().enumerate() {
        if !atom_matches(atom, chars[idx]) {
            return false;
        }
    }
    true
}

pub(crate) fn matches_suffix_condition(stem: &str, cond: &[CondAtom]) -> bool {
    if cond.is_empty() {
        return true;
    }
    let chars: Vec<char> = stem.chars().collect();
    if chars.len() < cond.len() {
        return false;
    }
    let offset = chars.len() - cond.len();
    for (idx, atom) in cond.iter().enumerate() {
        if !atom_matches(atom, chars[offset + idx]) {
            return false;
        }
    }
    true
}

fn parse_compound_rule_pattern(pat: &str, mode: FlagMode) -> Vec<(u32, char)> {
    let mut out = Vec::new();
    if mode == FlagMode::Numeric || pat.contains('(') {
        let chars: Vec<char> = pat.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            if chars[i] == '(' {
                i += 1;
                let start = i;
                while i < chars.len() && chars[i] != ')' {
                    i += 1;
                }
                let s: String = chars[start..i].iter().collect();
                if i < chars.len() {
                    i += 1;
                }
                let q = if i < chars.len() && (chars[i] == '*' || chars[i] == '?') {
                    let c = chars[i];
                    i += 1;
                    c
                } else {
                    '1'
                };
                if let Ok(num) = s.parse::<u32>() {
                    out.push((num, q));
                }
            } else {
                i += 1;
            }
        }
        return out;
    }

    let chars: Vec<char> = pat.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        let flag = if mode == FlagMode::TwoCharLong && i + 1 < chars.len() {
            let v = ((chars[i] as u32) << 16) | (chars[i + 1] as u32);
            i += 2;
            v
        } else {
            let v = chars[i] as u32;
            i += 1;
            v
        };
        let quant = if i < chars.len() && (chars[i] == '*' || chars[i] == '?') {
            let q = chars[i];
            i += 1;
            q
        } else {
            '1'
        };
        out.push((flag, quant));
    }
    out
}
