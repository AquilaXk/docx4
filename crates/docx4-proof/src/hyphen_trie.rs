// SPDX-License-Identifier: MIT OR Apache-2.0
//! Compressed Liang TeX hyphenation radix trie (`CompactHyphenTrie`) with configurable
//! `left_hyphen_min` and `right_hyphen_min` thresholds, custom exception dictionary parser,
//! pattern priority merging, and soft-hyphen (`\u{00AD}`) or custom delimiter insertion.

use crate::hyphen_liang::DEFAULT_EN_US_PATTERNS;
use std::collections::{BTreeMap, HashMap};

/// Unicode soft hyphen character (`U+00AD`).
pub const SOFT_HYPHEN: &str = "\u{00AD}";

/// Strategy controlling how conflicting pattern weights are reconciled during merges.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatternMergePolicy {
    MaxWeight,
    OverrideExisting,
    KeepExisting,
}

/// Configuration thresholds for Liang hyphenation break suppression.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HyphenTrieConfig {
    pub left_hyphen_min: usize,
    pub right_hyphen_min: usize,
    pub min_word_len: usize,
}

impl Default for HyphenTrieConfig {
    fn default() -> Self {
        Self {
            left_hyphen_min: 2,
            right_hyphen_min: 3,
            min_word_len: 5,
        }
    }
}

/// Parsed Liang TeX pattern consisting of lowercase letters and positional weights.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedPattern {
    pub letters: Vec<char>,
    pub weights: Vec<(u8, u8)>,
}

/// Structural diagnostics for a compressed radix hyphenation trie.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TrieStats {
    pub node_count: usize,
    pub pattern_count: usize,
    pub exception_count: usize,
    pub total_edge_chars: usize,
    pub max_depth: usize,
}

#[derive(Debug, Clone, Default)]
struct RadixNode {
    edge: Vec<char>,
    children: Vec<u32>,
    weights: Vec<(u8, u8)>,
}

/// Compressed radix trie implementing Frank Liang's TeX hyphenation algorithm.
#[derive(Debug, Clone)]
pub struct CompactHyphenTrie {
    nodes: Vec<RadixNode>,
    exceptions: HashMap<String, Vec<usize>>,
    config: HyphenTrieConfig,
    pattern_count: usize,
}

impl Default for CompactHyphenTrie {
    fn default() -> Self {
        Self::english_us()
    }
}

impl CompactHyphenTrie {
    /// Creates an empty compressed hyphenation trie with the given configuration.
    pub fn new(config: HyphenTrieConfig) -> Self {
        let clamped = HyphenTrieConfig {
            left_hyphen_min: config.left_hyphen_min.max(1),
            right_hyphen_min: config.right_hyphen_min.max(1),
            min_word_len: config.min_word_len.max(2),
        };
        Self {
            nodes: vec![RadixNode::default()],
            exceptions: HashMap::new(),
            config: clamped,
            pattern_count: 0,
        }
    }

    /// Creates a pre-populated US English compressed radix hyphenation trie.
    pub fn english_us() -> Self {
        let mut trie = Self::new(HyphenTrieConfig::default());
        trie.merge_patterns(&DEFAULT_EN_US_PATTERNS, PatternMergePolicy::MaxWeight);
        trie.parse_exceptions(
            "hy-phen-a-tion doc-u-ment par-a-graph al-go-rithm ar-chi-tec-ture as-so-ciate pro-ject man-u-script",
        );
        trie
    }

    /// Returns the active hyphenation threshold configuration.
    pub fn config(&self) -> HyphenTrieConfig {
        self.config
    }

    /// Updates `left_hyphen_min` and `right_hyphen_min` thresholds (clamped to >= 1).
    pub fn set_thresholds(&mut self, left_hyphen_min: usize, right_hyphen_min: usize) {
        self.config.left_hyphen_min = left_hyphen_min.max(1);
        self.config.right_hyphen_min = right_hyphen_min.max(1);
    }

