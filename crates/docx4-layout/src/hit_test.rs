#![allow(unused_imports)]
// SPDX-License-Identifier: MIT OR Apache-2.0
//! 64-band CSR `PageHitIndex`, `ViewportHitIndex`, binary-search caret hit-testing, and selection geometry.

#[allow(unused_imports)]
use std::collections::{BTreeMap, HashMap};
use std::hash::{Hash, Hasher};
use std::ops::ControlFlow;
use std::sync::Arc;

use crate::*;
use docx4_chart::{
    compile_chart_layout_with_theme, ChartPrimitive, ChartSpaceModel, ChartTextAlign, CompiledChart,
};
use docx4_drawing::{DrawingScene, TextboxVAnchor};
use docx4_fields::{FieldEvalContext, ParsedField, TocHeadingEntry};
use docx4_image::DecodedImage;
use docx4_model::{
    extract_child_runs_from_element, extract_drawing_spec, parse_block, Block, CellVAlign,
    CommentsStory, DrawingSpec, HeaderFooterSlot, HeaderFooterStory, InlineNode, Justification,
    LineRule, ModelBorderEdge, NotesStory, Paragraph, Run, RunItem, SectPr, SectionBreakKind,
    TabLeaderKind, TabStopKind, Table, VMergeState, VertAlignRun, WordDocument,
};
use docx4_numbering::{NumberingEvaluator, NumberingSheet, ResolvedListMarker};
use docx4_omml::{
    layout_math_expr, parse_omath_expr, parse_omath_para, LaidOutMath, MathAtomRole,
    MathJustification, MathMetricsOracle, MathPrimitive,
};
use docx4_style::{
    resolve_tc_border_conflict, BorderSpec, ResolvedParagraphStyle, ResolvedRunStyle, StyleSheet,
};
use docx4_ttf::TrueTypeFont;
use docx4_units::{
    AabbTwip, BlockSummaryMask, DashPatternBits, FenwickIndex, FieldDirtyMask, HalfPt, PointTwip,
    Twip,
};
use docx4_xml::{XmlElement, XmlNode};

/// 64-band `u64` occupancy bitboard + CSR directory accelerating 2D pixel/Twip hit-testing.
/// Uses single-cycle `leading_zeros` (`LZCNT`) and `trailing_zeros` (`TZCNT`) to jump across empty
/// vertical bands in `O(1)` and binary search (`partition_point`) over monotonic cluster midpoints.
#[derive(Debug, Clone)]
pub struct PageHitIndex {
    pub page_height_twip: i32,
    pub occupied_bands_mask: u64,
    band_offsets: [u32; 65],
    band_entries: Vec<u32>,
    pub math_bands_mask: u64,
    math_band_offsets: [u32; 65],
    math_band_entries: Vec<u32>,
    pub shape_bands_mask: u64,
    shape_band_offsets: [u32; 65],
    shape_band_entries: Vec<u32>,
    pub chart_bands_mask: u64,
    chart_band_offsets: [u32; 65],
    chart_band_entries: Vec<u32>,
}

