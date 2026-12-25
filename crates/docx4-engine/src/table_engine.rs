// SPDX-License-Identifier: MIT OR Apache-2.0
//! Advanced table grid normalization, occupancy matrix, multi-key typed sorting,
//! content-driven column auto-fit width solver, banded shading, and CSV/TSV conversion.

use crate::cmd::helpers::make_text_paragraph;
use crate::compare_combine::paragraph_plain_text;
use docx4_model::{
    Block, CellVAlign, ParagraphProps, RunProps, Table, TableCell, TableRow, VMergeState,
};
use docx4_units::Twip;
use std::cmp::Ordering;

/// Sort data type for a table column comparator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableSortKind {
    TextCaseInsensitive,
    Numeric,
    IsoDate,
}

/// A single column sort key specification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TableSortKey {
    pub col_index: usize,
    pub kind: TableSortKind,
    pub ascending: bool,
}

/// Occupancy entry mapping a logical `(row, col)` grid coordinate to its owning `(row, cell_idx)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GridCellRef {
    pub owner_row: usize,
    pub owner_cell_idx: usize,
    pub is_origin: bool,
}

/// Normalized 2D logical grid over a `Table` accounting for `grid_span` and `v_merge`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableGridMatrix {
    pub num_rows: usize,
    pub num_cols: usize,
    pub cells: Vec<Vec<Option<GridCellRef>>>,
}

impl TableGridMatrix {
    /// Builds the logical `(row, col)` occupancy matrix for `table`.
    pub fn from_table(table: &Table) -> Self {
        let num_rows = table.rows.len();
        let num_cols = compute_logical_column_count(table);
        let mut cells: Vec<Vec<Option<GridCellRef>>> = vec![vec![None; num_cols]; num_rows];

        for (ri, row) in table.rows.iter().enumerate() {
            let mut col = 0usize;
            for (ci, cell) in row.cells.iter().enumerate() {
                while col < num_cols && cells[ri][col].is_some() {
                    col += 1;
                }
                let span = (cell.grid_span.max(1) as usize).min(num_cols.saturating_sub(col));
                let is_vmerge_cont = matches!(cell.v_merge, Some(VMergeState::Continue));
                for off in 0..span {
                    let c = col + off;
                    if is_vmerge_cont && ri > 0 {
                        if let Some(above) = cells[ri - 1][c] {
                            cells[ri][c] = Some(GridCellRef {
                                owner_row: above.owner_row,
                                owner_cell_idx: above.owner_cell_idx,
                                is_origin: false,
                            });
                            continue;
                        }
                    }
                    cells[ri][c] = Some(GridCellRef {
                        owner_row: ri,
                        owner_cell_idx: ci,
                        is_origin: off == 0 && !is_vmerge_cont,
                    });
                }
                col += span;
            }
        }

        Self {
            num_rows,
            num_cols,
            cells,
        }
    }

    /// Returns `true` if every logical cell in the rectangle is occupied without jagged gaps.
    pub fn is_rectangular(&self) -> bool {
        self.cells
            .iter()
            .all(|row| row.len() == self.num_cols && row.iter().all(Option::is_some))
    }

    /// Resolves the logical owner of `(row, col)`.
    pub fn owner_at(&self, row: usize, col: usize) -> Option<GridCellRef> {
        self.cells
            .get(row)
            .and_then(|r| r.get(col))
            .copied()
            .flatten()
    }
}

/// Computes the maximum logical column width across `tbl_grid` and all row `grid_span` sums.
pub fn compute_logical_column_count(table: &Table) -> usize {
    let mut cols = table.tbl_grid.len();
    for row in &table.rows {
        let sum: usize = row.cells.iter().map(|c| c.grid_span.max(1) as usize).sum();
        if sum > cols {
            cols = sum;
        }
    }
    cols
}

/// Extracts plain text from a single `TableCell`.
pub fn extract_cell_text(cell: &TableCell) -> String {
    let mut out = String::new();
    for b in &cell.blocks {
        if let Block::Paragraph(p) = b {
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(&paragraph_plain_text(p));
        }
    }
    out
}

