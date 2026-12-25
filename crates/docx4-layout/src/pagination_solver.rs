// SPDX-License-Identifier: MIT OR Apache-2.0
//! ECMA-376 pagination constraint solver: `keepNext` lookahead chains, `keepLines` / `widowControl`
//! split planning, `w:trHeight` / `w:gridBefore` / `w:gridAfter` / `w:tblCellSpacing` extraction,
//! `tblHeader` / `cantSplit` table row pagination, and even/odd section break parity.

use docx4_model::{Table, TableRow};
use docx4_units::Twip;

/// Parsed OOXML `<w:trHeight>` rule for a table row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RowHeightRule {
    /// Natural content height (`w:hRule="auto"` or omitted).
    #[default]
    Auto,
    /// Row is at least `height` twips tall (`w:hRule="atLeast"`).
    AtLeast,
    /// Row is fixed to exactly `height` twips (`w:hRule="exact"`).
    Exact,
}

/// Complete row properties extracted from `TableRow.tr_pr` (`w:trPr`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ParsedRowLayoutProps {
    pub height_twip: Twip,
    pub height_rule: RowHeightRule,
    pub grid_before: usize,
    pub grid_after: usize,
    pub width_before: Twip,
    pub width_after: Twip,
    pub cant_split: bool,
    pub is_header: bool,
}

/// Extracts `w:trHeight`, `w:gridBefore`, `w:gridAfter`, `w:wBefore`, `w:wAfter`, `w:cantSplit`,
/// and `w:tblHeader` from a `TableRow`.
pub fn parse_row_layout_props(row: &TableRow) -> ParsedRowLayoutProps {
    let mut out = ParsedRowLayoutProps {
        cant_split: row.cant_split,
        is_header: row.is_header,
        ..ParsedRowLayoutProps::default()
    };
    if let Some(pr) = &row.tr_pr {
        for c in pr.child_elements() {
            apply_row_pr_child(&mut out, c);
        }
    }
    out
}

fn apply_row_pr_child(out: &mut ParsedRowLayoutProps, c: &docx4_xml::XmlElement) {
    match c.local_name() {
        "trHeight" => {
            let val = parse_int_attr(c, "w:val", "val").max(0);
            let rule_str = c.attr("w:hRule").or_else(|| c.attr("hRule"));
            out.height_twip = Twip(val);
            out.height_rule = match rule_str {
                Some("exact") => RowHeightRule::Exact,
                Some("atLeast") => RowHeightRule::AtLeast,
                Some("auto") => RowHeightRule::Auto,
                _ if val > 0 => RowHeightRule::AtLeast,
                _ => RowHeightRule::Auto,
            };
        }
        "gridBefore" => out.grid_before = parse_int_attr(c, "w:val", "val").max(0) as usize,
        "gridAfter" => out.grid_after = parse_int_attr(c, "w:val", "val").max(0) as usize,
        "wBefore" => out.width_before = parse_dxa_width_attr(c),
        "wAfter" => out.width_after = parse_dxa_width_attr(c),
        "cantSplit" => out.cant_split = parse_ooxml_toggle(c),
        "tblHeader" => out.is_header = parse_ooxml_toggle(c),
        _ => {}
    }
}

fn parse_int_attr(c: &docx4_xml::XmlElement, k1: &str, k2: &str) -> i32 {
    c.attr(k1)
        .or_else(|| c.attr(k2))
        .and_then(|v| v.parse::<i32>().ok())
        .unwrap_or(0)
}

/// Applies `RowHeightRule` (`Exact`, `AtLeast`, `Auto`) to a row's measured content height.
#[inline]
pub fn resolve_row_height_twip(measured_content_h: Twip, props: &ParsedRowLayoutProps) -> Twip {
    match props.height_rule {
        RowHeightRule::Exact => Twip(props.height_twip.0.max(20)),
        RowHeightRule::AtLeast => Twip(measured_content_h.0.max(props.height_twip.0).max(20)),
        RowHeightRule::Auto => Twip(measured_content_h.0.max(20)),
    }
}

/// Computes the full column count of a table considering `tblGrid`, `gridBefore`, `gridSpan`, and `gridAfter`.
pub fn compute_effective_table_grid_cols(table: &Table) -> usize {
    let mut cols = table.tbl_grid.len();
    for row in &table.rows {
        let rp = parse_row_layout_props(row);
        let cell_spans: usize = row
            .cells
            .iter()
            .map(|c| (c.grid_span as usize).max(1))
            .sum();
        let row_total = rp.grid_before + cell_spans + rp.grid_after;
        if row_total > cols {
            cols = row_total;
        }
    }
    cols.max(1)
}