pub(crate) fn build_64band_csr<F>(
    count: usize,
    page_h: i32,
    mut y_range_of: F,
) -> (u64, [u32; 65], Vec<u32>)
where
    F: FnMut(usize) -> (i32, i32),
{
    let mut counts = [0u32; 64];
    let mut mask = 0u64;
    for i in 0..count {
        let (raw_y0, raw_y1) = y_range_of(i);
        let y0 = raw_y0.clamp(0, page_h - 1);
        let y1 = raw_y1.clamp(y0, page_h - 1);
        let b0 = (((y0 as i64) * 64) / (page_h as i64)).clamp(0, 63) as usize;
        let b1 = (((y1 as i64) * 64) / (page_h as i64)).clamp(b0 as i64, 63) as usize;
        for (offset, slot) in counts[b0..=b1].iter_mut().enumerate() {
            *slot += 1;
            mask |= 1u64 << (b0 + offset);
        }
    }
    let mut offsets = [0u32; 65];
    for b in 0..64 {
        offsets[b + 1] = offsets[b] + counts[b];
    }
    let mut entries = vec![0u32; offsets[64] as usize];
    let mut cursors = [0u32; 64];
    cursors.copy_from_slice(&offsets[..64]);
    for i in 0..count {
        let (raw_y0, raw_y1) = y_range_of(i);
        let y0 = raw_y0.clamp(0, page_h - 1);
        let y1 = raw_y1.clamp(y0, page_h - 1);
        let b0 = (((y0 as i64) * 64) / (page_h as i64)).clamp(0, 63) as usize;
        let b1 = (((y1 as i64) * 64) / (page_h as i64)).clamp(b0 as i64, 63) as usize;
        for cursor in &mut cursors[b0..=b1] {
            let pos = *cursor as usize;
            entries[pos] = i as u32;
            *cursor += 1;
        }
    }
    (mask, offsets, entries)
}

impl PageHitIndex {
    pub fn build(page: &PageDisplayList) -> Self {
        let page_h = page.height_twip.0.max(1);
        let (occupied_bands_mask, band_offsets, band_entries) =
            build_64band_csr(page.placed_lines.len(), page_h, |i| {
                let pl = &page.placed_lines[i];
                (pl.y_top.0, pl.y_top.0 + pl.line.height_twip.0.max(1) - 1)
            });
        let (math_bands_mask, math_band_offsets, math_band_entries) =
            build_64band_csr(page.placed_math_boxes.len(), page_h, |i| {
                let mb = &page.placed_math_boxes[i];
                (mb.page_bounds.min_y.0 - 30, mb.page_bounds.max_y.0 + 30)
            });
        let (shape_bands_mask, shape_band_offsets, shape_band_entries) =
            build_64band_csr(page.placed_shapes.len(), page_h, |i| {
                let sh = &page.placed_shapes[i];
                (sh.page_bounds.min_y.0 - 60, sh.page_bounds.max_y.0 + 60)
            });
        let (chart_bands_mask, chart_band_offsets, chart_band_entries) =
            build_64band_csr(page.placed_charts.len(), page_h, |i| {
                let ch = &page.placed_charts[i];
                (ch.page_bounds.min_y.0 - 30, ch.page_bounds.max_y.0 + 30)
            });

        Self {
            page_height_twip: page_h,
            occupied_bands_mask,
            band_offsets,
            band_entries,
            math_bands_mask,
            math_band_offsets,
            math_band_entries,
            shape_bands_mask,
            shape_band_offsets,
            shape_band_entries,
            chart_bands_mask,
            chart_band_offsets,
            chart_band_entries,
        }
    }

    #[inline]
    pub fn hit_test_pixel(
        &self,
        page: &PageDisplayList,
        px_x: f64,
        px_y: f64,
        dpi: u32,
    ) -> Option<LayoutCaretHit> {
        let scale = 1440.0 / (dpi.max(1) as f64);
        let x_twip = Twip((px_x * scale).round() as i32);
        let y_twip = Twip((px_y * scale).round() as i32);
        self.hit_test_twip(page, x_twip, y_twip)
    }

    #[inline]
    pub fn hit_test_shape_pixel(
        &self,
        page: &PageDisplayList,
        px_x: f64,
        px_y: f64,
        dpi: u32,
    ) -> Option<PlacedShapeHit> {
        let scale = 1440.0 / (dpi.max(1) as f64);
        let x_twip = Twip((px_x * scale).round() as i32);
        let y_twip = Twip((px_y * scale).round() as i32);
        self.hit_test_shape_twip(page, x_twip, y_twip)
    }

