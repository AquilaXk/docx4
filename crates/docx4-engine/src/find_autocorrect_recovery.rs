// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::compare_combine::paragraph_plain_text;
use docx4_model::{Block, InlineNode, Paragraph, Run, RunItem, RunProps, WordDocument};
use docx4_opc::crc32_ieee;
use docx4_query::{DocumentQuery, DocumentSecondaryIndex};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
enum CharPred {
    Any,
    Literal(char),
    Digit,
    Letter,
    Class {
        negated: bool,
        ranges: Vec<(char, char)>,
    },
}

impl CharPred {
    fn matches(&self, ch: char, case_sensitive: bool) -> bool {
        match self {
            Self::Any => ch != '\n',
            Self::Literal(target) => {
                if case_sensitive {
                    ch == *target
                } else {
                    ch.to_lowercase().eq(target.to_lowercase())
                }
            }
            Self::Digit => ch.is_ascii_digit(),
            Self::Letter => ch.is_alphabetic(),
            Self::Class { negated, ranges } => {
                let mut hit = false;
                for (lo, hi) in ranges {
                    if case_sensitive {
                        if ch >= *lo && ch <= *hi {
                            hit = true;
                            break;
                        }
                    } else {
                        let cl = ch.to_lowercase().next().unwrap_or(ch);
                        let ll = lo.to_lowercase().next().unwrap_or(*lo);
                        let hl = hi.to_lowercase().next().unwrap_or(*hi);
                        if cl >= ll && cl <= hl {
                            hit = true;
                            break;
                        }
                    }
                }
                if *negated {
                    !hit
                } else {
                    hit
                }
            }
        }
    }
}

#[derive(Debug, Clone)]
enum NfaStep {
    Consume { pred: CharPred, next: usize },
    Split(usize, usize),
    WordStart(usize),
    WordEnd(usize),
    SaveGroupSlot { slot: usize, next: usize },
    Accept,
}

#[derive(Debug, Clone)]
pub struct WildcardPattern {
    steps: Vec<NfaStep>,
    start: usize,
    group_count: usize,
    case_sensitive: bool,
    longest_literal: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WildcardMatch {
    pub block_index: usize,
    pub byte_start: usize,
    pub byte_end: usize,
    pub matched_text: String,
    pub groups: Vec<String>,
}

impl WildcardPattern {
    pub fn compile(
        pattern: &str,
        use_wildcards: bool,
        case_sensitive: bool,
    ) -> Result<Self, crate::EngineError> {
        Self::compile_inner(pattern, use_wildcards, case_sensitive)
            .map_err(crate::EngineError::from)
    }

    fn compile_inner(
        pattern: &str,
        use_wildcards: bool,
        case_sensitive: bool,
    ) -> Result<Self, String> {
        let mut steps = Vec::new();
        let mut group_idx = 0usize;
        let mut longest_lit = String::new();
        let mut cur_lit = String::new();

        let expanded = expand_word_special_codes(pattern);
        if !use_wildcards {
            for ch in expanded.chars() {
                let id = steps.len();
                steps.push(NfaStep::Consume {
                    pred: CharPred::Literal(ch),
                    next: id + 1,
                });
            }
            steps.push(NfaStep::Accept);
            return Ok(Self {
                steps,
                start: 0,
                group_count: 0,
                case_sensitive,
                longest_literal: expanded,
            });
        }

        let tokens = tokenize_wildcard(&expanded)?;
        for tok in &tokens {
            if let WildTok::Pred(CharPred::Literal(c)) = tok {
                cur_lit.push(*c);
                if cur_lit.len() > longest_lit.len() {
                    longest_lit = cur_lit.clone();
                }
            } else {
                cur_lit.clear();
            }
        }

        let (s, e) = build_nfa_seq(&tokens, &mut steps, &mut group_idx);
        let acc = steps.len();
        steps.push(NfaStep::Accept);
        patch_exit(&mut steps, e, acc);

        Ok(Self {
            steps,
            start: s,
            group_count: group_idx,
            case_sensitive,
            longest_literal: longest_lit,
        })
    }

