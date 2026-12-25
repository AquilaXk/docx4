// SPDX-License-Identifier: MIT OR Apache-2.0

use docx4_units::{HalfPt, Twip};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RubyAlignKind {
    Center,
    DistributeLetter,
    DistributeSpace,
    Left,
    Right,
    RightVertical,
}

impl RubyAlignKind {
    pub fn from_ooxml(raw: &str) -> Self {
        match raw.trim() {
            "distributeLetter" => Self::DistributeLetter,
            "distributeSpace" => Self::DistributeSpace,
            "left" => Self::Left,
            "right" => Self::Right,
            "rightVertical" => Self::RightVertical,
            _ => Self::Center,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RubyAnnotationSpec {
    pub base_text: String,
    pub guide_text: String,
    pub align: RubyAlignKind,
    pub guide_size_hps: HalfPt,
    pub base_size_hps: HalfPt,
    pub raise_hps: HalfPt,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaidOutRubyGlyph {
    pub ch: char,
    pub rel_x_twip: Twip,
    pub rel_y_baseline_twip: Twip,
    pub advance_twip: Twip,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaidOutRubyBox {
    pub total_advance_twip: Twip,
    pub total_ascent_twip: Twip,
    pub base_glyphs: Vec<LaidOutRubyGlyph>,
    pub guide_glyphs: Vec<LaidOutRubyGlyph>,
}

pub fn layout_ruby_annotation<F>(spec: &RubyAnnotationSpec, mut measure_char: F) -> LaidOutRubyBox
where
    F: FnMut(char, HalfPt) -> Twip,
{
    let base_chars: Vec<char> = spec.base_text.chars().collect();
    let guide_chars: Vec<char> = spec.guide_text.chars().collect();

    let base_widths: Vec<i32> = base_chars
        .iter()
        .map(|&c| measure_char(c, spec.base_size_hps).0.max(20))
        .collect();
    let guide_widths: Vec<i32> = guide_chars
        .iter()
        .map(|&c| measure_char(c, spec.guide_size_hps).0.max(10))
        .collect();

    let base_sum: i32 = base_widths.iter().sum();
    let guide_sum: i32 = guide_widths.iter().sum();
    let box_w = base_sum.max(guide_sum);

    let base_glyphs = distribute_chars(
        &base_chars,
        &base_widths,
        box_w,
        Twip(0),
        RubyAlignKind::Center,
    );
    let guide_baseline = Twip(-spec.raise_hps.0 * 10);
    let guide_glyphs = distribute_chars(
        &guide_chars,
        &guide_widths,
        box_w,
        guide_baseline,
        spec.align,
    );

    let guide_ascent = spec.raise_hps.0 * 10 + spec.guide_size_hps.0 * 10;
    let base_ascent = spec.base_size_hps.0 * 9;

    LaidOutRubyBox {
        total_advance_twip: Twip(box_w),
        total_ascent_twip: Twip(guide_ascent.max(base_ascent)),
        base_glyphs,
        guide_glyphs,
    }
}

fn distribute_chars(
    chars: &[char],
    widths: &[i32],
    box_w: i32,
    y_base: Twip,
    align: RubyAlignKind,
) -> Vec<LaidOutRubyGlyph> {
    if chars.is_empty() {
        return Vec::new();
    }
    let sum_w: i32 = widths.iter().sum();
    let slack = (box_w - sum_w).max(0);
    let n = chars.len() as i32;

    let (mut cursor, inter_gap) = match align {
        RubyAlignKind::Left => (0, 0),
        RubyAlignKind::Right | RubyAlignKind::RightVertical => (slack, 0),
        RubyAlignKind::Center => (slack / 2, 0),
        RubyAlignKind::DistributeLetter => {
            if n <= 1 {
                (slack / 2, 0)
            } else {
                (0, slack / (n - 1))
            }
        }
        RubyAlignKind::DistributeSpace => {
            let gap = slack / (n + 1);
            (gap, gap)
        }
    };

    let mut out = Vec::with_capacity(chars.len());
    for (ch, &w) in chars.iter().zip(widths.iter()) {
        out.push(LaidOutRubyGlyph {
            ch: *ch,
            rel_x_twip: Twip(cursor),
            rel_y_baseline_twip: y_base,
            advance_twip: Twip(w),
        });
        cursor += w + inter_gap;
    }
    out
}