    pub fn hit_test_shape_twip(
        &self,
        page: &PageDisplayList,
        x_twip: Twip,
        y_twip: Twip,
    ) -> Option<PlacedShapeHit> {
        if self.shape_bands_mask == 0 || page.placed_shapes.is_empty() {
            return None;
        }
        let page_h = self.page_height_twip.max(1);
        let target_b =
            (((y_twip.0.clamp(0, page_h - 1) as i64) * 64) / (page_h as i64)).clamp(0, 63) as usize;
        if (self.shape_bands_mask & (1u64 << target_b)) == 0 {
            return None;
        }
        let start = self.shape_band_offsets[target_b] as usize;
        let end = self.shape_band_offsets[target_b + 1] as usize;
        for &sh_idx in self.shape_band_entries[start..end].iter().rev() {
            let ps = &page.placed_shapes[sh_idx as usize];
            if !ps.page_bounds.inflate(Twip(60)).contains(PointTwip {
                x: x_twip,
                y: y_twip,
            }) {
                continue;
            }
            let local_pt = PointTwip {
                x: x_twip - ps.origin_x,
                y: y_twip - ps.origin_y,
            };
            if let Some(hit) = ps.scene.hit_test_local(local_pt) {
                return Some(PlacedShapeHit {
                    block_index: ps.block_index,
                    shape_id: hit.shape_id,
                    shape_name: hit.shape_name,
                    group_depth: hit.group_depth,
                    in_textbox_area: hit.in_textbox_area,
                    distance_twip: hit.distance_twip,
                });
            }
        }
        None
    }

    #[inline]
    pub fn hit_test_chart_pixel(
        &self,
        page: &PageDisplayList,
        px_x: f64,
        px_y: f64,
        dpi: u32,
    ) -> Option<PlacedChartHit> {
        let scale = 1440.0 / (dpi.max(1) as f64);
        let x_twip = Twip((px_x * scale).round() as i32);
        let y_twip = Twip((px_y * scale).round() as i32);
        self.hit_test_chart_twip(page, x_twip, y_twip)
    }

    pub fn hit_test_chart_twip(
        &self,
        page: &PageDisplayList,
        x_twip: Twip,
        y_twip: Twip,
    ) -> Option<PlacedChartHit> {
        if self.chart_bands_mask == 0 || page.placed_charts.is_empty() {
            return None;
        }
        let page_h = self.page_height_twip.max(1);
        let target_b =
            (((y_twip.0.clamp(0, page_h - 1) as i64) * 64) / (page_h as i64)).clamp(0, 63) as usize;
        if (self.chart_bands_mask & (1u64 << target_b)) == 0 {
            return None;
        }
        let start = self.chart_band_offsets[target_b] as usize;
        let end = self.chart_band_offsets[target_b + 1] as usize;
        for &ch_idx in self.chart_band_entries[start..end].iter().rev() {
            let pc = &page.placed_charts[ch_idx as usize];
            if !pc.page_bounds.inflate(Twip(36)).contains(PointTwip {
                x: x_twip,
                y: y_twip,
            }) {
                continue;
            }
            let local_pt = PointTwip {
                x: x_twip - pc.origin_x,
                y: y_twip - pc.origin_y,
            };
            if let Some(hit) = pc.chart.hit_test_local(local_pt) {
                return Some(PlacedChartHit {
                    block_index: pc.block_index,
                    series_index: hit.series_index,
                    point_index: hit.point_index,
                    series_name: hit.series_name,
                    label: hit.label,
                    x_value: hit.x_value,
                    y_value: hit.y_value,
                    page_bounds: AabbTwip {
                        min_x: pc.origin_x + hit.bounds.min_x,
                        min_y: pc.origin_y + hit.bounds.min_y,
                        max_x: pc.origin_x + hit.bounds.max_x,
                        max_y: pc.origin_y + hit.bounds.max_y,
                    },
                });
            }
        }
        None
    }