    /// Inserts a single Liang pattern string using the specified merge policy.
    pub fn insert_pattern(&mut self, raw_pattern: &str, policy: PatternMergePolicy) -> bool {
        let Some(parsed) = parse_liang_pattern(raw_pattern) else {
            return false;
        };
        self.insert_parsed_pattern(&parsed.letters, &parsed.weights, policy);
        true
    }

    /// Merges a slice of raw Liang patterns into this trie with the given priority policy.
    pub fn merge_patterns(&mut self, patterns: &[&str], policy: PatternMergePolicy) -> usize {
        patterns
            .iter()
            .filter(|&&p| self.insert_pattern(p, policy))
            .count()
    }

    /// Merges all patterns and exceptions from another `CompactHyphenTrie` into `self`.
    pub fn merge_trie(&mut self, other: &CompactHyphenTrie, policy: PatternMergePolicy) -> usize {
        let count = other
            .export_patterns()
            .iter()
            .filter(|p| self.insert_pattern(p, policy))
            .count();
        for (word, breaks) in &other.exceptions {
            if policy == PatternMergePolicy::KeepExisting {
                self.exceptions
                    .entry(word.clone())
                    .or_insert_with(|| breaks.clone());
            } else {
                self.exceptions.insert(word.clone(), breaks.clone());
            }
        }
        count
    }

    /// Parses TeX `\patterns{...}` and `\hyphenation{...}` sections from a pattern file.
    pub fn parse_tex_source(&mut self, tex: &str, policy: PatternMergePolicy) -> (usize, usize) {
        let (mut pats, mut excs) = (0usize, 0usize);
        let mut in_exceptions = false;
        for raw_line in tex.lines() {
            let line = raw_line.split('%').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            if line.starts_with("\\patterns") {
                in_exceptions = false;
                continue;
            }
            if line.starts_with("\\hyphenation") {
                in_exceptions = true;
                continue;
            }
            for token in line.split_whitespace() {
                let clean = token.trim_matches(|c| matches!(c, '{' | '}'));
                if clean.is_empty() || clean.starts_with('\\') {
                    continue;
                }
                if in_exceptions {
                    excs += usize::from(self.add_exception(clean));
                } else {
                    pats += usize::from(self.insert_pattern(clean, policy));
                }
            }
        }
        (pats, excs)
    }

    /// Parses whitespace- or comma-separated hyphenation exceptions (`as-so-ciate`, `pro-ject`).
    pub fn parse_exceptions(&mut self, raw_exceptions: &str) -> usize {
        raw_exceptions
            .split(|c: char| c.is_whitespace() || c == ',' || c == ';')
            .map(str::trim)
            .filter(|t| !t.is_empty() && !t.starts_with('#'))
            .filter(|t| self.add_exception(t))
            .count()
    }

    /// Registers a single hyphenation exception entry (e.g. `"as-so-ciate"` or `"nohyphen"`).
    pub(crate) fn add_exception(&mut self, spec: &str) -> bool {
        let mut plain = String::new();
        let mut breaks = Vec::new();
        let mut char_pos = 0usize;
        for ch in spec.chars() {
            if ch == '-' || ch == '=' {
                if char_pos > 0 && breaks.last().copied() != Some(char_pos) {
                    breaks.push(char_pos);
                }
            } else if ch.is_alphabetic() {
                for lc in ch.to_lowercase() {
                    plain.push(lc);
                    char_pos += 1;
                }
            }
        }
        if plain.is_empty() {
            return false;
        }
        self.exceptions.insert(plain, breaks);
        true
    }

    /// Removes a previously registered exception word; returns true if present.
    pub fn remove_exception(&mut self, word: &str) -> bool {
        self.exceptions.remove(&word.to_lowercase()).is_some()
    }