/// Extracts `<w:tblCellSpacing>` (in twips) from `Table.tbl_pr`.
pub fn parse_table_cell_spacing_twip(table: &Table) -> Twip {
    let pr = match &table.tbl_pr {
        Some(el) => el,
        None => return Twip::ZERO,
    };
    for c in pr.child_elements() {
        if c.local_name() == "tblCellSpacing" {
            return parse_dxa_width_attr(c);
        }
    }
    Twip::ZERO
}

/// Extracts `<w:tblW>` explicit table width preference from `Table.tbl_pr`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableWidthConstraint {
    Auto,
    FixedTwip(Twip),
    PercentFiftieths(i32),
}

/// Parses `<w:tblW>` from `Table.tbl_pr`.
pub fn parse_table_width_constraint(table: &Table) -> TableWidthConstraint {
    let pr = match &table.tbl_pr {
        Some(el) => el,
        None => return TableWidthConstraint::Auto,
    };
    for c in pr.child_elements() {
        if c.local_name() == "tblW" {
            let w = c
                .attr("w:w")
                .or_else(|| c.attr("w"))
                .and_then(|v| v.parse::<i32>().ok())
                .unwrap_or(0);
            let ty = c.attr("w:type").or_else(|| c.attr("type")).unwrap_or("dxa");
            return match ty {
                "pct" if w > 0 => TableWidthConstraint::PercentFiftieths(w),
                "dxa" if w > 0 => TableWidthConstraint::FixedTwip(Twip(w)),
                _ => TableWidthConstraint::Auto,
            };
        }
    }
    TableWidthConstraint::Auto
}

/// Metadata summary of a paragraph or block used by the `keepNext` chain solver.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PaginationBlockSpec {
    pub block_index: usize,
    pub total_height_twip: i32,
    pub first_two_lines_height_twip: i32,
    pub line_count: usize,
    pub keep_next: bool,
    pub keep_lines: bool,
    pub widow_control: bool,
    pub page_break_before: bool,
}

/// Decision produced by the pagination constraint solver for placing a paragraph.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParagraphPlacementAction {
    /// Start rendering on the current page/column immediately.
    StayOnCurrent,
    /// Push the entire paragraph (and any attached `keepNext` chain) to the next column/page.
    MoveWholeToNextBreak,
}

/// Evaluates whether a `keepNext` chain starting at `chain[0]` fits in `remaining_twip`.
pub fn solve_keep_next_chain_placement(
    chain: &[PaginationBlockSpec],
    remaining_twip: i32,
    full_page_avail_twip: i32,
    at_top_of_column: bool,
) -> ParagraphPlacementAction {
    if chain.is_empty() || at_top_of_column {
        return ParagraphPlacementAction::StayOnCurrent;
    }
    let mut required_h = 0i32;
    for (idx, blk) in chain.iter().enumerate() {
        let is_tail = idx + 1 == chain.len() || !blk.keep_next;
        if is_tail {
            let tail_need = if blk.keep_lines || blk.line_count <= 2 {
                blk.total_height_twip
            } else if blk.widow_control {
                blk.first_two_lines_height_twip
            } else {
                blk.first_two_lines_height_twip.min(blk.total_height_twip)
            };
            required_h = required_h.saturating_add(tail_need);
            break;
        }
        required_h = required_h.saturating_add(blk.total_height_twip);
        if required_h > full_page_avail_twip {
            return ParagraphPlacementAction::StayOnCurrent;
        }
    }

    if required_h > remaining_twip && required_h <= full_page_avail_twip {
        ParagraphPlacementAction::MoveWholeToNextBreak
    } else {
        ParagraphPlacementAction::StayOnCurrent
    }
}

/// Computes the valid split line index for a paragraph subject to `keepLines` and `widowControl`.
/// Returns `None` if the entire paragraph fits, `Some(0)` if the whole paragraph must move to
/// the next page, or `Some(k)` where `0 < k < line_heights.len()` lines fit on the current page.
pub fn compute_paragraph_split_line(
    line_heights: &[i32],
    remaining_twip: i32,
    full_page_avail_twip: i32,
    keep_lines: bool,
    widow_control: bool,
    at_top_of_column: bool,
) -> Option<usize> {
    let n = line_heights.len();
    let total: i32 = line_heights.iter().sum();
    if n == 0 || total <= remaining_twip {
        return None;
    }
    if keep_lines && !at_top_of_column && total <= full_page_avail_twip {
        return Some(0);
    }
    let fit = count_fitting_lines(line_heights, remaining_twip);
    if fit == 0 {
        return Some(if at_top_of_column { 1 } else { 0 });
    }
    if !widow_control || n <= 1 {
        return Some(fit);
    }
    apply_widow_orphan_guard(fit, n, total, full_page_avail_twip, at_top_of_column)
}

