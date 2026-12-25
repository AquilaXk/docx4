// SPDX-License-Identifier: MIT OR Apache-2.0
//! True unrestricted Damerau-Levenshtein & Optimal String Alignment distances, American Soundex
//! and Double-Metaphone-style phonetic encoders/index, BK-tree nearest-neighbor metric index,
//! and QWERTY keyboard-adjacency weighted edit-distance suggestion ranker.

use crate::affix::HunspellDictionary;
use std::collections::{BTreeMap, HashMap, HashSet};

/// Optimal String Alignment (restricted Damerau-Levenshtein) distance between two strings.
pub fn optimal_string_alignment(a: &str, b: &str) -> usize {
    let (ca, cb): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    osa_chars(&ca, &cb)
}

/// Optimal String Alignment distance over pre-collected character slices.
pub fn osa_chars(a: &[char], b: &[char]) -> usize {
    let (la, lb) = (a.len(), b.len());
    if la == 0 || lb == 0 {
        return la.max(lb);
    }
    let cols = lb + 1;
    let mut dp = vec![0usize; (la + 1) * cols];
    for i in 0..=la {
        dp[i * cols] = i;
    }
    for (j, cell) in dp.iter_mut().enumerate().take(lb + 1) {
        *cell = j;
    }
    for i in 1..=la {
        for j in 1..=lb {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut best = (dp[(i - 1) * cols + j] + 1)
                .min(dp[i * cols + j - 1] + 1)
                .min(dp[(i - 1) * cols + j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                best = best.min(dp[(i - 2) * cols + j - 2] + 1);
            }
            dp[i * cols + j] = best;
        }
    }
    dp[la * cols + lb]
}

/// True unrestricted Damerau-Levenshtein distance (Lowrance-Wagner algorithm), which satisfies
/// the triangle inequality and forms a true metric space for BK-tree indexing.
pub fn true_damerau_levenshtein(a: &str, b: &str) -> usize {
    let (ca, cb): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    true_dl_chars(&ca, &cb)
}

/// True unrestricted Damerau-Levenshtein distance over character slices.
pub fn true_dl_chars(a: &[char], b: &[char]) -> usize {
    let (la, lb) = (a.len(), b.len());
    if la == 0 || lb == 0 {
        return la.max(lb);
    }
    let (max_dist, cols) = (la + lb, lb + 2);
    let mut dp = vec![0usize; (la + 2) * cols];
    dp[0] = max_dist;
    for i in 0..=la {
        dp[(i + 1) * cols] = max_dist;
        dp[(i + 1) * cols + 1] = i;
    }
    for j in 0..=lb {
        dp[j + 1] = max_dist;
        dp[cols + j + 1] = j;
    }
    let mut last_row: HashMap<char, usize> = HashMap::new();
    for i in 1..=la {
        let mut last_col = 0usize;
        for j in 1..=lb {
            let i1 = last_row.get(&b[j - 1]).copied().unwrap_or(0);
            let j1 = last_col;
            let cost = if a[i - 1] == b[j - 1] {
                last_col = j;
                0
            } else {
                1
            };
            let sub = dp[i * cols + j] + cost;
            let ins = dp[(i + 1) * cols + j] + 1;
            let del = dp[i * cols + j + 1] + 1;
            let trans = dp[i1 * cols + j1] + (i - i1 - 1) + 1 + (j - j1 - 1);
            dp[(i + 1) * cols + j + 1] = sub.min(ins).min(del).min(trans);
        }
        last_row.insert(a[i - 1], i);
    }
    dp[(la + 1) * cols + lb + 1]
}

/// Computes the standard 4-character American Soundex code for an ASCII word.
pub fn soundex(word: &str) -> String {
    let letters: Vec<char> = word
        .chars()
        .filter(|c| c.is_ascii_alphabetic())
        .map(|c| c.to_ascii_uppercase())
        .collect();
    let Some(&first) = letters.first() else {
        return String::new();
    };
    let mut code = String::with_capacity(4);
    code.push(first);
    let (mut prev, mut saw_vowel) = (soundex_digit(first), false);
    for &ch in &letters[1..] {
        if matches!(ch, 'H' | 'W') {
            continue;
        }
        let d = soundex_digit(ch);
        if d == 0 {
            saw_vowel = true;
            prev = 0;
            continue;
        }
        if d != prev || saw_vowel {
            code.push((b'0' + d) as char);
            if code.len() == 4 {
                break;
            }
        }
        prev = d;
        saw_vowel = false;
    }
    while code.len() < 4 {
        code.push('0');
    }
    code
}

fn soundex_digit(ch: char) -> u8 {
    match ch {
        'B' | 'F' | 'P' | 'V' => 1,
        'C' | 'G' | 'J' | 'K' | 'Q' | 'S' | 'X' | 'Z' => 2,
        'D' | 'T' => 3,
        'L' => 4,
        'M' | 'N' => 5,
        'R' => 6,
        _ => 0,
    }
}

/// Dual phonetic key produced by the Double-Metaphone-style encoder.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DoubleMetaphoneKey {
    pub primary: String,
    pub alternate: String,
}