    pub fn hit_test_twip(
        &self,
        page: &PageDisplayList,
        x_twip: Twip,
        y_twip: Twip,
    ) -> Option<LayoutCaretHit> {
        let page_h = self.page_height_twip.max(1);
        let target_b =
            (((y_twip.0.clamp(0, page_h - 1) as i64) * 64) / (page_h as i64)).clamp(0, 63) as u32;

        if (self.math_bands_mask & (1u64 << target_b)) != 0 {
            let start = self.math_band_offsets[target_b as usize] as usize;
            let end = self.math_band_offsets[(target_b as usize) + 1] as usize;
            let probe_pt = PointTwip {
                x: x_twip,
                y: y_twip,
            };
            for &mb_idx in self.math_band_entries[start..end].iter().rev() {
                let mb = &page.placed_math_boxes[mb_idx as usize];
                if !mb.page_bounds.inflate(Twip(24)).contains(probe_pt) {
                    continue;
                }
                let mtop = mb.top_y();
                let local_pt = PointTwip {
                    x: x_twip - mb.origin_x,
                    y: y_twip - mtop,
                };
                if let Some(sub) = mb.math.hit_test_local_fast(local_pt) {
                    return Some(LayoutCaretHit {
                        block_index: mb.block_index,
                        line_index: mb.math_expr_index as usize,
                        container: HitContainerTag::omath_atom(
                            mb.math_expr_index,
                            sub.atom_id,
                            sub.role,
                        ),
                        utf8_offset: sub.utf8_offset,
                        affinity: CaretAffinity::Downstream,
                        caret_x_twip: mb.origin_x + sub.caret_local_x,
                        line_y_top_twip: mtop + sub.atom_bounds.min_y,
                        line_height_twip: sub.atom_bounds.height().max(Twip(120)),
                    });
                }
            }
        }

        if self.occupied_bands_mask == 0 || page.placed_lines.is_empty() {
            return None;
        }
        let mask = self.occupied_bands_mask;

        let mut cand_bands = [0u8; 3];
        let mut n_cands = 0usize;

        if (mask & (1u64 << target_b)) != 0 {
            cand_bands[n_cands] = target_b as u8;
            n_cands += 1;
        }
        let below_mask = if target_b > 0 {
            mask & ((1u64 << target_b) - 1)
        } else {
            0
        };
        if below_mask != 0 {
            let prev_b = (63 - below_mask.leading_zeros()) as u8;
            cand_bands[n_cands] = prev_b;
            n_cands += 1;
        }
        let above_mask = if target_b < 63 {
            mask & (!0u64 << (target_b + 1))
        } else {
            0
        };
        if above_mask != 0 {
            let next_b = above_mask.trailing_zeros() as u8;
            cand_bands[n_cands] = next_b;
            n_cands += 1;
        }

        let mut best_line: Option<&PlacedLineRef> = None;
        let mut best_score = (i32::MAX, i32::MAX, i32::MAX, usize::MAX);

        for &b in &cand_bands[..n_cands] {
            let start = self.band_offsets[b as usize] as usize;
            let end = self.band_offsets[(b as usize) + 1] as usize;
            for &pl_idx in &self.band_entries[start..end] {
                let idx = pl_idx as usize;
                let pl = &page.placed_lines[idx];
                let (yd, xd) = line_2d_distance(pl, x_twip, y_twip);
                let score = (yd, xd, pl.container.layer_priority(), idx);
                if score < best_score {
                    best_score = score;
                    best_line = Some(pl);
                }
            }
        }

        best_line.map(|pl| binary_search_cluster_on_line(pl, x_twip))
    }
}

/// Multi-page viewport hit-test accelerator pairing `FenwickIndex` `O(log P)` vertical page
/// lookup with per-page 64-band `u64` bitboard `PageHitIndex` tables.
#[derive(Debug, Clone)]
pub struct ViewportHitIndex {
    pub page_y_fenwick: FenwickIndex,
    pub page_indices: Vec<PageHitIndex>,
}

