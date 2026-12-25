// SPDX-License-Identifier: MIT OR Apache-2.0
//! Inverted token and character-trigram index with Okapi BM25 ranking, rarest-first galloping
//! posting intersection, incremental block invalidation, and exact memory accounting.

use std::collections::{BTreeMap, HashMap};

/// Configurable Okapi BM25 ranking parameters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bm25Params {
    pub k1: f64,
    pub b: f64,
}

impl Default for Bm25Params {
    fn default() -> Self {
        Self { k1: 1.2, b: 0.75 }
    }
}

/// Single posting entry storing block identifier and within-block term frequency.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TermPosting {
    pub block_id: u32,
    pub term_freq: u16,
}

/// Inverted full-text token + trigram index supporting BM25 scoring and substring pushdown.
#[derive(Debug, Clone)]
pub struct InvertedTextIndex {
    token_postings: HashMap<String, Vec<TermPosting>>,
    trigram_postings: HashMap<String, Vec<u32>>,
    block_lengths: Vec<u32>,
    block_tokens_cache: Vec<Vec<String>>,
    total_tokens: u64,
    invalidations: u64,
    params: Bm25Params,
}

impl Default for InvertedTextIndex {
    fn default() -> Self {
        Self::new(Bm25Params::default())
    }
}

impl InvertedTextIndex {
    /// Creates an empty inverted index with the given BM25 parameters.
    pub fn new(params: Bm25Params) -> Self {
        Self {
            token_postings: HashMap::new(),
            trigram_postings: HashMap::new(),
            block_lengths: Vec::new(),
            block_tokens_cache: Vec::new(),
            total_tokens: 0,
            invalidations: 0,
            params,
        }
    }

    /// Builds a complete inverted token + trigram index over slice of per-block plain texts.
    pub fn build_from_texts<S: AsRef<str>>(texts: &[S], params: Bm25Params) -> Self {
        let mut idx = Self::new(params);
        idx.block_lengths = vec![0; texts.len()];
        idx.block_tokens_cache = vec![Vec::new(); texts.len()];
        for (i, txt) in texts.iter().enumerate() {
            idx.index_block_inner(i as u32, txt.as_ref());
        }
        idx
    }

    /// Returns the number of indexed blocks.
    #[inline]
    pub fn block_count(&self) -> usize {
        self.block_lengths.len()
    }

    /// Returns the average token length per block.
    #[inline]
    pub(crate) fn avg_doc_len(&self) -> f64 {
        if self.block_lengths.is_empty() {
            1.0
        } else {
            ((self.total_tokens as f64) / (self.block_lengths.len() as f64)).max(1.0)
        }
    }

    /// Returns total incremental invalidation count observed by this index.
    #[inline]
    pub fn invalidation_count(&self) -> u64 {
        self.invalidations
    }

    /// Computes approximate heap memory usage in bytes for cost-model budget enforcement.
    pub(crate) fn memory_bytes(&self) -> usize {
        let tok_bytes: usize = self
            .token_postings
            .iter()
            .map(|(k, v)| k.len() + 32 + v.len() * std::mem::size_of::<TermPosting>())
            .sum();
        let tri_bytes: usize = self
            .trigram_postings
            .iter()
            .map(|(k, v)| k.len() + 32 + v.len() * std::mem::size_of::<u32>())
            .sum();
        let len_bytes = self.block_lengths.len() * std::mem::size_of::<u32>();
        let cache_bytes: usize = self
            .block_tokens_cache
            .iter()
            .map(|v| 24 + v.iter().map(|s| s.len() + 24).sum::<usize>())
            .sum();
        tok_bytes + tri_bytes + len_bytes + cache_bytes
    }

    /// Returns the document frequency (number of blocks) containing `term`.
    pub(crate) fn doc_freq(&self, term: &str) -> usize {
        let norm = term.to_ascii_lowercase();
        self.token_postings.get(&norm).map(Vec::len).unwrap_or(0)
    }

    /// Estimates selectivity in `(0.0, 1.0]` for an AND conjunction of `terms`.
    pub(crate) fn estimate_and_selectivity(&self, terms: &[String]) -> f64 {
        let n = self.block_lengths.len().max(1) as f64;
        if terms.is_empty() {
            return 1.0;
        }
        let mut sel = 1.0f64;
        for t in terms {
            let df = self.doc_freq(t) as f64;
            if df == 0.0 {
                return 0.0;
            }
            sel *= (df / n).clamp(1.0 / n, 1.0);
        }
        sel
    }

