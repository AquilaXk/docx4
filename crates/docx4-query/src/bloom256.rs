// SPDX-License-Identifier: MIT OR Apache-2.0
//! 256-bit cache-line-friendly per-block Bloom filter (`[u64; 4]`) using Kirsch-Mitzenmacher
//! double hashing across separate token, trigram, style, and attribute namespaces.

/// 256-bit Bloom filter stored inline as four `u64` words (32 bytes).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct Bloom256 {
    pub words: [u64; 4],
}

const NS_TOKEN: u64 = 0x517C_C1B7_2722_0A95;
const NS_TRIGRAM: u64 = 0x2545_F491_4F6C_DD1D;
const NS_STYLE: u64 = 0x94D0_49BB_1331_11EB;
const NS_ATTR: u64 = 0xBF58_476D_1CE4_E5B9;

impl Bloom256 {
    /// Number of bits in a `Bloom256` signature.
    pub const BITS: usize = 256;

    /// Number of independent probe bits set per inserted item.
    pub const NUM_HASHES: usize = 4;

    /// Creates an empty 256-bit signature.
    #[inline]
    pub const fn new() -> Self {
        Self { words: [0; 4] }
    }

    /// Returns the exact memory footprint of a single `Bloom256` in bytes.
    #[inline]
    pub const fn memory_bytes() -> usize {
        std::mem::size_of::<Self>()
    }

    /// Returns `true` if no bits are set.
    #[inline]
    pub const fn is_empty(&self) -> bool {
        (self.words[0] | self.words[1] | self.words[2] | self.words[3]) == 0
    }

    /// Sets a single bit at index `bit_idx & 255`.
    #[inline]
    pub fn set_bit(&mut self, bit_idx: usize) {
        let idx = bit_idx & 0xFF;
        self.words[idx >> 6] |= 1u64 << (idx & 63);
    }

    /// Inserts a domain-separated byte slice using 4 Kirsch-Mitzenmacher double-hash probes.
    #[inline]
    pub(crate) fn insert_namespaced(&mut self, namespace: u64, bytes: &[u8]) {
        let (h1, h2) = double_hash64(namespace, bytes);
        for k in 0..Self::NUM_HASHES as u64 {
            let bit = (h1.wrapping_add(k.wrapping_mul(h2)) >> 56) as usize;
            self.set_bit(bit);
        }
    }

    /// Inserts a normalized lowercase token into the token namespace.
    pub fn insert_token(&mut self, token: &str) {
        let low = token.to_ascii_lowercase();
        self.insert_namespaced(NS_TOKEN, low.as_bytes());
    }

    /// Inserts all overlapping 3-character trigrams of `text` (case-folded) into the trigram namespace.
    pub(crate) fn insert_trigrams(&mut self, text: &str) {
        let chars: Vec<char> = text.chars().flat_map(|c| c.to_lowercase()).collect();
        if chars.len() < 3 {
            return;
        }
        let mut buf = [0u8; 12];
        for win in chars.windows(3) {
            let mut len = 0usize;
            for &ch in win {
                let slice = ch.encode_utf8(&mut buf[len..]);
                len += slice.len();
            }
            self.insert_namespaced(NS_TRIGRAM, &buf[..len]);
        }
    }

    /// Inserts a style identifier (case-insensitive) into the style namespace.
    pub fn insert_style(&mut self, style_id: &str) {
        let low = style_id.to_ascii_lowercase();
        self.insert_namespaced(NS_STYLE, low.as_bytes());
    }

    /// Inserts a key/value attribute pair into the attribute namespace.
    pub fn insert_attr(&mut self, key: &str, value: &str) {
        let mut combined = String::with_capacity(key.len() + 1 + value.len());
        combined.push_str(&key.to_ascii_lowercase());
        combined.push('=');
        combined.push_str(&value.to_ascii_lowercase());
        self.insert_namespaced(NS_ATTR, combined.as_bytes());
    }

    /// Inserts all tokens and trigrams extracted from `text`.
    pub fn insert_text(&mut self, text: &str) {
        for tok in extract_bloom_tokens(text) {
            self.insert_token(&tok);
            self.insert_trigrams(&tok);
        }
    }

    /// Branchless bitwise superset check: returns `false` only when guaranteed absent (zero false negatives).
    #[inline]
    pub const fn may_contain_all(&self, query: &Self) -> bool {
        ((self.words[0] & query.words[0]) == query.words[0])
            & ((self.words[1] & query.words[1]) == query.words[1])
            & ((self.words[2] & query.words[2]) == query.words[2])
            & ((self.words[3] & query.words[3]) == query.words[3])
    }

    /// Bitwise union of two `Bloom256` signatures (for block-group zone maps).
    #[inline]
    pub const fn union(self, other: Self) -> Self {
        Self {
            words: [
                self.words[0] | other.words[0],
                self.words[1] | other.words[1],
                self.words[2] | other.words[2],
                self.words[3] | other.words[3],
            ],
        }
    }

