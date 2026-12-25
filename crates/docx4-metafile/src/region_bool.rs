// SPDX-License-Identifier: MIT OR Apache-2.0
//! Analytical Y-X banded scanline clip region engine (`ScanRegion`) implementing GDI `HRGN`
//! construction (rect, rounded rect, ellipse, EvenOdd/NonZero polygon) and O(N+M) boolean algebra.

use crate::{FillRule, MetafileError, PointF, RectF};

/// Maximum horizontal spans allowed inside a single `ScanRegion` (Fail-Closed DoS cap).
pub const MAX_REGION_SPANS: usize = 200_000;

/// Half-open horizontal span `[x0, x1)` within a `YBand`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct XSpan {
    pub x0: i32,
    pub x1: i32,
}

/// Half-open vertical band `[y0, y1)` holding sorted, disjoint, non-adjacent `XSpan` intervals.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct YBand {
    pub y0: i32,
    pub y1: i32,
    pub spans: Vec<XSpan>,
}

/// GDI `CombineRgn` / `SelectClipRgn` boolean set operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegionOp {
    Union,
    Intersect,
    Diff,
    Xor,
    Copy,
}

/// Canonical Y-X banded integer scanline region with adjacent-band coalescing.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ScanRegion {
    bands: Vec<YBand>,
}

impl ScanRegion {
    /// Returns an empty region covering zero area.
    pub fn empty() -> Self {
        Self { bands: Vec::new() }
    }

    /// Creates a rectangular region from integer half-open coordinates `[left, right) x [top, bottom)`.
    pub fn from_rect_i32(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        let (x0, x1) = (left.min(right), left.max(right));
        let (y0, y1) = (top.min(bottom), top.max(bottom));
        if x0 >= x1 || y0 >= y1 {
            return Self::empty();
        }
        Self {
            bands: vec![YBand {
                y0,
                y1,
                spans: vec![XSpan { x0, x1 }],
            }],
        }
    }

    /// Creates a rectangular region from a `RectF` rounded to pixel boundaries.
    pub(crate) fn from_rect_f(rect: RectF) -> Self {
        let n = rect.normalized();
        Self::from_rect_i32(
            n.left.floor() as i32,
            n.top.floor() as i32,
            n.right.ceil() as i32,
            n.bottom.ceil() as i32,
        )
    }

    /// Creates an elliptical scanline region bounded by `rect`.
    pub fn from_ellipse(rect: RectF) -> Result<Self, MetafileError> {
        let n = rect.normalized();
        let rx = (n.right - n.left) * 0.5;
        let ry = (n.bottom - n.top) * 0.5;
        if rx <= 0.0 || ry <= 0.0 {
            return Ok(Self::empty());
        }
        let cx = n.left + rx;
        let cy = n.top + ry;
        let y_start = n.top.floor() as i32;
        let y_end = n.bottom.ceil() as i32;
        if (y_end - y_start) as usize > MAX_REGION_SPANS {
            return Err(MetafileError::PointLimitExceeded {
                count: (y_end - y_start) as usize,
                max: MAX_REGION_SPANS,
            });
        }
        let mut bands = Vec::new();
        for y in y_start..y_end {
            let dy = ((y as f32) + 0.5 - cy) / ry;
            let inside = 1.0 - dy * dy;
            if inside <= 0.0 {
                continue;
            }
            let half_w = rx * inside.sqrt();
            let x0 = (cx - half_w).round() as i32;
            let x1 = (cx + half_w).round() as i32;
            if x1 > x0 {
                push_or_coalesce_band(&mut bands, y, y + 1, vec![XSpan { x0, x1 }]);
            }
        }
        Ok(Self { bands })
    }