/// Encodes an alphabetic word into primary and alternate Double-Metaphone-style phonetic keys.
pub fn double_metaphone(word: &str) -> DoubleMetaphoneKey {
    let chars: Vec<char> = word
        .chars()
        .filter(|c| c.is_ascii_alphabetic())
        .map(|c| c.to_ascii_uppercase())
        .collect();
    if chars.is_empty() {
        return DoubleMetaphoneKey {
            primary: String::new(),
            alternate: String::new(),
        };
    }
    let mut enc = MetaphoneState::new(&chars);
    enc.encode_all();
    DoubleMetaphoneKey {
        primary: enc.primary,
        alternate: enc.alternate,
    }
}

struct MetaphoneState<'a> {
    chars: &'a [char],
    pos: usize,
    primary: String,
    alternate: String,
}

impl<'a> MetaphoneState<'a> {
    fn new(chars: &'a [char]) -> Self {
        Self {
            chars,
            pos: 0,
            primary: String::with_capacity(6),
            alternate: String::with_capacity(6),
        }
    }

    fn push_both(&mut self, s: &str) {
        self.push_pair(s, s);
    }

    fn push_pair(&mut self, p: &str, a: &str) {
        if self.primary.len() < 6 {
            self.primary.push_str(p);
        }
        if self.alternate.len() < 6 {
            self.alternate.push_str(a);
        }
    }

    fn at(&self, idx: usize) -> Option<char> {
        self.chars.get(idx).copied()
    }

    fn starts_at(&self, idx: usize, pat: &str) -> bool {
        pat.chars()
            .enumerate()
            .all(|(o, t)| self.at(idx + o) == Some(t))
    }

    fn encode_all(&mut self) {
        if ["GN", "KN", "PN", "WR", "PS"]
            .iter()
            .any(|p| self.starts_at(0, p))
        {
            self.pos = 1;
        }
        if self.at(0) == Some('X') {
            self.push_both("S");
            self.pos = 1;
        }
        while self.pos < self.chars.len() && (self.primary.len() < 6 || self.alternate.len() < 6) {
            self.step();
        }
        self.primary.truncate(6);
        self.alternate.truncate(6);
    }

    fn step(&mut self) {
        let Some(ch) = self.at(self.pos) else {
            return;
        };
        match ch {
            'A' | 'E' | 'I' | 'O' | 'U' | 'Y' => {
                if self.pos == 0 {
                    self.push_both("A");
                }
                self.pos += 1;
            }
            'B' => self.encode_dup('B', "P"),
            'C' => self.encode_c(),
            'D' => self.encode_d(),
            'F' | 'V' => self.encode_dup(ch, "F"),
            'G' => self.encode_g(),
            'H' => self.encode_h(),
            'J' => {
                self.push_pair("J", "H");
                self.pos += usize::from(self.at(self.pos + 1) == Some('J')) + 1;
            }
            'K' | 'Q' => self.encode_dup(ch, "K"),
            'L' => self.encode_dup('L', "L"),
            'M' => self.encode_dup('M', "M"),
            'N' => self.encode_dup('N', "N"),
            'P' => self.encode_p(),
            'R' => self.encode_dup('R', "R"),
            'S' => self.encode_s(),
            'T' => self.encode_t(),
            'W' => self.encode_w(),
            'X' => {
                self.push_both("KS");
                self.pos += usize::from(self.at(self.pos + 1) == Some('X')) + 1;
            }
            'Z' => self.encode_z(),
            _ => self.pos += 1,
        }
    }

    fn encode_dup(&mut self, same: char, out: &str) {
        self.push_both(out);
        self.pos += usize::from(self.at(self.pos + 1) == Some(same)) + 1;
    }