impl ViewportHitIndex {
    pub fn build(pages: &[PageDisplayList], page_y_fenwick: FenwickIndex) -> Self {
        let page_indices = pages.iter().map(PageHitIndex::build).collect();
        Self {
            page_y_fenwick,
            page_indices,
        }
    }

    pub fn hit_test_viewport_pixel(
        &self,
        pages: &[PageDisplayList],
        px_x: f64,
        viewport_scroll_px_y: f64,
        dpi: u32,
    ) -> Option<(usize, LayoutCaretHit)> {
        if pages.is_empty() {
            return None;
        }
        let scale = 1440.0 / (dpi.max(1) as f64);
        let global_y_twip = (viewport_scroll_px_y * scale).round() as i64;
        let (p_idx, page_top_twip) = self.page_y_fenwick.find_bucket(global_y_twip.max(0));
        let clamped_p = p_idx.min(pages.len() - 1);
        let local_y = Twip((global_y_twip - page_top_twip) as i32);
        let local_x = Twip((px_x * scale).round() as i32);
        let hit =
            self.page_indices[clamped_p].hit_test_twip(&pages[clamped_p], local_x, local_y)?;
        Some((clamped_p, hit))
    }
}

#[inline]
pub(crate) fn line_2d_distance(pl: &PlacedLineRef, x_twip: Twip, y_twip: Twip) -> (i32, i32) {
    let top = pl.y_top.0;
    let bot = top + pl.line.height_twip.0;
    let y_dist = if y_twip.0 < top {
        top - y_twip.0
    } else if y_twip.0 > bot {
        y_twip.0 - bot
    } else {
        0
    };
    let left = pl.origin_x.0 + pl.line.x_twip.0;
    let right = left + pl.line.width_twip.0;
    let x_dist = if x_twip.0 < left {
        left - x_twip.0
    } else if x_twip.0 > right {
        x_twip.0 - right
    } else {
        0
    };
    (y_dist, x_dist)
}

#[inline]
pub(crate) fn binary_search_cluster_on_line(best: &PlacedLineRef, x_twip: Twip) -> LayoutCaretHit {
    let line_left = best.origin_x.0 + best.line.x_twip.0;
    let rel_x = x_twip.0 - line_left;
    let clusters = &best.line.clusters;
    if clusters.is_empty() || rel_x <= 0 {
        return LayoutCaretHit {
            block_index: best.block_index,
            line_index: best.line_index,
            container: best.container,
            utf8_offset: best.line.utf8_start,
            affinity: CaretAffinity::Downstream,
            caret_x_twip: Twip(line_left),
            line_y_top_twip: best.y_top,
            line_height_twip: best.line.height_twip,
        };
    }

    let idx = clusters.partition_point(|cl| (cl.x_twip.0 + cl.advance_twip.0 / 2) <= rel_x);
    if idx < clusters.len() {
        let cl = &clusters[idx];
        LayoutCaretHit {
            block_index: best.block_index,
            line_index: best.line_index,
            container: best.container,
            utf8_offset: cl.utf8_start,
            affinity: CaretAffinity::Downstream,
            caret_x_twip: Twip(line_left + cl.x_twip.0),
            line_y_top_twip: best.y_top,
            line_height_twip: best.line.height_twip,
        }
    } else {
        let end_x = clusters
            .iter()
            .rev()
            .find(|c| !c.is_trailing_space)
            .map(|c| line_left + c.x_twip.0 + c.advance_twip.0)
            .unwrap_or(line_left);
        LayoutCaretHit {
            block_index: best.block_index,
            line_index: best.line_index,
            container: best.container,
            utf8_offset: best.line.utf8_end,
            affinity: CaretAffinity::Upstream,
            caret_x_twip: Twip(end_x),
            line_y_top_twip: best.y_top,
            line_height_twip: best.line.height_twip,
        }
    }
}

