// SPDX-License-Identifier: MIT OR Apache-2.0

use docx4_proof::hyphen_liang::Hyphenator;
use docx4_units::Twip;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HyphenationConfig {
    pub auto_hyphenation: bool,
    pub do_not_hyphenate_caps: bool,
    pub hyphenation_zone_twip: Twip,
    pub consecutive_hyphen_limit: usize,
    pub min_prefix_chars: usize,
    pub min_suffix_chars: usize,
}

impl Default for HyphenationConfig {
    fn default() -> Self {
        Self {
            auto_hyphenation: false,
            do_not_hyphenate_caps: true,
            hyphenation_zone_twip: Twip(360),
            consecutive_hyphen_limit: 0,
            min_prefix_chars: 2,
            min_suffix_chars: 3,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WordHyphenChoice {
    pub prefix_text: String,
    pub remainder_text: String,
    pub prefix_width_with_hyphen: Twip,
    pub split_byte_offset: usize,
}

pub fn find_best_hyphen_split<F>(
    word: &str,
    remaining_line_width: Twip,
    hyphen_glyph_width: Twip,
    consecutive_hyphens_so_far: usize,
    cfg: &HyphenationConfig,
    hyph: &Hyphenator,
    mut measure_fn: F,
) -> Option<WordHyphenChoice>
where
    F: FnMut(&str) -> Twip,
{
    if remaining_line_width.0 <= hyphen_glyph_width.0 {
        return None;
    }
    if cfg.consecutive_hyphen_limit > 0
        && consecutive_hyphens_so_far >= cfg.consecutive_hyphen_limit
    {
        return None;
    }

    if word.contains('\u{00AD}') {
        let mut best: Option<WordHyphenChoice> = None;
        for (idx, _) in word.match_indices('\u{00AD}') {
            let clean_prefix: String = word[..idx].chars().filter(|&c| c != '\u{00AD}').collect();
            let clean_rest: String = word[idx + '\u{00AD}'.len_utf8()..]
                .chars()
                .filter(|&c| c != '\u{00AD}')
                .collect();
            if clean_prefix.is_empty() || clean_rest.is_empty() {
                continue;
            }
            let w = Twip(measure_fn(&clean_prefix).0 + hyphen_glyph_width.0);
            if w <= remaining_line_width {
                best = Some(WordHyphenChoice {
                    prefix_text: format!("{}-", clean_prefix),
                    remainder_text: clean_rest,
                    prefix_width_with_hyphen: w,
                    split_byte_offset: idx,
                });
            }
        }
        if best.is_some() {
            return best;
        }
    }

    if !cfg.auto_hyphenation {
        return None;
    }

    let alpha_only: Vec<char> = word.chars().collect();
    if alpha_only.len() < cfg.min_prefix_chars + cfg.min_suffix_chars {
        return None;
    }
    if cfg.do_not_hyphenate_caps
        && alpha_only
            .iter()
            .filter(|c| c.is_alphabetic())
            .all(|c| c.is_uppercase())
    {
        return None;
    }

    let points = hyph.hyphenate_byte_offsets(word);
    let mut chosen: Option<WordHyphenChoice> = None;
    for &boff in &points {
        if boff == 0 || boff >= word.len() {
            continue;
        }
        let pref = &word[..boff];
        let rest = &word[boff..];
        if pref.chars().count() < cfg.min_prefix_chars
            || rest.chars().count() < cfg.min_suffix_chars
        {
            continue;
        }
        let w = Twip(measure_fn(pref).0 + hyphen_glyph_width.0);
        if w <= remaining_line_width {
            chosen = Some(WordHyphenChoice {
                prefix_text: format!("{}-", pref),
                remainder_text: rest.to_string(),
                prefix_width_with_hyphen: w,
                split_byte_offset: boff,
            });
        } else {
            break;
        }
    }
    chosen
}
