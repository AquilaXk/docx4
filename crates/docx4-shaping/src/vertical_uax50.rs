// SPDX-License-Identifier: MIT OR Apache-2.0
//! Unicode `UAX #50` Vertical Text Orientation (`U`, `R`, `Tu`, `Tr`) and `vert`/`vrt2` CJK presentation substitution.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerticalOrientation {
    Upright,
    Rotated,
    TransformedUpright,
    TransformedRotated,
}

impl VerticalOrientation {
    pub fn draws_upright(self) -> bool {
        matches!(self, Self::Upright | Self::TransformedUpright)
    }

    pub fn draws_rotated_90_cw(self) -> bool {
        matches!(self, Self::Rotated | Self::TransformedRotated)
    }
}

pub fn vertical_orientation_of(ch: char) -> VerticalOrientation {
    let cp = ch as u32;
    if vertical_presentation_substitute(ch).is_some() {
        if matches!(
            cp,
            0x3008..=0x3011
                | 0x3014..=0x301F
                | 0xFF08
                | 0xFF09
                | 0xFF3B
                | 0xFF3D
                | 0xFF5B
                | 0xFF5D
                | 0x30FC
                | 0x2014
                | 0x2015
                | 0x2025
                | 0x2026
        ) {
            return VerticalOrientation::TransformedRotated;
        }
        return VerticalOrientation::TransformedUpright;
    }
    if (0x0020..=0x007E).contains(&cp)
        || (0x00A0..=0x024F).contains(&cp)
        || (0x0370..=0x052F).contains(&cp)
        || (0x0590..=0x06FF).contains(&cp)
        || (0x0900..=0x0DFF).contains(&cp)
        || (0xFF61..=0xFF9F).contains(&cp)
    {
        if matches!(cp, 0x00A7 | 0x00A9 | 0x00AE | 0x00B1 | 0x00D7 | 0x00F7) {
            return VerticalOrientation::Upright;
        }
        return VerticalOrientation::Rotated;
    }
    if (0x1100..=0x11FF).contains(&cp)
        || (0x2E80..=0x303F).contains(&cp)
        || (0x3040..=0x30FF).contains(&cp)
        || (0x3100..=0x31FF).contains(&cp)
        || (0x3200..=0x9FFF).contains(&cp)
        || (0xAC00..=0xD7AF).contains(&cp)
        || (0xF900..=0xFAFF).contains(&cp)
        || (0xFE10..=0xFE19).contains(&cp)
        || (0xFE30..=0xFE4F).contains(&cp)
        || (0xFF01..=0xFF60).contains(&cp)
        || (0x1F000..=0x2FA1F).contains(&cp)
    {
        return VerticalOrientation::Upright;
    }
    VerticalOrientation::Rotated
}

pub fn vertical_presentation_substitute(ch: char) -> Option<char> {
    match ch {
        '、' => Some('\u{FE11}'),
        '。' => Some('\u{FE12}'),
        '，' => Some('\u{FE10}'),
        '：' => Some('\u{FE13}'),
        '；' => Some('\u{FE14}'),
        '！' => Some('\u{FE15}'),
        '？' => Some('\u{FE16}'),
        '〖' => Some('\u{FE17}'),
        '〗' => Some('\u{FE18}'),
        '…' => Some('\u{FE19}'),
        '‥' => Some('\u{FE30}'),
        '—' => Some('\u{FE31}'),
        '–' => Some('\u{FE32}'),
        '_' => Some('\u{FE33}'),
        '（' => Some('\u{FE35}'),
        '）' => Some('\u{FE36}'),
        '｛' => Some('\u{FE37}'),
        '｝' => Some('\u{FE38}'),
        '〔' => Some('\u{FE39}'),
        '〕' => Some('\u{FE3A}'),
        '【' => Some('\u{FE3B}'),
        '】' => Some('\u{FE3C}'),
        '《' => Some('\u{FE3D}'),
        '》' => Some('\u{FE3E}'),
        '〈' => Some('\u{FE3F}'),
        '〉' => Some('\u{FE40}'),
        '「' => Some('\u{FE41}'),
        '」' => Some('\u{FE42}'),
        '『' => Some('\u{FE43}'),
        '』' => Some('\u{FE44}'),
        '［' => Some('\u{FE47}'),
        '］' => Some('\u{FE48}'),
        _ => None,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerticalShapedChar {
    pub logical_char: char,
    pub display_char: char,
    pub orientation: VerticalOrientation,
}

pub fn shape_vertical_tbrl_run(text: &str) -> Vec<VerticalShapedChar> {
    let mut out = Vec::with_capacity(text.chars().count());
    for ch in text.chars() {
        let orientation = vertical_orientation_of(ch);
        let display_char = vertical_presentation_substitute(ch).unwrap_or(ch);
        out.push(VerticalShapedChar {
            logical_char: ch,
            display_char,
            orientation,
        });
    }
    out
}