    /// Returns character-index hyphenation positions for a single word or hyphenated compound.
    pub(crate) fn hyphenate_char_positions(&self, word: &str) -> Vec<usize> {
        if word.contains('-') {
            return self.hyphenate_compound_parts(word);
        }
        let chars: Vec<char> = word.chars().collect();
        let n = chars.len();
        let min_req = self
            .config
            .min_word_len
            .max(self.config.left_hyphen_min + self.config.right_hyphen_min);
        if n < min_req || !chars.iter().all(|c| c.is_alphabetic()) {
            return Vec::new();
        }
        let lower = word.to_lowercase();
        if let Some(exc) = self.exceptions.get(&lower) {
            return exc
                .iter()
                .copied()
                .filter(|&b| {
                    b >= self.config.left_hyphen_min && b + self.config.right_hyphen_min <= n
                })
                .collect();
        }
        self.score_word_breaks(&lower, n)
    }

    /// Returns UTF-8 byte offsets of all valid hyphenation points in `word`.
    pub fn hyphenate_byte_offsets(&self, word: &str) -> Vec<usize> {
        let char_positions = self.hyphenate_char_positions(word);
        if char_positions.is_empty() {
            return Vec::new();
        }
        let byte_map: Vec<usize> = word.char_indices().map(|(b, _)| b).collect();
        char_positions
            .into_iter()
            .filter_map(|ci| byte_map.get(ci).copied())
            .collect()
    }

    /// Inserts Unicode soft hyphens (`\u{00AD}`) at valid hyphenation boundaries.
    pub fn insert_soft_hyphens(&self, word: &str) -> String {
        self.insert_delimiter(word, SOFT_HYPHEN)
    }

    /// Inserts `delimiter` at every valid hyphenation boundary in `word`.
    pub fn insert_delimiter(&self, word: &str, delimiter: &str) -> String {
        let offsets = self.hyphenate_byte_offsets(word);
        if offsets.is_empty() {
            return word.to_string();
        }
        let mut out = String::with_capacity(word.len() + offsets.len() * delimiter.len());
        let mut prev = 0usize;
        for b in offsets {
            out.push_str(&word[prev..b]);
            out.push_str(delimiter);
            prev = b;
        }
        out.push_str(&word[prev..]);
        out
    }

    /// Hyphenates every alphabetic word inside a paragraph while preserving punctuation/spaces.
    pub fn hyphenate_text(&self, text: &str, delimiter: &str) -> String {
        let mut out = String::with_capacity(text.len() + text.len() / 4);
        let mut start: Option<usize> = None;
        for (idx, ch) in text.char_indices() {
            if ch.is_alphabetic() {
                if start.is_none() {
                    start = Some(idx);
                }
            } else {
                if let Some(s) = start.take() {
                    out.push_str(&self.insert_delimiter(&text[s..idx], delimiter));
                }
                out.push(ch);
            }
        }
        if let Some(s) = start {
            out.push_str(&self.insert_delimiter(&text[s..], delimiter));
        }
        out
    }

    /// Computes compression and size statistics for the radix trie.
    pub fn stats(&self) -> TrieStats {
        TrieStats {
            node_count: self.nodes.len(),
            pattern_count: self.pattern_count,
            exception_count: self.exceptions.len(),
            total_edge_chars: self.nodes.iter().map(|n| n.edge.len()).sum(),
            max_depth: self.compute_max_depth(),
        }
    }

    /// Reconstructs all canonical Liang pattern strings stored in the radix trie.
    pub fn export_patterns(&self) -> Vec<String> {
        let mut out = Vec::new();
        let mut prefix = Vec::new();
        self.collect_patterns_dfs(0, &mut prefix, &mut out);
        out.sort();
        out
    }

    fn hyphenate_compound_parts(&self, word: &str) -> Vec<usize> {
        let mut out = Vec::new();
        let mut char_offset = 0usize;
        for part in word.split('-') {
            for pos in self.hyphenate_char_positions(part) {
                out.push(char_offset + pos);
            }
            char_offset += part.chars().count() + 1;
        }
        out
    }

