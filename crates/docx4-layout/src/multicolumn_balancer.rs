// SPDX-License-Identifier: MIT OR Apache-2.0
//! Multi-column balancing solver (`solve_balanced_column_breaks`) for continuous section
//! transitions, column breaks, unequal column widths, and RTL column ordering.

use docx4_units::Twip;

/// Atomic line/block item fed into the multi-column balancing solver.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColumnFlowAtom {
    pub block_index: usize,
    pub line_index: usize,
    pub height_twip: i32,
    pub space_before_twip: i32,
    pub keep_with_next: bool,
    pub forced_column_break_before: bool,
}

/// Assignment of contiguous `ColumnFlowAtom` slices to columns `0..num_cols`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BalancedColumnPlan {
    /// Start index into the input atom slice for each column (`len == num_cols + 1`).
    pub column_boundaries: Vec<usize>,
    /// Computed pixel/twip height of each column.
    pub column_heights_twip: Vec<i32>,
    /// Tallest column height across all columns (the vertical advance of the balanced zone).
    pub max_column_height_twip: i32,
}

/// Solves optimal balanced column break points for a continuous multi-column section using
/// binary search over target column height combined with greedy feasible packing and
/// `keep_with_next` / forced column break enforcement.
pub fn solve_balanced_column_breaks(
    atoms: &[ColumnFlowAtom],
    num_cols: usize,
    max_allowed_height_twip: i32,
) -> BalancedColumnPlan {
    let k = num_cols.max(1);
    if atoms.is_empty() || k == 1 {
        let total_h = measure_column_slice_height(atoms);
        return BalancedColumnPlan {
            column_boundaries: vec![0, atoms.len()],
            column_heights_twip: vec![total_h],
            max_column_height_twip: total_h,
        };
    }
    let forced_breaks: Vec<usize> = atoms
        .iter()
        .enumerate()
        .skip(1)
        .filter(|(_, a)| a.forced_column_break_before)
        .map(|(i, _)| i)
        .collect();
    if forced_breaks.len() >= k - 1 {
        return build_plan_from_forced_breaks(atoms, k, &forced_breaks);
    }
    let best_bounds = binary_search_column_bounds(atoms, k, max_allowed_height_twip);
    finalize_balanced_plan(atoms, k, best_bounds)
}

fn binary_search_column_bounds(
    atoms: &[ColumnFlowAtom],
    k: usize,
    max_allowed_height_twip: i32,
) -> Vec<usize> {
    let total_h = measure_column_slice_height(atoms);
    let max_single = atoms
        .iter()
        .map(|a| a.height_twip)
        .max()
        .unwrap_or(240)
        .max(20);
    let mut lo = (total_h / (k as i32)).max(max_single);
    let mut hi = total_h.min(max_allowed_height_twip.max(total_h));
    let mut best_bounds = pack_columns_for_limit(atoms, k, hi);
    while lo <= hi {
        let mid = lo + (hi - lo) / 2;
        if let Some(bounds) = try_pack_columns_within_limit(atoms, k, mid) {
            best_bounds = bounds;
            hi = mid - 1;
        } else {
            lo = mid + 1;
        }
    }
    best_bounds
}

/// Computes visual column `(x_left, width)` rects for equal or custom columns, honoring RTL order.
pub fn resolve_visual_columns(
    margin_left: Twip,
    printable_width: Twip,
    num_cols: usize,
    equal_width: bool,
    default_space: Twip,
    custom_cols: &[(Twip, Twip)],
    rtl_section: bool,
) -> Vec<(Twip, Twip)> {
    let regions = crate::columns_balance::compute_section_column_regions(
        margin_left,
        printable_width,
        num_cols,
        equal_width,
        default_space,
        custom_cols,
        rtl_section,
        false,
    );
    regions.into_iter().map(|r| (r.x_left, r.width)).collect()
}

