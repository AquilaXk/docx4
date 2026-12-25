// SPDX-License-Identifier: MIT OR Apache-2.0
//! Ranked spelling suggestion generator combining Hunspell `REP`/`MAP` phonetic rules,
//! split-word detection, `TRY` single-edit probes, and Damerau-Levenshtein OSA distance (`d <= 2`).

use crate::affix::HunspellDictionary;
use std::collections::HashSet;

const BUILTIN_PHONETIC_REPS: [(&str, &str); 24] = [
    ("ie", "ei"),
    ("ei", "ie"),
    ("ph", "f"),
    ("f", "ph"),
    ("tion", "shun"),
    ("sion", "zhun"),
    ("cious", "shus"),
    ("tious", "shus"),
    ("ence", "ance"),
    ("ance", "ence"),
    ("ent", "ant"),
    ("ant", "ent"),
    ("ible", "able"),
    ("able", "ible"),
    ("er", "ar"),
    ("ar", "er"),
    ("or", "er"),
    ("ite", "ight"),
    ("ight", "ite"),
    ("cc", "c"),
    ("c", "cc"),
    ("rr", "r"),
    ("ss", "s"),
    ("ll", "l"),
];

pub(crate) fn damerau_levenshtein_bounded(
    a: &[char],
    b: &[char],
    max_dist: usize,
) -> Option<usize> {
    let la = a.len();
    let lb = b.len();
    if la.abs_diff(lb) > max_dist {
        return None;
    }
    if la == 0 {
        return Some(lb);
    }
    if lb == 0 {
        return Some(la);
    }

    let cols = lb + 1;
    let mut dp = vec![0usize; (la + 1) * cols];
    for i in 0..=la {
        dp[i * cols] = i;
    }
    for (j, cell) in dp[..=lb].iter_mut().enumerate() {
        *cell = j;
    }

    for i in 1..=la {
        let mut row_min = usize::MAX;
        for j in 1..=lb {
            let cost = if a[i - 1] == b[j - 1] { 0 } else { 1 };
            let mut best = (dp[(i - 1) * cols + j] + 1)
                .min(dp[i * cols + (j - 1)] + 1)
                .min(dp[(i - 1) * cols + (j - 1)] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                best = best.min(dp[(i - 2) * cols + (j - 2)] + 1);
            }
            dp[i * cols + j] = best;
            if best < row_min {
                row_min = best;
            }
        }
        if row_min > max_dist {
            return None;
        }
    }

    let ans = dp[la * cols + lb];
    if ans <= max_dist {
        Some(ans)
    } else {
        None
    }
}

