// SPDX-License-Identifier: MIT OR Apache-2.0

pub(crate) fn distribute_vmerge_heights(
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
