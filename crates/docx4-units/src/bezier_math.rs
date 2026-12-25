// SPDX-License-Identifier: MIT OR Apache-2.0
//! Quadratic/cubic Bezier arc-length parameterization, analytic extrema,
//! curve-curve & curve-segment intersection, and nearest-point projection.

use crate::bezier_clip::{CubicBezier2F, Point2F};

const GAUSS5_NODES: [f64; 5] = [
    -0.906_179_845_938_664,
    -0.538_469_310_105_683_1,
    0.0,
    0.538_469_310_105_683_1,
    0.906_179_845_938_664,
];

const GAUSS5_WEIGHTS: [f64; 5] = [
    0.236_926_885_056_189_1,
    0.478_628_670_499_366_5,
    0.568_888_888_888_888_9,
    0.478_628_670_499_366_5,
    0.236_926_885_056_189_1,
];

/// Explicit quadratic Bezier curve with closed-form extrema and arc-length evaluation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct QuadBezier2F {
    pub p0: Point2F,
    pub p1: Point2F,
    pub p2: Point2F,
}

impl QuadBezier2F {
    /// Evaluates the curve at parameter `t` in `[0, 1]`.
    pub fn eval(self, t: f64) -> Point2F {
        let u = 1.0 - t;
        Point2F::new(
            u * u * self.p0.x + 2.0 * u * t * self.p1.x + t * t * self.p2.x,
            u * u * self.p0.y + 2.0 * u * t * self.p1.y + t * t * self.p2.y,
        )
    }

    /// Evaluates the first derivative vector `B'(t)`.
    pub fn derivative(self, t: f64) -> Point2F {
        let a = self.p1.sub(self.p0).scale(2.0 * (1.0 - t));
        let b = self.p2.sub(self.p1).scale(2.0 * t);
        a.add(b)
    }

    /// Splits this quadratic curve at parameter `t` via de Casteljau's algorithm.
    pub fn split_at(self, t: f64) -> (Self, Self) {
        let q0 = self.p0.lerp(self.p1, t);
        let q1 = self.p1.lerp(self.p2, t);
        let mid = q0.lerp(q1, t);
        (
            Self {
                p0: self.p0,
                p1: q0,
                p2: mid,
            },
            Self {
                p0: mid,
                p1: q1,
                p2: self.p2,
            },
        )
    }

    /// Computes exact axis-aligned tight bounding box `(min, max)` including interior extrema.
    pub fn tight_bounds(self) -> (Point2F, Point2F) {
        let mut min_x = self.p0.x.min(self.p2.x);
        let mut max_x = self.p0.x.max(self.p2.x);
        let mut min_y = self.p0.y.min(self.p2.y);
        let mut max_y = self.p0.y.max(self.p2.y);
        if let Some(tx) = quad_extremum_t(self.p0.x, self.p1.x, self.p2.x) {
            let x = self.eval(tx).x;
            min_x = min_x.min(x);
            max_x = max_x.max(x);
        }
        if let Some(ty) = quad_extremum_t(self.p0.y, self.p1.y, self.p2.y) {
            let y = self.eval(ty).y;
            min_y = min_y.min(y);
            max_y = max_y.max(y);
        }
        (Point2F::new(min_x, min_y), Point2F::new(max_x, max_y))
    }

    /// Elevates this quadratic Bezier to an equivalent degree-3 cubic Bezier.
    pub fn to_cubic(self) -> CubicBezier2F {
        CubicBezier2F::from_quadratic(self.p0, self.p1, self.p2)
    }

    /// Closed-form arc length of the quadratic Bezier over `[0, 1]`.
    pub fn arc_length_exact(self) -> f64 {
        let ax = self.p0.x - 2.0 * self.p1.x + self.p2.x;
        let ay = self.p0.y - 2.0 * self.p1.y + self.p2.y;
        let bx = 2.0 * (self.p1.x - self.p0.x);
        let by = 2.0 * (self.p1.y - self.p0.y);
        let big_a = 4.0 * (ax * ax + ay * ay);
        let big_b = 4.0 * (ax * bx + ay * by);
        let big_c = bx * bx + by * by;
        if big_a <= 1e-12 {
            return self.p0.distance(self.p2);
        }
        let s_abc = 2.0 * (big_a + big_b + big_c).max(0.0).sqrt();
        let a_sqrt = big_a.sqrt();
        let a2 = 2.0 * big_a * a_sqrt;
        let c_sqrt = 2.0 * big_c.max(0.0).sqrt();
        let ba = big_b / a_sqrt;
        let denom = (ba + c_sqrt).max(1e-12);
        let numer = (2.0 * a_sqrt + ba + s_abc).max(1e-12);
        let log_term = (4.0 * big_c * big_a - big_b * big_b) * (numer / denom).ln();
        let val = (a2 * s_abc + a_sqrt * big_b * (s_abc - c_sqrt) + log_term) / (4.0 * a2);
        if val.is_finite() && val >= 0.0 {
            val
        } else {
            cubic_arc_length(self.to_cubic(), 1e-7)
        }
    }
}