    /// Creates a rounded-rectangle scanline region with corner radii `(rx, ry)`.
    pub fn from_rounded_rect(rect: RectF, rx: f32, ry: f32) -> Result<Self, MetafileError> {
        let n = rect.normalized();
        let crx = rx.abs().min((n.right - n.left) * 0.5);
        let cry = ry.abs().min((n.bottom - n.top) * 0.5);
        if crx < 0.5 || cry < 0.5 {
            return Ok(Self::from_rect_f(n));
        }
        let y_start = n.top.floor() as i32;
        let y_end = n.bottom.ceil() as i32;
        if (y_end - y_start) as usize > MAX_REGION_SPANS {
            return Err(MetafileError::PointLimitExceeded {
                count: (y_end - y_start) as usize,
                max: MAX_REGION_SPANS,
            });
        }
        let mut bands = Vec::new();
        for y in y_start..y_end {
            let yc = (y as f32) + 0.5;
            let inset = rounded_rect_x_inset(yc, n.top, n.bottom, crx, cry);
            let x0 = (n.left + inset).round() as i32;
            let x1 = (n.right - inset).round() as i32;
            if x1 > x0 {
                push_or_coalesce_band(&mut bands, y, y + 1, vec![XSpan { x0, x1 }]);
            }
        }
        Ok(Self { bands })
    }

    /// Scan-converts one or more polygon rings into a `ScanRegion` using `EvenOdd` or `NonZeroWinding`.
    pub fn from_polygons(
        rings: &[Vec<PointF>],
        fill_rule: FillRule,
    ) -> Result<Self, MetafileError> {
        let edges = build_region_edges(rings);
        if edges.is_empty() {
            return Ok(Self::empty());
        }
        let (min_y, max_y) = edge_y_bounds(&edges);
        if (max_y - min_y) as usize > MAX_REGION_SPANS {
            return Err(MetafileError::PointLimitExceeded {
                count: (max_y - min_y) as usize,
                max: MAX_REGION_SPANS,
            });
        }
        let mut bands = Vec::new();
        let mut total_spans = 0usize;
        let mut crossings = Vec::new();
        for y in min_y..max_y {
            let yf = (y as f32) + 0.5;
            collect_edge_crossings(&edges, yf, &mut crossings);
            let spans = crossings_to_spans(&crossings, fill_rule);
            if !spans.is_empty() {
                total_spans += spans.len();
                if total_spans > MAX_REGION_SPANS {
                    return Err(MetafileError::PointLimitExceeded {
                        count: total_spans,
                        max: MAX_REGION_SPANS,
                    });
                }
                push_or_coalesce_band(&mut bands, y, y + 1, spans);
            }
        }
        Ok(Self { bands })
    }

    /// Combines `self` and `other` via `RegionOp` in O(N+M) sweep-line band merge.
    pub fn combine(&self, other: &Self, op: RegionOp) -> Result<Self, MetafileError> {
        if op == RegionOp::Copy {
            return Ok(other.clone());
        }
        let y_coords = collect_merged_y_coords(&self.bands, &other.bands);
        if y_coords.len() < 2 {
            return Ok(Self::empty());
        }
        let mut bands = Vec::new();
        let mut ia = 0usize;
        let mut ib = 0usize;
        let mut total_spans = 0usize;
        for w in y_coords.windows(2) {
            let (y0, y1) = (w[0], w[1]);
            if y0 >= y1 {
                continue;
            }
            while ia < self.bands.len() && self.bands[ia].y1 <= y0 {
                ia += 1;
            }
            while ib < other.bands.len() && other.bands[ib].y1 <= y0 {
                ib += 1;
            }
            let sa = active_spans_at(&self.bands, ia, y0);
            let sb = active_spans_at(&other.bands, ib, y0);
            let merged = combine_x_spans(sa, sb, op);
            if !merged.is_empty() {
                total_spans += merged.len();
                if total_spans > MAX_REGION_SPANS {
                    return Err(MetafileError::PointLimitExceeded {
                        count: total_spans,
                        max: MAX_REGION_SPANS,
                    });
                }
                push_or_coalesce_band(&mut bands, y0, y1, merged);
            }
        }
        Ok(Self { bands })
    }

    /// Returns true if the region contains no covered pixels.
    pub fn is_empty(&self) -> bool {
        self.bands.is_empty()
    }

    /// Returns the read-only slice of canonical Y-bands.
    pub fn bands(&self) -> &[YBand] {
        &self.bands
    }