    pub fn find_in_str(&self, text: &str, block_index: usize) -> Vec<WildcardMatch> {
        let chars: Vec<(usize, char)> = text.char_indices().collect();
        let mut results = Vec::new();
        let mut start_ci = 0usize;

        while start_ci < chars.len() {
            if let Some((end_ci, slots)) = self.match_at(&chars, text.len(), start_ci) {
                let b_start = chars[start_ci].0;
                let b_end = if end_ci < chars.len() {
                    chars[end_ci].0
                } else {
                    text.len()
                };
                if b_end > b_start {
                    let mut groups = Vec::with_capacity(self.group_count);
                    for g in 0..self.group_count {
                        let gs = slots.get(g * 2).copied().flatten().unwrap_or(b_start);
                        let ge = slots.get(g * 2 + 1).copied().flatten().unwrap_or(gs);
                        if gs <= ge && ge <= text.len() {
                            groups.push(text[gs..ge].to_string());
                        } else {
                            groups.push(String::new());
                        }
                    }
                    results.push(WildcardMatch {
                        block_index,
                        byte_start: b_start,
                        byte_end: b_end,
                        matched_text: text[b_start..b_end].to_string(),
                        groups,
                    });
                    start_ci = end_ci;
                    continue;
                }
            }
            start_ci += 1;
        }
        results
    }

    fn match_at(
        &self,
        chars: &[(usize, char)],
        total_bytes: usize,
        start_ci: usize,
    ) -> Option<(usize, Vec<Option<usize>>)> {
        let n_states = self.steps.len();
        let slot_len = self.group_count * 2;
        let mut current: Vec<(usize, Vec<Option<usize>>)> = Vec::new();
        let mut visited = vec![false; n_states];
        let start_byte = chars.get(start_ci).map(|p| p.0).unwrap_or(total_bytes);
        self.add_epsilon_closure(
            self.start,
            vec![None; slot_len],
            chars,
            start_ci,
            start_byte,
            &mut visited,
            &mut current,
        );

        let mut best: Option<(usize, Vec<Option<usize>>)> = None;
        for &(st, ref sl) in &current {
            if matches!(self.steps[st], NfaStep::Accept) {
                best = Some((start_ci, sl.clone()));
            }
        }

        for (offset, &(_, ch)) in chars[start_ci..].iter().enumerate() {
            let ci = start_ci + offset;
            if current.is_empty() {
                break;
            }
            let next_byte = chars.get(ci + 1).map(|p| p.0).unwrap_or(total_bytes);
            let mut next_threads: Vec<(usize, Vec<Option<usize>>)> = Vec::new();
            let mut next_vis = vec![false; n_states];

            for (st, sl) in &current {
                if let NfaStep::Consume { pred, next } = &self.steps[*st] {
                    if pred.matches(ch, self.case_sensitive) {
                        self.add_epsilon_closure(
                            *next,
                            sl.clone(),
                            chars,
                            ci + 1,
                            next_byte,
                            &mut next_vis,
                            &mut next_threads,
                        );
                    }
                }
            }

            for &(st, ref sl) in &next_threads {
                if matches!(self.steps[st], NfaStep::Accept) {
                    best = Some((ci + 1, sl.clone()));
                }
            }
            current = next_threads;
        }
        best
    }