    fn encode_c(&mut self) {
        if self.starts_at(self.pos, "CH") {
            if self.pos > 0 && self.starts_at(self.pos, "CHR") {
                self.push_pair("K", "X");
            } else {
                self.push_pair("X", "K");
            }
            self.pos += 2;
        } else if self.starts_at(self.pos, "CK") {
            self.push_both("K");
            self.pos += 2;
        } else if matches!(self.at(self.pos + 1), Some('E' | 'I' | 'Y')) {
            if self.starts_at(self.pos, "CIO") || self.starts_at(self.pos, "CIA") {
                self.push_pair("S", "X");
            } else {
                self.push_both("S");
            }
            self.pos += 1;
        } else {
            self.encode_dup('C', "K");
        }
    }

    fn encode_d(&mut self) {
        if self.starts_at(self.pos, "DG") {
            if matches!(self.at(self.pos + 2), Some('I' | 'E' | 'Y')) {
                self.push_both("J");
                self.pos += 3;
            } else {
                self.push_both("TK");
                self.pos += 2;
            }
        } else {
            self.push_both("T");
            self.pos += usize::from(matches!(self.at(self.pos + 1), Some('D' | 'T'))) + 1;
        }
    }

    fn encode_g(&mut self) {
        if self.at(self.pos + 1) == Some('H') {
            let prev_v = self
                .pos
                .checked_sub(1)
                .and_then(|i| self.at(i))
                .is_some_and(is_vowel);
            if self.pos == 0 || !prev_v {
                self.push_both("K");
            } else if self.pos + 2 == self.chars.len() {
                self.push_pair("", "F");
            }
            self.pos += 2;
        } else if self.at(self.pos + 1) == Some('N') {
            self.push_pair("N", "KN");
            self.pos += 2;
        } else if matches!(self.at(self.pos + 1), Some('E' | 'I' | 'Y')) {
            self.push_pair("J", "K");
            self.pos += 1;
        } else {
            self.encode_dup('G', "K");
        }
    }

    fn encode_h(&mut self) {
        let prev_v = self
            .pos
            .checked_sub(1)
            .and_then(|i| self.at(i))
            .is_some_and(is_vowel);
        if (self.pos == 0 || prev_v) && self.at(self.pos + 1).is_some_and(is_vowel) {
            self.push_both("H");
            self.pos += 2;
        } else {
            self.pos += 1;
        }
    }

    fn encode_p(&mut self) {
        if self.at(self.pos + 1) == Some('H') {
            self.push_both("F");
            self.pos += 2;
        } else {
            self.push_both("P");
            self.pos += usize::from(matches!(self.at(self.pos + 1), Some('P' | 'B'))) + 1;
        }
    }

    fn encode_s(&mut self) {
        if self.starts_at(self.pos, "SH")
            || self.starts_at(self.pos, "SIO")
            || self.starts_at(self.pos, "SIA")
        {
            self.push_both("X");
            self.pos += 2;
        } else if self.starts_at(self.pos, "SCH") {
            self.push_pair("X", "SK");
            self.pos += 3;
        } else if self.starts_at(self.pos, "SC")
            && matches!(self.at(self.pos + 2), Some('E' | 'I' | 'Y'))
        {
            self.push_both("S");
            self.pos += 2;
        } else {
            self.encode_dup('S', "S");
        }
    }

    fn encode_t(&mut self) {
        if self.starts_at(self.pos, "TION")
            || self.starts_at(self.pos, "TIA")
            || self.starts_at(self.pos, "TCH")
        {
            self.push_both("X");
            self.pos += 3;
        } else if self.starts_at(self.pos, "TH") {
            self.push_pair("0", "T");
            self.pos += 2;
        } else {
            self.push_both("T");
            self.pos += usize::from(matches!(self.at(self.pos + 1), Some('T' | 'D'))) + 1;
        }
    }

    fn encode_w(&mut self) {
        if self.at(self.pos + 1) == Some('R') {
            self.push_both("R");
            self.pos += 2;
        } else if self.pos == 0 && self.at(1).is_some_and(is_vowel) {
            self.push_pair("A", "F");
            self.pos += 1;
        } else if self.pos == 0 && self.at(1) == Some('H') {
            self.push_both("A");
            self.pos += 2;
        } else {
            self.pos += 1;
        }
    }

    fn encode_z(&mut self) {
        if self.at(self.pos + 1) == Some('H') {
            self.push_both("J");
            self.pos += 2;
        } else {
            self.push_pair("S", "TS");
            self.pos += usize::from(self.at(self.pos + 1) == Some('Z')) + 1;
        }
    }
}

