// SPDX-License-Identifier: MIT OR Apache-2.0

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnchorWrapKind {
    None,
    TopAndBottom,
    Square,
    Tight,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlacedAnchorObstacle {
    pub x0_twip: i32,
    pub y0_twip: i32,
    pub x1_twip: i32,
    pub y1_twip: i32,
    pub pad_x_twip: i32,
    pub pad_y_twip: i32,
    pub wrap: AnchorWrapKind,
    pub allow_overlap: bool,
}

pub(crate) fn resolve_non_overlapping_anchor_y(
    proposed_y_twip: i32,
    height_twip: i32,
    x0_twip: i32,
    x1_twip: i32,
    allow_overlap: bool,
    existing: &[PlacedAnchorObstacle],
) -> i32 {
    if allow_overlap {
        return proposed_y_twip;
    }
    let mut y = proposed_y_twip;
    for obs in existing {
        if obs.allow_overlap {
            continue;
        }
        let x_overlaps =
            x0_twip < (obs.x1_twip + obs.pad_x_twip) && x1_twip > (obs.x0_twip - obs.pad_x_twip);
        if x_overlaps
            && y < (obs.y1_twip + obs.pad_y_twip)
            && (y + height_twip) > (obs.y0_twip - obs.pad_y_twip)
        {
            y = obs.y1_twip + obs.pad_y_twip;
        }
    }
    y
}

pub(crate) fn available_horizontal_bands(
    col_x0_twip: i32,
    col_x1_twip: i32,
    band_y0_twip: i32,
    band_y1_twip: i32,
    obstacles: &[PlacedAnchorObstacle],
) -> Vec<(i32, i32)> {
    let mut intervals = vec![(col_x0_twip, col_x1_twip)];
    for obs in obstacles {
        if obs.wrap == AnchorWrapKind::None {
            continue;
        }
        let oy0 = obs.y0_twip - obs.pad_y_twip;
        let oy1 = obs.y1_twip + obs.pad_y_twip;
        if band_y1_twip <= oy0 || band_y0_twip >= oy1 {
            continue;
        }
        if obs.wrap == AnchorWrapKind::TopAndBottom {
            return Vec::new();
        }
        let cut0 = obs.x0_twip - obs.pad_x_twip;
        let cut1 = obs.x1_twip + obs.pad_x_twip;
        let mut next = Vec::new();
        for (a, b) in intervals {
            if cut1 <= a || cut0 >= b {
                next.push((a, b));
            } else {
                if cut0 - a >= 360 {
                    next.push((a, cut0));
                }
                if b - cut1 >= 360 {
                    next.push((cut1, b));
                }
            }
        }
        intervals = next;
    }
    intervals
}