    #[allow(clippy::too_many_arguments)]
    fn add_epsilon_closure(
        &self,
        state: usize,
        mut slots: Vec<Option<usize>>,
        chars: &[(usize, char)],
        ci: usize,
        byte_pos: usize,
        visited: &mut [bool],
        out: &mut Vec<(usize, Vec<Option<usize>>)>,
    ) {
        if state >= self.steps.len() || visited[state] {
            return;
        }
        visited[state] = true;
        match &self.steps[state] {
            NfaStep::Split(a, b) => {
                self.add_epsilon_closure(*a, slots.clone(), chars, ci, byte_pos, visited, out);
                self.add_epsilon_closure(*b, slots, chars, ci, byte_pos, visited, out);
            }
            NfaStep::SaveGroupSlot { slot, next } => {
                if *slot < slots.len() {
                    slots[*slot] = Some(byte_pos);
                }
                self.add_epsilon_closure(*next, slots, chars, ci, byte_pos, visited, out);
            }
            NfaStep::WordStart(next) => {
                let prev_word = ci > 0 && is_word_char(chars[ci - 1].1);
                let cur_word = ci < chars.len() && is_word_char(chars[ci].1);
                if !prev_word && cur_word {
                    self.add_epsilon_closure(*next, slots, chars, ci, byte_pos, visited, out);
                }
            }
            NfaStep::WordEnd(next) => {
                let prev_word = ci > 0 && is_word_char(chars[ci - 1].1);
                let cur_word = ci < chars.len() && is_word_char(chars[ci].1);
                if prev_word && !cur_word {
                    self.add_epsilon_closure(*next, slots, chars, ci, byte_pos, visited, out);
                }
            }
            NfaStep::Consume { .. } | NfaStep::Accept => {
                out.push((state, slots));
            }
        }
    }
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

#[derive(Debug, Clone)]
enum WildTok {
    Pred(CharPred),
    Star,
    OneOrMore,
    RepeatRange(usize, usize),
    WordStart,
    WordEnd,
    Group(Vec<WildTok>),
}

fn expand_word_special_codes(pat: &str) -> String {
    let mut out = String::with_capacity(pat.len());
    let mut chars = pat.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '^' {
            if let Some(&nxt) = chars.peek() {
                match nxt {
                    't' => {
                        out.push('\t');
                        chars.next();
                        continue;
                    }
                    'p' | 'l' => {
                        out.push('\n');
                        chars.next();
                        continue;
                    }
                    's' => {
                        out.push('\u{00A0}');
                        chars.next();
                        continue;
                    }
                    '+' => {
                        out.push('\u{2014}');
                        chars.next();
                        continue;
                    }
                    '=' => {
                        out.push('\u{2013}');
                        chars.next();
                        continue;
                    }
                    '#' => {
                        out.push_str("[0-9]");
                        chars.next();
                        continue;
                    }
                    '$' => {
                        out.push_str("[A-Za-z]");
                        chars.next();
                        continue;
                    }
                    '?' => {
                        out.push('?');
                        chars.next();
                        continue;
                    }
                    '^' => {
                        out.push('^');
                        chars.next();
                        continue;
                    }
                    _ => {}
                }
            }
        }
        out.push(c);
    }
    out
}

fn tokenize_wildcard(s: &str) -> Result<Vec<WildTok>, String> {
    let chars: Vec<char> = s.chars().collect();
    let (toks, _) = parse_wild_seq(&chars, 0, false)?;
    Ok(toks)
}

fn parse_wild_seq(
    chars: &[char],
    mut i: usize,
    stop_on_rparen: bool,
) -> Result<(Vec<WildTok>, usize), String> {
    let mut out = Vec::new();
    while i < chars.len() {
        let c = chars[i];
        if stop_on_rparen && c == ')' {
            return Ok((out, i + 1));
        }
        match c {
            '\\' => {
                if i + 1 < chars.len() {
                    out.push(WildTok::Pred(CharPred::Literal(chars[i + 1])));
                    i += 2;
                } else {
                    out.push(WildTok::Pred(CharPred::Literal('\\')));
                    i += 1;
                }
            }
            '?' => {
                out.push(WildTok::Pred(CharPred::Any));
                i += 1;
            }
            '*' => {
                out.push(WildTok::Star);
                i += 1;
            }
            '@' => {
                out.push(WildTok::OneOrMore);
                i += 1;
            }
            '<' => {
                out.push(WildTok::WordStart);
                i += 1;
            }
            '>' => {
                out.push(WildTok::WordEnd);
                i += 1;
            }
            '(' => {
                let (inner, next_i) = parse_wild_seq(chars, i + 1, true)?;
                out.push(WildTok::Group(inner));
                i = next_i;
            }
            '[' => {
                i += 1;
                let negated = if i < chars.len() && chars[i] == '!' {
                    i += 1;
                    true
                } else {
                    false
                };
                let mut ranges = Vec::new();
                while i < chars.len() && chars[i] != ']' {
                    let lo = chars[i];
                    if i + 2 < chars.len() && chars[i + 1] == '-' && chars[i + 2] != ']' {
                        let hi = chars[i + 2];
                        ranges.push((lo, hi));
                        i += 3;
                    } else {
                        ranges.push((lo, lo));
                        i += 1;
                    }
                }
                if i >= chars.len() {
                    return Err("Unclosed character class '['".to_string());
                }
                i += 1;
                if ranges.len() == 1 && ranges[0] == ('0', '9') && !negated {
                    out.push(WildTok::Pred(CharPred::Digit));
                } else if ranges.len() == 2
                    && ranges[0] == ('A', 'Z')
                    && ranges[1] == ('a', 'z')
                    && !negated
                {
                    out.push(WildTok::Pred(CharPred::Letter));
                } else {
                    out.push(WildTok::Pred(CharPred::Class { negated, ranges }));
                }
            }
            '{' => {
                let start_b = i + 1;
                while i < chars.len() && chars[i] != '}' {
                    i += 1;
                }
                if i >= chars.len() {
                    return Err("Unclosed repeat '{'".to_string());
                }
                let inner: String = chars[start_b..i].iter().collect();
                i += 1;
                if let Some(comma) = inner.find(',') {
                    let lo = inner[..comma].trim().parse::<usize>().unwrap_or(1);
                    let hi_str = inner[comma + 1..].trim();
                    let hi = if hi_str.is_empty() {
                        lo.max(32)
                    } else {
                        hi_str.parse::<usize>().unwrap_or(lo)
                    };
                    out.push(WildTok::RepeatRange(lo, hi.max(lo)));
                } else {
                    let n = inner.trim().parse::<usize>().unwrap_or(1);
                    out.push(WildTok::RepeatRange(n, n));
                }
            }
            other => {
                out.push(WildTok::Pred(CharPred::Literal(other)));
                i += 1;
            }
        }
    }
    Ok((out, i))
}

fn build_nfa_seq(
    tokens: &[WildTok],
    steps: &mut Vec<NfaStep>,
    group_idx: &mut usize,
) -> (usize, usize) {
    let mut seq_start: Option<usize> = None;
    let mut prev_exit: Option<usize> = None;
    let mut i = 0usize;

    while i < tokens.len() {
        let (atom_s, mut atom_e) = match &tokens[i] {
            WildTok::Star => {
                let sp = steps.len();
                let cons = sp + 1;
                steps.push(NfaStep::Split(cons, usize::MAX));
                steps.push(NfaStep::Consume {
                    pred: CharPred::Any,
                    next: sp,
                });
                (sp, sp)
            }
            WildTok::Pred(p) => {
                let id = steps.len();
                steps.push(NfaStep::Consume {
                    pred: p.clone(),
                    next: usize::MAX,
                });
                (id, id)
            }
            WildTok::WordStart => {
                let id = steps.len();
                steps.push(NfaStep::WordStart(usize::MAX));
                (id, id)
            }
            WildTok::WordEnd => {
                let id = steps.len();
                steps.push(NfaStep::WordEnd(usize::MAX));
                (id, id)
            }
            WildTok::Group(inner) => {
                let g = *group_idx;
                *group_idx += 1;
                let s_save = steps.len();
                steps.push(NfaStep::SaveGroupSlot {
                    slot: g * 2,
                    next: usize::MAX,
                });
                let (in_s, in_e) = build_nfa_seq(inner, steps, group_idx);
                patch_exit(steps, s_save, in_s);
                let e_save = steps.len();
                steps.push(NfaStep::SaveGroupSlot {
                    slot: g * 2 + 1,
                    next: usize::MAX,
                });
                patch_exit(steps, in_e, e_save);
                (s_save, e_save)
            }
            WildTok::OneOrMore | WildTok::RepeatRange(_, _) => {
                i += 1;
                continue;
            }
        };

        let mut final_s = atom_s;
        if i + 1 < tokens.len() {
            match tokens[i + 1] {
                WildTok::OneOrMore => {
                    let sp = steps.len();
                    steps.push(NfaStep::Split(atom_s, usize::MAX));
                    patch_exit(steps, atom_e, sp);
                    atom_e = sp;
                    i += 1;
                }
                WildTok::RepeatRange(lo, hi) => {
                    let base_tok = tokens[i].clone();
                    let mut cur_e = atom_e;
                    for _ in 1..lo {
                        let (cs, ce) =
                            build_nfa_seq(std::slice::from_ref(&base_tok), steps, group_idx);
                        patch_exit(steps, cur_e, cs);
                        cur_e = ce;
                    }
                    let mut opt_exits = Vec::new();
                    for _ in lo..hi.min(lo + 32) {
                        let sp = steps.len();
                        steps.push(NfaStep::Split(usize::MAX, usize::MAX));
                        patch_exit(steps, cur_e, sp);
                        let (cs, ce) =
                            build_nfa_seq(std::slice::from_ref(&base_tok), steps, group_idx);
                        if let NfaStep::Split(ref mut a, _) = steps[sp] {
                            *a = cs;
                        }
                        opt_exits.push(sp);
                        cur_e = ce;
                    }
                    if !opt_exits.is_empty() {
                        let join = steps.len();
                        steps.push(NfaStep::Split(usize::MAX, usize::MAX));
                        patch_exit(steps, cur_e, join);
                        for oe in opt_exits {
                            if let NfaStep::Split(_, ref mut b) = steps[oe] {
                                *b = join;
                            }
                        }
                        if let NfaStep::Split(ref mut a, ref mut b) = steps[join] {
                            *a = usize::MAX;
                            *b = usize::MAX;
                        }
                        cur_e = join;
                    }
                    if lo == 0 {
                        let sp0 = steps.len();
                        steps.push(NfaStep::Split(atom_s, cur_e));
                        final_s = sp0;
                    }
                    atom_e = cur_e;
                    i += 1;
                }
                _ => {}
            }
        }

        if let Some(pe) = prev_exit {
            patch_exit(steps, pe, final_s);
        } else {
            seq_start = Some(final_s);
        }
        prev_exit = Some(atom_e);
        i += 1;
    }

    if let (Some(s), Some(e)) = (seq_start, prev_exit) {
        (s, e)
    } else {
        let id = steps.len();
        steps.push(NfaStep::Split(usize::MAX, usize::MAX));
        (id, id)
    }
}

fn patch_exit(steps: &mut [NfaStep], state: usize, target: usize) {
    match &mut steps[state] {
        NfaStep::Consume { next, .. }
        | NfaStep::SaveGroupSlot { next, .. }
        | NfaStep::WordStart(next)
        | NfaStep::WordEnd(next) => {
            *next = target;
        }
        NfaStep::Split(a, b) => {
            if *a == usize::MAX && *b == usize::MAX {
                *a = target;
                *b = target;
            } else if *b == usize::MAX {
                *b = target;
            } else if *a == usize::MAX {
                *a = target;
            }
        }
        NfaStep::Accept => {}
    }
}

pub fn find_all_in_document(
    doc: &WordDocument,
    pattern: &str,
    use_wildcards: bool,
    case_sensitive: bool,
) -> Result<Vec<WildcardMatch>, crate::EngineError> {
    find_all_in_document_inner(doc, pattern, use_wildcards, case_sensitive)
        .map_err(crate::EngineError::from)
}

fn find_all_in_document_inner(
    doc: &WordDocument,
    pattern: &str,
    use_wildcards: bool,
    case_sensitive: bool,
) -> Result<Vec<WildcardMatch>, String> {
    let compiled = WildcardPattern::compile(pattern, use_wildcards, case_sensitive)?;
    let mut candidate_blocks: Option<Vec<usize>> = None;
    if !case_sensitive
        && compiled.longest_literal.len() >= 3
        && !compiled.longest_literal.contains('\n')
    {
        let sec = DocumentSecondaryIndex::build(doc);
        let qr = DocumentQuery::new()
            .containing_text(compiled.longest_literal.clone())
            .execute(doc, None, Some(&sec));
        let mut idxs: Vec<usize> = qr.hits.into_iter().map(|h| h.block_index).collect();
        idxs.sort_unstable();
        idxs.dedup();
        candidate_blocks = Some(idxs);
    }

    let mut all_matches = Vec::new();
    match candidate_blocks {
        Some(cands) => {
            for bi in cands {
                if let Some(Block::Paragraph(p)) = doc.body.blocks.get(bi) {
                    let txt = paragraph_plain_text(p);
                    all_matches.extend(compiled.find_in_str(&txt, bi));
                }
            }
        }
        None => {
            for (bi, blk) in doc.body.blocks.iter().enumerate() {
                if let Block::Paragraph(p) = blk {
                    let txt = paragraph_plain_text(p);
                    all_matches.extend(compiled.find_in_str(&txt, bi));
                }
            }
        }
    }
    Ok(all_matches)
}

pub fn replace_all_in_document(
    doc: &mut WordDocument,
    pattern: &str,
    replacement: &str,
    use_wildcards: bool,
    case_sensitive: bool,
) -> Result<usize, crate::EngineError> {
    replace_all_in_document_inner(doc, pattern, replacement, use_wildcards, case_sensitive)
        .map_err(crate::EngineError::from)
}

fn replace_all_in_document_inner(
    doc: &mut WordDocument,
    pattern: &str,
    replacement: &str,
    use_wildcards: bool,
    case_sensitive: bool,
) -> Result<usize, String> {
    let compiled = WildcardPattern::compile(pattern, use_wildcards, case_sensitive)?;
    let mut total_replaced = 0usize;

    for (bi, blk) in doc.body.blocks.iter_mut().enumerate() {
        if let Block::Paragraph(p) = blk {
            let txt = paragraph_plain_text(p);
            let hits = compiled.find_in_str(&txt, bi);
            if hits.is_empty() {
                continue;
            }
            let rpr = p
                .inlines
                .iter()
                .find_map(|n| match n {
                    InlineNode::Run(r) => Some(r.props.clone()),
                    _ => None,
                })
                .unwrap_or_default();
            let mut rebuilt = String::with_capacity(txt.len());
            let mut cursor = 0usize;
            for h in &hits {
                rebuilt.push_str(&txt[cursor..h.byte_start]);
                rebuilt.push_str(&expand_replacement_backrefs(
                    replacement,
                    &h.matched_text,
                    &h.groups,
                ));
                cursor = h.byte_end;
                total_replaced += 1;
            }
            rebuilt.push_str(&txt[cursor..]);
            p.inlines = vec![InlineNode::Run(Run {
                attrs: Vec::new(),
                props: rpr,
                items: vec![RunItem::Text(rebuilt)],
            })];
            p.recompute_summary_mask();
        }
    }
    Ok(total_replaced)
}

fn expand_replacement_backrefs(rep: &str, full: &str, groups: &[String]) -> String {
    let expanded = expand_word_special_codes(rep);
    let mut out = String::with_capacity(expanded.len());
    let mut chars = expanded.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' {
            if let Some(&d) = chars.peek() {
                if ('1'..='9').contains(&d) {
                    let idx = (d as u8 - b'1') as usize;
                    if let Some(g) = groups.get(idx) {
                        out.push_str(g);
                    }
                    chars.next();
                    continue;
                }
            }
        } else if c == '^' && chars.peek() == Some(&'&') {
            out.push_str(full);
            chars.next();
            continue;
        }
        out.push(c);
    }
    out
}

