// SPDX-License-Identifier: MIT OR Apache-2.0

use docx4_units::Twip;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnRegion {
    pub col_index: usize,
    pub x_left: Twip,
    pub width: Twip,
    pub separator_x: Option<Twip>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BalancedColumnAssignment {
    pub target_height: Twip,
    pub column_item_ranges: Vec<(usize, usize)>,
    pub column_heights: Vec<Twip>,
}

#[allow(clippy::too_many_arguments)]
pub fn compute_section_column_regions(
    content_left: Twip,
    printable_width: Twip,
    num_cols: usize,
    equal_width: bool,
    default_space: Twip,
    explicit_cols: &[(Twip, Twip)],
    draw_separator: bool,
    rtl_columns: bool,
) -> Vec<ColumnRegion> {
    let n = num_cols.max(1);
    if n == 1 {
        return vec![ColumnRegion {
            col_index: 0,
            x_left: content_left,
            width: printable_width.max(Twip(144)),
            separator_x: None,
        }];
    }

    let mut widths_and_spaces: Vec<(Twip, Twip)> = Vec::with_capacity(n);
    if !equal_width && explicit_cols.len() == n {
        let raw_sum: i32 = explicit_cols
            .iter()
            .enumerate()
            .map(|(i, (w, sp))| w.0.max(72) + if i + 1 < n { sp.0.max(0) } else { 0 })
            .sum();
        let scale = if raw_sum > 0 && raw_sum != printable_width.0 {
            (printable_width.0 as f64) / (raw_sum as f64)
        } else {
            1.0
        };
        for (i, &(w, sp)) in explicit_cols.iter().enumerate() {
            let sw = Twip(((w.0.max(72) as f64) * scale).round() as i32);
            let ssp = if i + 1 < n {
                Twip(((sp.0.max(0) as f64) * scale).round() as i32)
            } else {
                Twip(0)
            };
            widths_and_spaces.push((sw, ssp));
        }
    } else {
        let total_gaps = default_space.0.max(0) * ((n - 1) as i32);
        let each_w = ((printable_width.0 - total_gaps) / (n as i32)).max(144);
        for i in 0..n {
            let sp = if i + 1 < n {
                default_space.max(Twip(0))
            } else {
                Twip(0)
            };
            widths_and_spaces.push((Twip(each_w), sp));
        }
    }

    let mut ltr_regions = Vec::with_capacity(n);
    let mut cursor = content_left.0;
    for (i, &(w, sp)) in widths_and_spaces.iter().enumerate() {
        let sep_x = if draw_separator && i + 1 < n {
            Some(Twip(cursor + w.0 + sp.0 / 2))
        } else {
            None
        };
        ltr_regions.push(ColumnRegion {
            col_index: i,
            x_left: Twip(cursor),
            width: w,
            separator_x: sep_x,
        });
        cursor += w.0 + sp.0;
    }

    if rtl_columns {
        ltr_regions.reverse();
        for (idx, reg) in ltr_regions.iter_mut().enumerate() {
            reg.col_index = idx;
        }
    }
    ltr_regions
}

pub fn balance_items_across_columns(
    item_heights: &[Twip],
    keep_with_next: &[bool],
    num_cols: usize,
    max_available_height: Twip,
) -> BalancedColumnAssignment {
    let n_cols = num_cols.max(1);
    if item_heights.is_empty() {
        return BalancedColumnAssignment {
            target_height: Twip(0),
            column_item_ranges: vec![(0, 0); n_cols],
            column_heights: vec![Twip(0); n_cols],
        };
    }
    if n_cols == 1 {
        let sum: i32 = item_heights.iter().map(|h| h.0.max(0)).sum();
        return BalancedColumnAssignment {
            target_height: Twip(sum),
            column_item_ranges: vec![(0, item_heights.len())],
            column_heights: vec![Twip(sum)],
        };
    }

    let total_h: i32 = item_heights.iter().map(|h| h.0.max(0)).sum();
    let max_single: i32 = item_heights.iter().map(|h| h.0.max(0)).max().unwrap_or(0);
    let mut lo = ((total_h + (n_cols as i32) - 1) / (n_cols as i32)).max(max_single);
    let mut hi = total_h.min(max_available_height.0.max(total_h));

    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        if can_pack_columns(item_heights, keep_with_next, n_cols, mid) {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }

    let target = lo;
    let mut ranges = Vec::with_capacity(n_cols);
    let mut heights = Vec::with_capacity(n_cols);
    let mut idx = 0usize;

    for col in 0..n_cols {
        let start = idx;
        let mut cur_h = 0i32;
        while idx < item_heights.len() {
            let h = item_heights[idx].0.max(0);
            if col + 1 < n_cols && cur_h > 0 && cur_h + h > target {
                break;
            }
            cur_h += h;
            let kwn = keep_with_next.get(idx).copied().unwrap_or(false);
            idx += 1;
            if kwn && idx < item_heights.len() && col + 1 < n_cols {
                let next_h = item_heights[idx].0.max(0);
                if cur_h + next_h <= target + next_h / 2 {
                    cur_h += next_h;
                    idx += 1;
                }
            }
        }
        ranges.push((start, idx));
        heights.push(Twip(cur_h));
    }

    BalancedColumnAssignment {
        target_height: Twip(target),
        column_item_ranges: ranges,
        column_heights: heights,
    }
}

fn can_pack_columns(heights: &[Twip], keep_with_next: &[bool], n_cols: usize, cap: i32) -> bool {
    let mut used_cols = 1usize;
    let mut cur_h = 0i32;
    let mut i = 0usize;
    while i < heights.len() {
        let mut unit_h = heights[i].0.max(0);
        let mut step = 1usize;
        if keep_with_next.get(i).copied().unwrap_or(false) && i + 1 < heights.len() {
            let nh = heights[i + 1].0.max(0);
            if unit_h + nh <= cap {
                unit_h += nh;
                step = 2;
            }
        }
        if cur_h > 0 && cur_h + unit_h > cap {
            used_cols += 1;
            if used_cols > n_cols {
                return false;
            }
            cur_h = unit_h;
        } else {
            cur_h += unit_h;
        }
        i += step;
    }
    used_cols <= n_cols
}