fn quad_extremum_t(v0: f64, v1: f64, v2: f64) -> Option<f64> {
    let denom = v0 - 2.0 * v1 + v2;
    if denom.abs() <= 1e-12 {
        return None;
    }
    let t = (v0 - v1) / denom;
    if t > 0.0 && t < 1.0 {
        Some(t)
    } else {
        None
    }
}

/// Evaluates cubic Bezier arc length over `[t0, t1]` using 5-point Gauss-Legendre quadrature.
pub(crate) fn cubic_arc_length_gauss5(curve: CubicBezier2F, t0: f64, t1: f64) -> f64 {
    let half = 0.5 * (t1 - t0);
    let mid = 0.5 * (t0 + t1);
    let mut sum = 0.0;
    for i in 0..5 {
        let t = mid + half * GAUSS5_NODES[i];
        let d = curve.derivative(t);
        sum += GAUSS5_WEIGHTS[i] * d.x.hypot(d.y);
    }
    half.abs() * sum
}

/// Computes adaptive arc length of `curve` over `[0, 1]` within tolerance `tol`.
pub fn cubic_arc_length(curve: CubicBezier2F, tol: f64) -> f64 {
    adaptive_arc_len(curve, 0.0, 1.0, tol.max(1e-9), 0)
}

fn adaptive_arc_len(curve: CubicBezier2F, t0: f64, t1: f64, tol: f64, depth: usize) -> f64 {
    let whole = cubic_arc_length_gauss5(curve, t0, t1);
    let tm = 0.5 * (t0 + t1);
    let left = cubic_arc_length_gauss5(curve, t0, tm);
    let right = cubic_arc_length_gauss5(curve, tm, t1);
    let combined = left + right;
    if depth >= 10 || (combined - whole).abs() <= tol {
        combined
    } else {
        adaptive_arc_len(curve, t0, tm, tol * 0.5, depth + 1)
            + adaptive_arc_len(curve, tm, t1, tol * 0.5, depth + 1)
    }
}

/// Monotone cumulative arc-length lookup table for uniform speed parameterization of a cubic Bezier.
#[derive(Debug, Clone)]
pub struct CubicArcLengthLut {
    curve: CubicBezier2F,
    cum_len: Vec<f64>,
}

impl CubicArcLengthLut {
    /// Builds a lookup table with `segments` uniform parameter subdivisions.
    pub fn build(curve: CubicBezier2F, segments: usize) -> Self {
        let n = segments.clamp(4, 1024);
        let mut cum_len = Vec::with_capacity(n + 1);
        cum_len.push(0.0);
        let mut acc = 0.0;
        for i in 0..n {
            let t0 = (i as f64) / (n as f64);
            let t1 = ((i + 1) as f64) / (n as f64);
            acc += cubic_arc_length_gauss5(curve, t0, t1);
            cum_len.push(acc);
        }
        Self { curve, cum_len }
    }

    /// Returns total arc length of the parameterized curve.
    pub fn total_length(&self) -> f64 {
        self.cum_len.last().copied().unwrap_or(0.0)
    }

    /// Solves parameter `t` in `[0, 1]` corresponding to arc-length `target_s`.
    pub(crate) fn t_at_length(&self, target_s: f64) -> f64 {
        let total = self.total_length();
        if total <= 1e-12 || target_s <= 0.0 {
            return 0.0;
        }
        if target_s >= total {
            return 1.0;
        }
        let idx = match self.cum_len.binary_search_by(|v| v.total_cmp(&target_s)) {
            Ok(i) => return (i as f64) / ((self.cum_len.len() - 1) as f64),
            Err(i) => i.saturating_sub(1),
        };
        let n = (self.cum_len.len() - 1) as f64;
        let s0 = self.cum_len[idx];
        let s1 = self.cum_len[idx + 1];
        let frac = if (s1 - s0).abs() <= 1e-12 {
            0.0
        } else {
            (target_s - s0) / (s1 - s0)
        };
        let mut t = ((idx as f64) + frac) / n;
        for _ in 0..5 {
            let cur_s = s0 + cubic_arc_length_gauss5(self.curve, (idx as f64) / n, t);
            let err = cur_s - target_s;
            if err.abs() <= 1e-7 {
                break;
            }
            let d = self.curve.derivative(t);
            let speed = d.x.hypot(d.y);
            if speed <= 1e-9 {
                break;
            }
            t = (t - err / speed).clamp((idx as f64) / n, ((idx + 1) as f64) / n);
        }
        t
    }