#[derive(Debug, Clone)]
pub struct AutoCorrectEngine {
    pub replace_table: BTreeMap<String, String>,
    pub smart_quotes: bool,
    pub smart_dashes: bool,
    pub auto_fractions: bool,
}

impl Default for AutoCorrectEngine {
    fn default() -> Self {
        let mut map = BTreeMap::new();
        for (k, v) in [
            ("(c)", "\u{00A9}"),
            ("(r)", "\u{00AE}"),
            ("(tm)", "\u{2122}"),
            ("->", "\u{2192}"),
            ("<-", "\u{2190}"),
            ("=>", "\u{21D2}"),
            ("teh", "the"),
            ("recieve", "receive"),
            ("seperate", "separate"),
            ("occured", "occurred"),
            ("definately", "definitely"),
            ("되요", "돼요"),
            ("안되", "안 돼"),
            ("웬만하면", "웬만하면"),
            ("왠지", "왠지"),
        ] {
            map.insert(k.to_string(), v.to_string());
        }
        Self {
            replace_table: map,
            smart_quotes: true,
            smart_dashes: true,
            auto_fractions: true,
        }
    }
}

impl AutoCorrectEngine {
    pub fn apply_to_line(&self, input: &str) -> String {
        let mut s = input.to_string();
        if self.smart_dashes {
            s = s.replace("---", "\u{2014}").replace("--", "\u{2013}");
        }
        if self.auto_fractions {
            s = s
                .replace(" 1/2 ", " \u{00BD} ")
                .replace(" 1/4 ", " \u{00BC} ")
                .replace(" 3/4 ", " \u{00BE} ");
        }
        let mut tokens: Vec<String> = Vec::new();
        let mut cur = String::new();
        for ch in s.chars() {
            if ch.is_whitespace() {
                if !cur.is_empty() {
                    if let Some(rep) = self.replace_table.get(&cur) {
                        tokens.push(rep.clone());
                    } else {
                        tokens.push(std::mem::take(&mut cur));
                    }
                    cur.clear();
                }
                tokens.push(ch.to_string());
            } else {
                cur.push(ch);
            }
        }
        if !cur.is_empty() {
            if let Some(rep) = self.replace_table.get(&cur) {
                tokens.push(rep.clone());
            } else {
                tokens.push(cur);
            }
        }
        let joined = tokens.concat();
        if !self.smart_quotes {
            return joined;
        }
        let mut out = String::with_capacity(joined.len());
        let mut prev_ws = true;
        for ch in joined.chars() {
            if ch == '"' {
                out.push(if prev_ws { '\u{201C}' } else { '\u{201D}' });
            } else if ch == '\'' {
                out.push(if prev_ws { '\u{2018}' } else { '\u{2019}' });
            } else {
                out.push(ch);
            }
            prev_ws = ch.is_whitespace() || ch == '(' || ch == '[';
        }
        out
    }

