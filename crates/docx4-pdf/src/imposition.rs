// SPDX-License-Identifier: MIT OR Apache-2.0
//! Sheet imposition (`2-up`, `4-up`, `8-up`, `SaddleStitchBooklet`), creep compensation, and prepress crop/registration marks.

use std::fmt::Write as _;

use docx4_layout::{DrawCmd, PageDisplayList};
use docx4_units::{PointTwip, Twip};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImpositionLayout {
    SinglePage,
    TwoUpSideBySide,
    TwoUpTopBottom,
    FourUpGrid,
    EightUpGrid,
    SaddleStitchBooklet,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PrepressBoxesPt {
    pub bleed_pt: f64,
    pub slug_pt: f64,
    pub draw_crop_marks: bool,
    pub draw_registration_marks: bool,
    pub draw_color_bars: bool,
}

impl Default for PrepressBoxesPt {
    fn default() -> Self {
        Self {
            bleed_pt: 0.0,
            slug_pt: 0.0,
            draw_crop_marks: false,
            draw_registration_marks: false,
            draw_color_bars: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ImpositionSpec {
    pub layout: ImpositionLayout,
    pub gutter_pt: f64,
    pub booklet_creep_per_sheet_pt: f64,
    pub prepress: PrepressBoxesPt,
}

impl Default for ImpositionSpec {
    fn default() -> Self {
        Self {
            layout: ImpositionLayout::SinglePage,
            gutter_pt: 0.0,
            booklet_creep_per_sheet_pt: 0.0,
            prepress: PrepressBoxesPt::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct BookletSpreadPair {
    pub sheet_index: usize,
    pub is_front_side: bool,
    pub left_page: Option<usize>,
    pub right_page: Option<usize>,
    pub inward_creep_pt: f64,
}

pub fn compute_saddle_stitch_signature(
    page_count: usize,
    creep_per_sheet_pt: f64,
) -> Vec<BookletSpreadPair> {
    if page_count == 0 {
        return Vec::new();
    }
    let padded = (page_count + 3) & !3;
    let num_sheets = padded / 4;
    let mut spreads = Vec::with_capacity(num_sheets * 2);

    for s in 0..num_sheets {
        let creep = (s as f64) * creep_per_sheet_pt.max(0.0);
        let front_left = padded - 1 - 2 * s;
        let front_right = 2 * s;
        spreads.push(BookletSpreadPair {
            sheet_index: s,
            is_front_side: true,
            left_page: if front_left < page_count {
                Some(front_left)
            } else {
                None
            },
            right_page: if front_right < page_count {
                Some(front_right)
            } else {
                None
            },
            inward_creep_pt: creep,
        });

        let back_left = 2 * s + 1;
        let back_right = padded - 2 - 2 * s;
        spreads.push(BookletSpreadPair {
            sheet_index: s,
            is_front_side: false,
            left_page: if back_left < page_count {
                Some(back_left)
            } else {
                None
            },
            right_page: if back_right < page_count {
                Some(back_right)
            } else {
                None
            },
            inward_creep_pt: creep,
        });
    }
    spreads
}

pub fn impose_display_lists(
    pages: &[&PageDisplayList],
    spec: &ImpositionSpec,
) -> Vec<PageDisplayList> {
    if pages.is_empty() {
        return Vec::new();
    }
    let margin_tw = pt_to_twip(spec.prepress.bleed_pt + spec.prepress.slug_pt);
    let gutter_tw = pt_to_twip(spec.gutter_pt);

    match spec.layout {
        ImpositionLayout::SinglePage => {
            if margin_tw == 0
                && !spec.prepress.draw_crop_marks
                && !spec.prepress.draw_registration_marks
                && !spec.prepress.draw_color_bars
            {
                return pages.iter().map(|p| (*p).clone()).collect();
            }
            let mut out = Vec::with_capacity(pages.len());
            for (idx, p) in pages.iter().enumerate() {
                let mut sheet = PageDisplayList {
                    page_index: idx,
                    width_twip: Twip(p.width_twip.0 + 2 * margin_tw),
                    height_twip: Twip(p.height_twip.0 + 2 * margin_tw),
                    commands: Vec::with_capacity(p.commands.len() + 32),
                    placed_lines: Vec::new(),
                    placed_shapes: Vec::new(),
                    placed_charts: Vec::new(),
                    placed_math_boxes: Vec::new(),
                };
                translate_and_append_cmds(&p.commands, margin_tw, margin_tw, &mut sheet.commands);
                append_prepress_marks_twip(
                    &mut sheet.commands,
                    margin_tw,
                    margin_tw,
                    p.width_twip.0,
                    p.height_twip.0,
                    &spec.prepress,
                );
                out.push(sheet);
            }
            out
        }
        ImpositionLayout::TwoUpSideBySide => {
            compose_grid_sheets(pages, 2, 1, gutter_tw, margin_tw, &spec.prepress)
        }
        ImpositionLayout::TwoUpTopBottom => {
            compose_grid_sheets(pages, 1, 2, gutter_tw, margin_tw, &spec.prepress)
        }
        ImpositionLayout::FourUpGrid => {
            compose_grid_sheets(pages, 2, 2, gutter_tw, margin_tw, &spec.prepress)
        }
        ImpositionLayout::EightUpGrid => {
            compose_grid_sheets(pages, 4, 2, gutter_tw, margin_tw, &spec.prepress)
        }
        ImpositionLayout::SaddleStitchBooklet => {
            let pw = pages[0].width_twip.0;
            let ph = pages[0].height_twip.0;
            let spreads =
                compute_saddle_stitch_signature(pages.len(), spec.booklet_creep_per_sheet_pt);
            let mut out = Vec::with_capacity(spreads.len());

            for (s_idx, sp) in spreads.iter().enumerate() {
                let creep_tw = pt_to_twip(sp.inward_creep_pt);
                let trim_w = pw * 2 + gutter_tw;
                let trim_h = ph;
                let mut sheet = PageDisplayList {
                    page_index: s_idx,
                    width_twip: Twip(trim_w + 2 * margin_tw),
                    height_twip: Twip(trim_h + 2 * margin_tw),
                    commands: Vec::new(),
                    placed_lines: Vec::new(),
                    placed_shapes: Vec::new(),
                    placed_charts: Vec::new(),
                    placed_math_boxes: Vec::new(),
                };
                if let Some(lp) = sp.left_page {
                    translate_and_append_cmds(
                        &pages[lp].commands,
                        margin_tw + creep_tw,
                        margin_tw,
                        &mut sheet.commands,
                    );
                }
                if let Some(rp) = sp.right_page {
                    translate_and_append_cmds(
                        &pages[rp].commands,
                        margin_tw + pw + gutter_tw - creep_tw,
                        margin_tw,
                        &mut sheet.commands,
                    );
                }
                append_prepress_marks_twip(
                    &mut sheet.commands,
                    margin_tw,
                    margin_tw,
                    trim_w,
                    trim_h,
                    &spec.prepress,
                );
                out.push(sheet);
            }
            out
        }
    }
}

fn compose_grid_sheets(
    pages: &[&PageDisplayList],
    cols: usize,
    rows: usize,
    gutter_tw: i32,
    margin_tw: i32,
    prepress: &PrepressBoxesPt,
) -> Vec<PageDisplayList> {
    let pw = pages[0].width_twip.0;
    let ph = pages[0].height_twip.0;
    let per_sheet = (cols * rows).max(1);
    let trim_w = (cols as i32) * pw + ((cols.saturating_sub(1)) as i32) * gutter_tw;
    let trim_h = (rows as i32) * ph + ((rows.saturating_sub(1)) as i32) * gutter_tw;

    let mut out = Vec::new();
    for (sheet_idx, chunk) in pages.chunks(per_sheet).enumerate() {
        let mut sheet = PageDisplayList {
            page_index: sheet_idx,
            width_twip: Twip(trim_w + 2 * margin_tw),
            height_twip: Twip(trim_h + 2 * margin_tw),
            commands: Vec::new(),
            placed_lines: Vec::new(),
            placed_shapes: Vec::new(),
            placed_charts: Vec::new(),
            placed_math_boxes: Vec::new(),
        };
        for (slot, p) in chunk.iter().enumerate() {
            let c = (slot % cols) as i32;
            let r = (slot / cols) as i32;
            let dx = margin_tw + c * (pw + gutter_tw);
            let dy = margin_tw + r * (ph + gutter_tw);
            translate_and_append_cmds(&p.commands, dx, dy, &mut sheet.commands);
        }
        append_prepress_marks_twip(
            &mut sheet.commands,
            margin_tw,
            margin_tw,
            trim_w,
            trim_h,
            prepress,
        );
        out.push(sheet);
    }
    out
}

fn translate_and_append_cmds(cmds: &[DrawCmd], dx: i32, dy: i32, out: &mut Vec<DrawCmd>) {
    for cmd in cmds {
        let shifted = match cmd {
            DrawCmd::FillRect {
                x,
                y,
                w,
                h,
                rgba_hex,
            } => DrawCmd::FillRect {
                x: Twip(x.0 + dx),
                y: Twip(y.0 + dy),
                w: *w,
                h: *h,
                rgba_hex: rgba_hex.clone(),
            },
            DrawCmd::StrokeRect {
                x,
                y,
                w,
                h,
                stroke_twip,
                rgba_hex,
            } => DrawCmd::StrokeRect {
                x: Twip(x.0 + dx),
                y: Twip(y.0 + dy),
                w: *w,
                h: *h,
                stroke_twip: *stroke_twip,
                rgba_hex: rgba_hex.clone(),
            },
            DrawCmd::FillRoundedRect {
                x,
                y,
                w,
                h,
                radius_twip,
                fill_hex,
                stroke_hex,
                stroke_twip,
            } => DrawCmd::FillRoundedRect {
                x: Twip(x.0 + dx),
                y: Twip(y.0 + dy),
                w: *w,
                h: *h,
                radius_twip: *radius_twip,
                fill_hex: fill_hex.clone(),
                stroke_hex: stroke_hex.clone(),
                stroke_twip: *stroke_twip,
            },
            DrawCmd::DrawLine {
                x0,
                y0,
                x1,
                y1,
                stroke_twip,
                rgba_hex,
            } => DrawCmd::DrawLine {
                x0: Twip(x0.0 + dx),
                y0: Twip(y0.0 + dy),
                x1: Twip(x1.0 + dx),
                y1: Twip(y1.0 + dy),
                stroke_twip: *stroke_twip,
                rgba_hex: rgba_hex.clone(),
            },
            DrawCmd::FillPolygon { points, fill_hex } => DrawCmd::FillPolygon {
                points: points
                    .iter()
                    .map(|pt| PointTwip {
                        x: Twip(pt.x.0 + dx),
                        y: Twip(pt.y.0 + dy),
                    })
                    .collect(),
                fill_hex: fill_hex.clone(),
            },
            DrawCmd::StrokePolyline {
                points,
                closed,
                stroke_twip,
                dash,
                rgba_hex,
            } => DrawCmd::StrokePolyline {
                points: points
                    .iter()
                    .map(|pt| PointTwip {
                        x: Twip(pt.x.0 + dx),
                        y: Twip(pt.y.0 + dy),
                    })
                    .collect(),
                closed: *closed,
                stroke_twip: *stroke_twip,
                dash: *dash,
                rgba_hex: rgba_hex.clone(),
            },
            DrawCmd::DrawImage { x, y, w, h, image } => DrawCmd::DrawImage {
                x: Twip(x.0 + dx),
                y: Twip(y.0 + dy),
                w: *w,
                h: *h,
                image: image.clone(),
            },
            DrawCmd::DrawGlyphCluster {
                font_family,
                size_hps,
                bold,
                italic,
                color_hex,
                x,
                baseline_y,
                text,
            } => DrawCmd::DrawGlyphCluster {
                font_family: font_family.clone(),
                size_hps: *size_hps,
                bold: *bold,
                italic: *italic,
                color_hex: color_hex.clone(),
                x: Twip(x.0 + dx),
                baseline_y: Twip(baseline_y.0 + dy),
                text: text.clone(),
            },
        };
        out.push(shifted);
    }
}

fn append_prepress_marks_twip(
    out: &mut Vec<DrawCmd>,
    trim_x: i32,
    trim_y: i32,
    trim_w: i32,
    trim_h: i32,
    prepress: &PrepressBoxesPt,
) {
    let x0 = trim_x;
    let y0 = trim_y;
    let x1 = trim_x + trim_w;
    let y1 = trim_y + trim_h;
    let hair = Twip(6);
    let gap = Twip(120);
    let len = Twip(360);

    if prepress.draw_crop_marks && trim_x >= len.0 {
        for &(cx, dir_x) in &[(x0, -1), (x1, 1)] {
            for &(cy, dir_y) in &[(y0, -1), (y1, 1)] {
                out.push(DrawCmd::DrawLine {
                    x0: Twip(cx + dir_x * gap.0),
                    y0: Twip(cy),
                    x1: Twip(cx + dir_x * (gap.0 + len.0)),
                    y1: Twip(cy),
                    stroke_twip: hair,
                    rgba_hex: String::from("000000"),
                });
                out.push(DrawCmd::DrawLine {
                    x0: Twip(cx),
                    y0: Twip(cy + dir_y * gap.0),
                    x1: Twip(cx),
                    y1: Twip(cy + dir_y * (gap.0 + len.0)),
                    stroke_twip: hair,
                    rgba_hex: String::from("000000"),
                });
            }
        }
    }

    if prepress.draw_registration_marks && trim_y >= 260 {
        let mid_x = trim_x + trim_w / 2;
        let top_ry = (trim_y - 200).max(80);
        for ry in [top_ry, y1 + 200] {
            out.push(DrawCmd::DrawLine {
                x0: Twip(mid_x - 140),
                y0: Twip(ry),
                x1: Twip(mid_x + 140),
                y1: Twip(ry),
                stroke_twip: hair,
                rgba_hex: String::from("000000"),
            });
            out.push(DrawCmd::DrawLine {
                x0: Twip(mid_x),
                y0: Twip(ry - 140),
                x1: Twip(mid_x),
                y1: Twip(ry + 140),
                stroke_twip: hair,
                rgba_hex: String::from("000000"),
            });
        }
    }

    if prepress.draw_color_bars && trim_y >= 320 {
        let bar_w = 240i32;
        let bar_h = 160i32;
        let start_x = trim_x + 360;
        let bar_y = (trim_y - 280).max(40);
        for step in 0..=10 {
            let luma = ((10 - step) * 255 / 10) as u8;
            let hex = format!("{:02X}{:02X}{:02X}", luma, luma, luma);
            out.push(DrawCmd::FillRect {
                x: Twip(start_x + step * bar_w),
                y: Twip(bar_y),
                w: Twip(bar_w),
                h: Twip(bar_h),
                rgba_hex: hex,
            });
        }
    }
}

pub fn format_prepress_page_boxes(
    sheet_w_pt: f64,
    sheet_h_pt: f64,
    prepress: &PrepressBoxesPt,
) -> String {
    let margin = prepress.bleed_pt + prepress.slug_pt;
    if margin <= 0.001 {
        return format!("/MediaBox [0 0 {:.2} {:.2}]", sheet_w_pt, sheet_h_pt);
    }
    let trim_x0 = margin;
    let trim_y0 = margin;
    let trim_x1 = (sheet_w_pt - margin).max(trim_x0);
    let trim_y1 = (sheet_h_pt - margin).max(trim_y0);
    let bleed_x0 = prepress.slug_pt;
    let bleed_y0 = prepress.slug_pt;
    let bleed_x1 = (sheet_w_pt - prepress.slug_pt).max(bleed_x0);
    let bleed_y1 = (sheet_h_pt - prepress.slug_pt).max(bleed_y0);

    let mut out = String::with_capacity(192);
    let _ = write!(
        out,
        "/MediaBox [0 0 {:.2} {:.2}] /CropBox [0 0 {:.2} {:.2}] /BleedBox [{:.2} {:.2} {:.2} {:.2}] /TrimBox [{:.2} {:.2} {:.2} {:.2}]",
        sheet_w_pt,
        sheet_h_pt,
        sheet_w_pt,
        sheet_h_pt,
        bleed_x0,
        bleed_y0,
        bleed_x1,
        bleed_y1,
        trim_x0,
        trim_y0,
        trim_x1,
        trim_y1
    );
    out
}

#[inline]
fn pt_to_twip(pt: f64) -> i32 {
    (pt.max(0.0) * 20.0).round() as i32
}
