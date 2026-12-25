// SPDX-License-Identifier: MIT OR Apache-2.0
//! Adaptive de Casteljau Bezier flattening, dash pattern subdivision, and full geometric
//! stroke widening (`Flat`/`Round`/`Square` caps and `Miter`/`Bevel`/`Round` joins).

use crate::{LineCapStyle, LineDashStyle, LineJoinStyle, MetafileError, PathVerb, PenSpec, PointF};

/// Maximum recursion depth for adaptive de Casteljau Bezier subdivision.
pub const MAX_BEZIER_DEPTH: u8 = 16;

/// Default maximum vertices emitted during path flattening or stroke widening.
pub const DEFAULT_MAX_PATH_POINTS: usize = 250_000;

/// Configuration for path flattening and stroke widening.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StrokeExpandOptions {
    pub flatness_tolerance: f32,
    pub miter_limit: f32,
    pub max_output_points: usize,
    pub dash_phase: f32,
}

impl Default for StrokeExpandOptions {
    fn default() -> Self {
        Self {
            flatness_tolerance: 0.25,
            miter_limit: 10.0,
            max_output_points: DEFAULT_MAX_PATH_POINTS,
            dash_phase: 0.0,
        }
    }
}

/// Flattened contour extracted from a sequence of `PathVerb` commands.
#[derive(Debug, Clone, PartialEq)]
pub struct FlattenedContour {
    pub points: Vec<PointF>,
    pub closed: bool,
}

/// Flattens a cubic Bezier using adaptive de Casteljau subdivision with Fail-Closed depth/point caps.
pub fn flatten_cubic_adaptive(
    p0: PointF,
    p1: PointF,
    p2: PointF,
    p3: PointF,
    flatness_tol: f32,
    max_points: usize,
    out: &mut Vec<PointF>,
) -> Result<(), MetafileError> {
    let tol = flatness_tol.max(0.01);
    flatten_cubic_rec(p0, p1, p2, p3, tol, 0, max_points, out)
}

#[allow(clippy::too_many_arguments)]
fn flatten_cubic_rec(
    p0: PointF,
    p1: PointF,
    p2: PointF,
    p3: PointF,
    tol: f32,
    depth: u8,
    max_points: usize,
    out: &mut Vec<PointF>,
) -> Result<(), MetafileError> {
    if depth >= MAX_BEZIER_DEPTH || cubic_flatness_error(p0, p1, p2, p3) <= tol {
        return push_point_bounded(out, p3, max_points);
    }
    let m01 = midpoint(p0, p1);
    let m12 = midpoint(p1, p2);
    let m23 = midpoint(p2, p3);
    let m012 = midpoint(m01, m12);
    let m123 = midpoint(m12, m23);
    let m0123 = midpoint(m012, m123);
    flatten_cubic_rec(p0, m01, m012, m0123, tol, depth + 1, max_points, out)?;
    flatten_cubic_rec(m0123, m123, m23, p3, tol, depth + 1, max_points, out)
}

/// Flattens a quadratic Bezier `(p0, p1, p2)` via degree elevation and adaptive subdivision.
pub fn flatten_quadratic_adaptive(
    p0: PointF,
    p1: PointF,
    p2: PointF,
    flatness_tol: f32,
    max_points: usize,
    out: &mut Vec<PointF>,
) -> Result<(), MetafileError> {
    let c1 = PointF {
        x: p0.x + (2.0 / 3.0) * (p1.x - p0.x),
        y: p0.y + (2.0 / 3.0) * (p1.y - p0.y),
    };
    let c2 = PointF {
        x: p2.x + (2.0 / 3.0) * (p1.x - p2.x),
        y: p2.y + (2.0 / 3.0) * (p1.y - p2.y),
    };
    flatten_cubic_adaptive(p0, c1, c2, p2, flatness_tol, max_points, out)
}

/// Evaluates a cubic Bezier curve at parameter `t in [0.0, 1.0]` using de Casteljau's algorithm.
pub fn eval_cubic_de_casteljau(p0: PointF, p1: PointF, p2: PointF, p3: PointF, t: f32) -> PointF {
    let q0 = lerp_pt(p0, p1, t);
    let q1 = lerp_pt(p1, p2, t);
    let q2 = lerp_pt(p2, p3, t);
    let r0 = lerp_pt(q0, q1, t);
    let r1 = lerp_pt(q1, q2, t);
    lerp_pt(r0, r1, t)
}