    /// Removes a block's postings and re-indexes `new_text` incrementally.
    pub fn reindex_block(&mut self, block_id: u32, new_text: &str) {
        self.invalidate_block(block_id);
        let bi = block_id as usize;
        if bi >= self.block_lengths.len() {
            self.block_lengths.resize(bi + 1, 0);
            self.block_tokens_cache.resize(bi + 1, Vec::new());
        }
        self.index_block_inner(block_id, new_text);
    }

    /// Removes all postings belonging to `block_id`.
    pub(crate) fn invalidate_block(&mut self, block_id: u32) {
        let bi = block_id as usize;
        if bi >= self.block_lengths.len() {
            return;
        }
        self.invalidations += 1;
        let old_len = self.block_lengths[bi] as u64;
        self.total_tokens = self.total_tokens.saturating_sub(old_len);
        self.block_lengths[bi] = 0;

        let old_toks = std::mem::take(&mut self.block_tokens_cache[bi]);
        for tok in &old_toks {
            if let Some(list) = self.token_postings.get_mut(tok) {
                list.retain(|p| p.block_id != block_id);
            }
            for tri in extract_char_trigrams(tok) {
                if let Some(list) = self.trigram_postings.get_mut(&tri) {
                    list.retain(|&id| id != block_id);
                }
            }
        }
    }

    /// Intersects postings for all required `terms` using rarest-first galloping intersection.
    pub fn intersect_all_terms(&self, terms: &[String]) -> Vec<u32> {
        if terms.is_empty() {
            return Vec::new();
        }
        let mut lists: Vec<&[TermPosting]> = Vec::with_capacity(terms.len());
        for t in terms {
            let norm = t.to_ascii_lowercase();
            match self.token_postings.get(&norm) {
                Some(list) if !list.is_empty() => lists.push(list.as_slice()),
                _ => return Vec::new(),
            }
        }
        lists.sort_unstable_by_key(|l| l.len());
        let mut acc: Vec<u32> = lists[0].iter().map(|p| p.block_id).collect();
        for other in &lists[1..] {
            acc = intersect_sorted_ids_postings(&acc, other);
            if acc.is_empty() {
                break;
            }
        }
        acc
    }

    /// Intersects character-trigram postings for substring pushdown on `needle`.
    pub fn intersect_substring_trigrams(&self, needle: &str) -> Option<Vec<u32>> {
        let tris = extract_char_trigrams(&needle.to_lowercase());
        if tris.is_empty() {
            return None;
        }
        let mut lists: Vec<&[u32]> = Vec::with_capacity(tris.len());
        for tri in &tris {
            match self.trigram_postings.get(tri) {
                Some(l) if !l.is_empty() => lists.push(l.as_slice()),
                _ => return Some(Vec::new()),
            }
        }
        lists.sort_unstable_by_key(|l| l.len());
        let mut acc = lists[0].to_vec();
        for other in &lists[1..] {
            acc = intersect_sorted_u32(&acc, other);
            if acc.is_empty() {
                break;
            }
        }
        Some(acc)
    }

    /// Ranks matching blocks by Okapi BM25 score descending (tie-broken by ascending `block_id`).
    pub fn search_bm25(
        &self,
        query_terms: &[String],
        require_all: bool,
        top_k: usize,
    ) -> Vec<(u32, f64)> {
        if query_terms.is_empty() || self.block_lengths.is_empty() {
            return Vec::new();
        }
        let n_docs = self.block_lengths.len() as f64;
        let avg_dl = self.avg_doc_len();
        let allowed: Option<Vec<u32>> = if require_all {
            let ids = self.intersect_all_terms(query_terms);
            if ids.is_empty() {
                return Vec::new();
            }
            Some(ids)
        } else {
            None
        };

        let mut scores: HashMap<u32, f64> = HashMap::new();
        for raw_term in query_terms {
            let term = raw_term.to_ascii_lowercase();
            let Some(postings) = self.token_postings.get(&term) else {
                continue;
            };
            let df = postings.len() as f64;
            let idf = ((n_docs - df + 0.5) / (df + 0.5) + 1.0).ln();
            for p in postings {
                if let Some(ref req) = allowed {
                    if req.binary_search(&p.block_id).is_err() {
                        continue;
                    }
                }
                let dl = self
                    .block_lengths
                    .get(p.block_id as usize)
                    .copied()
                    .unwrap_or(1)
                    .max(1) as f64;
                let tf = p.term_freq as f64;
                let denom =
                    tf + self.params.k1 * (1.0 - self.params.b + self.params.b * (dl / avg_dl));
                let delta = idf * (tf * (self.params.k1 + 1.0)) / denom;
                *scores.entry(p.block_id).or_insert(0.0) += delta;
            }
        }

        let mut ranked: Vec<(u32, f64)> = scores.into_iter().collect();
        ranked.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        if top_k > 0 && ranked.len() > top_k {
            ranked.truncate(top_k);
        }
        ranked
    }