    pub fn apply_enter_autoformat(&self, para: &mut Paragraph) {
        let raw = paragraph_plain_text(para);
        let trimmed = raw.trim_start();
        let mut new_txt: Option<String> = None;

        for (hashes, lvl) in [("### ", 3u8), ("## ", 2u8), ("# ", 1u8)] {
            if let Some(rest) = trimmed.strip_prefix(hashes) {
                para.props.present = true;
                para.props.style_id = Some(format!("Heading{}", lvl));
                para.props.outline_lvl = Some(lvl - 1);
                new_txt = Some(self.apply_to_line(rest));
                break;
            }
        }
        if new_txt.is_none() {
            if let Some(rest) = trimmed
                .strip_prefix("- ")
                .or_else(|| trimmed.strip_prefix("* "))
            {
                para.props.present = true;
                para.props.num_id = Some(2);
                para.props.num_ilvl = Some(0);
                new_txt = Some(self.apply_to_line(rest));
            } else if let Some(rest) = trimmed.strip_prefix("1. ") {
                para.props.present = true;
                para.props.num_id = Some(1);
                para.props.num_ilvl = Some(0);
                new_txt = Some(self.apply_to_line(rest));
            } else {
                new_txt = Some(self.apply_to_line(&raw));
            }
        }

        if let Some(updated) = new_txt {
            para.inlines = vec![InlineNode::Run(Run {
                attrs: Vec::new(),
                props: RunProps::default(),
                items: vec![RunItem::Text(updated)],
            })];
            para.recompute_summary_mask();
        }
    }
}