    /// Samples `count` points evenly spaced by arc length (inclusive of endpoints).
    pub fn sample_uniform(&self, count: usize) -> Vec<Point2F> {
        if count == 0 {
            return Vec::new();
        }
        if count == 1 {
            return vec![self.curve.p0];
        }
        let total = self.total_length();
        let mut pts = Vec::with_capacity(count);
        for i in 0..count {
            let s = total * (i as f64) / ((count - 1) as f64);
            pts.push(self.curve.eval(self.t_at_length(s)));
        }
        pts
    }
}

/// Intersection point between two curves (or a curve and a line segment).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CurveIntersection {
    pub t_a: f64,
    pub t_b: f64,
    pub point: Point2F,
}

/// Finds all intersections between two cubic Beziers via recursive AABB subdivision.
pub fn intersect_cubic_cubic(
    a: CubicBezier2F,
    b: CubicBezier2F,
    tol: f64,
) -> Vec<CurveIntersection> {
    let eps = tol.max(1e-6);
    let mut hits = Vec::new();
    let mut stack = vec![(a, 0.0f64, 1.0f64, b, 0.0f64, 1.0f64, 0usize)];
    while let Some((ca, a0, a1, cb, b0, b1, depth)) = stack.pop() {
        let (amin, amax) = ca.tight_bounds();
        let (bmin, bmax) = cb.tight_bounds();
        if !boxes_overlap(amin, amax, bmin, bmax, eps) {
            continue;
        }
        let a_span = (amax.x - amin.x).max(amax.y - amin.y);
        let b_span = (bmax.x - bmin.x).max(bmax.y - bmin.y);
        if depth >= 28 || (a_span <= eps && b_span <= eps) {
            let ta = 0.5 * (a0 + a1);
            let tb = 0.5 * (b0 + b1);
            if let Some(hit) = refine_curve_intersection(a, b, ta, tb, a0, a1, b0, b1, eps) {
                push_unique_intersection(&mut hits, hit, eps.max(1e-3) * 4.0);
            }
            continue;
        }
        push_subdivisions(
            &mut stack,
            ca,
            a0,
            a1,
            cb,
            b0,
            b1,
            a_span >= b_span,
            depth + 1,
        );
    }
    hits.sort_by(|x, y| x.t_a.total_cmp(&y.t_a));
    hits
}

#[allow(clippy::too_many_arguments)]
fn push_subdivisions(
    stack: &mut Vec<(CubicBezier2F, f64, f64, CubicBezier2F, f64, f64, usize)>,
    ca: CubicBezier2F,
    a0: f64,
    a1: f64,
    cb: CubicBezier2F,
    b0: f64,
    b1: f64,
    split_a: bool,
    next_depth: usize,
) {
    if split_a {
        let am = 0.5 * (a0 + a1);
        let (al, ar) = ca.split_at(0.5);
        stack.push((ar, am, a1, cb, b0, b1, next_depth));
        stack.push((al, a0, am, cb, b0, b1, next_depth));
    } else {
        let bm = 0.5 * (b0 + b1);
        let (bl, br) = cb.split_at(0.5);
        stack.push((ca, a0, a1, br, bm, b1, next_depth));
        stack.push((ca, a0, a1, bl, b0, bm, next_depth));
    }
}

fn boxes_overlap(amin: Point2F, amax: Point2F, bmin: Point2F, bmax: Point2F, pad: f64) -> bool {
    amin.x - pad <= bmax.x
        && amax.x + pad >= bmin.x
        && amin.y - pad <= bmax.y
        && amax.y + pad >= bmin.y
}