/// Splits a cubic Bezier at parameter `t` into left and right cubic control point quads.
pub fn split_cubic_de_casteljau(
    p0: PointF,
    p1: PointF,
    p2: PointF,
    p3: PointF,
    t: f32,
) -> ([PointF; 4], [PointF; 4]) {
    let q0 = lerp_pt(p0, p1, t);
    let q1 = lerp_pt(p1, p2, t);
    let q2 = lerp_pt(p2, p3, t);
    let r0 = lerp_pt(q0, q1, t);
    let r1 = lerp_pt(q1, q2, t);
    let s = lerp_pt(r0, r1, t);
    ([p0, q0, r0, s], [s, r1, q2, p3])
}

/// Flattens a `PathVerb` sequence into bounded polylines preserving open/closed status.
pub fn flatten_path_verbs(
    verbs: &[PathVerb],
    flatness_tol: f32,
    max_points: usize,
) -> Result<Vec<FlattenedContour>, MetafileError> {
    let mut st = PathFlattenState::new(flatness_tol, max_points);
    for &verb in verbs {
        st.step(verb)?;
    }
    Ok(st.finish())
}

struct PathFlattenState {
    contours: Vec<FlattenedContour>,
    cur: Vec<PointF>,
    pen: PointF,
    start: PointF,
    total_pts: usize,
    tol: f32,
    max_points: usize,
}

impl PathFlattenState {
    fn new(tol: f32, max_points: usize) -> Self {
        let zero = PointF { x: 0.0, y: 0.0 };
        Self {
            contours: Vec::new(),
            cur: Vec::new(),
            pen: zero,
            start: zero,
            total_pts: 0,
            tol,
            max_points,
        }
    }

    fn step(&mut self, verb: PathVerb) -> Result<(), MetafileError> {
        match verb {
            PathVerb::MoveTo(p) => {
                if !self.cur.is_empty() {
                    self.contours.push(FlattenedContour {
                        points: std::mem::take(&mut self.cur),
                        closed: false,
                    });
                }
                push_point_bounded(
                    &mut self.cur,
                    p,
                    self.max_points.saturating_sub(self.total_pts),
                )?;
                self.total_pts += 1;
                self.pen = p;
                self.start = p;
            }
            PathVerb::LineTo(p) => {
                push_point_bounded(
                    &mut self.cur,
                    p,
                    self.max_points.saturating_sub(self.total_pts),
                )?;
                self.total_pts += 1;
                self.pen = p;
            }
            PathVerb::CubicTo(c1, c2, p) => {
                let before = self.cur.len();
                let rem = self.max_points.saturating_sub(self.total_pts) + before;
                flatten_cubic_adaptive(self.pen, c1, c2, p, self.tol, rem, &mut self.cur)?;
                self.total_pts += self.cur.len().saturating_sub(before);
                self.pen = p;
            }
            PathVerb::Close => {
                if self.cur.len() >= 2 {
                    self.contours.push(FlattenedContour {
                        points: std::mem::take(&mut self.cur),
                        closed: true,
                    });
                } else {
                    self.cur.clear();
                }
                self.pen = self.start;
            }
        }
        Ok(())
    }

    fn finish(mut self) -> Vec<FlattenedContour> {
        if self.cur.len() >= 2 {
            self.contours.push(FlattenedContour {
                points: self.cur,
                closed: false,
            });
        }
        self.contours
    }
}

/// Returns the canonical GDI dash-gap pattern (scaled by stroke width) for a `LineDashStyle`.
pub fn dash_pattern_for_style(style: LineDashStyle, stroke_width: f32) -> Vec<f32> {
    let w = stroke_width.max(1.0);
    match style {
        LineDashStyle::Solid | LineDashStyle::Null => Vec::new(),
        LineDashStyle::Dash => vec![3.0 * w, 1.5 * w],
        LineDashStyle::Dot => vec![1.0 * w, 1.5 * w],
        LineDashStyle::DashDot => vec![3.0 * w, 1.5 * w, 1.0 * w, 1.5 * w],
        LineDashStyle::DashDotDot => vec![3.0 * w, 1.5 * w, 1.0 * w, 1.5 * w, 1.0 * w, 1.5 * w],
    }
}