    /// Tests whether integer pixel `(x, y)` lies inside the region in O(log B + log S).
    pub fn contains_point(&self, x: i32, y: i32) -> bool {
        let Ok(bi) = self.bands.binary_search_by(|b| {
            if y < b.y0 {
                std::cmp::Ordering::Greater
            } else if y >= b.y1 {
                std::cmp::Ordering::Less
            } else {
                std::cmp::Ordering::Equal
            }
        }) else {
            return false;
        };
        self.bands[bi]
            .spans
            .binary_search_by(|s| {
                if x < s.x0 {
                    std::cmp::Ordering::Greater
                } else if x >= s.x1 {
                    std::cmp::Ordering::Less
                } else {
                    std::cmp::Ordering::Equal
                }
            })
            .is_ok()
    }

    /// Tests whether any part of half-open integer rect `[x0, x1) x [y0, y1)` overlaps the region.
    pub fn intersects_rect(&self, x0: i32, y0: i32, x1: i32, y1: i32) -> bool {
        if x0 >= x1 || y0 >= y1 {
            return false;
        }
        for band in &self.bands {
            if band.y1 <= y0 {
                continue;
            }
            if band.y0 >= y1 {
                break;
            }
            for span in &band.spans {
                if span.x1 > x0 && span.x0 < x1 {
                    return true;
                }
            }
        }
        false
    }

    /// Returns the tight bounding box `(x0, y0, x1, y1)` of the region, or `None` if empty.
    pub fn bounds(&self) -> Option<(i32, i32, i32, i32)> {
        let first = self.bands.first()?;
        let last = self.bands.last()?;
        let mut min_x = i32::MAX;
        let mut max_x = i32::MIN;
        for b in &self.bands {
            if let Some(s) = b.spans.first() {
                min_x = min_x.min(s.x0);
            }
            if let Some(s) = b.spans.last() {
                max_x = max_x.max(s.x1);
            }
        }
        if min_x < max_x {
            Some((min_x, first.y0, max_x, last.y1))
        } else {
            None
        }
    }

    /// Returns total integer pixel area covered by the region.
    pub fn area(&self) -> u64 {
        let mut acc = 0u64;
        for b in &self.bands {
            let h = (b.y1 - b.y0).max(0) as u64;
            for s in &b.spans {
                let w = (s.x1 - s.x0).max(0) as u64;
                acc = acc.saturating_add(w.saturating_mul(h));
            }
        }
        acc
    }

    /// Returns a translated copy shifted by `(dx, dy)`.
    pub fn translated(&self, dx: i32, dy: i32) -> Self {
        let bands = self
            .bands
            .iter()
            .map(|b| YBand {
                y0: b.y0.saturating_add(dy),
                y1: b.y1.saturating_add(dy),
                spans: b
                    .spans
                    .iter()
                    .map(|s| XSpan {
                        x0: s.x0.saturating_add(dx),
                        x1: s.x1.saturating_add(dx),
                    })
                    .collect(),
            })
            .collect();
        Self { bands }
    }
}

fn rounded_rect_x_inset(yc: f32, top: f32, bottom: f32, rx: f32, ry: f32) -> f32 {
    if yc < top + ry {
        let dy = (top + ry - yc) / ry;
        rx * (1.0 - (1.0 - dy * dy).max(0.0).sqrt())
    } else if yc > bottom - ry {
        let dy = (yc - (bottom - ry)) / ry;
        rx * (1.0 - (1.0 - dy * dy).max(0.0).sqrt())
    } else {
        0.0
    }
}

fn push_or_coalesce_band(bands: &mut Vec<YBand>, y0: i32, y1: i32, spans: Vec<XSpan>) {
    if let Some(last) = bands.last_mut() {
        if last.y1 == y0 && last.spans == spans {
            last.y1 = y1;
            return;
        }
    }
    bands.push(YBand { y0, y1, spans });
}

fn collect_merged_y_coords(a: &[YBand], b: &[YBand]) -> Vec<i32> {
    let mut ys = Vec::with_capacity((a.len() + b.len()) * 2);
    for band in a {
        ys.push(band.y0);
        ys.push(band.y1);
    }
    for band in b {
        ys.push(band.y0);
        ys.push(band.y1);
    }
    ys.sort_unstable();
    ys.dedup();
    ys
}

