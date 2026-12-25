// SPDX-License-Identifier: MIT OR Apache-2.0
//! Cross-page table row line-slicing, table horizontal alignment (`w:jc` / `w:tblInd`),
//! inter-paragraph cell spacing resolution, and header-row repeat height accounting.

use docx4_model::Table;
use docx4_units::Twip;

/// Horizontal table alignment parsed from `<w:tblPr><w:jc w:val="..."/></w:tblPr>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TableHorizontalAlign {
    #[default]
    Start,
    Center,
    End,
}

impl TableHorizontalAlign {
    /// Parses OOXML `<w:jc>` alignment string for a table.
    pub fn from_ooxml(val: &str) -> Self {
        match val {
            "center" => Self::Center,
            "right" | "end" => Self::End,
            _ => Self::Start,
        }
    }
}

/// Extracts table horizontal alignment from `Table.tbl_pr`.
pub fn parse_table_horizontal_align(table: &Table) -> TableHorizontalAlign {
    let pr = match &table.tbl_pr {
        Some(el) => el,
        None => return TableHorizontalAlign::Start,
    };
    for c in pr.child_elements() {
        if c.local_name() == "jc" {
            if let Some(v) = c.attr("w:val").or_else(|| c.attr("val")) {
                return TableHorizontalAlign::from_ooxml(v);
            }
        }
    }
    TableHorizontalAlign::Start
}

/// Computes the horizontal origin offset for a table inside `column_width` respecting
/// explicit `tblInd` and `w:jc` (`center` / `right`).
pub fn compute_table_origin_offset(
    align: TableHorizontalAlign,
    indent_left: Twip,
    total_table_width: Twip,
    column_width: Twip,
) -> Twip {
    match align {
        TableHorizontalAlign::Start => indent_left,
        TableHorizontalAlign::Center => Twip(((column_width.0 - total_table_width.0) / 2).max(0)),
        TableHorizontalAlign::End => Twip((column_width.0 - total_table_width.0).max(0)),
    }
}

/// Slice descriptor describing how a single tall table cell splits across a page break.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CellLineSlice {
    pub cell_index: usize,
    pub first_page_item_end: usize,
    pub remaining_item_start: usize,
    pub first_page_height_twip: i32,
    pub remaining_height_twip: i32,
}

/// Computes exact line-boundary split points across all cells in a splittable row when
/// the row exceeds `available_height_twip` and does not have `cantSplit`.
pub fn compute_row_cross_page_split(
    cell_item_heights: &[Vec<i32>],
    cell_v_pads: &[(i32, i32)],
    available_height_twip: i32,
) -> Vec<CellLineSlice> {
    let mut out = Vec::with_capacity(cell_item_heights.len());
    for (c_idx, heights) in cell_item_heights.iter().enumerate() {
        let (pt, pb) = cell_v_pads.get(c_idx).copied().unwrap_or((72, 72));
        let inner_budget = (available_height_twip - pt - pb).max(120);
        let mut acc = 0i32;
        let mut split_idx = 0usize;
        for &lh in heights {
            if acc + lh <= inner_budget || split_idx == 0 {
                acc += lh;
                split_idx += 1;
            } else {
                break;
            }
        }
        let rem_h: i32 = heights[split_idx..].iter().sum();
        out.push(CellLineSlice {
            cell_index: c_idx,
            first_page_item_end: split_idx,
            remaining_item_start: split_idx,
            first_page_height_twip: acc + pt + pb,
            remaining_height_twip: if rem_h > 0 { rem_h + pt + pb } else { 0 },
        });
    }
    out
}

/// Computes collapsed inter-paragraph vertical gap between two consecutive paragraphs inside
/// a table cell, honoring the ECMA-376 max(prev_after, next_before) rule and contextual spacing.
#[inline]
pub fn compute_cell_paragraph_gap(
    prev_space_after: Twip,
    cur_space_before: Twip,
    prev_contextual: bool,
    same_style: bool,
) -> Twip {
    if prev_contextual && same_style {
        Twip::ZERO
    } else {
        Twip(prev_space_after.0.max(cur_space_before.0).max(0))
    }
}

/// Computes the cumulative vertical height of repeating `tblHeader` rows at the top of a table.
pub fn compute_repeating_header_height(row_heights: &[Twip], header_count: usize) -> Twip {
    let sum: i32 = row_heights
        .iter()
        .take(header_count)
        .map(|h| h.0.max(0))
        .sum();
    Twip(sum)
}

/// Computes the ending row index for each row's `vMerge` vertical span so pagination can keep
/// vertically merged cell clusters intact whenever they fit on a single page.
pub fn compute_vmerge_group_end_indices(
    row_count: usize,
    vmerge_restart_spans: &[(usize, usize)],
) -> Vec<usize> {
    let mut ends: Vec<usize> = (0..row_count).collect();
    for &(start_r, end_r) in vmerge_restart_spans {
        if start_r < row_count {
            let clamped_end = end_r.min(row_count - 1).max(start_r);
            if clamped_end > ends[start_r] {
                ends[start_r] = clamped_end;
            }
        }
    }
    ends
}
