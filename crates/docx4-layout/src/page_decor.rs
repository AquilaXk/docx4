// SPDX-License-Identifier: MIT OR Apache-2.0

use docx4_units::{AabbTwip, HalfPt, Twip};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageBorderOffsetBase {
    PageEdge,
    TextMargin,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageBorderDisplayScope {
    AllPages,
    FirstPageOnly,
    NotFirstPage,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageBorderSpec {
    pub offset_from: PageBorderOffsetBase,
    pub display: PageBorderDisplayScope,
    pub top_space_pt: i32,
    pub bottom_space_pt: i32,
    pub left_space_pt: i32,
    pub right_space_pt: i32,
    pub stroke_width_eighth_pt: u32,
    pub color_hex: String,
    pub double_line: bool,
}

pub fn compute_page_border_rect(
    spec: &PageBorderSpec,
    is_first_page_of_section: bool,
    page_w: Twip,
    page_h: Twip,
    margins_ltrb: (Twip, Twip, Twip, Twip),
) -> Option<AabbTwip> {
    let show = match spec.display {
        PageBorderDisplayScope::AllPages => true,
        PageBorderDisplayScope::FirstPageOnly => is_first_page_of_section,
        PageBorderDisplayScope::NotFirstPage => !is_first_page_of_section,
    };
    if !show {
        return None;
    }
    let (ml, mt, mr, mb) = margins_ltrb;
    let pad_l = spec.left_space_pt.clamp(0, 31) * 20;
    let pad_t = spec.top_space_pt.clamp(0, 31) * 20;
    let pad_r = spec.right_space_pt.clamp(0, 31) * 20;
    let pad_b = spec.bottom_space_pt.clamp(0, 31) * 20;

    let rect = match spec.offset_from {
        PageBorderOffsetBase::PageEdge => AabbTwip {
            min_x: Twip(pad_l.max(240)),
            min_y: Twip(pad_t.max(240)),
            max_x: Twip((page_w.0 - pad_r.max(240)).max(480)),
            max_y: Twip((page_h.0 - pad_b.max(240)).max(480)),
        },
        PageBorderOffsetBase::TextMargin => AabbTwip {
            min_x: Twip((ml.0 - pad_l).max(60)),
            min_y: Twip((mt.0 - pad_t).max(60)),
            max_x: Twip((page_w.0 - mr.0 + pad_r).min(page_w.0 - 60)),
            max_y: Twip((page_h.0 - mb.0 + pad_b).min(page_h.0 - 60)),
        },
    };
    Some(rect)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineNumberRestartMode {
    NewPage,
    NewSection,
    Continuous,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineNumberingSpec {
    pub start: usize,
    pub count_by: usize,
    pub distance_twip: Twip,
    pub restart: LineNumberRestartMode,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarginLineNumberLabel {
    pub line_number: usize,
    pub x_right_twip: Twip,
    pub baseline_y_twip: Twip,
}

pub fn generate_margin_line_numbers(
    spec: &LineNumberingSpec,
    initial_counter: usize,
    column_left_twip: Twip,
    line_baselines_and_suppressed: &[(Twip, bool)],
) -> (Vec<MarginLineNumberLabel>, usize) {
    let step = spec.count_by.max(1);
    let dist = if spec.distance_twip.0 > 0 {
        spec.distance_twip.0
    } else {
        360
    };
    let x_right = Twip((column_left_twip.0 - dist).max(60));
    let mut counter = initial_counter.max(spec.start.max(1));
    let mut out = Vec::new();

    for &(base_y, suppressed) in line_baselines_and_suppressed {
        if suppressed {
            continue;
        }
        if counter.is_multiple_of(step) {
            out.push(MarginLineNumberLabel {
                line_number: counter,
                x_right_twip: x_right,
                baseline_y_twip: base_y,
            });
        }
        counter += 1;
    }
    (out, counter)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WatermarkOverlaySpec {
    pub text: String,
    pub diagonal_45_deg: bool,
    pub color_hex: String,
    pub semitransparent: bool,
    pub font_size_hps: HalfPt,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlacedWatermarkVisual {
    pub center_x_twip: Twip,
    pub center_y_twip: Twip,
    pub rotation_60k: i32,
    pub alpha_pct: u8,
    pub font_size_hps: HalfPt,
    pub color_hex: String,
    pub text: String,
}

pub fn layout_page_watermark(
    spec: &WatermarkOverlaySpec,
    page_w: Twip,
    page_h: Twip,
) -> PlacedWatermarkVisual {
    let rot = if spec.diagonal_45_deg {
        -45 * 60_000
    } else {
        0
    };
    let alpha = if spec.semitransparent { 35 } else { 100 };
    let auto_hps = if spec.font_size_hps.0 == 0 {
        let diag = ((page_w.0 as f64).hypot(page_h.0 as f64)) * 0.55;
        let per_char = diag / (spec.text.chars().count().max(3) as f64);
        HalfPt((per_char / 10.0).round().clamp(48.0, 288.0) as i32)
    } else {
        spec.font_size_hps
    };
    PlacedWatermarkVisual {
        center_x_twip: Twip(page_w.0 / 2),
        center_y_twip: Twip(page_h.0 / 2),
        rotation_60k: rot,
        alpha_pct: alpha,
        font_size_hps: auto_hps,
        color_hex: spec.color_hex.clone(),
        text: spec.text.clone(),
    }
}