/// Computes vertical separator line X coordinates between adjacent visual columns.
pub fn compute_column_separator_xs(cols: &[(Twip, Twip)]) -> Vec<Twip> {
    if cols.len() <= 1 {
        return Vec::new();
    }
    let mut sorted: Vec<(i32, i32)> = cols.iter().map(|(x, w)| (x.0, w.0)).collect();
    sorted.sort_unstable_by_key(|&(x, _)| x);
    let mut xs = Vec::with_capacity(sorted.len() - 1);
    for pair in sorted.windows(2) {
        let left_edge = pair[0].0 + pair[0].1;
        let right_edge = pair[1].0;
        xs.push(Twip((left_edge + right_edge) / 2));
    }
    xs
}

/// Measures the stacked height of a contiguous slice of atoms within a single column.
/// Top-of-column `space_before` is collapsed to zero matching ECMA-376 column auto-wrap rules.
pub(crate) fn measure_column_slice_height(slice: &[ColumnFlowAtom]) -> i32 {
    let mut h = 0i32;
    for (idx, a) in slice.iter().enumerate() {
        if idx > 0 {
            h += a.space_before_twip.max(0);
        }
        h += a.height_twip.max(0);
    }
    h
}

fn try_pack_columns_within_limit(
    atoms: &[ColumnFlowAtom],
    k: usize,
    limit: i32,
) -> Option<Vec<usize>> {
    let mut bounds = Vec::with_capacity(k + 1);
    bounds.push(0);
    let (mut col, mut cur_h, mut idx) = (0usize, 0i32, 0usize);
    while idx < atoms.len() {
        let a = &atoms[idx];
        let is_start = idx == bounds[col];
        let add_h = if is_start {
            a.height_twip
        } else {
            a.space_before_twip.max(0) + a.height_twip
        };
        if !is_start && (a.forced_column_break_before || cur_h + add_h > limit) {
            let mut brk = idx;
            if !a.forced_column_break_before
                && brk > bounds[col] + 1
                && atoms[brk - 1].keep_with_next
            {
                brk -= 1;
            }
            col += 1;
            if col >= k {
                return None;
            }
            bounds.push(brk);
            cur_h = 0;
            idx = brk;
            continue;
        }
        cur_h += add_h;
        idx += 1;
    }
    while bounds.len() <= k {
        bounds.push(atoms.len());
    }
    Some(bounds)
}

fn pack_columns_for_limit(atoms: &[ColumnFlowAtom], k: usize, limit: i32) -> Vec<usize> {
    if let Some(b) = try_pack_columns_within_limit(atoms, k, limit) {
        return b;
    }
    let mut bounds = Vec::with_capacity(k + 1);
    bounds.push(0);
    let step = atoms.len().div_ceil(k);
    for c in 1..k {
        bounds.push((c * step).min(atoms.len()));
    }
    bounds.push(atoms.len());
    bounds
}

fn build_plan_from_forced_breaks(
    atoms: &[ColumnFlowAtom],
    k: usize,
    forced_breaks: &[usize],
) -> BalancedColumnPlan {
    let mut bounds = Vec::with_capacity(k + 1);
    bounds.push(0);
    for &b in forced_breaks.iter().take(k - 1) {
        bounds.push(b.min(atoms.len()));
    }
    while bounds.len() <= k {
        bounds.push(atoms.len());
    }
    finalize_balanced_plan(atoms, k, bounds)
}

fn finalize_balanced_plan(
    atoms: &[ColumnFlowAtom],
    k: usize,
    mut bounds: Vec<usize>,
) -> BalancedColumnPlan {
    bounds.truncate(k + 1);
    while bounds.len() <= k {
        bounds.push(atoms.len());
    }
    bounds[k] = atoms.len();

    let mut heights = Vec::with_capacity(k);
    let mut max_h = 0i32;
    for c in 0..k {
        let s = bounds[c].min(atoms.len());
        let e = bounds[c + 1].min(atoms.len()).max(s);
        let h = measure_column_slice_height(&atoms[s..e]);
        if h > max_h {
            max_h = h;
        }
        heights.push(h);
    }

    BalancedColumnPlan {
        column_boundaries: bounds,
        column_heights_twip: heights,
        max_column_height_twip: max_h,
    }
}