fn is_vowel(ch: char) -> bool {
    matches!(ch, 'A' | 'E' | 'I' | 'O' | 'U' | 'Y')
}

/// Inverted phonetic lookup index supporting Soundex and Double-Metaphone buckets.
#[derive(Debug, Clone, Default)]
pub struct PhoneticIndex {
    soundex_buckets: HashMap<String, Vec<String>>,
    metaphone_buckets: HashMap<String, Vec<String>>,
    terms: HashSet<String>,
}

impl PhoneticIndex {
    /// Creates an empty phonetic index.
    pub fn new() -> Self {
        Self::default()
    }

    /// Inserts a term into the phonetic index; returns false if already present.
    pub fn insert(&mut self, term: &str) -> bool {
        let norm = term.trim().to_lowercase();
        if norm.is_empty() || !self.terms.insert(norm.clone()) {
            return false;
        }
        let sx = soundex(&norm);
        if !sx.is_empty() {
            self.soundex_buckets
                .entry(sx)
                .or_default()
                .push(norm.clone());
        }
        let dm = double_metaphone(&norm);
        if !dm.primary.is_empty() {
            self.metaphone_buckets
                .entry(dm.primary.clone())
                .or_default()
                .push(norm.clone());
        }
        if !dm.alternate.is_empty() && dm.alternate != dm.primary {
            self.metaphone_buckets
                .entry(dm.alternate)
                .or_default()
                .push(norm);
        }
        true
    }

    /// Returns the number of unique indexed terms.
    pub fn len(&self) -> usize {
        self.terms.len()
    }

    /// Returns true if no terms have been indexed.
    pub fn is_empty(&self) -> bool {
        self.terms.is_empty()
    }

    /// Queries all indexed terms sharing a Double-Metaphone or Soundex code with `query`.
    pub fn lookup(&self, query: &str) -> Vec<String> {
        let (mut seen, mut out) = (HashSet::new(), Vec::new());
        let dm = double_metaphone(query);
        for key in [&dm.primary, &dm.alternate] {
            if let Some(bucket) = self.metaphone_buckets.get(key) {
                for t in bucket {
                    if seen.insert(t.clone()) {
                        out.push(t.clone());
                    }
                }
            }
        }
        if let Some(bucket) = self.soundex_buckets.get(&soundex(query)) {
            for t in bucket {
                if seen.insert(t.clone()) {
                    out.push(t.clone());
                }
            }
        }
        out
    }
}

/// Match result returned by a BK-tree range query.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BkHit {
    pub term: String,
    pub distance: usize,
}

#[derive(Debug, Clone)]
struct BkNode {
    term: String,
    chars: Vec<char>,
    children: BTreeMap<usize, usize>,
}

/// Burkhard-Keller metric tree indexed under true unrestricted Damerau-Levenshtein distance.
#[derive(Debug, Clone, Default)]
pub struct BkTree {
    nodes: Vec<BkNode>,
}

impl BkTree {
    /// Creates an empty BK-tree.
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the number of stored terms.
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    /// Returns true when the tree is empty.
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// Inserts a term into the BK-tree; returns false if an exact duplicate already exists.
    pub fn insert(&mut self, raw_term: &str) -> bool {
        let term = raw_term.trim().to_lowercase();
        if term.is_empty() {
            return false;
        }
        let chars: Vec<char> = term.chars().collect();
        if self.nodes.is_empty() {
            self.nodes.push(BkNode {
                term,
                chars,
                children: BTreeMap::new(),
            });
            return true;
        }
        let mut cur = 0usize;
        loop {
            let dist = true_dl_chars(&chars, &self.nodes[cur].chars);
            if dist == 0 {
                return false;
            }
            if let Some(&next) = self.nodes[cur].children.get(&dist) {
                cur = next;
            } else {
                let id = self.nodes.len();
                self.nodes.push(BkNode {
                    term,
                    chars,
                    children: BTreeMap::new(),
                });
                self.nodes[cur].children.insert(dist, id);
                return true;
            }
        }
    }

    /// Inserts a batch of terms and returns the count of newly inserted unique items.
    pub fn insert_batch<I: IntoIterator<Item = S>, S: AsRef<str>>(&mut self, iter: I) -> usize {
        iter.into_iter().filter(|s| self.insert(s.as_ref())).count()
    }

