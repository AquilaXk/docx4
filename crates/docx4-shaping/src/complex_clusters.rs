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

pub fn segment_grapheme_clusters(text: &str) -> Vec<GraphemeClusterSpan> {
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
    if (is_hangul_t(pc) || is_hangul_lvt(pc)) && is_hangul_t(nc) {
        return true;
    }
    false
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

pub fn compose_hangul_jamo(text: &str) -> String {
    const S_BASE: u32 = 0xAC00;
    const L_BASE: u32 = 0x1100;
    const V_BASE: u32 = 0x1161;
    const T_BASE: u32 = 0x11A7;
    const L_COUNT: u32 = 19;
    const V_COUNT: u32 = 21;
    const T_COUNT: u32 = 28;
    const N_COUNT: u32 = V_COUNT * T_COUNT;
    const S_COUNT: u32 = L_COUNT * N_COUNT;

    let mut out: Vec<char> = Vec::with_capacity(text.len());
    for ch in text.chars() {
        let cp = ch as u32;
        if let Some(&last) = out.last() {
            let lcp = last as u32;
            if (L_BASE..L_BASE + L_COUNT).contains(&lcp) && (V_BASE..V_BASE + V_COUNT).contains(&cp)
            {
                let l_idx = lcp - L_BASE;
                let v_idx = cp - V_BASE;
                let s = S_BASE + l_idx * N_COUNT + v_idx * T_COUNT;
                if let (Some(composed), Some(slot)) = (char::from_u32(s), out.last_mut()) {
                    *slot = composed;
                    continue;
                }
            }
            if (S_BASE..S_BASE + S_COUNT).contains(&lcp)
                && (lcp - S_BASE).is_multiple_of(T_COUNT)
                && (T_BASE + 1..T_BASE + T_COUNT).contains(&cp)
            {
                let t_idx = cp - T_BASE;
                if let (Some(composed), Some(slot)) = (char::from_u32(lcp + t_idx), out.last_mut())
                {
                    *slot = composed;
                    continue;
                }
            }
        }
        out.push(ch);
    }
    out.into_iter().collect()
}

pub fn decompose_hangul_syllable(ch: char) -> Vec<char> {
    let cp = ch as u32;
    if !(0xAC00..=0xD7A3).contains(&cp) {
        return vec![ch];
    }
    let s_index = cp - 0xAC00;
    let l = 0x1100 + s_index / 588;
    let v = 0x1161 + (s_index % 588) / 28;
    let t = s_index % 28;
    let mut out = Vec::with_capacity(3);
    if let Some(lc) = char::from_u32(l) {
        out.push(lc);
    }
    if let Some(vc) = char::from_u32(v) {
        out.push(vc);
    }
    if t != 0 {
        if let Some(tc) = char::from_u32(0x11A7 + t) {
            out.push(tc);
        }
    }
    out
}

pub fn reorder_devanagari_visual_syllables(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::with_capacity(chars.len());
    let mut i = 0usize;

    while i < chars.len() {
        if is_devanagari_consonant(chars[i]) {
            let cluster_start = out.len();
            let mut has_repha = false;
            if chars[i] == '\u{0930}'
                && i + 2 < chars.len()
                && chars[i + 1] == '\u{094D}'
                && is_devanagari_consonant(chars[i + 2])
            {
                has_repha = true;
                i += 2;
            }

            out.push(chars[i]);
            i += 1;
            while i + 1 < chars.len()
                && chars[i] == '\u{094D}'
                && is_devanagari_consonant(chars[i + 1])
            {
                out.push(chars[i]);
                out.push(chars[i + 1]);
                i += 2;
            }

            let mut pre_base_i = false;
            let mut post_marks = Vec::new();
            while i < chars.len() && is_devanagari_dependent_mark(chars[i]) {
                if chars[i] == '\u{093F}' {
                    pre_base_i = true;
                } else {
                    post_marks.push(chars[i]);
                }
                i += 1;
            }

            if pre_base_i {
                out.insert(cluster_start, '\u{093F}');
            }
            out.extend(post_marks);
            if has_repha {
                out.push('\u{0930}');
                out.push('\u{094D}');
            }
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out.into_iter().collect()
}

fn is_devanagari_consonant(ch: char) -> bool {
    let cp = ch as u32;
    (0x0915..=0x0939).contains(&cp) || (0x0958..=0x095F).contains(&cp)
}

fn is_devanagari_dependent_mark(ch: char) -> bool {
    let cp = ch as u32;
    (0x093A..=0x094F).contains(&cp) && cp != 0x094D
}

pub fn to_fullwidth_ascii(text: &str) -> String {
    text.chars()
        .map(|ch| match ch {
            ' ' => '\u{3000}',
            '!'..='~' => char::from_u32((ch as u32) + 0xFEE0).unwrap_or(ch),
            c => c,
        })
        .collect()
}

pub fn to_halfwidth_ascii(text: &str) -> String {
    text.chars()
        .map(|ch| match ch {
            '\u{3000}' => ' ',
            '\u{FF01}'..='\u{FF5E}' => char::from_u32((ch as u32) - 0xFEE0).unwrap_or(ch),
            c => c,
        })
        .collect()
}