    fn score_word_breaks(&self, lower: &str, char_len: usize) -> Vec<usize> {
        let mut framed = Vec::with_capacity(char_len + 2);
        framed.push('.');
        framed.extend(lower.chars());
        framed.push('.');
        let mut scores = vec![0u8; framed.len() + 1];
        for start in 0..framed.len() {
            self.walk_radix_from(&framed, start, &mut scores);
        }
        let upper = char_len.saturating_sub(self.config.right_hyphen_min);
        (self.config.left_hyphen_min..=upper)
            .filter(|&p| scores.get(p + 1).is_some_and(|&s| (s & 1) == 1))
            .collect()
    }

    fn walk_radix_from(&self, framed: &[char], start: usize, scores: &mut [u8]) {
        let mut cur = 0usize;
        let mut offset = start;
        while offset < framed.len() {
            let Some(cid) = self
                .find_child_slot(cur, framed[offset])
                .map(|s| self.nodes[cur].children[s] as usize)
            else {
                break;
            };
            let edge = &self.nodes[cid].edge;
            if framed.len() - offset < edge.len()
                || &framed[offset..offset + edge.len()] != edge.as_slice()
            {
                break;
            }
            offset += edge.len();
            cur = cid;
            for &(rel_pos, weight) in &self.nodes[cur].weights {
                if let Some(slot) = scores.get_mut(start + usize::from(rel_pos)) {
                    if weight > *slot {
                        *slot = weight;
                    }
                }
            }
        }
    }