    /// Total number of set bits across all 4 words (`0..=256`).
    #[inline]
    pub const fn popcount(&self) -> u32 {
        self.words[0].count_ones()
            + self.words[1].count_ones()
            + self.words[2].count_ones()
            + self.words[3].count_ones()
    }

    /// Fraction of set bits in `[0.0, 1.0]`.
    #[inline]
    pub(crate) fn fill_ratio(&self) -> f64 {
        (self.popcount() as f64) / (Self::BITS as f64)
    }

    /// Estimates false-positive probability for a query with `k_bits` active signature bits against this block.
    #[inline]
    pub fn estimated_fp_rate(&self, k_bits: u32) -> f64 {
        if k_bits == 0 {
            return 1.0;
        }
        self.fill_ratio().powi(k_bits.min(32) as i32)
    }
}

/// Collection of per-block `Bloom256` signatures plus 64-block super-zone summaries for fast skip scanning.
#[derive(Debug, Clone, Default)]
pub struct Bloom256Table {
    pub block_sigs: Vec<Bloom256>,
    pub zone_sigs: Vec<Bloom256>,
    pub zone_stride: usize,
}

impl Bloom256Table {
    /// Builds a `Bloom256Table` from pre-computed per-block signatures with 16-block zone summaries.
    pub fn from_signatures(block_sigs: Vec<Bloom256>) -> Self {
        let zone_stride = 16usize;
        let zone_count = block_sigs.len().div_ceil(zone_stride);
        let mut zone_sigs = vec![Bloom256::new(); zone_count];
        for (idx, sig) in block_sigs.iter().enumerate() {
            let z = idx / zone_stride;
            zone_sigs[z] = zone_sigs[z].union(*sig);
        }
        Self {
            block_sigs,
            zone_sigs,
            zone_stride,
        }
    }

    /// Exact memory footprint of this table in bytes.
    pub(crate) fn memory_bytes(&self) -> usize {
        (self.block_sigs.len() + self.zone_sigs.len()) * Bloom256::memory_bytes()
    }

    /// Updates one block's signature and refreshes its containing zone summary.
    pub fn update_block(&mut self, block_idx: usize, sig: Bloom256) {
        if block_idx >= self.block_sigs.len() {
            return;
        }
        self.block_sigs[block_idx] = sig;
        let z = block_idx / self.zone_stride;
        let start = z * self.zone_stride;
        let end = (start + self.zone_stride).min(self.block_sigs.len());
        let mut acc = Bloom256::new();
        for s in &self.block_sigs[start..end] {
            acc = acc.union(*s);
        }
        if let Some(slot) = self.zone_sigs.get_mut(z) {
            *slot = acc;
        }
    }

    /// Scans all blocks using two-level zone + block `Bloom256` pruning, returning candidate block indices.
    pub fn filter_candidates(&self, query_sig: &Bloom256) -> (Vec<usize>, usize) {
        if query_sig.is_empty() {
            return ((0..self.block_sigs.len()).collect(), 0);
        }
        let mut candidates = Vec::new();
        let mut pruned = 0usize;
        for (z_idx, z_sig) in self.zone_sigs.iter().enumerate() {
            let start = z_idx * self.zone_stride;
            let end = (start + self.zone_stride).min(self.block_sigs.len());
            if !z_sig.may_contain_all(query_sig) {
                pruned += end - start;
                continue;
            }
            for (offset, sig) in self.block_sigs[start..end].iter().enumerate() {
                if sig.may_contain_all(query_sig) {
                    candidates.push(start + offset);
                } else {
                    pruned += 1;
                }
            }
        }
        (candidates, pruned)
    }

    /// Computes average fill ratio across all indexed blocks for cost-model selectivity estimation.
    pub fn avg_fill_ratio(&self) -> f64 {
        if self.block_sigs.is_empty() {
            return 0.0;
        }
        let sum: f64 = self.block_sigs.iter().map(Bloom256::fill_ratio).sum();
        sum / (self.block_sigs.len() as f64)
    }
}

#[inline]
fn double_hash64(seed: u64, bytes: &[u8]) -> (u64, u64) {
    let mut h1 = seed ^ 0xcbf2_9ce4_8422_2325;
    let mut h2 = seed.rotate_left(29) ^ 0x9E37_79B9_7F4A_7C15;
    for &b in bytes {
        h1 ^= b as u64;
        h1 = h1.wrapping_mul(0x0000_0100_0000_01B3);
        h2 = h2.wrapping_add((b as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9));
        h2 = (h2 ^ (h2 >> 30)).wrapping_mul(0x94D0_49BB_1331_11EB);
    }
    h1 ^= h1 >> 33;
    h1 = h1.wrapping_mul(0xff51_afd7_ed55_8ccd);
    h1 ^= h1 >> 33;
    h2 |= 1;
    (h1, h2)
}

/// Tokenizes text into normalized lowercase words for Bloom256 indexing.
pub(crate) fn extract_bloom_tokens(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for ch in text.chars() {
        if ch.is_alphanumeric() || ('\u{AC00}'..='\u{D7AF}').contains(&ch) {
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