fn active_spans_at(bands: &[YBand], idx: usize, y0: i32) -> &[XSpan] {
    match bands.get(idx) {
        Some(b) if b.y0 <= y0 && b.y1 > y0 => &b.spans,
        _ => &[],
    }
}

fn combine_x_spans(sa: &[XSpan], sb: &[XSpan], op: RegionOp) -> Vec<XSpan> {
    let mut events = Vec::with_capacity((sa.len() + sb.len()) * 2);
    for s in sa {
        events.push((s.x0, 1i8, 0i8));
        events.push((s.x1, -1i8, 0i8));
    }
    for s in sb {
        events.push((s.x0, 0i8, 1i8));
        events.push((s.x1, 0i8, -1i8));
    }
    events.sort_unstable_by_key(|e| e.0);
    let mut out: Vec<XSpan> = Vec::new();
    let mut in_a = 0i32;
    let mut in_b = 0i32;
    let mut i = 0usize;
    let mut active_start: Option<i32> = None;
    while i < events.len() {
        let x = events[i].0;
        while i < events.len() && events[i].0 == x {
            in_a += events[i].1 as i32;
            in_b += events[i].2 as i32;
            i += 1;
        }
        let inside = eval_region_op_bool(in_a > 0, in_b > 0, op);
        match (active_start, inside) {
            (None, true) => active_start = Some(x),
            (Some(x0), false) => {
                if x > x0 {
                    out.push(XSpan { x0, x1: x });
                }
                active_start = None;
            }
            _ => {}
        }
    }
    out
}

#[inline]
fn eval_region_op_bool(a: bool, b: bool, op: RegionOp) -> bool {
    match op {
        RegionOp::Union => a || b,
        RegionOp::Intersect => a && b,
        RegionOp::Diff => a && !b,
        RegionOp::Xor => a ^ b,
        RegionOp::Copy => b,
    }
}

struct RegionEdge {
    y_min: f32,
    y_max: f32,
    x0: f32,
    y0: f32,
    inv_slope: f32,
    dir: i32,
}

fn build_region_edges(rings: &[Vec<PointF>]) -> Vec<RegionEdge> {
    let mut edges = Vec::new();
    for poly in rings {
        if poly.len() < 3 {
            continue;
        }
        for i in 0..poly.len() {
            let a = poly[i];
            let b = poly[(i + 1) % poly.len()];
            if (a.y - b.y).abs() < 1e-6 {
                continue;
            }
            let (p0, p1, dir) = if a.y < b.y { (a, b, 1) } else { (b, a, -1) };
            edges.push(RegionEdge {
                y_min: p0.y,
                y_max: p1.y,
                x0: p0.x,
                y0: p0.y,
                inv_slope: (p1.x - p0.x) / (p1.y - p0.y),
                dir,
            });
        }
    }
    edges
}

fn edge_y_bounds(edges: &[RegionEdge]) -> (i32, i32) {
    let mut min_y = f32::INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for e in edges {
        min_y = min_y.min(e.y_min);
        max_y = max_y.max(e.y_max);
    }
    (min_y.floor() as i32, max_y.ceil() as i32)
}

fn collect_edge_crossings(edges: &[RegionEdge], y: f32, out: &mut Vec<(f32, i32)>) {
    out.clear();
    for e in edges {
        if y >= e.y_min && y < e.y_max {
            out.push((e.x0 + (y - e.y0) * e.inv_slope, e.dir));
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
}

fn crossings_to_spans(crossings: &[(f32, i32)], fill_rule: FillRule) -> Vec<XSpan> {
    let mut spans: Vec<XSpan> = Vec::new();
    let mut winding = 0i32;
    for pair in crossings.windows(2) {
        winding += pair[0].1;
        let inside = match fill_rule {
            FillRule::EvenOdd => (winding & 1) != 0,
            FillRule::NonZeroWinding => winding != 0,
        };
        if !inside {
            continue;
        }
        let x0 = pair[0].0.round() as i32;
        let x1 = pair[1].0.round() as i32;
        if x1 <= x0 {
            continue;
        }
        if let Some(last) = spans.last_mut() {
            if last.x1 >= x0 {
                last.x1 = last.x1.max(x1);
                continue;
            }
        }
        spans.push(XSpan { x0, x1 });
    }
    spans
}