pub(crate) fn suggest_corrections(
    dict: &HunspellDictionary,
    raw_word: &str,
    max_suggestions: usize,
) -> Vec<String> {
    if max_suggestions == 0 {
        return Vec::new();
    }
    let norm = dict.normalize_input(raw_word);
    let was_title = norm
        .chars()
        .next()
        .map(|c| c.is_uppercase())
        .unwrap_or(false);
    let low = norm.to_lowercase();
    let low_chars: Vec<char> = low.chars().collect();
    if low_chars.is_empty() {
        return Vec::new();
    }

    let mut scored: Vec<(i32, String)> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    let record_if_valid = |scored: &mut Vec<(i32, String)>,
                           seen: &mut HashSet<String>,
                           cand: String,
                           bonus_penalty: i32| {
        if seen.contains(&cand) {
            return;
        }
        if is_nosuggest_stem(dict, &cand) {
            return;
        }
        if cand.contains(' ') || dict.check_word(&cand) {
            seen.insert(cand.clone());
            let c_chars: Vec<char> = cand.to_lowercase().chars().collect();
            let dist = damerau_levenshtein_bounded(&low_chars, &c_chars, 4).unwrap_or(3) as i32;
            let first_match = if low_chars.first() == c_chars.first() {
                0
            } else {
                4
            };
            let len_diff = low_chars.len().abs_diff(c_chars.len()) as i32;
            let score = dist * 20 + bonus_penalty + first_match + len_diff * 2;
            scored.push((score, dict.normalize_output(&apply_case(&cand, was_title))));
        }
    };

    for (from, to) in dict
        .rep_table
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .chain(BUILTIN_PHONETIC_REPS)
    {
        let mut start = 0usize;
        while let Some(rel) = low[start..].find(from) {
            let pos = start + rel;
            let replaced = format!("{}{}{}", &low[..pos], to, &low[pos + from.len()..]);
            record_if_valid(&mut scored, &mut seen, replaced, -8);
            start = pos + from.len().max(1);
        }
    }

    if low_chars.len() >= 3 {
        for split in 1..low_chars.len() {
            let left: String = low_chars[..split].iter().collect();
            let right: String = low_chars[split..].iter().collect();
            if dict.check_word(&left) && dict.check_word(&right) {
                record_if_valid(&mut scored, &mut seen, format!("{} {}", left, right), 5);
            }
        }
    }

    for i in 0..low_chars.len() {
        let mut del = low_chars.clone();
        del.remove(i);
        let s: String = del.into_iter().collect();
        record_if_valid(&mut scored, &mut seen, s, 0);
    }

    for i in 0..low_chars.len().saturating_sub(1) {
        if low_chars[i] != low_chars[i + 1] {
            let mut tr = low_chars.clone();
            tr.swap(i, i + 1);
            let s: String = tr.into_iter().collect();
            record_if_valid(&mut scored, &mut seen, s, -4);
        }
    }

    let try_slice = &dict.try_chars[..dict.try_chars.len().min(32)];
    for i in 0..low_chars.len() {
        for &ch in try_slice {
            if ch != low_chars[i] {
                let mut sub = low_chars.clone();
                sub[i] = ch;
                let s: String = sub.into_iter().collect();
                record_if_valid(&mut scored, &mut seen, s, 2);
            }
        }
    }

    if low_chars.len() <= 16 {
        for i in 0..=low_chars.len() {
            for &ch in try_slice {
                let mut ins = Vec::with_capacity(low_chars.len() + 1);
                ins.extend_from_slice(&low_chars[..i]);
                ins.push(ch);
                ins.extend_from_slice(&low_chars[i..]);
                let s: String = ins.into_iter().collect();
                record_if_valid(&mut scored, &mut seen, s, 2);
            }
        }
    }

    if scored.len() < max_suggestions {
        for (stem_low, exacts) in &dict.lower_to_exact {
            if stem_low.len().abs_diff(low.len()) > 2 {
                continue;
            }
            let sc_chars: Vec<char> = stem_low.chars().collect();
            if damerau_levenshtein_bounded(&low_chars, &sc_chars, 2).is_some() {
                if let Some(ex) = exacts.first() {
                    record_if_valid(&mut scored, &mut seen, ex.clone(), 4);
                }
            }
        }
    }

    scored.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    let mut final_out = Vec::with_capacity(max_suggestions);
    let mut dedup = HashSet::new();
    for (_, w) in scored {
        if dedup.insert(w.clone()) {
            final_out.push(w);
            if final_out.len() >= max_suggestions {
                break;
            }
        }
    }
    final_out
}

fn is_nosuggest_stem(dict: &HunspellDictionary, cand: &str) -> bool {
    if let Some(flag_sets) = dict.stems.get(cand) {
        return flag_sets
            .iter()
            .all(|fs| dict.is_nosuggest(fs) || dict.is_forbidden(fs));
    }
    false
}

fn apply_case(word: &str, title_case: bool) -> String {
    if !title_case {
        return word.to_string();
    }
    let mut it = word.chars();
    match it.next() {
        Some(first) => first.to_uppercase().collect::<String>() + it.as_str(),
        None => String::new(),
    }
}