/// Unindexed `O(L + C)` linear baseline kept for differential correctness & benchmark comparison.
pub fn hit_test_page_linear_baseline(
    page: &PageDisplayList,
    x_twip: Twip,
    y_twip: Twip,
) -> Option<LayoutCaretHit> {
    let probe_pt = PointTwip {
        x: x_twip,
        y: y_twip,
    };
    for mb in page.placed_math_boxes.iter().rev() {
        if mb.page_bounds.inflate(Twip(24)).contains(probe_pt) {
            let mtop = mb.top_y();
            let local_pt = PointTwip {
                x: x_twip - mb.origin_x,
                y: y_twip - mtop,
            };
            if let Some(sub) = mb.math.hit_test_local_fast(local_pt) {
                return Some(LayoutCaretHit {
                    block_index: mb.block_index,
                    line_index: mb.math_expr_index as usize,
                    container: HitContainerTag::omath_atom(
                        mb.math_expr_index,
                        sub.atom_id,
                        sub.role,
                    ),
                    utf8_offset: sub.utf8_offset,
                    affinity: CaretAffinity::Downstream,
                    caret_x_twip: mb.origin_x + sub.caret_local_x,
                    line_y_top_twip: mtop + sub.atom_bounds.min_y,
                    line_height_twip: sub.atom_bounds.height().max(Twip(120)),
                });
            }
        }
    }
    if page.placed_lines.is_empty() {
        return None;
    }
    let mut best = &page.placed_lines[0];
    let mut best_score = (i32::MAX, i32::MAX, i32::MAX, usize::MAX);
    for (idx, pl) in page.placed_lines.iter().enumerate() {
        let (yd, xd) = line_2d_distance(pl, x_twip, y_twip);
        let score = (yd, xd, pl.container.layer_priority(), idx);
        if score < best_score {
            best_score = score;
            best = pl;
        }
    }
    let line_left = best.origin_x.0 + best.line.x_twip.0;
    let rel_x = x_twip.0 - line_left;
    if best.line.clusters.is_empty() || rel_x <= 0 {
        return Some(LayoutCaretHit {
            block_index: best.block_index,
            line_index: best.line_index,
            container: best.container,
            utf8_offset: best.line.utf8_start,
            affinity: CaretAffinity::Downstream,
            caret_x_twip: Twip(line_left),
            line_y_top_twip: best.y_top,
            line_height_twip: best.line.height_twip,
        });
    }
    for cl in &best.line.clusters {
        let mid = cl.x_twip.0 + cl.advance_twip.0 / 2;
        if rel_x < mid {
            return Some(LayoutCaretHit {
                block_index: best.block_index,
                line_index: best.line_index,
                container: best.container,
                utf8_offset: cl.utf8_start,
                affinity: CaretAffinity::Downstream,
                caret_x_twip: Twip(line_left + cl.x_twip.0),
                line_y_top_twip: best.y_top,
                line_height_twip: best.line.height_twip,
            });
        }
    }
    let end_x = best
        .line
        .clusters
        .iter()
        .rev()
        .find(|c| !c.is_trailing_space)
        .map(|c| line_left + c.x_twip.0 + c.advance_twip.0)
        .unwrap_or(line_left);
    Some(LayoutCaretHit {
        block_index: best.block_index,
        line_index: best.line_index,
        container: best.container,
        utf8_offset: best.line.utf8_end,
        affinity: CaretAffinity::Upstream,
        caret_x_twip: Twip(end_x),
        line_y_top_twip: best.y_top,
        line_height_twip: best.line.height_twip,
    })
}

pub fn hit_test_page(page: &PageDisplayList, x_twip: Twip, y_twip: Twip) -> Option<LayoutCaretHit> {
    PageHitIndex::build(page).hit_test_twip(page, x_twip, y_twip)
}