fn count_fitting_lines(line_heights: &[i32], budget: i32) -> usize {
    let mut fit = 0usize;
    let mut acc = 0i32;
    for &h in line_heights {
        if acc + h <= budget {
            acc += h;
            fit += 1;
        } else {
            break;
        }
    }
    fit
}

fn apply_widow_orphan_guard(
    fit: usize,
    n: usize,
    total: i32,
    full_page_avail_twip: i32,
    at_top_of_column: bool,
) -> Option<usize> {
    if fit == 1 && !at_top_of_column {
        return Some(0);
    }
    if n - fit == 1 {
        if fit >= 3 {
            return Some(fit - 1);
        }
        if !at_top_of_column && total <= full_page_avail_twip {
            return Some(0);
        }
    }
    Some(fit)
}

/// Planning descriptor for a single table row during cross-page table pagination.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TableRowBreakInfo {
    pub row_index: usize,
    pub height_twip: i32,
    pub is_header: bool,
    pub cant_split: bool,
    pub vmerge_group_end: usize,
}

/// Decision for laying out a table row at the current vertical cursor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowPageDecision {
    /// Place the entire row on the current page.
    PlaceOnCurrent,
    /// Advance to the next page (repeating `tblHeader` rows) and place the row there.
    MoveToNextPageWithHeaders,
    /// Row exceeds remaining height AND exceeds full page height (or is splittable): split lines.
    SplitRowAcrossPages { first_slice_budget_twip: i32 },
}

/// Determines whether a table row fits on the current page, moves intact to the next page,
/// or must split across pages while honoring `cantSplit` and `vMerge` groups.
pub fn decide_table_row_pagination(
    rows: &[TableRowBreakInfo],
    row_idx: usize,
    remaining_twip: i32,
    full_page_avail_twip: i32,
    header_height_twip: i32,
    at_top_of_column: bool,
) -> RowPageDecision {
    let row = match rows.get(row_idx) {
        Some(r) => r,
        None => return RowPageDecision::PlaceOnCurrent,
    };
    let next_budget = (full_page_avail_twip - header_height_twip).max(240);
    if row.height_twip <= remaining_twip {
        return decide_fitting_row(rows, row_idx, remaining_twip, next_budget, at_top_of_column);
    }
    if !at_top_of_column && (row.height_twip <= next_budget || row.cant_split) {
        return RowPageDecision::MoveToNextPageWithHeaders;
    }
    if row.cant_split {
        return RowPageDecision::PlaceOnCurrent;
    }
    if remaining_twip >= 360 {
        RowPageDecision::SplitRowAcrossPages {
            first_slice_budget_twip: remaining_twip,
        }
    } else if !at_top_of_column {
        RowPageDecision::MoveToNextPageWithHeaders
    } else {
        RowPageDecision::SplitRowAcrossPages {
            first_slice_budget_twip: full_page_avail_twip.max(360),
        }
    }
}

fn decide_fitting_row(
    rows: &[TableRowBreakInfo],
    row_idx: usize,
    remaining_twip: i32,
    next_budget: i32,
    at_top_of_column: bool,
) -> RowPageDecision {
    let group_end = rows[row_idx]
        .vmerge_group_end
        .max(row_idx)
        .min(rows.len() - 1);
    let group_h: i32 = rows[row_idx..=group_end]
        .iter()
        .map(|r| r.height_twip)
        .sum();
    if group_end > row_idx
        && group_h > remaining_twip
        && group_h <= next_budget
        && !at_top_of_column
    {
        RowPageDecision::MoveToNextPageWithHeaders
    } else {
        RowPageDecision::PlaceOnCurrent
    }
}

/// Computes whether an `EvenPage` or `OddPage` section break requires inserting a blank page.
#[inline]
pub fn section_break_needs_blank_page(
    break_kind: docx4_model::SectionBreakKind,
    next_page_number_1based: usize,
) -> bool {
    match break_kind {
        docx4_model::SectionBreakKind::EvenPage => next_page_number_1based % 2 == 1,
        docx4_model::SectionBreakKind::OddPage => next_page_number_1based.is_multiple_of(2),
        _ => false,
    }
}

fn parse_dxa_width_attr(el: &docx4_xml::XmlElement) -> Twip {
    let w = el
        .attr("w:w")
        .or_else(|| el.attr("w"))
        .and_then(|v| v.parse::<i32>().ok())
        .unwrap_or(0);
    let ty = el
        .attr("w:type")
        .or_else(|| el.attr("type"))
        .unwrap_or("dxa");
    if ty == "dxa" || ty.is_empty() {
        Twip(w.max(0))
    } else {
        Twip::ZERO
    }
}

fn parse_ooxml_toggle(el: &docx4_xml::XmlElement) -> bool {
    !matches!(
        el.attr("w:val").or_else(|| el.attr("val")),
        Some("0" | "false" | "off")
    )
}