    /// Searches all terms within `max_distance` (inclusive) under true Damerau-Levenshtein.
    pub fn search(&self, query: &str, max_distance: usize) -> Vec<BkHit> {
        if self.nodes.is_empty() {
            return Vec::new();
        }
        let q_chars: Vec<char> = query.trim().to_lowercase().chars().collect();
        let (mut hits, mut stack) = (Vec::new(), vec![0usize]);
        while let Some(id) = stack.pop() {
            let node = &self.nodes[id];
            let dist = true_dl_chars(&q_chars, &node.chars);
            if dist <= max_distance {
                hits.push(BkHit {
                    term: node.term.clone(),
                    distance: dist,
                });
            }
            let (lo, hi) = (
                dist.saturating_sub(max_distance),
                dist.saturating_add(max_distance),
            );
            for (_, &child_id) in node.children.range(lo..=hi) {
                stack.push(child_id);
            }
        }
        hits.sort_by(|a, b| {
            a.distance
                .cmp(&b.distance)
                .then_with(|| a.term.cmp(&b.term))
        });
        hits
    }

    /// Returns up to `k` nearest neighbors within `max_radius`.
    pub fn nearest_k(&self, query: &str, k: usize, max_radius: usize) -> Vec<BkHit> {
        let mut hits = self.search(query, max_radius);
        hits.truncate(k);
        hits
    }

    /// Computes maximum root-to-leaf depth of the tree.
    pub fn max_depth(&self) -> usize {
        if self.nodes.is_empty() {
            return 0;
        }
        let (mut best, mut stack) = (0usize, vec![(0usize, 1usize)]);
        while let Some((id, d)) = stack.pop() {
            best = best.max(d);
            for &child in self.nodes[id].children.values() {
                stack.push((child, d + 1));
            }
        }
        best
    }
}

/// QWERTY physical key coordinate (scaled by 100 in X and Y for exact integer geometry).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyCoord {
    pub x: i32,
    pub y: i32,
}

/// Returns the staggered QWERTY coordinate for an ASCII letter or digit.
pub fn qwerty_coord(ch: char) -> Option<KeyCoord> {
    let low = ch.to_ascii_lowercase();
    const ROWS: [(&str, i32, i32); 4] = [
        ("1234567890", 0, 0),
        ("qwertyuiop", 25, 100),
        ("asdfghjkl", 50, 200),
        ("zxcvbnm", 100, 300),
    ];
    for &(row, x_off, y) in &ROWS {
        if let Some(col) = row.find(low) {
            return Some(KeyCoord {
                x: x_off + (col as i32) * 100,
                y,
            });
        }
    }
    None
}

/// Substitution cost in hundredths (0 = identical, ~38..60 = adjacent QWERTY key, 100 = distant).
pub fn qwerty_substitution_cost(a: char, b: char) -> u32 {
    let (la, lb) = (a.to_ascii_lowercase(), b.to_ascii_lowercase());
    if la == lb {
        return 0;
    }
    let (Some(ca), Some(cb)) = (qwerty_coord(la), qwerty_coord(lb)) else {
        return 100;
    };
    let (dx, dy) = (i64::from(ca.x - cb.x), i64::from(ca.y - cb.y));
    match dx * dx + dy * dy {
        0..=13_000 => 38,
        13_001..=26_000 => 60,
        26_001..=50_000 => 80,
        _ => 100,
    }
}

/// Computes QWERTY-adjacency weighted Damerau-Levenshtein distance (cost unit = 1/100 edit).
pub fn keyboard_weighted_distance(a: &str, b: &str) -> u32 {
    let ca: Vec<char> = a.to_lowercase().chars().collect();
    let cb: Vec<char> = b.to_lowercase().chars().collect();
    let (la, lb) = (ca.len(), cb.len());
    if la == 0 || lb == 0 {
        return (la.max(lb) as u32) * 100;
    }
    let cols = lb + 1;
    let mut dp = vec![0u32; (la + 1) * cols];
    for i in 0..=la {
        dp[i * cols] = (i as u32) * 100;
    }
    for (j, cell) in dp.iter_mut().enumerate().take(lb + 1) {
        *cell = (j as u32) * 100;
    }
    for i in 1..=la {
        for j in 1..=lb {
            let sub = qwerty_substitution_cost(ca[i - 1], cb[j - 1]);
            let del = if i > 1 && ca[i - 1] == ca[i - 2] {
                65
            } else {
                100
            };
            let ins = if j > 1 && cb[j - 1] == cb[j - 2] {
                65
            } else {
                100
            };
            let mut best = (dp[(i - 1) * cols + j] + del)
                .min(dp[i * cols + j - 1] + ins)
                .min(dp[(i - 1) * cols + j - 1] + sub);
            if i > 1 && j > 1 && ca[i - 1] == cb[j - 2] && ca[i - 2] == cb[j - 1] {
                best = best.min(dp[(i - 2) * cols + j - 2] + 55);
            }
            dp[i * cols + j] = best;
        }
    }
    dp[la * cols + lb]
}

