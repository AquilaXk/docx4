// SPDX-License-Identifier: MIT OR Apache-2.0

use docx4_units::{AabbTwip, HalfPt, Twip};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropCapPlacement {
    None,
    DroppedInBody,
    InLeftMargin,
}

impl DropCapPlacement {
    pub fn from_ooxml(raw: &str) -> Self {
        match raw.trim() {
            "drop" => Self::DroppedInBody,
            "margin" => Self::InLeftMargin,
            _ => Self::None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DropCapSpec {
    pub placement: DropCapPlacement,
    pub span_lines: usize,
    pub h_space_twip: Twip,
    pub v_space_twip: Twip,
    pub initial_text: String,
    pub body_line_height_twip: Twip,
    pub cap_height_ratio_permille: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SolvedDropCapBox {
    pub glyph_font_size_hps: HalfPt,
    pub glyph_x_twip: Twip,
    pub glyph_baseline_y_twip: Twip,
    pub exclusion_aabb: Option<AabbTwip>,
    pub affected_lines: usize,
}

pub fn solve_drop_cap_box<F>(
    spec: &DropCapSpec,
    column_left_twip: Twip,
    para_top_y_twip: Twip,
    mut measure_advance_fn: F,
) -> SolvedDropCapBox
where
    F: FnMut(&str, HalfPt) -> Twip,
{
    let lines = spec.span_lines.clamp(1, 10);
    let line_h = spec.body_line_height_twip.0.max(160);
    let cap_ratio = (spec.cap_height_ratio_permille.clamp(500, 900) as f64) / 1000.0;

    let target_visual_h = (lines as i32) * line_h - (line_h / 5);
    let em_twip = ((target_visual_h as f64) / cap_ratio).round().max(160.0) as i32;
    let size_hps = HalfPt(((em_twip + 5) / 10).clamp(16, 3276));
    let glyph_w = measure_advance_fn(&spec.initial_text, size_hps)
        .0
        .max(em_twip / 2);

    match spec.placement {
        DropCapPlacement::None => SolvedDropCapBox {
            glyph_font_size_hps: HalfPt(22),
            glyph_x_twip: column_left_twip,
            glyph_baseline_y_twip: Twip(para_top_y_twip.0 + line_h),
            exclusion_aabb: None,
            affected_lines: 0,
        },
        DropCapPlacement::DroppedInBody => {
            let box_right = column_left_twip.0 + glyph_w + spec.h_space_twip.0.max(0);
            let box_bottom =
                para_top_y_twip.0 + (lines as i32) * line_h + spec.v_space_twip.0.max(0);
            SolvedDropCapBox {
                glyph_font_size_hps: size_hps,
                glyph_x_twip: column_left_twip,
                glyph_baseline_y_twip: Twip(para_top_y_twip.0 + target_visual_h),
                exclusion_aabb: Some(AabbTwip {
                    min_x: column_left_twip,
                    min_y: para_top_y_twip,
                    max_x: Twip(box_right),
                    max_y: Twip(box_bottom),
                }),
                affected_lines: lines,
            }
        }
        DropCapPlacement::InLeftMargin => {
            let gx = column_left_twip.0 - glyph_w - spec.h_space_twip.0.max(0);
            SolvedDropCapBox {
                glyph_font_size_hps: size_hps,
                glyph_x_twip: Twip(gx),
                glyph_baseline_y_twip: Twip(para_top_y_twip.0 + target_visual_h),
                exclusion_aabb: None,
                affected_lines: lines,
            }
        }
    }
}