fn push_unique_intersection(
    hits: &mut Vec<CurveIntersection>,
    cand: CurveIntersection,
    merge_dist: f64,
) {
    let md2 = merge_dist * merge_dist;
    for existing in hits.iter() {
        if existing.point.distance_sq(cand.point) <= md2
            || ((existing.t_a - cand.t_a).abs() <= 1e-3 && (existing.t_b - cand.t_b).abs() <= 1e-3)
        {
            return;
        }
    }
    hits.push(cand);
}

#[allow(clippy::too_many_arguments)]
fn refine_curve_intersection(
    a: CubicBezier2F,
    b: CubicBezier2F,
    mut ta: f64,
    mut tb: f64,
    a0: f64,
    a1: f64,
    b0: f64,
    b1: f64,
    tol: f64,
) -> Option<CurveIntersection> {
    for _ in 0..8 {
        let pa = a.eval(ta);
        let pb = b.eval(tb);
        if pa.distance(pb) <= tol * 0.1 {
            return Some(CurveIntersection {
                t_a: ta,
                t_b: tb,
                point: pa.lerp(pb, 0.5),
            });
        }
        let Some((dta, dtb)) = newton_step_curves(a, b, ta, tb, pa, pb) else {
            break;
        };
        ta = (ta + dta).clamp(a0, a1);
        tb = (tb + dtb).clamp(b0, b1);
    }
    let pa = a.eval(ta);
    let pb = b.eval(tb);
    if pa.distance(pb) <= tol * 2.0 {
        Some(CurveIntersection {
            t_a: ta,
            t_b: tb,
            point: pa.lerp(pb, 0.5),
        })
    } else {
        None
    }
}

fn newton_step_curves(
    a: CubicBezier2F,
    b: CubicBezier2F,
    ta: f64,
    tb: f64,
    pa: Point2F,
    pb: Point2F,
) -> Option<(f64, f64)> {
    let fx = pa.x - pb.x;
    let fy = pa.y - pb.y;
    let da = a.derivative(ta);
    let db = b.derivative(tb);
    let det = -da.x * db.y + da.y * db.x;
    if det.abs() <= 1e-12 {
        return None;
    }
    Some((
        (-db.y * (-fx) + db.x * (-fy)) / det,
        (-da.y * (-fx) + da.x * (-fy)) / det,
    ))
}

/// Finds all intersections between a cubic Bezier and line segment `(seg_a, seg_b)`.
pub fn intersect_cubic_segment(
    curve: CubicBezier2F,
    seg_a: Point2F,
    seg_b: Point2F,
    tol: f64,
) -> Vec<CurveIntersection> {
    let seg_as_cubic = CubicBezier2F {
        p0: seg_a,
        p1: seg_a.lerp(seg_b, 1.0 / 3.0),
        p2: seg_a.lerp(seg_b, 2.0 / 3.0),
        p3: seg_b,
    };
    intersect_cubic_cubic(curve, seg_as_cubic, tol)
}

/// Projects `probe` onto the closest point on `curve`, returning `(t, closest_point, dist_sq)`.
pub fn nearest_point_on_cubic(curve: CubicBezier2F, probe: Point2F) -> (f64, Point2F, f64) {
    const SAMPLES: usize = 32;
    let mut best_t = 0.0;
    let mut best_pt = curve.p0;
    let mut best_d2 = curve.p0.distance_sq(probe);
    for i in 1..=SAMPLES {
        let t = (i as f64) / (SAMPLES as f64);
        let pt = curve.eval(t);
        let d2 = pt.distance_sq(probe);
        if d2 < best_d2 {
            best_d2 = d2;
            best_t = t;
            best_pt = pt;
        }
    }
    refine_nearest_cubic(curve, probe, best_t, best_pt, best_d2)
}

fn refine_nearest_cubic(
    curve: CubicBezier2F,
    probe: Point2F,
    mut t: f64,
    mut pt: Point2F,
    mut d2: f64,
) -> (f64, Point2F, f64) {
    let mut step = 1.0 / 32.0;
    for _ in 0..16 {
        let tl = (t - step).max(0.0);
        let tr = (t + step).min(1.0);
        let pl = curve.eval(tl);
        let pr = curve.eval(tr);
        let dl = pl.distance_sq(probe);
        let dr = pr.distance_sq(probe);
        if dl < d2 {
            t = tl;
            pt = pl;
            d2 = dl;
        } else if dr < d2 {
            t = tr;
            pt = pr;
            d2 = dr;
        } else {
            step *= 0.5;
        }
    }
    (t, pt, d2)
}