/// Sorts data rows of `table` in-place using a priority list of typed `TableSortKey`s.
pub fn sort_table_multi_key(table: &mut Table, keys: &[TableSortKey], preserve_header: bool) {
    if keys.is_empty() || table.rows.len() <= 1 {
        return;
    }
    let start = if preserve_header && table.rows.first().map(|r| r.is_header).unwrap_or(false) {
        1
    } else {
        0
    };
    table.rows[start..].sort_by(|ra, rb| compare_rows_by_keys(ra, rb, keys));
    table.recompute_summary_mask();
}

fn compare_rows_by_keys(ra: &TableRow, rb: &TableRow, keys: &[TableSortKey]) -> Ordering {
    for key in keys {
        let sa = ra
            .cells
            .get(key.col_index)
            .map(extract_cell_text)
            .unwrap_or_default();
        let sb = rb
            .cells
            .get(key.col_index)
            .map(extract_cell_text)
            .unwrap_or_default();
        let ord = compare_cell_values(&sa, &sb, key.kind);
        if ord != Ordering::Equal {
            return if key.ascending { ord } else { ord.reverse() };
        }
    }
    Ordering::Equal
}

fn compare_cell_values(a: &str, b: &str, kind: TableSortKind) -> Ordering {
    match kind {
        TableSortKind::Numeric => {
            let na = parse_loose_number(a);
            let nb = parse_loose_number(b);
            match (na, nb) {
                (Some(x), Some(y)) => x.total_cmp(&y),
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) => a.to_lowercase().cmp(&b.to_lowercase()),
            }
        }
        TableSortKind::IsoDate => parse_iso_date_tuple(a).cmp(&parse_iso_date_tuple(b)),
        TableSortKind::TextCaseInsensitive => a.trim().to_lowercase().cmp(&b.trim().to_lowercase()),
    }
}

/// Parses numeric values stripping currency symbols, commas, and percent signs.
pub fn parse_loose_number(raw: &str) -> Option<f64> {
    let cleaned: String = raw
        .trim()
        .chars()
        .filter(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | '+'))
        .collect();
    if cleaned.is_empty() {
        return None;
    }
    cleaned.parse::<f64>().ok()
}

fn parse_iso_date_tuple(raw: &str) -> (i32, u32, u32) {
    let parts: Vec<&str> = raw.trim().split(['-', '/', '.']).collect();
    if parts.len() >= 3 {
        let y = parts[0].parse::<i32>().unwrap_or(0);
        let m = parts[1].parse::<u32>().unwrap_or(0);
        let d = parts[2].parse::<u32>().unwrap_or(0);
        return (y, m, d);
    }
    (0, 0, 0)
}

/// Solves optimal content-weighted column widths in twips constrained to `available_width_twip`.
pub fn solve_autofit_column_widths(
    table: &Table,
    available_width_twip: i32,
    min_col_twip: i32,
) -> Vec<Twip> {
    let cols = compute_logical_column_count(table);
    if cols == 0 {
        return Vec::new();
    }
    let avail = available_width_twip.max(min_col_twip * cols as i32);
    let mut max_chars = vec![1usize; cols];
    for row in &table.rows {
        let mut c = 0usize;
        for cell in &row.cells {
            let span = cell.grid_span.max(1) as usize;
            let len = extract_cell_text(cell).chars().count().max(1);
            let per_col = len.div_ceil(span);
            for off in 0..span {
                if c + off < cols && per_col > max_chars[c + off] {
                    max_chars[c + off] = per_col;
                }
            }
            c += span;
        }
    }
    let total_weight: usize = max_chars.iter().sum::<usize>().max(1);
    let mut widths: Vec<i32> = max_chars
        .iter()
        .map(|&w| {
            let proportional = ((avail as i64) * (w as i64) / (total_weight as i64)) as i32;
            proportional.max(min_col_twip)
        })
        .collect();

    let sum: i32 = widths.iter().sum();
    if sum > avail && sum > 0 {
        let scale = (avail as f64) / (sum as f64);
        for w in &mut widths {
            *w = ((*w as f64) * scale).round().max(min_col_twip as f64) as i32;
        }
    }
    widths.into_iter().map(Twip).collect()
}

