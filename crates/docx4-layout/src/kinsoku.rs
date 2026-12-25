// SPDX-License-Identifier: MIT OR Apache-2.0

use docx4_units::Twip;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KinsokuLocale {
    JapaneseStrict,
    JapaneseLoose,
    KoreanKsX1001,
    SimplifiedChineseGb,
    TraditionalChineseCns,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KinsokuPolicy {
    pub locale: KinsokuLocale,
    pub enabled: bool,
    pub overflow_hanging_punct: bool,
    pub compress_top_line_punct: bool,
    pub auto_space_cjk_latin: bool,
    pub auto_space_cjk_digits: bool,
    pub custom_no_start: String,
    pub custom_no_end: String,
}

impl Default for KinsokuPolicy {
    fn default() -> Self {
        Self {
            locale: KinsokuLocale::KoreanKsX1001,
            enabled: true,
            overflow_hanging_punct: false,
            compress_top_line_punct: true,
            auto_space_cjk_latin: true,
            auto_space_cjk_digits: true,
            custom_no_start: String::new(),
            custom_no_end: String::new(),
        }
    }
}

pub(crate) fn is_leading_prohibited(ch: char, policy: &KinsokuPolicy) -> bool {
    if !policy.enabled {
        return false;
    }
    if policy.custom_no_start.contains(ch) {
        return true;
    }
    let common = matches!(
        ch,
        ')' | ']'
            | '}'
            | ','
            | '.'
            | '!'
            | '?'
            | ':'
            | ';'
            | '%'
            | '\u{2019}'
            | '\u{201D}'
            | '\u{2030}'
            | '\u{2103}'
            | '\u{3001}'
            | '\u{3002}'
            | '\u{3009}'
            | '\u{300B}'
            | '\u{300D}'
            | '\u{300F}'
            | '\u{3011}'
            | '\u{3015}'
            | '\u{FF01}'
            | '\u{FF05}'
            | '\u{FF09}'
            | '\u{FF0C}'
            | '\u{FF0E}'
            | '\u{FF1A}'
            | '\u{FF1B}'
            | '\u{FF1F}'
            | '\u{FF3D}'
            | '\u{FF5D}'
            | '\u{00B0}'
            | '\u{00B7}'
    );
    if common {
        return true;
    }
    match policy.locale {
        KinsokuLocale::JapaneseStrict => matches!(
            ch,
            '\u{3005}'
                | '\u{303B}'
                | '\u{309D}'
                | '\u{309E}'
                | '\u{30FD}'
                | '\u{30FE}'
                | '\u{30FC}'
                | '\u{3041}'
                | '\u{3043}'
                | '\u{3045}'
                | '\u{3047}'
                | '\u{3049}'
                | '\u{3063}'
                | '\u{3083}'
                | '\u{3085}'
                | '\u{3087}'
                | '\u{308E}'
                | '\u{30A1}'
                | '\u{30A3}'
                | '\u{30A5}'
                | '\u{30A7}'
                | '\u{30A9}'
                | '\u{30C3}'
                | '\u{30E3}'
                | '\u{30E5}'
                | '\u{30E7}'
                | '\u{30EE}'
                | '\u{30F5}'
                | '\u{30F6}'
        ),
        KinsokuLocale::JapaneseLoose => {
            matches!(ch, '\u{3005}' | '\u{309D}' | '\u{30FD}' | '\u{30FC}')
        }
        KinsokuLocale::KoreanKsX1001
        | KinsokuLocale::SimplifiedChineseGb
        | KinsokuLocale::TraditionalChineseCns => {
            matches!(ch, '\u{30FC}' | '\u{2015}' | '\u{223C}')
        }
    }
}

pub(crate) fn is_trailing_prohibited(ch: char, policy: &KinsokuPolicy) -> bool {
    if !policy.enabled {
        return false;
    }
    if policy.custom_no_end.contains(ch) {
        return true;
    }
    matches!(
        ch,
        '(' | '['
            | '{'
            | '$'
            | '\u{00A3}'
            | '\u{00A5}'
            | '\u{20AC}'
            | '\u{20A9}'
            | '\u{2018}'
            | '\u{201C}'
            | '\u{3008}'
            | '\u{300A}'
            | '\u{300C}'
            | '\u{300E}'
            | '\u{3010}'
            | '\u{3014}'
            | '\u{FF04}'
            | '\u{FF08}'
            | '\u{FF3B}'
            | '\u{FF5B}'
            | '\u{FFE1}'
            | '\u{FFE5}'
            | '\u{FFE6}'
    )
}

pub(crate) fn is_hanging_eligible_punct(ch: char) -> bool {
    matches!(
        ch,
        ',' | '.' | '\u{3001}' | '\u{3002}' | '\u{FF0C}' | '\u{FF0E}'
    )
}

pub(crate) fn is_cjk_ideograph_or_syllable(ch: char) -> bool {
    let u = ch as u32;
    (0xAC00..=0xD7A3).contains(&u)
        || (0x3040..=0x30FF).contains(&u)
        || (0x3400..=0x4DBF).contains(&u)
        || (0x4E00..=0x9FFF).contains(&u)
        || (0xF900..=0xFAFF).contains(&u)
        || (0x20000..=0x2FA1F).contains(&u)
}

pub fn cjk_autospace_gap_twip(
    left_ch: char,
    right_ch: char,
    font_size_twip: Twip,
    policy: &KinsokuPolicy,
) -> Twip {
    let l_cjk = is_cjk_ideograph_or_syllable(left_ch);
    let r_cjk = is_cjk_ideograph_or_syllable(right_ch);
    if l_cjk == r_cjk {
        return Twip(0);
    }
    let other = if l_cjk { right_ch } else { left_ch };
    if other.is_ascii_digit() {
        if policy.auto_space_cjk_digits {
            return Twip((font_size_twip.0 / 8).max(10));
        }
    } else if other.is_alphabetic()
        && !is_cjk_ideograph_or_syllable(other)
        && policy.auto_space_cjk_latin
    {
        return Twip((font_size_twip.0 / 8).max(10));
    }
    Twip(0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KinsokuResolution {
    BreakAt(usize),
    HangingOverflowAt(usize),
    PushBackTo(usize),
}

pub fn resolve_kinsoku_break_index(
    chars: &[char],
    line_start: usize,
    proposed_break: usize,
    policy: &KinsokuPolicy,
) -> KinsokuResolution {
    if !policy.enabled || proposed_break <= line_start || proposed_break >= chars.len() {
        return KinsokuResolution::BreakAt(proposed_break);
    }

    let next_ch = chars[proposed_break];
    if policy.overflow_hanging_punct && is_hanging_eligible_punct(next_ch) {
        return KinsokuResolution::HangingOverflowAt(proposed_break + 1);
    }

    let mut cursor = proposed_break;
    let mut back_steps = 0usize;
    while cursor > line_start + 1 && back_steps < 4 {
        let prev_ch = chars[cursor - 1];
        let cur_ch = chars[cursor];
        if is_leading_prohibited(cur_ch, policy) || is_trailing_prohibited(prev_ch, policy) {
            cursor -= 1;
            back_steps += 1;
        } else {
            break;
        }
    }

    if cursor < proposed_break {
        KinsokuResolution::PushBackTo(cursor)
    } else {
        KinsokuResolution::BreakAt(proposed_break)
    }
}

pub(crate) fn top_line_opening_punct_compression_twip(
    first_ch: char,
    full_advance: Twip,
    policy: &KinsokuPolicy,
) -> Twip {
    if !policy.compress_top_line_punct {
        return full_advance;
    }
    if matches!(
        first_ch,
        '\u{3008}'
            | '\u{300A}'
            | '\u{300C}'
            | '\u{300E}'
            | '\u{3010}'
            | '\u{FF08}'
            | '\u{FF3B}'
            | '\u{FF5B}'
    ) {
        Twip((full_advance.0 / 2).max(20))
    } else {
        full_advance
    }
}
