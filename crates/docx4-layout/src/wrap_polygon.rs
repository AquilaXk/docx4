// SPDX-License-Identifier: MIT OR Apache-2.0

use docx4_units::{AabbTwip, PointTwip, Twip};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WrapSidePolicy {
    BothSides,
    LeftOnly,
    RightOnly,
    LargestSide,
}

impl WrapSidePolicy {
    pub fn from_ooxml(raw: &str) -> Self {
        match raw.trim() {
            "left" => Self::LeftOnly,
            "right" => Self::RightOnly,
            "largest" => Self::LargestSide,
            _ => Self::BothSides,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WrapPolygon21600 {
    pub vertices: Vec<(i32, i32)>,
}

impl WrapPolygon21600 {
    pub(crate) fn unit_square() -> Self {
        Self {
            vertices: vec![(0, 0), (21_600, 0), (21_600, 21_600), (0, 21_600)],
        }
    }

    pub fn to_page_twips(&self, dest_aabb: AabbTwip) -> Vec<PointTwip> {
        let w = (dest_aabb.max_x.0 - dest_aabb.min_x.0).max(1) as i64;
        let h = (dest_aabb.max_y.0 - dest_aabb.min_y.0).max(1) as i64;
        self.vertices
            .iter()
            .map(|&(ux, uy)| {
                let px = dest_aabb.min_x.0 + (((ux as i64) * w + 10_800) / 21_600) as i32;
                let py = dest_aabb.min_y.0 + (((uy as i64) * h + 10_800) / 21_600) as i32;
                PointTwip::new(px, py)
            })
            .collect()
    }
}

pub fn compute_alpha_convex_hull_21600(
    rgba: &[u8],
    width: u32,
    height: u32,
    alpha_threshold: u8,
) -> WrapPolygon21600 {
    if width == 0 || height == 0 || rgba.len() < (width as usize) * (height as usize) * 4 {
        return WrapPolygon21600::unit_square();
    }
    let mut pts: Vec<(i64, i64)> = Vec::new();
    let step_y = (height / 64).max(1);
    let step_x = (width / 64).max(1);
    let mut y = 0u32;
    while y < height {
        let mut first_x: Option<u32> = None;
        let mut last_x: Option<u32> = None;
        let mut x = 0u32;
        while x < width {
            let idx = ((y * width + x) as usize) * 4 + 3;
            if rgba[idx] >= alpha_threshold {
                if first_x.is_none() {
                    first_x = Some(x);
                }
                last_x = Some(x);
            }
            x += step_x;
        }
        if let (Some(fx), Some(lx)) = (first_x, last_x) {
            let ny = ((y as i64) * 21_600) / (height.max(1) as i64);
            let nfx = ((fx as i64) * 21_600) / (width.max(1) as i64);
            let nlx = (((lx + step_x).min(width) as i64) * 21_600) / (width.max(1) as i64);
            pts.push((nfx, ny));
            if nlx != nfx {
                pts.push((nlx, ny));
            }
        }
        y += step_y;
    }
    if pts.len() < 3 {
        return WrapPolygon21600::unit_square();
    }
    pts.sort_unstable();
    pts.dedup();
    let cross = |o: (i64, i64), a: (i64, i64), b: (i64, i64)| -> i64 {
        (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0)
    };
    let mut lower: Vec<(i64, i64)> = Vec::new();
    for &p in &pts {
        while lower.len() >= 2 && cross(lower[lower.len() - 2], lower[lower.len() - 1], p) <= 0 {
            lower.pop();
        }
        lower.push(p);
    }
    let mut upper: Vec<(i64, i64)> = Vec::new();
    for &p in pts.iter().rev() {
        while upper.len() >= 2 && cross(upper[upper.len() - 2], upper[upper.len() - 1], p) <= 0 {
            upper.pop();
        }
        upper.push(p);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    WrapPolygon21600 {
        vertices: lower
            .into_iter()
            .map(|(x, y)| (x as i32, y as i32))
            .collect(),
    }
}

pub fn polygon_band_horizontal_span(
    poly: &[PointTwip],
    band_top: Twip,
    band_bottom: Twip,
    pad_left: Twip,
    pad_right: Twip,
) -> Option<(Twip, Twip)> {
    if poly.len() < 3 || band_bottom.0 <= band_top.0 {
        return None;
    }
    let mut min_x = i32::MAX;
    let mut max_x = i32::MIN;
    let samples = [
        band_top.0,
        band_top.0 + (band_bottom.0 - band_top.0) / 2,
        band_bottom.0,
    ];
    for &p in poly {
        if p.y.0 >= band_top.0 && p.y.0 <= band_bottom.0 {
            min_x = min_x.min(p.x.0);
            max_x = max_x.max(p.x.0);
        }
    }
    let n = poly.len();
    for &sy in &samples {
        for i in 0..n {
            let a = poly[i];
            let b = poly[(i + 1) % n];
            let (y0, y1) = (a.y.0.min(b.y.0), a.y.0.max(b.y.0));
            if sy >= y0 && sy <= y1 {
                if a.y.0 == b.y.0 {
                    min_x = min_x.min(a.x.0.min(b.x.0));
                    max_x = max_x.max(a.x.0.max(b.x.0));
                } else {
                    let t_num = (sy - a.y.0) as i64;
                    let t_den = (b.y.0 - a.y.0) as i64;
                    let ix = a.x.0 + (((b.x.0 - a.x.0) as i64 * t_num) / t_den) as i32;
                    min_x = min_x.min(ix);
                    max_x = max_x.max(ix);
                }
            }
        }
    }
    if min_x <= max_x {
        Some((
            Twip(min_x - pad_left.0.max(0)),
            Twip(max_x + pad_right.0.max(0)),
        ))
    } else {
        None
    }
}

pub fn available_text_segments_around_obstacle(
    col_left: Twip,
    col_right: Twip,
    obs_left: Twip,
    obs_right: Twip,
    policy: WrapSidePolicy,
    min_usable_width: Twip,
) -> Vec<(Twip, Twip)> {
    if obs_right.0 <= col_left.0 || obs_left.0 >= col_right.0 {
        return vec![(col_left, col_right)];
    }
    let left_seg = (col_left, Twip(obs_left.0.clamp(col_left.0, col_right.0)));
    let right_seg = (Twip(obs_right.0.clamp(col_left.0, col_right.0)), col_right);
    let lw = left_seg.1 .0 - left_seg.0 .0;
    let rw = right_seg.1 .0 - right_seg.0 .0;
    let min_w = min_usable_width.0.max(120);

    let mut out = Vec::new();
    match policy {
        WrapSidePolicy::BothSides => {
            if lw >= min_w {
                out.push(left_seg);
            }
            if rw >= min_w {
                out.push(right_seg);
            }
        }
        WrapSidePolicy::LeftOnly => {
            if lw >= min_w {
                out.push(left_seg);
            }
        }
        WrapSidePolicy::RightOnly => {
            if rw >= min_w {
                out.push(right_seg);
            }
        }
        WrapSidePolicy::LargestSide => {
            if lw >= rw && lw >= min_w {
                out.push(left_seg);
            } else if rw >= min_w {
                out.push(right_seg);
            }
        }
    }
    out
}

pub fn resolve_non_overlapping_anchor_box(
    mut candidate: AabbTwip,
    allow_overlap: bool,
    placed_obstacles: &[AabbTwip],
    page_bottom_limit: Twip,
) -> AabbTwip {
    if allow_overlap {
        return candidate;
    }
    let h = candidate.max_y.0 - candidate.min_y.0;
    for _ in 0..32 {
        let mut collided = None;
        for obs in placed_obstacles {
            let x_overlap = candidate.min_x.0 < obs.max_x.0 && candidate.max_x.0 > obs.min_x.0;
            let y_overlap = candidate.min_y.0 < obs.max_y.0 && candidate.max_y.0 > obs.min_y.0;
            if x_overlap && y_overlap {
                collided = Some(*obs);
                break;
            }
        }
        match collided {
            Some(obs) => {
                let next_top = obs.max_y.0 + 20;
                if next_top + h > page_bottom_limit.0 {
                    candidate.min_y = Twip((page_bottom_limit.0 - h).max(candidate.min_y.0));
                    candidate.max_y = Twip(candidate.min_y.0 + h);
                    break;
                }
                candidate.min_y = Twip(next_top);
                candidate.max_y = Twip(next_top + h);
            }
            None => break,
        }
    }
    candidate
}
