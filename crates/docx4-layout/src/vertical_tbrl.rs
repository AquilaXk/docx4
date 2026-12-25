// SPDX-License-Identifier: MIT OR Apache-2.0

use docx4_shaping::vertical_uax50::{vertical_orientation_of, vertical_presentation_substitute};
use docx4_units::Twip;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerticalFlowMode {
    HorizontalLrTb,
    EastAsianTbRl,
    BottomToTopBtLr,
    LeftToRightVerticalLrTbV,
}

impl VerticalFlowMode {
    pub(crate) fn from_ooxml_text_direction(raw: &str) -> Self {
        match raw.trim() {
            "tbRl" | "tbRlV" | "rl" | "rlV" | "tb" => Self::EastAsianTbRl,
            "btLr" => Self::BottomToTopBtLr,
            "lrTbV" | "tbLrV" | "lrV" => Self::LeftToRightVerticalLrTbV,
            _ => Self::HorizontalLrTb,
        }
    }

    pub fn is_vertical(self) -> bool {
        self != Self::HorizontalLrTb
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VerticalGlyphPosture {
    UprightTranslated(char),
    Rotated90Clockwise(String),
    TateChuYoko(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlacedVerticalRunAtom {
    pub posture: VerticalGlyphPosture,
    pub x_center_twip: Twip,
    pub y_top_twip: Twip,
    pub advance_along_column_twip: Twip,
    pub column_index: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerticalBlockLayout {
    pub mode: VerticalFlowMode,
    pub columns_used: usize,
    pub atoms: Vec<PlacedVerticalRunAtom>,
}

pub(crate) fn segment_vertical_postures(
    text: &str,
    enable_tcy_2digit: bool,
) -> Vec<VerticalGlyphPosture> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0usize;

    while i < chars.len() {
        let ch = chars[i];
        if enable_tcy_2digit
            && ch.is_ascii_digit()
            && i + 1 < chars.len()
            && chars[i + 1].is_ascii_digit()
            && (i + 2 >= chars.len() || !chars[i + 2].is_ascii_digit())
            && (i == 0 || !chars[i - 1].is_ascii_digit())
        {
            let mut s = String::with_capacity(2);
            s.push(ch);
            s.push(chars[i + 1]);
            out.push(VerticalGlyphPosture::TateChuYoko(s));
            i += 2;
            continue;
        }

        let mapped = vertical_presentation_substitute(ch).unwrap_or(ch);
        let vo = vertical_orientation_of(ch);
        if vo.draws_upright() || mapped != ch {
            out.push(VerticalGlyphPosture::UprightTranslated(mapped));
            i += 1;
        } else {
            if false {
            } else {
                let mut rot = String::new();
                rot.push(ch);
                i += 1;
                while i < chars.len() {
                    let nxt = chars[i];
                    let nvo = vertical_orientation_of(nxt);
                    if nvo.draws_rotated_90_cw() && vertical_presentation_substitute(nxt).is_none()
                    {
                        rot.push(nxt);
                        i += 1;
                    } else {
                        break;
                    }
                }
                out.push(VerticalGlyphPosture::Rotated90Clockwise(rot));
            }
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
pub fn layout_vertical_text_columns<F>(
    text: &str,
    mode: VerticalFlowMode,
    box_left: Twip,
    box_top: Twip,
    box_width: Twip,
    box_height: Twip,
    em_size_twip: Twip,
    column_pitch_twip: Twip,
    enable_tcy_2digit: bool,
    mut measure_horiz_fn: F,
) -> VerticalBlockLayout
where
    F: FnMut(&str) -> Twip,
{
    let postures = segment_vertical_postures(text, enable_tcy_2digit);
    let pitch = column_pitch_twip.0.max(em_size_twip.0.max(120));
    let max_h = box_height.0.max(em_size_twip.0.max(120));

    let mut atoms = Vec::with_capacity(postures.len());
    let mut col_idx = 0usize;
    let mut y_cursor = 0i32;

    let col_x_for = |c: usize| -> Twip {
        match mode {
            VerticalFlowMode::EastAsianTbRl => {
                Twip(box_left.0 + box_width.0 - pitch / 2 - (c as i32) * pitch)
            }
            _ => Twip(box_left.0 + pitch / 2 + (c as i32) * pitch),
        }
    };

    for p in postures {
        let adv = match &p {
            VerticalGlyphPosture::UprightTranslated(_) | VerticalGlyphPosture::TateChuYoko(_) => {
                em_size_twip.0.max(120)
            }
            VerticalGlyphPosture::Rotated90Clockwise(s) => measure_horiz_fn(s).0.max(60),
        };
        if y_cursor > 0 && y_cursor + adv > max_h {
            col_idx += 1;
            y_cursor = 0;
        }
        let y_pos = match mode {
            VerticalFlowMode::BottomToTopBtLr => Twip(box_top.0 + max_h - y_cursor - adv),
            _ => Twip(box_top.0 + y_cursor),
        };
        atoms.push(PlacedVerticalRunAtom {
            posture: p,
            x_center_twip: col_x_for(col_idx),
            y_top_twip: y_pos,
            advance_along_column_twip: Twip(adv),
            column_index: col_idx,
        });
        y_cursor += adv;
    }

    VerticalBlockLayout {
        mode,
        columns_used: if atoms.is_empty() { 0 } else { col_idx + 1 },
        atoms,
    }
}
