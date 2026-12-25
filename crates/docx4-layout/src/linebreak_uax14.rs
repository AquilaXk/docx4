// SPDX-License-Identifier: MIT OR Apache-2.0

use docx4_units::Twip;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum LbClass {
    BK = 0,
    CR = 1,
    LF = 2,
    CM = 3,
    NL = 4,
    ZW = 5,
    WJ = 6,
    GL = 7,
    SP = 8,
    B2 = 9,
    BA = 10,
    BB = 11,
    HY = 12,
    CB = 13,
    CL = 14,
    CP = 15,
    EX = 16,
    IN = 17,
    NS = 18,
    OP = 19,
    QU = 20,
    IS = 21,
    NU = 22,
    PO = 23,
    PR = 24,
    SY = 25,
    AL = 26,
    HL = 27,
    ID = 28,
    EB = 29,
    EM = 30,
    H2 = 31,
    H3 = 32,
    JL = 33,
    JT = 34,
    JV = 35,
    RI = 36,
    SA = 37,
    ZWJ = 38,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BreakAction {
    Mandatory,
    DirectAllowed,
    IndirectOnlyAfterSpace,
    Prohibited,
}

pub(crate) fn classify_uax14_char(ch: char) -> LbClass {
    let u = ch as u32;
    match ch {
        '\r' => LbClass::CR,
        '\n' => LbClass::LF,
        '\u{0085}' => LbClass::NL,
        '\u{000B}' | '\u{000C}' | '\u{2028}' | '\u{2029}' => LbClass::BK,
        '\u{200B}' => LbClass::ZW,
        '\u{200D}' => LbClass::ZWJ,
        '\u{2060}' | '\u{FEFF}' => LbClass::WJ,
        '\u{00A0}' | '\u{202F}' | '\u{2007}' => LbClass::GL,
        ' ' => LbClass::SP,
        '\t' | '\u{00AD}' | '\u{2010}' | '\u{2012}' | '\u{2013}' => LbClass::BA,
        '\u{2014}' => LbClass::B2,
        '-' => LbClass::HY,
        '/' => LbClass::SY,
        '!' | '?' | '\u{FF01}' | '\u{FF1F}' => LbClass::EX,
        '.' | ',' | ':' | ';' => LbClass::IS,
        '(' | '[' | '{' | '\u{2018}' | '\u{201C}' | '\u{3008}' | '\u{300A}' | '\u{300C}'
        | '\u{300E}' | '\u{3010}' | '\u{FF08}' | '\u{FF3B}' | '\u{FF5B}' => LbClass::OP,
        ')' | ']' => LbClass::CP,
        '}' | '\u{2019}' | '\u{201D}' | '\u{3001}' | '\u{3002}' | '\u{3009}' | '\u{300B}'
        | '\u{300D}' | '\u{300F}' | '\u{3011}' | '\u{FF09}' | '\u{FF0C}' | '\u{FF0E}'
        | '\u{FF3D}' | '\u{FF5D}' => LbClass::CL,
        '"' | '\'' => LbClass::QU,
        '\u{2024}' | '\u{2025}' | '\u{2026}' => LbClass::IN,
        '%' | '\u{2030}' | '\u{00B0}' | '\u{2103}' => LbClass::PO,
        '$' | '\u{00A3}' | '\u{00A5}' | '\u{20AC}' | '\u{20A9}' => LbClass::PR,
        '\u{3005}' | '\u{301C}' | '\u{303B}' | '\u{309D}' | '\u{309E}' | '\u{30FD}'
        | '\u{30FE}' | '\u{3041}' | '\u{3043}' | '\u{3045}' | '\u{3047}' | '\u{3049}'
        | '\u{3063}' | '\u{3083}' | '\u{3085}' | '\u{3087}' | '\u{308E}' | '\u{30A1}'
        | '\u{30A3}' | '\u{30A5}' | '\u{30A7}' | '\u{30A9}' | '\u{30C3}' | '\u{30E3}'
        | '\u{30E5}' | '\u{30E7}' | '\u{30EE}' | '\u{30FC}' => LbClass::NS,
        '\u{FFFC}' => LbClass::CB,
        _ if ch.is_ascii_digit() => LbClass::NU,
        _ if (0x0300..=0x036F).contains(&u)
            || (0x20D0..=0x20FF).contains(&u)
            || (0xFE00..=0xFE0F).contains(&u) =>
        {
            LbClass::CM
        }
        _ if (0x0590..=0x05FF).contains(&u) || (0xFB1D..=0xFB4F).contains(&u) => LbClass::HL,
        _ if (0x1100..=0x115F).contains(&u) || (0xA960..=0xA97C).contains(&u) => LbClass::JL,
        _ if (0x1160..=0x11A7).contains(&u) || (0xD7B0..=0xD7C6).contains(&u) => LbClass::JV,
        _ if (0x11A8..=0x11FF).contains(&u) || (0xD7CB..=0xD7FB).contains(&u) => LbClass::JT,
        _ if (0xAC00..=0xD7A3).contains(&u) => {
            if (u - 0xAC00).is_multiple_of(28) {
                LbClass::H2
            } else {
                LbClass::H3
            }
        }
        _ if (0x0E00..=0x0E7F).contains(&u)
            || (0x0E80..=0x0EFF).contains(&u)
            || (0x1780..=0x17FF).contains(&u)
            || (0x1000..=0x109F).contains(&u) =>
        {
            LbClass::SA
        }
        _ if (0x1F1E6..=0x1F1FF).contains(&u) => LbClass::RI,
        _ if (0x1F3FB..=0x1F3FF).contains(&u) => LbClass::EM,
        _ if (0x2E80..=0x9FFF).contains(&u)
            || (0x3040..=0x30FF).contains(&u)
            || (0x3400..=0x4DBF).contains(&u)
            || (0xF900..=0xFAFF).contains(&u)
            || (0xFF00..=0xFF60).contains(&u)
            || (0x20000..=0x2FA1F).contains(&u)
            || (0x1F300..=0x1FAFF).contains(&u) =>
        {
            LbClass::ID
        }
        _ => LbClass::AL,
    }
}

pub(crate) fn pair_break_rule(
    prev: LbClass,
    next: LbClass,
    word_compat_slash: bool,
) -> BreakAction {
    if matches!(prev, LbClass::BK | LbClass::LF | LbClass::NL) {
        return BreakAction::Mandatory;
    }
    if prev == LbClass::CR {
        return if next == LbClass::LF {
            BreakAction::Prohibited
        } else {
            BreakAction::Mandatory
        };
    }
    if matches!(
        next,
        LbClass::BK | LbClass::CR | LbClass::LF | LbClass::NL | LbClass::SP | LbClass::ZW
    ) {
        return BreakAction::Prohibited;
    }
    if prev == LbClass::ZW {
        return BreakAction::DirectAllowed;
    }
    if prev == LbClass::ZWJ || next == LbClass::CM || next == LbClass::ZWJ {
        return BreakAction::Prohibited;
    }
    if prev == LbClass::WJ || next == LbClass::WJ {
        return BreakAction::Prohibited;
    }
    if prev == LbClass::GL {
        return BreakAction::Prohibited;
    }
    if next == LbClass::GL && !matches!(prev, LbClass::SP | LbClass::BA | LbClass::HY) {
        return BreakAction::Prohibited;
    }
    if matches!(
        next,
        LbClass::CL | LbClass::CP | LbClass::EX | LbClass::IS | LbClass::SY
    ) {
        return BreakAction::Prohibited;
    }
    if prev == LbClass::OP {
        return BreakAction::Prohibited;
    }
    if prev == LbClass::QU || next == LbClass::QU {
        return BreakAction::IndirectOnlyAfterSpace;
    }
    if matches!(prev, LbClass::CL | LbClass::CP) && next == LbClass::NS {
        return BreakAction::IndirectOnlyAfterSpace;
    }
    if prev == LbClass::B2 && next == LbClass::B2 {
        return BreakAction::IndirectOnlyAfterSpace;
    }
    if prev == LbClass::CB || next == LbClass::CB {
        return BreakAction::DirectAllowed;
    }
    if next == LbClass::IN
        && matches!(
            prev,
            LbClass::AL
                | LbClass::HL
                | LbClass::EX
                | LbClass::ID
                | LbClass::EB
                | LbClass::EM
                | LbClass::IN
                | LbClass::NU
        )
    {
        return BreakAction::IndirectOnlyAfterSpace;
    }
    if prev == LbClass::HY && next == LbClass::NU {
        return BreakAction::Prohibited;
    }
    if prev == LbClass::SY && next == LbClass::NU {
        return BreakAction::Prohibited;
    }
    if prev == LbClass::SY && matches!(next, LbClass::AL | LbClass::HL) && word_compat_slash {
        return BreakAction::DirectAllowed;
    }
    if (prev == LbClass::NU && next == LbClass::PO)
        || (prev == LbClass::NU && next == LbClass::PR)
        || (prev == LbClass::PR && next == LbClass::NU)
        || (prev == LbClass::PR && matches!(next, LbClass::ID | LbClass::EB | LbClass::EM))
        || (matches!(prev, LbClass::ID | LbClass::EB | LbClass::EM) && next == LbClass::PO)
    {
        return BreakAction::IndirectOnlyAfterSpace;
    }
    if matches!(prev, LbClass::AL | LbClass::HL | LbClass::NU)
        && matches!(next, LbClass::AL | LbClass::HL | LbClass::NU)
    {
        return BreakAction::IndirectOnlyAfterSpace;
    }
    if prev == LbClass::IS && matches!(next, LbClass::AL | LbClass::HL | LbClass::NU) {
        return BreakAction::IndirectOnlyAfterSpace;
    }
    if (prev == LbClass::JL
        && matches!(next, LbClass::JL | LbClass::JV | LbClass::H2 | LbClass::H3))
        || (matches!(prev, LbClass::JV | LbClass::H2) && matches!(next, LbClass::JV | LbClass::JT))
        || (matches!(prev, LbClass::JT | LbClass::H3) && next == LbClass::JT)
    {
        return BreakAction::Prohibited;
    }
    if prev == LbClass::RI && next == LbClass::RI {
        return BreakAction::Prohibited;
    }
    if prev == LbClass::EB && next == LbClass::EM {
        return BreakAction::Prohibited;
    }
    if next == LbClass::NS {
        return BreakAction::IndirectOnlyAfterSpace;
    }
    if prev == LbClass::BB {
        return BreakAction::IndirectOnlyAfterSpace;
    }
    BreakAction::DirectAllowed
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineBreakOpportunity {
    pub char_index: usize,
    pub byte_offset: usize,
    pub mandatory: bool,
}

pub fn compute_uax14_break_opportunities(
    text: &str,
    word_compat_slash: bool,
) -> Vec<LineBreakOpportunity> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    if chars.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut effective_prev = classify_uax14_char(chars[0].1);
    if effective_prev == LbClass::CM {
        effective_prev = LbClass::AL;
    }
    let mut saw_space = effective_prev == LbClass::SP;

    for (idx, &(byte_off, ch)) in chars.iter().enumerate().skip(1) {
        let raw_next = classify_uax14_char(ch);

        if matches!(effective_prev, LbClass::BK | LbClass::LF | LbClass::NL)
            || (effective_prev == LbClass::CR && raw_next != LbClass::LF)
        {
            out.push(LineBreakOpportunity {
                char_index: idx,
                byte_offset: byte_off,
                mandatory: true,
            });
            effective_prev = if raw_next == LbClass::CM {
                LbClass::AL
            } else {
                raw_next
            };
            saw_space = raw_next == LbClass::SP;
            continue;
        }

        if raw_next == LbClass::SP {
            saw_space = true;
            continue;
        }
        if matches!(raw_next, LbClass::CM | LbClass::ZWJ)
            && !saw_space
            && effective_prev != LbClass::ZW
        {
            continue;
        }

        let action = pair_break_rule(effective_prev, raw_next, word_compat_slash);
        let allowed = match action {
            BreakAction::Mandatory => true,
            BreakAction::DirectAllowed => true,
            BreakAction::IndirectOnlyAfterSpace => saw_space,
            BreakAction::Prohibited => false,
        };
        if allowed {
            out.push(LineBreakOpportunity {
                char_index: idx,
                byte_offset: byte_off,
                mandatory: action == BreakAction::Mandatory,
            });
        }
        effective_prev = if raw_next == LbClass::CM {
            LbClass::AL
        } else {
            raw_next
        };
        saw_space = false;
    }
    out
}

pub(crate) fn word2013_shrunk_space_width(nominal_space: Twip, spaces_on_line: usize) -> Twip {
    if spaces_on_line == 0 || nominal_space.0 <= 0 {
        return nominal_space;
    }
    let ratio = (0.3337 + (0.215 / (spaces_on_line as f64))).min(1.0);
    Twip(((nominal_space.0 as f64) * ratio).round().max(20.0) as i32)
}

pub fn can_fit_with_word2013_space_shrink(
    non_space_width: Twip,
    nominal_space: Twip,
    spaces_on_line: usize,
    available_width: Twip,
) -> Option<Twip> {
    if spaces_on_line == 0 {
        return if non_space_width <= available_width {
            Some(Twip(0))
        } else {
            None
        };
    }
    let min_sp = word2013_shrunk_space_width(nominal_space, spaces_on_line);
    let min_total = non_space_width.0 + (min_sp.0 * (spaces_on_line as i32));
    if min_total <= available_width.0 {
        let slack = (available_width.0 - non_space_width.0) / (spaces_on_line as i32);
        Some(Twip(slack.clamp(min_sp.0, nominal_space.0)))
    } else {
        None
    }
}