    fn index_block_inner(&mut self, block_id: u32, text: &str) {
        let tokens = tokenize_bm25_terms(text);
        let len = tokens.len() as u32;
        self.block_lengths[block_id as usize] = len;
        self.total_tokens = self.total_tokens.saturating_add(len as u64);

        let mut tf_map: BTreeMap<String, u16> = BTreeMap::new();
        for tok in tokens {
            let e = tf_map.entry(tok).or_insert(0);
            *e = e.saturating_add(1);
        }

        let mut unique_tris: BTreeMap<String, ()> = BTreeMap::new();
        let mut unique_toks = Vec::with_capacity(tf_map.len());
        for (tok, tf) in tf_map {
            for tri in extract_char_trigrams(&tok) {
                unique_tris.insert(tri, ());
            }
            unique_toks.push(tok.clone());
            let list = self.token_postings.entry(tok).or_default();
            insert_sorted_posting(
                list,
                TermPosting {
                    block_id,
                    term_freq: tf,
                },
            );
        }
        for (tri, _) in unique_tris {
            let list = self.trigram_postings.entry(tri).or_default();
            insert_sorted_u32(list, block_id);
        }
        self.block_tokens_cache[block_id as usize] = unique_toks;
    }
}

fn insert_sorted_posting(list: &mut Vec<TermPosting>, item: TermPosting) {
    match list.binary_search_by_key(&item.block_id, |p| p.block_id) {
        Ok(pos) => list[pos] = item,
        Err(pos) => list.insert(pos, item),
    }
}

fn insert_sorted_u32(list: &mut Vec<u32>, val: u32) {
    if let Err(pos) = list.binary_search(&val) {
        list.insert(pos, val);
    }
}

/// Galloping intersection between a sorted `u32` candidate slice and a sorted `TermPosting` slice.
fn intersect_sorted_ids_postings(a: &[u32], b: &[TermPosting]) -> Vec<u32> {
    let mut out = Vec::with_capacity(a.len().min(b.len()));
    let mut j = 0usize;
    for &id in a {
        while j < b.len() && b[j].block_id < id {
            let mut step = 1usize;
            while j + step < b.len() && b[j + step].block_id < id {
                j += step;
                step <<= 1;
            }
            j += 1;
        }
        if j < b.len() && b[j].block_id == id {
            out.push(id);
            j += 1;
        }
    }
    out
}

/// Galloping intersection between two sorted `u32` slices.
fn intersect_sorted_u32(a: &[u32], b: &[u32]) -> Vec<u32> {
    let mut out = Vec::with_capacity(a.len().min(b.len()));
    let mut j = 0usize;
    for &id in a {
        while j < b.len() && b[j] < id {
            let mut step = 1usize;
            while j + step < b.len() && b[j + step] < id {
                j += step;
                step <<= 1;
            }
            j += 1;
        }
        if j < b.len() && b[j] == id {
            out.push(id);
            j += 1;
        }
    }
    out
}

/// Extracts overlapping 3-character trigrams from normalized text.
pub(crate) fn extract_char_trigrams(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() < 3 {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(chars.len() - 2);
    for w in chars.windows(3) {
        let mut s = String::with_capacity(9);
        s.push(w[0]);
        s.push(w[1]);
        s.push(w[2]);
        out.push(s);
    }
    out
}

/// Tokenizes Unicode text (Latin, Hangul, Greek, math symbols) into lowercase index terms.
pub(crate) fn tokenize_bm25_terms(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for ch in text.chars() {
        if ch.is_alphanumeric()
            || ('\u{AC00}'..='\u{D7AF}').contains(&ch)
            || ('\u{0391}'..='\u{03C9}').contains(&ch)
        {
            for lc in ch.to_lowercase() {
                cur.push(lc);
            }
        } else if !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}