pub fn selection_visual_rects(
    pages: &[PageDisplayList],
    start_block: usize,
    start_utf8: usize,
    end_block: usize,
    end_utf8: usize,
) -> Vec<SelectionHighlightRect> {
    let ((sb, so), (eb, eo)) = if (start_block, start_utf8) <= (end_block, end_utf8) {
        ((start_block, start_utf8), (end_block, end_utf8))
    } else {
        ((end_block, end_utf8), (start_block, start_utf8))
    };
    if (sb, so) == (eb, eo) {
        return Vec::new();
    }
    let mut rects = Vec::new();
    for page in pages {
        for pl in &page.placed_lines {
            if pl.container.is_table_cell() || pl.block_index < sb || pl.block_index > eb {
                continue;
            }
            let seg_start = if pl.block_index == sb {
                so.max(pl.line.utf8_start)
            } else {
                pl.line.utf8_start
            };
            let seg_end = if pl.block_index == eb {
                eo.min(pl.line.utf8_end)
            } else {
                pl.line.utf8_end
            };
            if seg_start >= seg_end
                && !(pl.line.clusters.is_empty() && pl.block_index > sb && pl.block_index < eb)
            {
                continue;
            }
            let line_left = pl.origin_x.0 + pl.line.x_twip.0;
            let mut min_x = i32::MAX;
            let mut max_x = i32::MIN;
            for cl in &pl.line.clusters {
                if cl.utf8_end > seg_start && cl.utf8_start < seg_end {
                    min_x = min_x.min(line_left + cl.x_twip.0);
                    max_x = max_x.max(line_left + cl.x_twip.0 + cl.advance_twip.0);
                }
            }
            if min_x <= max_x {
                rects.push(SelectionHighlightRect {
                    page_index: page.page_index,
                    x_twip: Twip(min_x),
                    y_top_twip: pl.y_top,
                    width_twip: Twip((max_x - min_x).max(40)),
                    height_twip: pl.line.height_twip,
                });
            } else if pl.line.clusters.is_empty() {
                rects.push(SelectionHighlightRect {
                    page_index: page.page_index,
                    x_twip: Twip(line_left),
                    y_top_twip: pl.y_top,
                    width_twip: Twip(120),
                    height_twip: pl.line.height_twip,
                });
            }
        }
    }
    rects
}

pub fn caret_visual_rect(
    pages: &[PageDisplayList],
    block_index: usize,
    utf8_offset: usize,
    affinity: CaretAffinity,
) -> Option<CaretVisualRect> {
    for page in pages {
        for pl in &page.placed_lines {
            if pl.block_index != block_index {
                continue;
            }
            let at_end = utf8_offset == pl.line.utf8_end;
            let inside = utf8_offset >= pl.line.utf8_start && utf8_offset < pl.line.utf8_end;
            if inside || (at_end && affinity == CaretAffinity::Upstream) {
                let line_left = pl.origin_x + pl.line.x_twip;
                let mut cx = line_left;
                for cl in &pl.line.clusters {
                    if cl.utf8_end <= utf8_offset && !cl.is_trailing_space {
                        cx = line_left + cl.x_twip + cl.advance_twip;
                    }
                }
                return Some(CaretVisualRect {
                    page_index: page.page_index,
                    x_twip: cx,
                    y_top_twip: pl.y_top,
                    height_twip: pl.line.height_twip,
                });
            }
        }
    }
    for page in pages.iter().rev() {
        for pl in page.placed_lines.iter().rev() {
            if pl.block_index == block_index && utf8_offset >= pl.line.utf8_start {
                let end_x = pl
                    .line
                    .clusters
                    .iter()
                    .rfind(|c| !c.is_trailing_space)
                    .map(|c| pl.origin_x + pl.line.x_twip + c.x_twip + c.advance_twip)
                    .unwrap_or(pl.origin_x + pl.line.x_twip);
                return Some(CaretVisualRect {
                    page_index: page.page_index,
                    x_twip: end_x,
                    y_top_twip: pl.y_top,
                    height_twip: pl.line.height_twip,
                });
            }
        }
    }
    None
}