/// Subdivides a polyline according to a repeating `[dash, gap, ...]` pattern and initial phase.
pub fn subdivide_polyline_dashes(
    points: &[PointF],
    closed: bool,
    pattern: &[f32],
    phase: f32,
    max_points: usize,
) -> Result<Vec<Vec<PointF>>, MetafileError> {
    if points.len() < 2 || pattern.is_empty() {
        return Ok(vec![points.to_vec()]);
    }
    let clean_pat = normalize_dash_pattern(pattern);
    if clean_pat.is_empty() {
        return Ok(vec![points.to_vec()]);
    }
    let mut seq = points.to_vec();
    if closed && dist(seq[0], seq[seq.len() - 1]) > 1e-4 {
        seq.push(seq[0]);
    }
    let mut walker = DashWalker::new(&clean_pat, phase);
    let mut dashes: Vec<Vec<PointF>> = Vec::new();
    let mut active: Vec<PointF> = Vec::new();
    let mut emitted_pts = 0usize;
    for seg in seq.windows(2) {
        walk_segment_dashes(
            seg[0],
            seg[1],
            &mut walker,
            &mut active,
            &mut dashes,
            &mut emitted_pts,
            max_points,
        )?;
    }
    if active.len() >= 2 {
        dashes.push(active);
    }
    Ok(dashes)
}

fn normalize_dash_pattern(pattern: &[f32]) -> Vec<f32> {
    let mut clean: Vec<f32> = pattern.iter().copied().filter(|&v| v > 1e-4).collect();
    if clean.len() % 2 == 1 {
        let copy = clean.clone();
        clean.extend_from_slice(&copy);
    }
    clean
}

struct DashWalker<'a> {
    pattern: &'a [f32],
    idx: usize,
    rem: f32,
    drawing: bool,
}

impl<'a> DashWalker<'a> {
    fn new(pattern: &'a [f32], phase: f32) -> Self {
        let total: f32 = pattern.iter().sum();
        let mut p = phase.rem_euclid(total.max(1e-4));
        let mut idx = 0usize;
        let mut drawing = true;
        while idx < pattern.len() && p >= pattern[idx] {
            p -= pattern[idx];
            idx = (idx + 1) % pattern.len();
            drawing = !drawing;
        }
        Self {
            pattern,
            idx,
            rem: (pattern[idx] - p).max(1e-4),
            drawing,
        }
    }

    fn advance_interval(&mut self) {
        self.idx = (self.idx + 1) % self.pattern.len();
        self.rem = self.pattern[self.idx];
        self.drawing = !self.drawing;
    }
}

#[allow(clippy::too_many_arguments)]
fn walk_segment_dashes(
    a: PointF,
    b: PointF,
    walker: &mut DashWalker<'_>,
    active: &mut Vec<PointF>,
    dashes: &mut Vec<Vec<PointF>>,
    emitted_pts: &mut usize,
    max_points: usize,
) -> Result<(), MetafileError> {
    let seg_len = dist(a, b);
    if seg_len <= 1e-5 {
        return Ok(());
    }
    let mut consumed = 0.0f32;
    while consumed < seg_len - 1e-5 {
        let left = seg_len - consumed;
        let step = walker.rem.min(left);
        let t0 = consumed / seg_len;
        let t1 = (consumed + step) / seg_len;
        let p0 = lerp_pt(a, b, t0);
        let p1 = lerp_pt(a, b, t1);
        if walker.drawing {
            if active.is_empty() {
                push_point_bounded(active, p0, max_points.saturating_sub(*emitted_pts))?;
                *emitted_pts += 1;
            }
            push_point_bounded(active, p1, max_points.saturating_sub(*emitted_pts))?;
            *emitted_pts += 1;
        }
        consumed += step;
        walker.rem -= step;
        if walker.rem <= 1e-5 {
            if walker.drawing && active.len() >= 2 {
                dashes.push(std::mem::take(active));
            } else {
                active.clear();
            }
            walker.advance_interval();
        }
    }
    Ok(())
}

