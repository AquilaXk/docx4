// SPDX-License-Identifier: MIT OR Apache-2.0

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BorderEdgeCandidate {
    pub style: &'static str,
    pub width_eighth_pt: u16,
    pub color_rgb: [u8; 3],
}

pub fn border_style_rank(style: &str) -> u8 {
    match style {
        "none" | "nil" => 0,
        "dotted" => 1,
        "dashed" | "dashSmallGap" => 2,
        "single" => 3,
        "thick" => 4,
        "double" => 5,
        "triple" => 6,
        "thinThickSmallGap" | "thickThinSmallGap" => 7,
        _ => 3,
    }
}

pub fn resolve_collapsed_border_winner(
    a: BorderEdgeCandidate,
    b: BorderEdgeCandidate,
) -> BorderEdgeCandidate {
    if a.style == "nil" || a.style == "none" {
        return b;
    }
    if b.style == "nil" || b.style == "none" {
        return a;
    }
    if a.width_eighth_pt != b.width_eighth_pt {
        return if a.width_eighth_pt > b.width_eighth_pt {
            a
        } else {
            b
        };
    }
    let ra = border_style_rank(a.style);
    let rb = border_style_rank(b.style);
    if ra != rb {
        return if ra > rb { a } else { b };
    }
    let lum_a = (a.color_rgb[0] as u32) * 299
        + (a.color_rgb[1] as u32) * 587
        + (a.color_rgb[2] as u32) * 114;
    let lum_b = (b.color_rgb[0] as u32) * 299
        + (b.color_rgb[1] as u32) * 587
        + (b.color_rgb[2] as u32) * 114;
    if lum_a <= lum_b {
        a
    } else {
        b
    }
}

pub fn distribute_vmerge_heights(
    row_heights: &mut [i32],
    start_row: usize,
    end_row_inclusive: usize,
    required_twip: i32,
) {
    if start_row >= row_heights.len()
        || end_row_inclusive >= row_heights.len()
        || start_row > end_row_inclusive
    {
        return;
    }
    let cur_sum: i32 = row_heights[start_row..=end_row_inclusive].iter().sum();
    if required_twip <= cur_sum {
        return;
    }
    let deficit = required_twip - cur_sum;
    let span = (end_row_inclusive - start_row + 1) as i32;
    let each = deficit / span;
    let rem = deficit % span;
    for (offset, h) in row_heights[start_row..=end_row_inclusive]
        .iter_mut()
        .enumerate()
    {
        *h += each + if (offset as i32) < rem { 1 } else { 0 };
    }
}