pub const MAX_RECOVERY_JOURNAL_BYTES: usize = 300 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveryRecord {
    pub seq: u64,
    pub doc_id: String,
    pub payload: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct RecoveryJournal {
    dir: PathBuf,
    journal_path: PathBuf,
    total_bytes: usize,
    next_seq: u64,
}

impl RecoveryJournal {
    pub fn open(dir: impl AsRef<Path>) -> Result<Self, crate::EngineError> {
        Self::open_inner(dir).map_err(crate::EngineError::from)
    }

    fn open_inner(dir: impl AsRef<Path>) -> Result<Self, String> {
        let dir_path = dir.as_ref().to_path_buf();
        fs::create_dir_all(&dir_path).map_err(|e| format!("recovery mkdir error: {}", e))?;
        let jpath = dir_path.join("recovery.journal");
        let existing = if jpath.exists() {
            fs::read(&jpath).map_err(|e| format!("recovery read error: {}", e))?
        } else {
            Vec::new()
        };
        let recs = decode_frames(&existing);
        let max_seq = recs.last().map(|r| r.seq + 1).unwrap_or(1);
        Ok(Self {
            dir: dir_path,
            journal_path: jpath,
            total_bytes: existing.len(),
            next_seq: max_seq,
        })
    }

    pub fn append_checkpoint(
        &mut self,
        doc_id: &str,
        docx_bytes: &[u8],
    ) -> Result<u64, crate::EngineError> {
        self.append_checkpoint_inner(doc_id, docx_bytes)
            .map_err(crate::EngineError::from)
    }

    fn append_checkpoint_inner(&mut self, doc_id: &str, docx_bytes: &[u8]) -> Result<u64, String> {
        let frame = encode_frame(self.next_seq, doc_id, docx_bytes);
        if self.total_bytes.saturating_add(frame.len()) > MAX_RECOVERY_JOURNAL_BYTES {
            return Err("Recovery journal 300 MiB cap exceeded".to_string());
        }
        let mut combined = if self.journal_path.exists() {
            fs::read(&self.journal_path).unwrap_or_default()
        } else {
            Vec::new()
        };
        combined.extend_from_slice(&frame);

        let tmp_path = self
            .dir
            .join(format!("recovery.journal.tmp.{}", self.next_seq));
        fs::write(&tmp_path, &combined).map_err(|e| format!("recovery tmp write error: {}", e))?;
        fs::rename(&tmp_path, &self.journal_path)
            .map_err(|e| format!("recovery atomic rename error: {}", e))?;

        self.total_bytes = combined.len();
        let assigned = self.next_seq;
        self.next_seq += 1;
        Ok(assigned)
    }

    pub fn recover_all(&self) -> Result<Vec<RecoveryRecord>, crate::EngineError> {
        self.recover_all_inner().map_err(crate::EngineError::from)
    }

    fn recover_all_inner(&self) -> Result<Vec<RecoveryRecord>, String> {
        if !self.journal_path.exists() {
            return Ok(Vec::new());
        }
        let raw =
            fs::read(&self.journal_path).map_err(|e| format!("recovery read error: {}", e))?;
        Ok(decode_frames(&raw))
    }

    pub fn clear(&mut self) -> Result<(), crate::EngineError> {
        self.clear_inner().map_err(crate::EngineError::from)
    }

    fn clear_inner(&mut self) -> Result<(), String> {
        if self.journal_path.exists() {
            fs::remove_file(&self.journal_path).map_err(|e| e.to_string())?;
        }
        self.total_bytes = 0;
        Ok(())
    }
}

fn encode_frame(seq: u64, doc_id: &str, payload: &[u8]) -> Vec<u8> {
    let id_b = doc_id.as_bytes();
    let mut body = Vec::with_capacity(8 + 4 + id_b.len() + 4 + payload.len());
    body.extend_from_slice(&seq.to_le_bytes());
    body.extend_from_slice(&(id_b.len() as u32).to_le_bytes());
    body.extend_from_slice(id_b);
    body.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    body.extend_from_slice(payload);

    let crc = crc32_ieee(&body);
    let mut frame = Vec::with_capacity(12 + body.len());
    frame.extend_from_slice(b"DX4J");
    frame.extend_from_slice(&(body.len() as u32).to_le_bytes());
    frame.extend_from_slice(&crc.to_le_bytes());
    frame.extend_from_slice(&body);
    frame
}

fn decode_frames(raw: &[u8]) -> Vec<RecoveryRecord> {
    let mut out = Vec::new();
    let mut p = 0usize;
    while p + 12 <= raw.len() {
        if &raw[p..p + 4] != b"DX4J" {
            break;
        }
        let body_len =
            u32::from_le_bytes([raw[p + 4], raw[p + 5], raw[p + 6], raw[p + 7]]) as usize;
        let expected_crc = u32::from_le_bytes([raw[p + 8], raw[p + 9], raw[p + 10], raw[p + 11]]);
        if p + 12 + body_len > raw.len() {
            break;
        }
        let body = &raw[p + 12..p + 12 + body_len];
        if crc32_ieee(body) != expected_crc || body.len() < 16 {
            break;
        }
        let seq = u64::from_le_bytes([
            body[0], body[1], body[2], body[3], body[4], body[5], body[6], body[7],
        ]);
        let id_len = u32::from_le_bytes([body[8], body[9], body[10], body[11]]) as usize;
        if 12 + id_len + 4 > body.len() {
            break;
        }
        let doc_id = String::from_utf8_lossy(&body[12..12 + id_len]).into_owned();
        let pl_off = 12 + id_len;
        let pl_len = u32::from_le_bytes([
            body[pl_off],
            body[pl_off + 1],
            body[pl_off + 2],
            body[pl_off + 3],
        ]) as usize;
        if pl_off + 4 + pl_len > body.len() {
            break;
        }
        let payload = body[pl_off + 4..pl_off + 4 + pl_len].to_vec();
        out.push(RecoveryRecord {
            seq,
            doc_id,
            payload,
        });
        p += 12 + body_len;
    }
    out
}
