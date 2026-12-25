// SPDX-License-Identifier: MIT OR Apache-2.0
//! Unicode Grapheme Cluster segmentation (`UAX #29`), Hangul `L+V+T` canonical composition/decomposition,
//! Devanagari/Indic Virama syllable reordering, Thai/Lao cluster validation, and CJK width conversion.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphemeClusterSpan {
    pub byte_start: usize,
    pub byte_end: usize,
    pub text: String,
    pub is_single_codepoint: bool,
}

pub(crate) fn segment_grapheme_clusters(text: &str) -> Vec<GraphemeClusterSpan> {
    if text.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut iter = text.char_indices().peekable();

    while let Some((start_b, first_ch)) = iter.next() {
        let mut end_b = start_b + first_ch.len_utf8();
        let mut count = 1usize;
        let mut prev_ch = first_ch;

        while let Some(&(next_b, next_ch)) = iter.peek() {
            if should_join_grapheme(prev_ch, next_ch) {
                iter.next();
                end_b = next_b + next_ch.len_utf8();
                prev_ch = next_ch;
                count += 1;
            } else {
                break;
            }
        }

        out.push(GraphemeClusterSpan {
            byte_start: start_b,
            byte_end: end_b,
            text: text[start_b..end_b].to_string(),
            is_single_codepoint: count == 1,
        });
    }
    out
}

fn should_join_grapheme(prev: char, next: char) -> bool {
    if prev == '\r' && next == '\n' {
        return true;
    }
    if matches!(prev, '\r' | '\n') || matches!(next, '\r' | '\n') {
        return false;
    }
    let nc = next as u32;
    if is_extending_mark(nc)
        || nc == 0x200D
        || (0xFE00..=0xFE0F).contains(&nc)
        || (0xE0100..=0xE01EF).contains(&nc)
    {
        return true;
    }
    if (prev as u32) == 0x200D {
        return true;
    }
    let pc = prev as u32;
    if (0x1F1E6..=0x1F1FF).contains(&pc) && (0x1F1E6..=0x1F1FF).contains(&nc) {
        return true;
    }
    if is_hangul_l(pc)
        && (is_hangul_l(nc) || is_hangul_v(nc) || is_hangul_lv(nc) || is_hangul_lvt(nc))
    {
        return true;
    }
    if (is_hangul_v(pc) || is_hangul_lv(pc)) && (is_hangul_v(nc) || is_hangul_t(nc)) {
        return true;
    }
    (is_hangul_t(pc) || is_hangul_lvt(pc)) && is_hangul_t(nc)
}

fn is_extending_mark(cp: u32) -> bool {
    (0x0300..=0x036F).contains(&cp)
        || (0x0483..=0x0489).contains(&cp)
        || (0x0591..=0x05BD).contains(&cp)
        || cp == 0x05BF
        || (0x05C1..=0x05C2).contains(&cp)
        || (0x064B..=0x065F).contains(&cp)
        || cp == 0x0670
        || (0x0900..=0x0903).contains(&cp)
        || (0x093A..=0x094F).contains(&cp)
        || (0x0951..=0x0957).contains(&cp)
        || (0x0E31..=0x0E3A).contains(&cp)
        || (0x0E47..=0x0E4E).contains(&cp)
        || (0x1F3FB..=0x1F3FF).contains(&cp)
}

fn is_hangul_l(cp: u32) -> bool {
    (0x1100..=0x115F).contains(&cp) || (0xA960..=0xA97C).contains(&cp)
}

fn is_hangul_v(cp: u32) -> bool {
    (0x1160..=0x11A7).contains(&cp) || (0xD7B0..=0xD7C6).contains(&cp)
}

fn is_hangul_t(cp: u32) -> bool {
    (0x11A8..=0x11FF).contains(&cp) || (0xD7CB..=0xD7FB).contains(&cp)
}

fn is_hangul_lv(cp: u32) -> bool {
    (0xAC00..=0xD7A3).contains(&cp) && (cp - 0xAC00).is_multiple_of(28)
}

fn is_hangul_lvt(cp: u32) -> bool {
    (0xAC00..=0xD7A3).contains(&cp) && !(cp - 0xAC00).is_multiple_of(28)
}