/// Widens a complete `PathVerb` stroke into closed fill polygons honoring dash, cap, and join styles.
pub fn widen_stroke_path(
    verbs: &[PathVerb],
    pen: &PenSpec,
    opts: StrokeExpandOptions,
) -> Result<Vec<Vec<PointF>>, MetafileError> {
    if pen.style == LineDashStyle::Null || pen.width_twip <= 1e-5 {
        return Ok(Vec::new());
    }
    let contours = flatten_path_verbs(verbs, opts.flatness_tolerance, opts.max_output_points)?;
    let pattern = dash_pattern_for_style(pen.style, pen.width_twip);
    let mut polygons = Vec::new();
    for contour in &contours {
        if pattern.is_empty() {
            let mut polys = widen_polyline(&contour.points, contour.closed, pen, opts)?;
            polygons.append(&mut polys);
        } else {
            let dashes = subdivide_polyline_dashes(
                &contour.points,
                contour.closed,
                &pattern,
                opts.dash_phase,
                opts.max_output_points,
            )?;
            for dash in &dashes {
                let mut polys = widen_polyline(dash, false, pen, opts)?;
                polygons.append(&mut polys);
            }
        }
    }
    Ok(polygons)
}

/// Widens a single open or closed polyline into one or more closed outline polygons.
pub fn widen_polyline(
    points: &[PointF],
    closed: bool,
    pen: &PenSpec,
    opts: StrokeExpandOptions,
) -> Result<Vec<Vec<PointF>>, MetafileError> {
    let cleaned = deduplicate_polyline(points, closed);
    if cleaned.len() < 2 {
        return Ok(Vec::new());
    }
    let hw = (pen.width_twip * 0.5).max(0.25);
    let segs = build_segment_frames(&cleaned, closed);
    if segs.is_empty() {
        return Ok(Vec::new());
    }
    let (left_side, mut right_side) = build_offset_sides(&segs, closed, hw, pen, opts)?;
    if closed {
        right_side.reverse();
        Ok(vec![left_side, right_side])
    } else {
        Ok(vec![stitch_open_stroke_polygon(
            left_side, right_side, &segs, hw, pen, opts,
        )])
    }
}

fn build_offset_sides(
    segs: &[SegFrame],
    closed: bool,
    hw: f32,
    pen: &PenSpec,
    opts: StrokeExpandOptions,
) -> Result<(Vec<PointF>, Vec<PointF>), MetafileError> {
    let mut left_side = Vec::new();
    let mut right_side = Vec::new();
    let n = segs.len();
    for (i, &cur) in segs.iter().enumerate() {
        if i == 0 && !closed {
            left_side.push(offset_pt(cur.a, cur.normal, hw));
            right_side.push(offset_pt(cur.a, cur.normal, -hw));
        }
        if closed || i + 1 < n {
            emit_join(
                cur,
                segs[(i + 1) % n],
                hw,
                pen.join,
                opts.miter_limit,
                opts.flatness_tolerance,
                &mut left_side,
                &mut right_side,
            );
        } else {
            left_side.push(offset_pt(cur.b, cur.normal, hw));
            right_side.push(offset_pt(cur.b, cur.normal, -hw));
        }
        if left_side.len() + right_side.len() > opts.max_output_points {
            return Err(MetafileError::PointLimitExceeded {
                count: left_side.len() + right_side.len(),
                max: opts.max_output_points,
            });
        }
    }
    Ok((left_side, right_side))
}

fn stitch_open_stroke_polygon(
    mut poly: Vec<PointF>,
    mut right_side: Vec<PointF>,
    segs: &[SegFrame],
    hw: f32,
    pen: &PenSpec,
    opts: StrokeExpandOptions,
) -> Vec<PointF> {
    let last = segs[segs.len() - 1];
    append_line_cap(
        last.b,
        last.dir,
        last.normal,
        hw,
        pen.cap,
        opts.flatness_tolerance,
        &mut poly,
    );
    right_side.reverse();
    poly.extend_from_slice(&right_side);
    let first = segs[0];
    let neg_dir = PointF {
        x: -first.dir.x,
        y: -first.dir.y,
    };
    let neg_norm = PointF {
        x: -first.normal.x,
        y: -first.normal.y,
    };
    append_line_cap(
        first.a,
        neg_dir,
        neg_norm,
        hw,
        pen.cap,
        opts.flatness_tolerance,
        &mut poly,
    );
    poly
}