/// Ranked fuzzy suggestion combining edit distance, phonetic match, and keyboard proximity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RankedSuggestion {
    pub candidate: String,
    pub edit_distance: usize,
    pub keyboard_cost: u32,
    pub phonetic_match: bool,
    pub rank_score: u32,
}

/// Combined BK-tree + PhoneticIndex + QWERTY-weighted suggestion ranker.
#[derive(Debug, Clone, Default)]
pub struct FuzzySuggester {
    bk_tree: BkTree,
    phonetic: PhoneticIndex,
}

impl FuzzySuggester {
    /// Creates an empty fuzzy suggester.
    pub fn new() -> Self {
        Self::default()
    }

    /// Builds a `FuzzySuggester` populated from suggestible dictionary stems.
    pub fn from_dictionary(dict: &HunspellDictionary) -> Self {
        let mut s = Self::new();
        for (stem, flag_sets) in &dict.stems {
            if flag_sets.iter().any(|fs| {
                !dict.is_forbidden(fs) && !dict.is_nosuggest(fs) && !dict.is_only_in_compound(fs)
            }) {
                s.insert(stem);
            }
        }
        s
    }

    /// Inserts a vocabulary word into both the BK-tree and phonetic index.
    pub fn insert(&mut self, word: &str) -> bool {
        let a = self.bk_tree.insert(word);
        let b = self.phonetic.insert(word);
        a || b
    }

    /// Returns the number of indexed vocabulary entries.
    pub fn len(&self) -> usize {
        self.bk_tree.len()
    }

    /// Returns true if no vocabulary entries are indexed.
    pub fn is_empty(&self) -> bool {
        self.bk_tree.is_empty()
    }

    /// Returns a reference to the underlying BK-tree.
    pub fn bk_tree(&self) -> &BkTree {
        &self.bk_tree
    }

    /// Returns a reference to the underlying phonetic index.
    pub fn phonetic_index(&self) -> &PhoneticIndex {
        &self.phonetic
    }

    /// Produces ranked spelling suggestions merging BK-tree hits and phonetic hits.
    pub fn suggest(&self, query: &str, max_dist: usize, limit: usize) -> Vec<RankedSuggestion> {
        if limit == 0 || query.trim().is_empty() {
            return Vec::new();
        }
        let q_low = query.trim().to_lowercase();
        let mut candidates: HashMap<String, (usize, bool)> = HashMap::new();
        for hit in self.bk_tree.search(&q_low, max_dist) {
            candidates.insert(hit.term, (hit.distance, false));
        }
        for p_term in self.phonetic.lookup(&q_low) {
            let d = true_damerau_levenshtein(&q_low, &p_term);
            if d <= max_dist.saturating_add(2) {
                candidates
                    .entry(p_term)
                    .and_modify(|e| e.1 = true)
                    .or_insert((d, true));
            }
        }
        let mut ranked: Vec<RankedSuggestion> = candidates
            .into_iter()
            .map(|(c, (d, p))| score_candidate(&q_low, c, d, p))
            .collect();
        ranked.sort_by(|a, b| {
            a.rank_score
                .cmp(&b.rank_score)
                .then_with(|| a.edit_distance.cmp(&b.edit_distance))
                .then_with(|| a.candidate.cmp(&b.candidate))
        });
        ranked.truncate(limit);
        ranked
    }
}

fn score_candidate(
    q: &str,
    cand: String,
    edit_distance: usize,
    phonetic: bool,
) -> RankedSuggestion {
    let keyboard_cost = keyboard_weighted_distance(q, &cand);
    let prefix_penalty = if q.chars().next() == cand.chars().next() {
        0
    } else {
        25
    };
    let rank_score = keyboard_cost
        .saturating_add((edit_distance as u32) * 35)
        .saturating_add(prefix_penalty)
        .saturating_sub(if phonetic { 30 } else { 0 });
    RankedSuggestion {
        candidate: cand,
        edit_distance,
        keyboard_cost,
        phonetic_match: phonetic,
        rank_score,
    }
}
