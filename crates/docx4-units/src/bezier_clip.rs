// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::{AabbTwip, PointTwip, Twip};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point2F {
    pub x: f64,
    pub y: f64,
}

impl Point2F {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0 };

    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    pub fn from_twip(pt: PointTwip) -> Self {
        Self {
            x: pt.x.0 as f64,
            y: pt.y.0 as f64,
        }
    }

    pub fn to_twip_rounded(self) -> PointTwip {
        PointTwip::new(self.x.round() as i32, self.y.round() as i32)
    }

    pub fn lerp(self, other: Self, t: f64) -> Self {
        Self {
            x: self.x + (other.x - self.x) * t,
            y: self.y + (other.y - self.y) * t,
        }
    }

    pub fn distance_sq(self, other: Self) -> f64 {
        let dx = self.x - other.x;
        let dy = self.y - other.y;
        dx * dx + dy * dy
    }

    pub fn distance(self, other: Self) -> f64 {
        self.distance_sq(other).sqrt()
    }

    pub fn dot(self, other: Self) -> f64 {
        self.x * other.x + self.y * other.y
    }

    pub fn cross(self, other: Self) -> f64 {
        self.x * other.y - self.y * other.x
    }

    #[allow(clippy::should_implement_trait)]
    pub fn sub(self, other: Self) -> Self {
        Self {
            x: self.x - other.x,
            y: self.y - other.y,
        }
    }

    #[allow(clippy::should_implement_trait)]
    pub fn add(self, other: Self) -> Self {
        Self {
            x: self.x + other.x,
            y: self.y + other.y,
        }
    }

    pub fn scale(self, factor: f64) -> Self {
        Self {
            x: self.x * factor,
            y: self.y * factor,
        }
    }

    pub fn normalized_or_zero(self) -> Self {
        let len = (self.x * self.x + self.y * self.y).sqrt();
        if len <= 1e-12 {
            Self::ZERO
        } else {
            Self {
                x: self.x / len,
                y: self.y / len,
            }
        }
    }

    pub fn perp_ccw(self) -> Self {
        Self {
            x: -self.y,
            y: self.x,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FillRuleKind {
    NonZeroWinding,
    EvenOdd,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StrokeJoinStyle {
    Miter,
    Bevel,
    Round,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StrokeCapStyle {
    Butt,
    Square,
    Round,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CubicBezier2F {
    pub p0: Point2F,
    pub p1: Point2F,
    pub p2: Point2F,
    pub p3: Point2F,
}

impl CubicBezier2F {
    pub fn from_quadratic(p0: Point2F, c: Point2F, p2: Point2F) -> Self {
        let two_thirds = 2.0 / 3.0;
        Self {
            p0,
            p1: p0.add(c.sub(p0).scale(two_thirds)),
            p2: p2.add(c.sub(p2).scale(two_thirds)),
            p3: p2,
        }
    }

    pub fn eval(&self, t: f64) -> Point2F {
        let u = 1.0 - t;
        let uu = u * u;
        let tt = t * t;
        let w0 = uu * u;
        let w1 = 3.0 * uu * t;
        let w2 = 3.0 * u * tt;
        let w3 = tt * t;
        Point2F {
            x: w0 * self.p0.x + w1 * self.p1.x + w2 * self.p2.x + w3 * self.p3.x,
            y: w0 * self.p0.y + w1 * self.p1.y + w2 * self.p2.y + w3 * self.p3.y,
        }
    }

    pub fn derivative(&self, t: f64) -> Point2F {
        let u = 1.0 - t;
        let d0 = self.p1.sub(self.p0).scale(3.0 * u * u);
        let d1 = self.p2.sub(self.p1).scale(6.0 * u * t);
        let d2 = self.p3.sub(self.p2).scale(3.0 * t * t);
        d0.add(d1).add(d2)
    }

    pub fn split_at(&self, t: f64) -> (Self, Self) {
        let p01 = self.p0.lerp(self.p1, t);
        let p12 = self.p1.lerp(self.p2, t);
        let p23 = self.p2.lerp(self.p3, t);
        let p012 = p01.lerp(p12, t);
        let p123 = p12.lerp(p23, t);
        let mid = p012.lerp(p123, t);
        (
            Self {
                p0: self.p0,
                p1: p01,
                p2: p012,
                p3: mid,
            },
            Self {
                p0: mid,
                p1: p123,
                p2: p23,
                p3: self.p3,
            },
        )
    }

    pub fn flatness_error_sq(&self) -> f64 {
        let ux = 3.0 * self.p1.x - 2.0 * self.p0.x - self.p3.x;
        let uy = 3.0 * self.p1.y - 2.0 * self.p0.y - self.p3.y;
        let vx = 3.0 * self.p2.x - self.p0.x - 2.0 * self.p3.x;
        let vy = 3.0 * self.p2.y - self.p0.y - 2.0 * self.p3.y;
        let mx = (ux * ux).max(vx * vx);
        let my = (uy * uy).max(vy * vy);
        (mx + my) / 16.0
    }

    pub fn tight_bounds(&self) -> (Point2F, Point2F) {
        let mut min_x = self.p0.x.min(self.p3.x);
        let mut max_x = self.p0.x.max(self.p3.x);
        let mut min_y = self.p0.y.min(self.p3.y);
        let mut max_y = self.p0.y.max(self.p3.y);

        for t in cubic_axis_extrema(self.p0.x, self.p1.x, self.p2.x, self.p3.x) {
            if t > 0.0 && t < 1.0 {
                let x = self.eval(t).x;
                min_x = min_x.min(x);
                max_x = max_x.max(x);
            }
        }
        for t in cubic_axis_extrema(self.p0.y, self.p1.y, self.p2.y, self.p3.y) {
            if t > 0.0 && t < 1.0 {
                let y = self.eval(t).y;
                min_y = min_y.min(y);
                max_y = max_y.max(y);
            }
        }
        (Point2F::new(min_x, min_y), Point2F::new(max_x, max_y))
    }
}

fn cubic_axis_extrema(v0: f64, v1: f64, v2: f64, v3: f64) -> [f64; 2] {
    let a = -v0 + 3.0 * v1 - 3.0 * v2 + v3;
    let b = 2.0 * (v0 - 2.0 * v1 + v2);
    let c = v1 - v0;
    if a.abs() < 1e-12 {
        if b.abs() < 1e-12 {
            [-1.0, -1.0]
        } else {
            [-c / b, -1.0]
        }
    } else {
        let disc = b * b - 4.0 * a * c;
        if disc < 0.0 {
            [-1.0, -1.0]
        } else {
            let s = disc.sqrt();
            [(-b - s) / (2.0 * a), (-b + s) / (2.0 * a)]
        }
    }
}

pub fn flatten_cubic_adaptive(
    curve: CubicBezier2F,
    tolerance: f64,
    max_depth: usize,
    out: &mut Vec<Point2F>,
) {
    let tol_sq = tolerance.max(0.05) * tolerance.max(0.05);
    let mut stack: Vec<(CubicBezier2F, usize)> = Vec::with_capacity(16);
    stack.push((curve, 0));
    if out.is_empty() {
        out.push(curve.p0);
    }
    while let Some((seg, depth)) = stack.pop() {
        if depth >= max_depth || seg.flatness_error_sq() <= tol_sq {
            out.push(seg.p3);
        } else {
            let (left, right) = seg.split_at(0.5);
            stack.push((right, depth + 1));
            stack.push((left, depth + 1));
        }
    }
}

pub fn flatten_quadratic_adaptive(
    p0: Point2F,
    control: Point2F,
    p2: Point2F,
    tolerance: f64,
    out: &mut Vec<Point2F>,
) {
    let cubic = CubicBezier2F::from_quadratic(p0, control, p2);
    flatten_cubic_adaptive(cubic, tolerance, 10, out);
}

pub fn elliptical_arc_to_cubics(
    center: Point2F,
    rx: f64,
    ry: f64,
    x_axis_rotation_rad: f64,
    start_angle_rad: f64,
    sweep_angle_rad: f64,
) -> Vec<CubicBezier2F> {
    if rx.abs() <= 1e-9 || ry.abs() <= 1e-9 || sweep_angle_rad.abs() <= 1e-9 {
        return Vec::new();
    }
    let quarter = std::f64::consts::FRAC_PI_2;
    let seg_count = ((sweep_angle_rad.abs() / quarter).ceil() as usize).max(1);
    let delta = sweep_angle_rad / (seg_count as f64);
    let alpha = (4.0 / 3.0) * (delta / 4.0).tan();
    let (sin_phi, cos_phi) = x_axis_rotation_rad.sin_cos();

    let map_unit = |ux: f64, uy: f64| -> Point2F {
        let sx = ux * rx;
        let sy = uy * ry;
        Point2F {
            x: center.x + sx * cos_phi - sy * sin_phi,
            y: center.y + sx * sin_phi + sy * cos_phi,
        }
    };

    let mut cubics = Vec::with_capacity(seg_count);
    for idx in 0..seg_count {
        let t0 = start_angle_rad + (idx as f64) * delta;
        let t1 = t0 + delta;
        let (s0, c0) = t0.sin_cos();
        let (s1, c1) = t1.sin_cos();
        let p0 = map_unit(c0, s0);
        let p1 = map_unit(c0 - alpha * s0, s0 + alpha * c0);
        let p2 = map_unit(c1 + alpha * s1, s1 - alpha * c1);
        let p3 = map_unit(c1, s1);
        cubics.push(CubicBezier2F { p0, p1, p2, p3 });
    }
    cubics
}

pub fn svg_endpoint_arc_to_cubics(
    start: Point2F,
    end: Point2F,
    mut rx: f64,
    mut ry: f64,
    phi_deg: f64,
    large_arc: bool,
    sweep_flag: bool,
) -> Vec<CubicBezier2F> {
    rx = rx.abs();
    ry = ry.abs();
    if start.distance_sq(end) <= 1e-12 || rx <= 1e-9 || ry <= 1e-9 {
        return Vec::new();
    }
    let phi = phi_deg.to_radians();
    let (sin_phi, cos_phi) = phi.sin_cos();
    let dx2 = (start.x - end.x) * 0.5;
    let dy2 = (start.y - end.y) * 0.5;
    let x1p = cos_phi * dx2 + sin_phi * dy2;
    let y1p = -sin_phi * dx2 + cos_phi * dy2;

    let lambda = (x1p * x1p) / (rx * rx) + (y1p * y1p) / (ry * ry);
    if lambda > 1.0 {
        let s = lambda.sqrt();
        rx *= s;
        ry *= s;
    }

    let rx_sq = rx * rx;
    let ry_sq = ry * ry;
    let x1p_sq = x1p * x1p;
    let y1p_sq = y1p * y1p;
    let numer = (rx_sq * ry_sq - rx_sq * y1p_sq - ry_sq * x1p_sq).max(0.0);
    let denom = (rx_sq * y1p_sq + ry_sq * x1p_sq).max(1e-12);
    let sign = if large_arc == sweep_flag { -1.0 } else { 1.0 };
    let coef = sign * (numer / denom).sqrt();
    let cxp = coef * (rx * y1p / ry);
    let cyp = coef * -(ry * x1p / rx);

    let center = Point2F {
        x: cos_phi * cxp - sin_phi * cyp + (start.x + end.x) * 0.5,
        y: sin_phi * cxp + cos_phi * cyp + (start.y + end.y) * 0.5,
    };

    let vec_angle = |ux: f64, uy: f64, vx: f64, vy: f64| -> f64 {
        let dot = ux * vx + uy * vy;
        let det = ux * vy - uy * vx;
        det.atan2(dot)
    };

    let ux = (x1p - cxp) / rx;
    let uy = (y1p - cyp) / ry;
    let vx = (-x1p - cxp) / rx;
    let vy = (-y1p - cyp) / ry;
    let theta1 = vec_angle(1.0, 0.0, ux, uy);
    let mut dtheta = vec_angle(ux, uy, vx, vy);
    if !sweep_flag && dtheta > 0.0 {
        dtheta -= std::f64::consts::TAU;
    } else if sweep_flag && dtheta < 0.0 {
        dtheta += std::f64::consts::TAU;
    }
    elliptical_arc_to_cubics(center, rx, ry, phi, theta1, dtheta)
}

pub fn polygon_signed_area(points: &[Point2F]) -> f64 {
    if points.len() < 3 {
        return 0.0;
    }
    let mut acc = 0.0;
    for i in 0..points.len() {
        let a = points[i];
        let b = points[(i + 1) % points.len()];
        acc += a.x * b.y - b.x * a.y;
    }
    acc * 0.5
}

pub fn polygon_centroid(points: &[Point2F]) -> Option<Point2F> {
    if points.is_empty() {
        return None;
    }
    let area6 = polygon_signed_area(points) * 6.0;
    if area6.abs() <= 1e-12 {
        let sum = points.iter().fold(Point2F::ZERO, |acc, &p| acc.add(p));
        return Some(sum.scale(1.0 / (points.len() as f64)));
    }
    let mut cx = 0.0;
    let mut cy = 0.0;
    for i in 0..points.len() {
        let a = points[i];
        let b = points[(i + 1) % points.len()];
        let cross = a.x * b.y - b.x * a.y;
        cx += (a.x + b.x) * cross;
        cy += (a.y + b.y) * cross;
    }
    Some(Point2F::new(cx / area6, cy / area6))
}

pub fn polygon_winding_number(points: &[Point2F], probe: Point2F) -> i32 {
    if points.len() < 3 {
        return 0;
    }
    let mut winding = 0i32;
    for i in 0..points.len() {
        let a = points[i];
        let b = points[(i + 1) % points.len()];
        if a.y <= probe.y {
            if b.y > probe.y && b.sub(a).cross(probe.sub(a)) > 0.0 {
                winding += 1;
            }
        } else if b.y <= probe.y && b.sub(a).cross(probe.sub(a)) < 0.0 {
            winding -= 1;
        }
    }
    winding
}

pub fn point_in_polygon(points: &[Point2F], probe: Point2F, rule: FillRuleKind) -> bool {
    match rule {
        FillRuleKind::NonZeroWinding => polygon_winding_number(points, probe) != 0,
        FillRuleKind::EvenOdd => {
            if points.len() < 3 {
                return false;
            }
            let mut inside = false;
            for i in 0..points.len() {
                let a = points[i];
                let b = points[(i + 1) % points.len()];
                let crosses = (a.y > probe.y) != (b.y > probe.y);
                if crosses {
                    let x_int = a.x + (probe.y - a.y) * (b.x - a.x) / (b.y - a.y);
                    if probe.x < x_int {
                        inside = !inside;
                    }
                }
            }
            inside
        }
    }
}

pub fn clip_polygon_to_aabb(points: &[Point2F], bounds: AabbTwip) -> Vec<Point2F> {
    if points.is_empty() {
        return Vec::new();
    }
    let left = bounds.min_x.0 as f64;
    let right = bounds.max_x.0 as f64;
    let top = bounds.min_y.0 as f64;
    let bottom = bounds.max_y.0 as f64;

    let stage1 = clip_half_plane(
        points,
        |p| p.x >= left,
        |a, b| intersect_vertical(a, b, left),
    );
    let stage2 = clip_half_plane(
        &stage1,
        |p| p.x <= right,
        |a, b| intersect_vertical(a, b, right),
    );
    let stage3 = clip_half_plane(
        &stage2,
        |p| p.y >= top,
        |a, b| intersect_horizontal(a, b, top),
    );
    let raw = clip_half_plane(
        &stage3,
        |p| p.y <= bottom,
        |a, b| intersect_horizontal(a, b, bottom),
    );
    let mut deduped: Vec<Point2F> = Vec::with_capacity(raw.len());
    for pt in raw {
        if deduped
            .last()
            .is_none_or(|prev| prev.distance_sq(pt) > 1e-12)
        {
            deduped.push(pt);
        }
    }
    if deduped.len() > 1
        && deduped
            .last()
            .map(|&last| deduped[0].distance_sq(last) <= 1e-12)
            .unwrap_or(false)
    {
        deduped.pop();
    }
    deduped
}

fn clip_half_plane<FI, FX>(poly: &[Point2F], inside: FI, intersect: FX) -> Vec<Point2F>
where
    FI: Fn(Point2F) -> bool,
    FX: Fn(Point2F, Point2F) -> Point2F,
{
    if poly.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(poly.len() + 2);
    let mut prev = poly[poly.len() - 1];
    let mut prev_in = inside(prev);
    for &curr in poly {
        let curr_in = inside(curr);
        if curr_in {
            if !prev_in {
                out.push(intersect(prev, curr));
            }
            out.push(curr);
        } else if prev_in {
            out.push(intersect(prev, curr));
        }
        prev = curr;
        prev_in = curr_in;
    }
    out
}

fn intersect_vertical(a: Point2F, b: Point2F, x: f64) -> Point2F {
    let dx = b.x - a.x;
    if dx.abs() <= 1e-12 {
        Point2F::new(x, a.y)
    } else {
        let t = ((x - a.x) / dx).clamp(0.0, 1.0);
        Point2F::new(x, a.y + (b.y - a.y) * t)
    }
}

fn intersect_horizontal(a: Point2F, b: Point2F, y: f64) -> Point2F {
    let dy = b.y - a.y;
    if dy.abs() <= 1e-12 {
        Point2F::new(a.x, y)
    } else {
        let t = ((y - a.y) / dy).clamp(0.0, 1.0);
        Point2F::new(a.x + (b.x - a.x) * t, y)
    }
}

pub fn clip_segment_liang_barsky(
    p0: Point2F,
    p1: Point2F,
    bounds: AabbTwip,
) -> Option<(Point2F, Point2F)> {
    let xmin = bounds.min_x.0 as f64;
    let xmax = bounds.max_x.0 as f64;
    let ymin = bounds.min_y.0 as f64;
    let ymax = bounds.max_y.0 as f64;
    let dx = p1.x - p0.x;
    let dy = p1.y - p0.y;
    let mut u1 = 0.0f64;
    let mut u2 = 1.0f64;

    let checks = [
        (-dx, p0.x - xmin),
        (dx, xmax - p0.x),
        (-dy, p0.y - ymin),
        (dy, ymax - p0.y),
    ];
    for (p, q) in checks {
        if p.abs() <= 1e-12 {
            if q < 0.0 {
                return None;
            }
        } else {
            let r = q / p;
            if p < 0.0 {
                if r > u2 {
                    return None;
                }
                if r > u1 {
                    u1 = r;
                }
            } else {
                if r < u1 {
                    return None;
                }
                if r < u2 {
                    u2 = r;
                }
            }
        }
    }
    Some((p0.lerp(p1, u1), p0.lerp(p1, u2)))
}

pub fn monotone_chain_convex_hull(points: &[Point2F]) -> Vec<Point2F> {
    if points.len() <= 1 {
        return points.to_vec();
    }
    let mut sorted = points.to_vec();
    sorted.sort_by(|a, b| {
        a.x.partial_cmp(&b.x)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.y.partial_cmp(&b.y).unwrap_or(std::cmp::Ordering::Equal))
    });
    sorted.dedup_by(|a, b| a.distance_sq(*b) <= 1e-12);
    if sorted.len() <= 2 {
        return sorted;
    }

    let mut lower: Vec<Point2F> = Vec::with_capacity(sorted.len());
    for &p in &sorted {
        while lower.len() >= 2 {
            let o = lower[lower.len() - 2];
            let a = lower[lower.len() - 1];
            if a.sub(o).cross(p.sub(o)) <= 0.0 {
                lower.pop();
            } else {
                break;
            }
        }
        lower.push(p);
    }

    let mut upper: Vec<Point2F> = Vec::with_capacity(sorted.len());
    for &p in sorted.iter().rev() {
        while upper.len() >= 2 {
            let o = upper[upper.len() - 2];
            let a = upper[upper.len() - 1];
            if a.sub(o).cross(p.sub(o)) <= 0.0 {
                upper.pop();
            } else {
                break;
            }
        }
        upper.push(p);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

pub fn expand_polyline_stroke(
    points: &[Point2F],
    closed: bool,
    half_width: f64,
    join: StrokeJoinStyle,
    cap: StrokeCapStyle,
    miter_limit: f64,
) -> Vec<Point2F> {
    if points.len() < 2 || half_width <= 0.0 {
        return Vec::new();
    }
    let mut clean: Vec<Point2F> = Vec::with_capacity(points.len());
    for &p in points {
        if clean.last().is_none_or(|last| last.distance_sq(p) > 1e-9) {
            clean.push(p);
        }
    }
    if clean.len() < 2 {
        return Vec::new();
    }

    let seg_count = if closed { clean.len() } else { clean.len() - 1 };
    let mut normals = Vec::with_capacity(seg_count);
    let mut dirs = Vec::with_capacity(seg_count);
    for i in 0..seg_count {
        let a = clean[i];
        let b = clean[(i + 1) % clean.len()];
        let dir = b.sub(a).normalized_or_zero();
        dirs.push(dir);
        normals.push(dir.perp_ccw());
    }

    let mut left_side = Vec::with_capacity(clean.len() * 3);
    let mut right_side = Vec::with_capacity(clean.len() * 3);

    for i in 0..clean.len() {
        let p = clean[i];
        if !closed && i == 0 {
            let n = normals[0].scale(half_width);
            left_side.push(p.add(n));
            right_side.push(p.sub(n));
            continue;
        }
        if !closed && i == clean.len() - 1 {
            let n = normals[seg_count - 1].scale(half_width);
            left_side.push(p.add(n));
            right_side.push(p.sub(n));
            continue;
        }
        let prev_idx = if i == 0 { seg_count - 1 } else { i - 1 };
        let next_idx = i % seg_count;
        append_stroke_join(
            p,
            normals[prev_idx],
            normals[next_idx],
            half_width,
            join,
            miter_limit.max(1.0),
            &mut left_side,
            &mut right_side,
        );
    }

    let mut outline = Vec::with_capacity(left_side.len() + right_side.len() + 12);
    outline.extend_from_slice(&left_side);
    if !closed {
        append_stroke_cap(
            clean[clean.len() - 1],
            dirs[seg_count - 1],
            normals[seg_count - 1],
            half_width,
            cap,
            &mut outline,
        );
    }
    for &rp in right_side.iter().rev() {
        outline.push(rp);
    }
    if !closed {
        append_stroke_cap(
            clean[0],
            dirs[0].scale(-1.0),
            normals[0].scale(-1.0),
            half_width,
            cap,
            &mut outline,
        );
    }
    outline
}

#[allow(clippy::too_many_arguments)]
fn append_stroke_join(
    vertex: Point2F,
    n_prev: Point2F,
    n_next: Point2F,
    half_w: f64,
    join: StrokeJoinStyle,
    miter_limit: f64,
    left_out: &mut Vec<Point2F>,
    right_out: &mut Vec<Point2F>,
) {
    let bisector = n_prev.add(n_next).normalized_or_zero();
    let denom = bisector.dot(n_prev);
    if join == StrokeJoinStyle::Miter && denom > 1e-4 && (1.0 / denom) <= miter_limit {
        let m = bisector.scale(half_w / denom);
        left_out.push(vertex.add(m));
        right_out.push(vertex.sub(m));
        return;
    }
    if join == StrokeJoinStyle::Round {
        let a0 = n_prev.y.atan2(n_prev.x);
        let mut da = n_next.y.atan2(n_next.x) - a0;
        while da > std::f64::consts::PI {
            da -= std::f64::consts::TAU;
        }
        while da < -std::f64::consts::PI {
            da += std::f64::consts::TAU;
        }
        let steps = ((da.abs() / 0.35).ceil() as usize).clamp(1, 8);
        for s in 0..=steps {
            let ang = a0 + da * (s as f64) / (steps as f64);
            let u = Point2F::new(ang.cos() * half_w, ang.sin() * half_w);
            left_out.push(vertex.add(u));
            right_out.push(vertex.sub(u));
        }
        return;
    }
    left_out.push(vertex.add(n_prev.scale(half_w)));
    left_out.push(vertex.add(n_next.scale(half_w)));
    right_out.push(vertex.sub(n_prev.scale(half_w)));
    right_out.push(vertex.sub(n_next.scale(half_w)));
}

fn append_stroke_cap(
    endpoint: Point2F,
    forward: Point2F,
    normal: Point2F,
    half_w: f64,
    cap: StrokeCapStyle,
    outline: &mut Vec<Point2F>,
) {
    match cap {
        StrokeCapStyle::Butt => {}
        StrokeCapStyle::Square => {
            let ext = forward.scale(half_w);
            let n = normal.scale(half_w);
            outline.push(endpoint.add(n).add(ext));
            outline.push(endpoint.sub(n).add(ext));
        }
        StrokeCapStyle::Round => {
            let steps = 6usize;
            for s in 1..steps {
                let theta = (s as f64) * std::f64::consts::PI / (steps as f64);
                let (st, ct) = theta.sin_cos();
                let offset = normal.scale(ct * half_w).add(forward.scale(st * half_w));
                outline.push(endpoint.add(offset));
            }
        }
    }
}

pub fn polygon_bounds_twip(points: &[Point2F]) -> Option<AabbTwip> {
    if points.is_empty() {
        return None;
    }
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for &p in points {
        min_x = min_x.min(p.x);
        min_y = min_y.min(p.y);
        max_x = max_x.max(p.x);
        max_y = max_y.max(p.y);
    }
    Some(AabbTwip {
        min_x: Twip(min_x.floor() as i32),
        min_y: Twip(min_y.floor() as i32),
        max_x: Twip(max_x.ceil() as i32),
        max_y: Twip(max_y.ceil() as i32),
    })
}