/// Applies computed auto-fit widths to both `tbl_grid` and every cell in `table`.
pub fn apply_autofit_widths(table: &mut Table, available_width_twip: i32) {
    let widths = solve_autofit_column_widths(table, available_width_twip, 540);
    if widths.is_empty() {
        return;
    }
    table.tbl_grid = widths.clone();
    for row in &mut table.rows {
        let mut c = 0usize;
        for cell in &mut row.cells {
            let span = cell.grid_span.max(1) as usize;
            let mut sum = 0i32;
            for off in 0..span {
                if let Some(w) = widths.get(c + off) {
                    sum += w.0;
                }
            }
            cell.width_twip = Some(Twip(sum.max(540)));
            c += span;
        }
    }
    table.recompute_summary_mask();
}

/// Applies alternating banded row and optional header-row shading colors to `table`.
pub fn apply_banded_shading(
    table: &mut Table,
    header_hex: Option<&str>,
    odd_row_hex: &str,
    even_row_hex: Option<&str>,
) {
    for (ri, row) in table.rows.iter_mut().enumerate() {
        let fill = if ri == 0 && row.is_header {
            header_hex.map(|s| s.trim_start_matches('#').to_string())
        } else if ri % 2 == 1 {
            Some(odd_row_hex.trim_start_matches('#').to_string())
        } else {
            even_row_hex.map(|s| s.trim_start_matches('#').to_string())
        };
        for cell in &mut row.cells {
            cell.shading_fill_hex = fill.clone();
        }
    }
    table.recompute_summary_mask();
}

/// Converts a delimited text block (CSV or TSV) into a structured `Table`.
pub fn table_from_delimited(input: &str, delimiter: char, first_row_header: bool) -> Table {
    let parsed_rows: Vec<Vec<String>> = input
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| split_delimited_row(l, delimiter))
        .collect();
    let cols = parsed_rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
    let col_w = (9000 / cols as i32).max(540);
    let mut table = Table {
        tbl_grid: vec![Twip(col_w); cols],
        ..Table::default()
    };

    for (ri, r) in parsed_rows.into_iter().enumerate() {
        let mut tr = TableRow {
            is_header: first_row_header && ri == 0,
            ..TableRow::default()
        };
        for ci in 0..cols {
            let txt = r.get(ci).cloned().unwrap_or_default();
            tr.cells.push(TableCell {
                attrs: Vec::new(),
                tc_pr: None,
                width_twip: Some(Twip(col_w)),
                shading_fill_hex: None,
                grid_span: 1,
                v_merge: None,
                v_align: CellVAlign::Top,
                blocks: vec![Block::Paragraph(make_text_paragraph(
                    txt,
                    ParagraphProps::default(),
                    RunProps::default(),
                ))],
            });
        }
        table.rows.push(tr);
    }
    table.recompute_summary_mask();
    table
}

/// Serializes a `Table` into RFC 4180 CSV or TSV text.
pub fn table_to_delimited(table: &Table, delimiter: char) -> String {
    let mut out = String::new();
    for (ri, row) in table.rows.iter().enumerate() {
        if ri > 0 {
            out.push('\n');
        }
        for (ci, cell) in row.cells.iter().enumerate() {
            if ci > 0 {
                out.push(delimiter);
            }
            let raw = extract_cell_text(cell).replace('\n', " ");
            if raw.contains(delimiter) || raw.contains('"') {
                out.push('"');
                out.push_str(&raw.replace('"', "\"\""));
                out.push('"');
            } else {
                out.push_str(&raw);
            }
        }
    }
    out
}

fn split_delimited_row(line: &str, delimiter: char) -> Vec<String> {
    let mut fields = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    cur.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                cur.push(ch);
            }
        } else if ch == '"' && cur.is_empty() {
            in_quotes = true;
        } else if ch == delimiter {
            fields.push(std::mem::take(&mut cur));
        } else {
            cur.push(ch);
        }
    }
    fields.push(cur);
    fields
}
