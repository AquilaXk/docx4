// SPDX-License-Identifier: MIT OR Apache-2.0

use docx4_units::Twip;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KpItem {
    Box {
        width: Twip,
        token_index: usize,
    },
    Glue {
        width: Twip,
        stretch: Twip,
        shrink: Twip,
    },
    Penalty {
        width: Twip,
        penalty: i64,
        flagged_hyphen: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OptimalParagraphPlan {
    pub break_item_indices: Vec<usize>,
    pub total_demerits: i64,
}

pub const KP_INF_PENALTY: i64 = 10_000;
pub const KP_FORCED_BREAK: i64 = -10_000;

pub fn solve_knuth_plass_breaks(
    items: &[KpItem],
    line_widths: &[Twip],
    hyphen_demerit: i64,
) -> OptimalParagraphPlan {
    let n = items.len();
    if n == 0 {
        return OptimalParagraphPlan {
            break_item_indices: Vec::new(),
            total_demerits: 0,
        };
    }

    let default_w = line_widths.last().copied().unwrap_or(Twip(9360)).0.max(240);
    let mut best_cost = vec![i64::MAX / 4; n + 1];
    let mut best_prev = vec![0usize; n + 1];
    let mut best_line_no = vec![0usize; n + 1];
    let mut best_flagged = vec![false; n + 1];
    best_cost[0] = 0;

    for i in 0..n {
        if best_cost[i] >= i64::MAX / 8 {
            continue;
        }
        if i > 0 {
            let valid_anchor = match &items[i] {
                KpItem::Glue { .. } => true,
                KpItem::Penalty { penalty, .. } => *penalty < KP_INF_PENALTY,
                KpItem::Box { .. } => false,
            };
            if !valid_anchor {
                continue;
            }
        }

        let line_idx = best_line_no[i];
        let target_w = line_widths
            .get(line_idx)
            .map(|w| w.0.max(240))
            .unwrap_or(default_w);

        let mut start_j = i;
        if i > 0 {
            start_j += 1;
            while start_j < n && matches!(items[start_j], KpItem::Glue { .. }) {
                start_j += 1;
            }
        }

        let mut sum_w = 0i64;
        let mut sum_stretch = 0i64;
        let mut sum_shrink = 0i64;

        for j in start_j..n {
            match &items[j] {
                KpItem::Box { width, .. } => {
                    sum_w += width.0 as i64;
                }
                KpItem::Glue {
                    width,
                    stretch,
                    shrink,
                } => {
                    if j > start_j {
                        let dem = evaluate_line_demerits(
                            sum_w,
                            sum_stretch,
                            sum_shrink,
                            target_w as i64,
                            0,
                            false,
                            best_flagged[i],
                            hyphen_demerit,
                        );
                        if let Some(d) = dem {
                            let cand = best_cost[i].saturating_add(d);
                            if cand < best_cost[j] {
                                best_cost[j] = cand;
                                best_prev[j] = i;
                                best_line_no[j] = line_idx + 1;
                                best_flagged[j] = false;
                            }
                        }
                    }
                    sum_w += width.0 as i64;
                    sum_stretch += stretch.0 as i64;
                    sum_shrink += shrink.0 as i64;
                }
                KpItem::Penalty {
                    width,
                    penalty,
                    flagged_hyphen,
                } => {
                    if *penalty < KP_INF_PENALTY {
                        let eff_w = sum_w + (width.0 as i64);
                        let dem = evaluate_line_demerits(
                            eff_w,
                            sum_stretch,
                            sum_shrink,
                            target_w as i64,
                            *penalty,
                            *flagged_hyphen,
                            best_flagged[i],
                            hyphen_demerit,
                        );
                        if let Some(d) = dem {
                            let dest = if j + 1 == n { n } else { j };
                            let cand = best_cost[i].saturating_add(d);
                            if cand < best_cost[dest] {
                                best_cost[dest] = cand;
                                best_prev[dest] = i;
                                best_line_no[dest] = line_idx + 1;
                                best_flagged[dest] = *flagged_hyphen;
                            }
                        }
                        if *penalty <= KP_FORCED_BREAK {
                            break;
                        }
                    }
                }
            }
            if sum_w - sum_shrink > (target_w as i64) && best_cost[n] < i64::MAX / 8 {
                break;
            }
        }

        let tail_dem = ((target_w as i64 - sum_w).max(0)).pow(2) / 100;
        let cand_end = best_cost[i].saturating_add(tail_dem);
        if sum_w - sum_shrink <= (target_w as i64) && cand_end < best_cost[n] {
            best_cost[n] = cand_end;
            best_prev[n] = i;
            best_line_no[n] = line_idx + 1;
            best_flagged[n] = false;
        }
    }

    let mut breaks = Vec::new();
    let mut cur = n;
    while cur > 0 {
        breaks.push(cur);
        cur = best_prev[cur];
    }
    breaks.reverse();
    OptimalParagraphPlan {
        break_item_indices: breaks,
        total_demerits: best_cost[n],
    }
}

#[allow(clippy::too_many_arguments)]
fn evaluate_line_demerits(
    actual_w: i64,
    stretch: i64,
    shrink: i64,
    target_w: i64,
    penalty: i64,
    flagged: bool,
    prev_flagged: bool,
    hyphen_demerit: i64,
) -> Option<i64> {
    let diff = target_w - actual_w;
    let ratio = if diff == 0 {
        0.0
    } else if diff > 0 {
        if stretch <= 0 {
            if penalty <= KP_FORCED_BREAK {
                0.0
            } else {
                return None;
            }
        } else {
            (diff as f64) / (stretch as f64)
        }
    } else {
        let need_shrink = -diff;
        if need_shrink > shrink {
            return None;
        }
        -(need_shrink as f64) / (shrink.max(1) as f64)
    };

    if ratio < -1.0 || (ratio > 4.0 && penalty > KP_FORCED_BREAK) {
        return None;
    }
    let badness = (100.0 * ratio.abs().powi(3)).round() as i64;
    let base = (10 + badness + penalty.max(0)).pow(2);
    let double_hyph = if flagged && prev_flagged {
        hyphen_demerit
    } else {
        0
    };
    Some(base + double_hyph)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CellBorderCandidate {
    pub is_nil: bool,
    pub is_none: bool,
    pub width_eighth_pt: u32,
    pub style_priority: u8,
    pub origin_priority: u8,
    pub color_hex: String,
}

pub fn resolve_shared_table_border_winner<'a>(
    a: &'a CellBorderCandidate,
    b: &'a CellBorderCandidate,
) -> &'a CellBorderCandidate {
    if a.is_nil {
        return b;
    }
    if b.is_nil {
        return a;
    }
    if a.is_none != b.is_none {
        return if a.is_none { b } else { a };
    }
    if a.width_eighth_pt != b.width_eighth_pt {
        return if a.width_eighth_pt > b.width_eighth_pt {
            a
        } else {
            b
        };
    }
    if a.style_priority != b.style_priority {
        return if a.style_priority > b.style_priority {
            a
        } else {
            b
        };
    }
    if a.origin_priority >= b.origin_priority {
        a
    } else {
        b
    }
}