#[derive(Clone, Copy)]
struct SegFrame {
    a: PointF,
    b: PointF,
    dir: PointF,
    normal: PointF,
}

fn build_segment_frames(points: &[PointF], closed: bool) -> Vec<SegFrame> {
    let count = if closed {
        points.len()
    } else {
        points.len() - 1
    };
    let mut frames = Vec::with_capacity(count);
    for i in 0..count {
        let a = points[i];
        let b = points[(i + 1) % points.len()];
        let dx = b.x - a.x;
        let dy = b.y - a.y;
        let len = (dx * dx + dy * dy).sqrt();
        if len > 1e-5 {
            let dir = PointF {
                x: dx / len,
                y: dy / len,
            };
            let normal = PointF {
                x: -dir.y,
                y: dir.x,
            };
            frames.push(SegFrame { a, b, dir, normal });
        }
    }
    frames
}

#[allow(clippy::too_many_arguments)]
fn emit_join(
    cur: SegFrame,
    next: SegFrame,
    hw: f32,
    join: LineJoinStyle,
    miter_limit: f32,
    tol: f32,
    left: &mut Vec<PointF>,
    right: &mut Vec<PointF>,
) {
    let vertex = cur.b;
    let cross = cur.dir.x * next.dir.y - cur.dir.y * next.dir.x;
    if cross.abs() < 1e-5 {
        left.push(offset_pt(vertex, next.normal, hw));
        right.push(offset_pt(vertex, next.normal, -hw));
        return;
    }
    if cross > 0.0 {
        emit_outer_join(
            vertex,
            cur.normal,
            next.normal,
            -hw,
            join,
            miter_limit,
            tol,
            right,
        );
        left.push(offset_pt(vertex, cur.normal, hw));
        left.push(offset_pt(vertex, next.normal, hw));
    } else {
        emit_outer_join(
            vertex,
            cur.normal,
            next.normal,
            hw,
            join,
            miter_limit,
            tol,
            left,
        );
        right.push(offset_pt(vertex, cur.normal, -hw));
        right.push(offset_pt(vertex, next.normal, -hw));
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_outer_join(
    vertex: PointF,
    n0: PointF,
    n1: PointF,
    signed_hw: f32,
    join: LineJoinStyle,
    miter_limit: f32,
    tol: f32,
    side: &mut Vec<PointF>,
) {
    let p0 = offset_pt(vertex, n0, signed_hw);
    let p1 = offset_pt(vertex, n1, signed_hw);
    match join {
        LineJoinStyle::Bevel => {
            side.push(p0);
            side.push(p1);
        }
        LineJoinStyle::Miter => {
            let bis = PointF {
                x: n0.x + n1.x,
                y: n0.y + n1.y,
            };
            let bis_len = (bis.x * bis.x + bis.y * bis.y).sqrt();
            let cos_half = (bis_len * 0.5).max(1e-5);
            let miter_ratio = 1.0 / cos_half;
            if miter_ratio <= miter_limit.max(1.0) && bis_len > 1e-5 {
                let scale = signed_hw / (cos_half * bis_len);
                side.push(PointF {
                    x: vertex.x + bis.x * scale,
                    y: vertex.y + bis.y * scale,
                });
            } else {
                side.push(p0);
                side.push(p1);
            }
        }
        LineJoinStyle::Round => {
            let a0 = (n0.y * signed_hw.signum()).atan2(n0.x * signed_hw.signum());
            let a1 = (n1.y * signed_hw.signum()).atan2(n1.x * signed_hw.signum());
            append_arc_points(vertex, signed_hw.abs(), a0, a1, tol, side);
        }
    }
}

fn append_line_cap(
    end: PointF,
    dir: PointF,
    normal: PointF,
    hw: f32,
    cap: LineCapStyle,
    tol: f32,
    out: &mut Vec<PointF>,
) {
    match cap {
        LineCapStyle::Flat => {}
        LineCapStyle::Square => {
            let ext = offset_pt(end, dir, hw);
            out.push(offset_pt(ext, normal, hw));
            out.push(offset_pt(ext, normal, -hw));
        }
        LineCapStyle::Round => {
            let a0 = normal.y.atan2(normal.x);
            let steps = compute_arc_steps(hw, std::f32::consts::PI, tol);
            for i in 1..steps {
                let t = (i as f32) / (steps as f32);
                let ang = a0 - t * std::f32::consts::PI;
                out.push(PointF {
                    x: end.x + hw * ang.cos(),
                    y: end.y + hw * ang.sin(),
                });
            }
        }
    }
}

fn append_arc_points(
    center: PointF,
    radius: f32,
    a0: f32,
    a1: f32,
    tol: f32,
    out: &mut Vec<PointF>,
) {
    let mut delta = a1 - a0;
    while delta > std::f32::consts::PI {
        delta -= std::f32::consts::TAU;
    }
    while delta < -std::f32::consts::PI {
        delta += std::f32::consts::TAU;
    }
    let steps = compute_arc_steps(radius, delta.abs(), tol);
    for i in 0..=steps {
        let ang = a0 + delta * ((i as f32) / (steps as f32));
        out.push(PointF {
            x: center.x + radius * ang.cos(),
            y: center.y + radius * ang.sin(),
        });
    }
}

fn compute_arc_steps(radius: f32, sweep: f32, tol: f32) -> usize {
    let r = radius.max(0.5);
    let cos_val = (1.0 - tol.max(0.05) / r).clamp(-1.0, 1.0);
    let max_step = (2.0 * cos_val.acos()).max(0.08);
    (sweep / max_step).ceil().clamp(2.0, 64.0) as usize
}

fn deduplicate_polyline(points: &[PointF], closed: bool) -> Vec<PointF> {
    let mut out: Vec<PointF> = Vec::with_capacity(points.len());
    for &p in points {
        if out.last().is_none_or(|&prev| dist(prev, p) > 1e-4) {
            out.push(p);
        }
    }
    if closed && out.len() > 2 && dist(out[0], out[out.len() - 1]) <= 1e-4 {
        out.pop();
    }
    out
}

fn cubic_flatness_error(p0: PointF, p1: PointF, p2: PointF, p3: PointF) -> f32 {
    let ux = 3.0 * p1.x - 2.0 * p0.x - p3.x;
    let uy = 3.0 * p1.y - 2.0 * p0.y - p3.y;
    let vx = 3.0 * p2.x - 2.0 * p3.x - p0.x;
    let vy = 3.0 * p2.y - 2.0 * p3.y - p0.y;
    ((ux * ux).max(vx * vx) + (uy * uy).max(vy * vy)).sqrt() / 4.0
}

fn push_point_bounded(
    out: &mut Vec<PointF>,
    pt: PointF,
    max_points: usize,
) -> Result<(), MetafileError> {
    if out.len() >= max_points {
        return Err(MetafileError::PointLimitExceeded {
            count: out.len() + 1,
            max: max_points,
        });
    }
    out.push(pt);
    Ok(())
}

/// Computes the total Euclidean arc length of a polyline.
pub fn polyline_arc_length(points: &[PointF], closed: bool) -> f32 {
    if points.len() < 2 {
        return 0.0;
    }
    let mut total = 0.0f32;
    for w in points.windows(2) {
        total += dist(w[0], w[1]);
    }
    if closed {
        total += dist(points[points.len() - 1], points[0]);
    }
    total
}

#[inline]
fn midpoint(a: PointF, b: PointF) -> PointF {
    PointF {
        x: 0.5 * (a.x + b.x),
        y: 0.5 * (a.y + b.y),
    }
}

#[inline]
fn lerp_pt(a: PointF, b: PointF, t: f32) -> PointF {
    PointF {
        x: a.x + (b.x - a.x) * t,
        y: a.y + (b.y - a.y) * t,
    }
}

#[inline]
fn offset_pt(p: PointF, dir: PointF, scale: f32) -> PointF {
    PointF {
        x: p.x + dir.x * scale,
        y: p.y + dir.y * scale,
    }
}

#[inline]
fn dist(a: PointF, b: PointF) -> f32 {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    (dx * dx + dy * dy).sqrt()
}
