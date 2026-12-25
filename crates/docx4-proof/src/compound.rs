// SPDX-License-Identifier: MIT OR Apache-2.0
//! Bounded Hunspell compound-word validator (`COMPOUNDFLAG`, `COMPOUNDBEGIN`/`MIDDLE`/`END`,
//! `COMPOUNDRULE` wildcard patterns, triple-character boundary guard, recursion & visit caps).

use crate::affix::HunspellDictionary;

const MAX_COMPOUND_PARTS: usize = 5;
const MAX_COMPOUND_VISITS: usize = 256;

pub(crate) fn check_compound_word(dict: &HunspellDictionary, word: &str) -> bool {
    let has_positional = dict.compound_flag.is_some()
        || dict.compound_begin_flag.is_some()
        || dict.compound_end_flag.is_some();
    let has_rules = !dict.compound_rules.is_empty();
    if !has_positional && !has_rules {
        return false;
    }

    let chars: Vec<char> = word.chars().collect();
    if chars.len() < dict.compound_min * 2 {
        return false;
    }

    if has_positional {
        let mut visits = 0usize;
        if dfs_positional_compound(dict, &chars, 0, 0, &mut visits) {
            return true;
        }
    }

    if has_rules {
        let mut part_flags: Vec<Vec<u32>> = Vec::new();
        let mut visits = 0usize;
        if dfs_rule_compound(dict, &chars, 0, &mut part_flags, &mut visits) {
            return true;
        }
    }
    false
}

fn dfs_positional_compound(
    dict: &HunspellDictionary,
    chars: &[char],
    start: usize,
    part_idx: usize,
    visits: &mut usize,
) -> bool {
    if part_idx >= MAX_COMPOUND_PARTS || *visits >= MAX_COMPOUND_VISITS {
        return false;
    }
    let rem_len = chars.len() - start;
    if part_idx >= 1 && rem_len >= dict.compound_min {
        let tail: String = chars[start..].iter().collect();
        if part_matches_position(dict, &tail, part_idx, true) {
            return true;
        }
    }

    let min_step = dict.compound_min.max(1);
    if rem_len < min_step * 2 {
        return false;
    }
    for split in (start + min_step)..=(chars.len() - min_step) {
        *visits += 1;
        if *visits >= MAX_COMPOUND_VISITS {
            return false;
        }
        if dict.check_compound_triple && creates_triple_letter(chars, split) {
            continue;
        }
        let piece: String = chars[start..split].iter().collect();
        if part_matches_position(dict, &piece, part_idx, false)
            && dfs_positional_compound(dict, chars, split, part_idx + 1, visits)
        {
            return true;
        }
    }
    false
}

fn part_matches_position(
    dict: &HunspellDictionary,
    piece: &str,
    part_idx: usize,
    is_last: bool,
) -> bool {
    if let Some(flag_sets) = dict.stems.get(piece) {
        for flags in flag_sets {
            if dict.is_forbidden(flags) || dict.needs_affix(flags) {
                continue;
            }
            if let Some(cf) = dict.compound_flag {
                if flags.contains(&cf) {
                    return true;
                }
            }
            if part_idx == 0 {
                if let Some(bf) = dict.compound_begin_flag {
                    if flags.contains(&bf) {
                        return true;
                    }
                }
            } else if is_last {
                if let Some(ef) = dict.compound_end_flag {
                    if flags.contains(&ef) {
                        return true;
                    }
                }
            } else if let Some(mf) = dict.compound_middle_flag {
                if flags.contains(&mf) {
                    return true;
                }
            }
        }
    }
    false
}

fn creates_triple_letter(chars: &[char], split: usize) -> bool {
    if split == 0 || split >= chars.len() {
        return false;
    }
    let b = chars[split];
    let left_two = split >= 2 && chars[split - 1] == b && chars[split - 2] == b;
    let right_two = split + 1 < chars.len() && chars[split - 1] == b && chars[split + 1] == b;
    left_two || right_two
}

fn dfs_rule_compound(
    dict: &HunspellDictionary,
    chars: &[char],
    start: usize,
    acc: &mut Vec<Vec<u32>>,
    visits: &mut usize,
) -> bool {
    if start == chars.len() {
        return acc.len() >= 2
            && dict
                .compound_rules
                .iter()
                .any(|pat| matches_compound_rule(pat, acc));
    }
    if acc.len() >= MAX_COMPOUND_PARTS + 3 || *visits >= MAX_COMPOUND_VISITS {
        return false;
    }
    let min_step = dict.compound_min.max(1);
    for end in (start + min_step)..=chars.len() {
        *visits += 1;
        if *visits >= MAX_COMPOUND_VISITS {
            return false;
        }
        let seg: String = chars[start..end].iter().collect();
        if let Some(flag_sets) = dict.stems.get(&seg) {
            let mut merged = Vec::new();
            for fs in flag_sets {
                if !dict.is_forbidden(fs) {
                    for &f in fs {
                        if !merged.contains(&f) {
                            merged.push(f);
                        }
                    }
                }
            }
            if !merged.is_empty() {
                acc.push(merged);
                if dfs_rule_compound(dict, chars, end, acc, visits) {
                    return true;
                }
                acc.pop();
            }
        }
    }
    false
}

fn matches_compound_rule(pat: &[(u32, char)], parts: &[Vec<u32>]) -> bool {
    match_rule_rec(pat, 0, parts, 0)
}

fn match_rule_rec(pat: &[(u32, char)], pi: usize, parts: &[Vec<u32>], wi: usize) -> bool {
    if pi == pat.len() {
        return wi == parts.len();
    }
    let (flag, quant) = pat[pi];
    match quant {
        '1' => {
            wi < parts.len()
                && parts[wi].contains(&flag)
                && match_rule_rec(pat, pi + 1, parts, wi + 1)
        }
        '?' => {
            if match_rule_rec(pat, pi + 1, parts, wi) {
                return true;
            }
            wi < parts.len()
                && parts[wi].contains(&flag)
                && match_rule_rec(pat, pi + 1, parts, wi + 1)
        }
        '*' => {
            if match_rule_rec(pat, pi + 1, parts, wi) {
                return true;
            }
            wi < parts.len() && parts[wi].contains(&flag) && match_rule_rec(pat, pi, parts, wi + 1)
        }
        _ => false,
    }
}