    fn insert_parsed_pattern(
        &mut self,
        letters: &[char],
        weights: &[(u8, u8)],
        policy: PatternMergePolicy,
    ) {
        let (mut cur, mut pos) = (0usize, 0usize);
        while pos < letters.len() {
            let rem = &letters[pos..];
            let Some(slot) = self.find_child_slot(cur, rem[0]) else {
                let leaf = self.alloc_node(rem.to_vec(), weights.to_vec());
                self.insert_child_sorted(cur, leaf);
                self.pattern_count += 1;
                return;
            };
            let cid = self.nodes[cur].children[slot] as usize;
            let common = common_prefix_len(&self.nodes[cid].edge, rem);
            let edge_len = self.nodes[cid].edge.len();
            if common == edge_len && common == rem.len() {
                let empty = self.nodes[cid].weights.is_empty();
                merge_weights(&mut self.nodes[cid].weights, weights, policy);
                self.pattern_count += usize::from(empty && !self.nodes[cid].weights.is_empty());
                return;
            }
            if common == edge_len {
                cur = cid;
                pos += common;
                continue;
            }
            self.split_edge(cur, slot, cid, common, rem, weights, policy);
            return;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn split_edge(
        &mut self,
        parent: usize,
        slot: usize,
        cid: usize,
        common: usize,
        rem: &[char],
        weights: &[(u8, u8)],
        policy: PatternMergePolicy,
    ) {
        let shared = self.nodes[cid].edge[..common].to_vec();
        self.nodes[cid].edge = self.nodes[cid].edge[common..].to_vec();
        let split_id = self.alloc_node(shared, Vec::new());
        self.nodes[split_id].children.push(cid as u32);
        self.nodes[parent].children[slot] = split_id as u32;
        if common == rem.len() {
            merge_weights(&mut self.nodes[split_id].weights, weights, policy);
        } else {
            let leaf = self.alloc_node(rem[common..].to_vec(), weights.to_vec());
            self.insert_child_sorted(split_id, leaf);
        }
        self.pattern_count += 1;
    }

    fn alloc_node(&mut self, edge: Vec<char>, weights: Vec<(u8, u8)>) -> usize {
        let id = self.nodes.len();
        self.nodes.push(RadixNode {
            edge,
            children: Vec::new(),
            weights,
        });
        id
    }

    fn find_child_slot(&self, parent: usize, first_ch: char) -> Option<usize> {
        self.nodes[parent]
            .children
            .binary_search_by(|&cid| {
                self.nodes[cid as usize]
                    .edge
                    .first()
                    .copied()
                    .unwrap_or('\0')
                    .cmp(&first_ch)
            })
            .ok()
    }

    fn insert_child_sorted(&mut self, parent: usize, child_id: usize) {
        let first_ch = self.nodes[child_id].edge.first().copied().unwrap_or('\0');
        let pos = self.nodes[parent]
            .children
            .binary_search_by(|&cid| {
                self.nodes[cid as usize]
                    .edge
                    .first()
                    .copied()
                    .unwrap_or('\0')
                    .cmp(&first_ch)
            })
            .unwrap_or_else(|i| i);
        self.nodes[parent].children.insert(pos, child_id as u32);
    }

    fn compute_max_depth(&self) -> usize {
        let mut max_d = 0usize;
        let mut stack = vec![(0usize, 0usize)];
        while let Some((id, d)) = stack.pop() {
            max_d = max_d.max(d);
            for &cid in &self.nodes[id].children {
                stack.push((cid as usize, d + 1));
            }
        }
        max_d
    }

    fn collect_patterns_dfs(&self, id: usize, prefix: &mut Vec<char>, out: &mut Vec<String>) {
        let prev_len = prefix.len();
        prefix.extend_from_slice(&self.nodes[id].edge);
        if !self.nodes[id].weights.is_empty() {
            out.push(format_liang_pattern(prefix, &self.nodes[id].weights));
        }
        for &cid in &self.nodes[id].children {
            self.collect_patterns_dfs(cid as usize, prefix, out);
        }
        prefix.truncate(prev_len);
    }
}

/// Parses a Liang pattern string (e.g. `".al3t"`, `"2b1b"`) into letters and positional weights.
pub(crate) fn parse_liang_pattern(raw: &str) -> Option<ParsedPattern> {
    let mut letters = Vec::new();
    let mut weights = Vec::new();
    let mut pending = 0u8;
    for ch in raw.trim().chars() {
        if let Some(d) = ch.to_digit(10) {
            pending = d as u8;
        } else {
            if pending > 0 {
                weights.push((letters.len() as u8, pending));
                pending = 0;
            }
            letters.extend(ch.to_lowercase());
        }
    }
    if pending > 0 {
        weights.push((letters.len() as u8, pending));
    }
    (!letters.is_empty() && !weights.is_empty()).then_some(ParsedPattern { letters, weights })
}

fn format_liang_pattern(letters: &[char], weights: &[(u8, u8)]) -> String {
    let wmap: BTreeMap<usize, u8> = weights.iter().map(|&(p, w)| (usize::from(p), w)).collect();
    let mut out = String::with_capacity(letters.len() + weights.len());
    for (idx, &ch) in letters.iter().enumerate() {
        if let Some(&w) = wmap.get(&idx) {
            out.push((b'0' + w.min(9)) as char);
        }
        out.push(ch);
    }
    if let Some(&w) = wmap.get(&letters.len()) {
        out.push((b'0' + w.min(9)) as char);
    }
    out
}

fn common_prefix_len(a: &[char], b: &[char]) -> usize {
    a.iter().zip(b.iter()).take_while(|(x, y)| x == y).count()
}

fn merge_weights(target: &mut Vec<(u8, u8)>, incoming: &[(u8, u8)], policy: PatternMergePolicy) {
    if policy == PatternMergePolicy::OverrideExisting && !target.is_empty() {
        target.clear();
        target.extend_from_slice(incoming);
        return;
    }
    if policy == PatternMergePolicy::KeepExisting && !target.is_empty() {
        return;
    }
    for &(pos, weight) in incoming {
        if let Some(slot) = target.iter_mut().find(|(p, _)| *p == pos) {
            slot.1 = slot.1.max(weight);
        } else {
            target.push((pos, weight));
        }
    }
}
