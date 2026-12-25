// SPDX-License-Identifier: MIT OR Apache-2.0

use docx4_units::Twip;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CellWidthPreference {
    Auto,
    FixedDxa(Twip),
    PercentFiftieths(u16),
    NilZero,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutoFitCellMetric {
    pub col_start: usize,
    pub grid_span: usize,
    pub pref: CellWidthPreference,
    pub min_word_twip: Twip,
    pub max_line_twip: Twip,
    pub h_padding_twip: Twip,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaginatedTableSlice {
    pub page_offset: usize,
    pub repeated_header_rows: Vec<usize>,
    pub body_row_range: (usize, usize),
    pub total_slice_height_twip: Twip,
}

pub fn solve_table_autofit_widths(
    num_cols: usize,
    grid_hints: &[Twip],
    cells: &[AutoFitCellMetric],
    available_table_width: Twip,
    fixed_layout: bool,
) -> Vec<Twip> {
    let n = num_cols.max(1);
    let avail = available_table_width.0.max((n as i32) * 120);

    if fixed_layout && grid_hints.len() == n {
        let sum: i32 = grid_hints.iter().map(|w| w.0.max(60)).sum();
        if sum > 0 {
            return grid_hints.iter().map(|w| Twip(w.0.max(60))).collect();
        }
    }

    let mut min_col = vec![120i32; n];
    let mut max_col: Vec<i32> = (0..n)
        .map(|i| grid_hints.get(i).map(|w| w.0.max(120)).unwrap_or(120))
        .collect();

    for c in cells {
        if c.grid_span == 1 && c.col_start < n {
            let pad = c.h_padding_twip.0.max(0);
            let cell_min = (c.min_word_twip.0 + pad).max(120);
            let mut cell_max = (c.max_line_twip.0 + pad).max(cell_min);
            match c.pref {
                CellWidthPreference::FixedDxa(w) => {
                    let target = (w.0).max(cell_min);
                    cell_max = cell_max.max(target);
                }
                CellWidthPreference::PercentFiftieths(p) => {
                    let target = (((avail as i64) * (p as i64)) / 5000) as i32;
                    cell_max = cell_max.max(target.max(cell_min));
                }
                CellWidthPreference::NilZero => {
                    cell_max = cell_min;
                }
                CellWidthPreference::Auto => {}
            }
            min_col[c.col_start] = min_col[c.col_start].max(cell_min);
            max_col[c.col_start] = max_col[c.col_start].max(cell_max);
        }
    }

    for c in cells {
        if c.grid_span > 1 && c.col_start < n {
            let end = (c.col_start + c.grid_span).min(n);
            let span_cnt = (end - c.col_start) as i32;
            let pad = c.h_padding_twip.0.max(0);
            let req_min = c.min_word_twip.0 + pad;
            let req_max = (c.max_line_twip.0 + pad).max(req_min);

            let cur_min: i32 = min_col[c.col_start..end].iter().sum();
            if req_min > cur_min {
                let add_each = (req_min - cur_min + span_cnt - 1) / span_cnt;
                for m in &mut min_col[c.col_start..end] {
                    *m += add_each;
                }
            }
            let cur_max: i32 = max_col[c.col_start..end].iter().sum();
            if req_max > cur_max {
                let add_each = (req_max - cur_max + span_cnt - 1) / span_cnt;
                for mx in &mut max_col[c.col_start..end] {
                    *mx += add_each;
                }
            }
        }
    }

    for i in 0..n {
        if max_col[i] < min_col[i] {
            max_col[i] = min_col[i];
        }
    }

    let sum_min: i32 = min_col.iter().sum();
    let sum_max: i32 = max_col.iter().sum();

    if sum_max <= avail {
        return max_col.into_iter().map(Twip).collect();
    }
    if sum_min >= avail {
        let scale = (avail as f64) / (sum_min.max(1) as f64);
        return min_col
            .into_iter()
            .map(|m| Twip(((m as f64) * scale).round().max(60.0) as i32))
            .collect();
    }

    let flex_total = (sum_max - sum_min).max(1) as f64;
    let extra_avail = (avail - sum_min) as f64;
    let mut widths: Vec<i32> = (0..n)
        .map(|i| {
            let flex = (max_col[i] - min_col[i]) as f64;
            min_col[i] + ((extra_avail * flex) / flex_total).round() as i32
        })
        .collect();
    let diff = avail - widths.iter().sum::<i32>();
    if let Some(last) = widths.last_mut() {
        *last = (*last + diff).max(60);
    }
    widths.into_iter().map(Twip).collect()
}

pub fn paginate_table_rows(
    row_heights: &[Twip],
    is_header_row: &[bool],
    cant_split_row: &[bool],
    first_page_remaining: Twip,
    full_page_height: Twip,
) -> Vec<PaginatedTableSlice> {
    if row_heights.is_empty() {
        return Vec::new();
    }
    let mut header_prefix_end = 0usize;
    while header_prefix_end < row_heights.len()
        && is_header_row
            .get(header_prefix_end)
            .copied()
            .unwrap_or(false)
    {
        header_prefix_end += 1;
    }
    if header_prefix_end == row_heights.len() {
        header_prefix_end = 0;
    }
    let header_indices: Vec<usize> = (0..header_prefix_end).collect();
    let header_total_h: i32 = header_indices
        .iter()
        .map(|&i| row_heights[i].0.max(0))
        .sum();
    let full_h = full_page_height.0.max(header_total_h + 360);

    let mut slices = Vec::new();
    let mut page_off = 0usize;
    let mut avail = first_page_remaining.0.max(0);

    if avail
        < header_total_h
            + row_heights
                .get(header_prefix_end)
                .map(|h| h.0)
                .unwrap_or(240)
        && avail < full_h
    {
        page_off = 1;
        avail = full_h;
    }

    let mut idx = 0usize;
    while idx < row_heights.len() {
        let repeat_hdrs = if idx >= header_prefix_end && idx > 0 {
            header_indices.clone()
        } else {
            Vec::new()
        };
        let mut used_h: i32 = repeat_hdrs.iter().map(|&i| row_heights[i].0.max(0)).sum();
        let start_row = idx;

        while idx < row_heights.len() {
            let rh = row_heights[idx].0.max(0);
            let _atomic = cant_split_row.get(idx).copied().unwrap_or(true);
            if idx > start_row && used_h + rh > avail {
                break;
            }
            used_h += rh;
            idx += 1;
            if used_h >= avail {
                break;
            }
        }

        slices.push(PaginatedTableSlice {
            page_offset: page_off,
            repeated_header_rows: repeat_hdrs,
            body_row_range: (start_row, idx),
            total_slice_height_twip: Twip(used_h),
        });
        page_off += 1;
        avail = full_h;
    }
    slices
}
