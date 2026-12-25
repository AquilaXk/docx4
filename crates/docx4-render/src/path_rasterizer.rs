// SPDX-License-Identifier: MIT OR Apache-2.0
//! Vector 2D path builder, adaptive quadratic/cubic Bézier flattener, full stroke expander
//! (`Butt`/`Round`/`Square` caps, `Miter`/`Round`/`Bevel` joins, dash-offset cycling),
//! and analytical 4x sub-scanline Even-Odd / Non-Zero winding coverage rasterizer.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use docx4_ttf::LineSegmentF32;

use crate::effects_compositor::{blend_over_packed_u32, pack_rgba_u32};
use crate::RgbaPixmap;

const MAX_BEZIER_SUBDIV_DEPTH: u8 = 12;
const MAX_FLATTENED_POINTS: usize = 65_536;

/// Path winding rule for analytical polygon coverage fill.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FillRule {
    #[default]
    NonZero,
    EvenOdd,
}

/// Stroke endpoint cap geometry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LineCap {
    #[default]
    Butt,
    Round,
    Square,
}

/// Stroke vertex join geometry.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LineJoin {
    Miter { limit: f32 },
    Round,
    Bevel,
}

impl Default for LineJoin {
    fn default() -> Self {
        Self::Miter { limit: 4.0 }
    }
}

/// Complete stroke styling parameters including dash array and phase offset.
#[derive(Debug, Clone, PartialEq)]
pub struct StrokeStyle {
    pub width: f32,
    pub cap: LineCap,
    pub join: LineJoin,
    pub dash_array: Vec<f32>,
    pub dash_offset: f32,
    pub flatness_px: f32,
}

impl Default for StrokeStyle {
    fn default() -> Self {
        Self {
            width: 1.0,
            cap: LineCap::Butt,
            join: LineJoin::default(),
            dash_array: Vec::new(),
            dash_offset: 0.0,
            flatness_px: 0.25,
        }
    }
}

/// Path command stored inside `VectorPath`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PathCmd {
    MoveTo(f32, f32),
    LineTo(f32, f32),
    QuadTo(f32, f32, f32, f32),
    CubicTo(f32, f32, f32, f32, f32, f32),
    Close,
}

/// Flattened subpath polyline produced by Bézier subdivision.
#[derive(Debug, Clone, PartialEq)]
pub struct FlattenedSubpath {
    pub points: Vec<(f32, f32)>,
    pub closed: bool,
}

/// Resolution-independent 2D vector path supporting multiple subpaths and curves.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct VectorPath {
    pub cmds: Vec<PathCmd>,
}

impl VectorPath {
    /// Creates an empty vector path.
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts a new subpath at `(x, y)`.
    pub fn move_to(&mut self, x: f32, y: f32) -> &mut Self {
        self.cmds.push(PathCmd::MoveTo(x, y));
        self
    }

    /// Appends a straight line segment to `(x, y)`.
    pub fn line_to(&mut self, x: f32, y: f32) -> &mut Self {
        self.cmds.push(PathCmd::LineTo(x, y));
        self
    }

    /// Appends a quadratic Bézier curve with control point `(cx, cy)` to `(x, y)`.
    pub fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) -> &mut Self {
        self.cmds.push(PathCmd::QuadTo(cx, cy, x, y));
        self
    }

    /// Appends a cubic Bézier curve with control points `(c1x, c1y)`, `(c2x, c2y)` to `(x, y)`.
    pub fn cubic_to(
        &mut self,
        c1x: f32,
        c1y: f32,
        c2x: f32,
        c2y: f32,
        x: f32,
        y: f32,
    ) -> &mut Self {
        self.cmds.push(PathCmd::CubicTo(c1x, c1y, c2x, c2y, x, y));
        self
    }

    /// Closes the active subpath.
    pub fn close(&mut self) -> &mut Self {
        self.cmds.push(PathCmd::Close);
        self
    }

    /// Builds a closed rectangle path.
    pub fn rect(x: f32, y: f32, w: f32, h: f32) -> Self {
        let mut p = Self::new();
        p.move_to(x, y)
            .line_to(x + w, y)
            .line_to(x + w, y + h)
            .line_to(x, y + h)
            .close();
        p
    }

    /// Builds a closed rounded rectangle using 4 cubic Bézier quarter-arcs (`kappa = 0.55228475`).
    pub fn rounded_rect(x: f32, y: f32, w: f32, h: f32, radius: f32) -> Self {
        let r = radius.max(0.0).min(w * 0.5).min(h * 0.5);
        if r <= 1e-4 {
            return Self::rect(x, y, w, h);
        }
        let k = r * 0.552_284_8;
        let x1 = x + w;
        let y1 = y + h;
        let mut p = Self::new();
        p.move_to(x + r, y)
            .line_to(x1 - r, y)
            .cubic_to(x1 - r + k, y, x1, y + r - k, x1, y + r)
            .line_to(x1, y1 - r)
            .cubic_to(x1, y1 - r + k, x1 - r + k, y1, x1 - r, y1)
            .line_to(x + r, y1)
            .cubic_to(x + r - k, y1, x, y1 - r + k, x, y1 - r)
            .line_to(x, y + r)
            .cubic_to(x, y + r - k, x + r - k, y, x + r, y)
            .close();
        p
    }

    /// Builds a closed ellipse centered at `(cx, cy)` with radii `(rx, ry)`.
    pub fn ellipse(cx: f32, cy: f32, rx: f32, ry: f32) -> Self {
        let kx = rx * 0.552_284_8;
        let ky = ry * 0.552_284_8;
        let mut p = Self::new();
        p.move_to(cx + rx, cy)
            .cubic_to(cx + rx, cy + ky, cx + kx, cy + ry, cx, cy + ry)
            .cubic_to(cx - kx, cy + ry, cx - rx, cy + ky, cx - rx, cy)
            .cubic_to(cx - rx, cy - ky, cx - kx, cy - ry, cx, cy - ry)
            .cubic_to(cx + kx, cy - ry, cx + rx, cy - ky, cx + rx, cy)
            .close();
        p
    }

    /// Builds an open or closed polyline path from `points`.
    pub fn from_points(points: &[(f32, f32)], closed: bool) -> Self {
        let mut p = Self::new();
        if let Some(&(x0, y0)) = points.first() {
            p.move_to(x0, y0);
            for &(x, y) in &points[1..] {
                p.line_to(x, y);
            }
            if closed {
                p.close();
            }
        }
        p
    }

    /// Flattens all curves into subpaths within `flatness_px` pixel error tolerance.
    pub fn flatten(&self, flatness_px: f32) -> Vec<FlattenedSubpath> {
        let tol = flatness_px.clamp(0.05, 4.0);
        let mut subpaths = Vec::new();
        let mut cur_pts: Vec<(f32, f32)> = Vec::new();
        let mut cur_pos = (0.0f32, 0.0f32);
        let mut start_pos = (0.0f32, 0.0f32);
        let mut total_pts = 0usize;

        for &cmd in &self.cmds {
            if total_pts >= MAX_FLATTENED_POINTS {
                break;
            }
            match cmd {
                PathCmd::MoveTo(x, y) => {
                    flush_subpath(&mut subpaths, &mut cur_pts, false);
                    cur_pts.push((x, y));
                    cur_pos = (x, y);
                    start_pos = (x, y);
                    total_pts += 1;
                }
                PathCmd::LineTo(x, y) => {
                    if cur_pts.is_empty() {
                        cur_pts.push(cur_pos);
                    }
                    cur_pts.push((x, y));
                    cur_pos = (x, y);
                    total_pts += 1;
                }
                PathCmd::QuadTo(cx, cy, x, y) => {
                    let before = cur_pts.len();
                    flatten_quad(cur_pos, (cx, cy), (x, y), tol, 0, &mut cur_pts);
                    total_pts += cur_pts.len().saturating_sub(before);
                    cur_pos = (x, y);
                }
                PathCmd::CubicTo(c1x, c1y, c2x, c2y, x, y) => {
                    let before = cur_pts.len();
                    flatten_cubic(
                        cur_pos,
                        (c1x, c1y),
                        (c2x, c2y),
                        (x, y),
                        tol,
                        0,
                        &mut cur_pts,
                    );
                    total_pts += cur_pts.len().saturating_sub(before);
                    cur_pos = (x, y);
                }
                PathCmd::Close => {
                    flush_subpath(&mut subpaths, &mut cur_pts, true);
                    cur_pos = start_pos;
                }
            }
        }
        flush_subpath(&mut subpaths, &mut cur_pts, false);
        subpaths
    }
}

fn flush_subpath(out: &mut Vec<FlattenedSubpath>, pts: &mut Vec<(f32, f32)>, closed: bool) {
    if pts.len() >= 2 {
        out.push(FlattenedSubpath {
            points: std::mem::take(pts),
            closed,
        });
    } else {
        pts.clear();
    }
}

fn flatten_quad(
    p0: (f32, f32),
    p1: (f32, f32),
    p2: (f32, f32),
    tol: f32,
    depth: u8,
    out: &mut Vec<(f32, f32)>,
) {
    if out.len() >= MAX_FLATTENED_POINTS {
        return;
    }
    let mx = 0.5 * (p0.0 + p2.0) - p1.0;
    let my = 0.5 * (p0.1 + p2.1) - p1.1;
    if depth >= MAX_BEZIER_SUBDIV_DEPTH || (mx * mx + my * my) <= tol * tol * 4.0 {
        out.push(p2);
        return;
    }
    let q0 = midpoint(p0, p1);
    let q1 = midpoint(p1, p2);
    let mid = midpoint(q0, q1);
    flatten_quad(p0, q0, mid, tol, depth + 1, out);
    flatten_quad(mid, q1, p2, tol, depth + 1, out);
}

fn flatten_cubic(
    p0: (f32, f32),
    p1: (f32, f32),
    p2: (f32, f32),
    p3: (f32, f32),
    tol: f32,
    depth: u8,
    out: &mut Vec<(f32, f32)>,
) {
    if out.len() >= MAX_FLATTENED_POINTS {
        return;
    }
    let d1 = point_line_dist_sq(p1, p0, p3);
    let d2 = point_line_dist_sq(p2, p0, p3);
    if depth >= MAX_BEZIER_SUBDIV_DEPTH || d1.max(d2) <= tol * tol {
        out.push(p3);
        return;
    }
    let p01 = midpoint(p0, p1);
    let p12 = midpoint(p1, p2);
    let p23 = midpoint(p2, p3);
    let p012 = midpoint(p01, p12);
    let p123 = midpoint(p12, p23);
    let mid = midpoint(p012, p123);
    flatten_cubic(p0, p01, p012, mid, tol, depth + 1, out);
    flatten_cubic(mid, p123, p23, p3, tol, depth + 1, out);
}

#[inline]
fn midpoint(a: (f32, f32), b: (f32, f32)) -> (f32, f32) {
    (0.5 * (a.0 + b.0), 0.5 * (a.1 + b.1))
}

#[inline]
fn point_line_dist_sq(pt: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let len_sq = dx * dx + dy * dy;
    if len_sq <= 1e-8 {
        let ex = pt.0 - a.0;
        let ey = pt.1 - a.1;
        return ex * ex + ey * ey;
    }
    let cross = (pt.0 - a.0) * dy - (pt.1 - a.1) * dx;
    (cross * cross) / len_sq
}

/// Splits a flattened subpath into dashed sub-polylines respecting `dash_array` and `dash_offset`.
pub(crate) fn apply_dash_pattern(
    sub: &FlattenedSubpath,
    dash_array: &[f32],
    dash_offset: f32,
) -> Vec<FlattenedSubpath> {
    let clean: Vec<f32> = dash_array.iter().copied().filter(|&v| v > 1e-4).collect();
    if clean.is_empty() || sub.points.len() < 2 {
        return vec![sub.clone()];
    }
    let pattern: Vec<f32> = if clean.len() % 2 == 1 {
        let mut doubled = clean.clone();
        doubled.extend_from_slice(&clean);
        doubled
    } else {
        clean
    };
    let period: f32 = pattern.iter().sum();
    if period <= 1e-4 {
        return vec![sub.clone()];
    }

    let (mut pat_idx, mut pat_rem) = advance_dash_phase(&pattern, dash_offset.rem_euclid(period));
    let mut out = Vec::new();
    let mut active_pts: Vec<(f32, f32)> = Vec::new();
    let seg_count = if sub.closed {
        sub.points.len()
    } else {
        sub.points.len() - 1
    };

    for i in 0..seg_count {
        let p0 = sub.points[i];
        let p1 = sub.points[(i + 1) % sub.points.len()];
        emit_dashed_segment(
            p0,
            p1,
            &pattern,
            &mut pat_idx,
            &mut pat_rem,
            &mut active_pts,
            &mut out,
        );
    }
    flush_subpath(&mut out, &mut active_pts, false);
    out
}

fn advance_dash_phase(pattern: &[f32], mut phase: f32) -> (usize, f32) {
    for (idx, &len) in pattern.iter().enumerate() {
        if phase < len {
            return (idx, len - phase);
        }
        phase -= len;
    }
    (0, pattern[0])
}

fn emit_dashed_segment(
    mut p0: (f32, f32),
    p1: (f32, f32),
    pattern: &[f32],
    pat_idx: &mut usize,
    pat_rem: &mut f32,
    active_pts: &mut Vec<(f32, f32)>,
    out: &mut Vec<FlattenedSubpath>,
) {
    let mut seg_rem = hypot(p1.0 - p0.0, p1.1 - p0.1);
    while seg_rem > 1e-4 {
        let step = seg_rem.min(*pat_rem);
        let t = (step / seg_rem).clamp(0.0, 1.0);
        let next_pt = (p0.0 + (p1.0 - p0.0) * t, p0.1 + (p1.1 - p0.1) * t);
        let is_on = (*pat_idx).is_multiple_of(2);
        if is_on {
            if active_pts.is_empty() {
                active_pts.push(p0);
            }
            active_pts.push(next_pt);
        }
        p0 = next_pt;
        seg_rem -= step;
        *pat_rem -= step;
        if *pat_rem <= 1e-4 {
            if is_on {
                flush_subpath(out, active_pts, false);
            }
            *pat_idx = (*pat_idx + 1) % pattern.len();
            *pat_rem = pattern[*pat_idx];
        }
    }
}

/// Expands a stroked `VectorPath` into closed fill polygons honoring caps, joins, and dashing.
pub fn expand_path_stroke(path: &VectorPath, style: &StrokeStyle) -> Vec<Vec<(f32, f32)>> {
    let half_w = style.width * 0.5;
    if half_w <= 1e-4 {
        return Vec::new();
    }
    let flat = path.flatten(style.flatness_px);
    let mut dashed = Vec::new();
    for sub in &flat {
        if style.dash_array.is_empty() {
            dashed.push(sub.clone());
        } else {
            dashed.extend(apply_dash_pattern(
                sub,
                &style.dash_array,
                style.dash_offset,
            ));
        }
    }

    let mut polys = Vec::new();
    for sub in &dashed {
        expand_subpath_stroke(sub, half_w, style.cap, style.join, &mut polys);
    }
    polys
}

fn expand_subpath_stroke(
    sub: &FlattenedSubpath,
    half_w: f32,
    cap: LineCap,
    join: LineJoin,
    out_polys: &mut Vec<Vec<(f32, f32)>>,
) {
    let pts = dedup_consecutive_points(&sub.points);
    if pts.len() < 2 {
        return;
    }
    let seg_count = if sub.closed { pts.len() } else { pts.len() - 1 };
    let mut normals = Vec::with_capacity(seg_count);

    for i in 0..seg_count {
        let a = pts[i];
        let b = pts[(i + 1) % pts.len()];
        let (nx, ny) = unit_left_normal(a, b);
        normals.push((nx, ny));
        let (ox, oy) = (nx * half_w, ny * half_w);
        out_polys.push(vec![
            (a.0 + ox, a.1 + oy),
            (b.0 + ox, b.1 + oy),
            (b.0 - ox, b.1 - oy),
            (a.0 - ox, a.1 - oy),
        ]);
    }

    let join_start = if sub.closed { 0 } else { 1 };
    let join_end = if sub.closed { pts.len() } else { pts.len() - 1 };
    for (vi, &pt) in pts.iter().enumerate().take(join_end).skip(join_start) {
        let prev_i = if vi == 0 { seg_count - 1 } else { vi - 1 };
        let next_i = vi % seg_count;
        push_join_poly(
            pt,
            normals[prev_i],
            normals[next_i],
            half_w,
            join,
            out_polys,
        );
    }

    if !sub.closed {
        let first_dir = unit_dir(pts[1], pts[0]);
        let last_dir = unit_dir(pts[pts.len() - 2], pts[pts.len() - 1]);
        push_cap_poly(pts[0], first_dir, half_w, cap, out_polys);
        push_cap_poly(pts[pts.len() - 1], last_dir, half_w, cap, out_polys);
    }
}

fn push_cap_poly(
    end: (f32, f32),
    outward_dir: (f32, f32),
    half_w: f32,
    cap: LineCap,
    out_polys: &mut Vec<Vec<(f32, f32)>>,
) {
    match cap {
        LineCap::Butt => {}
        LineCap::Square => {
            let (dx, dy) = (outward_dir.0 * half_w, outward_dir.1 * half_w);
            let (nx, ny) = (-dy, dx);
            out_polys.push(vec![
                (end.0 + nx, end.1 + ny),
                (end.0 + dx + nx, end.1 + dy + ny),
                (end.0 + dx - nx, end.1 + dy - ny),
                (end.0 - nx, end.1 - ny),
            ]);
        }
        LineCap::Round => {
            let base_ang = outward_dir.1.atan2(outward_dir.0);
            let steps = ((half_w * 1.5).ceil() as usize).clamp(8, 24);
            let mut poly = Vec::with_capacity(steps + 2);
            poly.push(end);
            for s in 0..=steps {
                let a = base_ang - FRAC_PI_2 + PI * (s as f32) / (steps as f32);
                poly.push((end.0 + a.cos() * half_w, end.1 + a.sin() * half_w));
            }
            out_polys.push(poly);
        }
    }
}

fn push_join_poly(
    vertex: (f32, f32),
    n0: (f32, f32),
    n1: (f32, f32),
    half_w: f32,
    join: LineJoin,
    out_polys: &mut Vec<Vec<(f32, f32)>>,
) {
    let cross = n0.0 * n1.1 - n0.1 * n1.0;
    if cross.abs() < 1e-4 {
        return;
    }
    let sign = if cross > 0.0 { -1.0 } else { 1.0 };
    let (a0, a1) = (
        (n0.0 * sign * half_w, n0.1 * sign * half_w),
        (n1.0 * sign * half_w, n1.1 * sign * half_w),
    );
    let p_a = (vertex.0 + a0.0, vertex.1 + a0.1);
    let p_b = (vertex.0 + a1.0, vertex.1 + a1.1);

    match join {
        LineJoin::Bevel => {
            out_polys.push(vec![vertex, p_a, p_b]);
        }
        LineJoin::Miter { limit } => {
            let dot = (n0.0 * n1.0 + n0.1 * n1.1).clamp(-1.0, 1.0);
            let half_cos = ((1.0 + dot) * 0.5).max(1e-6).sqrt();
            let miter_ratio = 1.0 / half_cos;
            if miter_ratio <= limit.max(1.0) {
                let bx = a0.0 + a1.0;
                let by = a0.1 + a1.1;
                let blen = hypot(bx, by).max(1e-6);
                let mlen = half_w * miter_ratio;
                let tip = (vertex.0 + (bx / blen) * mlen, vertex.1 + (by / blen) * mlen);
                out_polys.push(vec![vertex, p_a, tip, p_b]);
            } else {
                out_polys.push(vec![vertex, p_a, p_b]);
            }
        }
        LineJoin::Round => {
            let ang0 = a0.1.atan2(a0.0);
            let ang1 = a1.1.atan2(a1.0);
            let mut delta = ang1 - ang0;
            while delta > PI {
                delta -= TAU;
            }
            while delta < -PI {
                delta += TAU;
            }
            let steps = ((half_w * delta.abs() * 0.8).ceil() as usize).clamp(4, 20);
            let mut poly = Vec::with_capacity(steps + 2);
            poly.push(vertex);
            for s in 0..=steps {
                let a = ang0 + delta * (s as f32) / (steps as f32);
                poly.push((vertex.0 + a.cos() * half_w, vertex.1 + a.sin() * half_w));
            }
            out_polys.push(poly);
        }
    }
}

/// Analytical 4x vertical sub-scanline coverage rasterizer supporting `NonZero` and `EvenOdd`.
/// Invokes `shade_pixel(x, y, coverage_u8)` for every covered pixel inside `[0, width) x [0, height)`.
pub(crate) fn rasterize_subpaths_coverage<F>(
    subpaths: &[FlattenedSubpath],
    fill_rule: FillRule,
    width: u32,
    height: u32,
    mut shade_pixel: F,
) where
    F: FnMut(u32, u32, u8),
{
    let (segs, ix0, iy0, ix1, iy1) = collect_edge_segments(subpaths, width, height);
    if segs.is_empty() || ix0 >= ix1 || iy0 >= iy1 {
        return;
    }
    let span_w = (ix1 - ix0) as usize;
    let mut crossings: Vec<(f32, i32)> = Vec::with_capacity(32);
    let mut row_cov = vec![0.0f32; span_w];

    for py in iy0..iy1 {
        row_cov.fill(0.0);
        let py_f = py as f32;
        for sub in 0..4 {
            let sy = py_f + ((sub as f32) + 0.5) * 0.25;
            collect_scanline_crossings(&segs, sy, &mut crossings);
            if crossings.len() < 2 {
                continue;
            }
            accumulate_scanline_spans(&crossings, fill_rule, ix0, span_w, &mut row_cov);
        }
        for (col, &cov) in row_cov.iter().enumerate() {
            if cov > 0.002 {
                let a = (cov.clamp(0.0, 1.0) * 255.0).round() as u8;
                if a > 0 {
                    shade_pixel((ix0 as u32) + (col as u32), py as u32, a);
                }
            }
        }
    }
}

fn collect_edge_segments(
    subpaths: &[FlattenedSubpath],
    width: u32,
    height: u32,
) -> (Vec<LineSegmentF32>, i32, i32, i32, i32) {
    let mut segs = Vec::new();
    let mut min_x = f32::MAX;
    let mut min_y = f32::MAX;
    let mut max_x = f32::MIN;
    let mut max_y = f32::MIN;

    for sub in subpaths {
        if sub.points.len() < 3 {
            continue;
        }
        for i in 0..sub.points.len() {
            let (x0, y0) = sub.points[i];
            let (x1, y1) = sub.points[(i + 1) % sub.points.len()];
            min_x = min_x.min(x0);
            min_y = min_y.min(y0);
            max_x = max_x.max(x0);
            max_y = max_y.max(y0);
            if (y0 - y1).abs() > 1e-5 {
                segs.push(LineSegmentF32 { x0, y0, x1, y1 });
            }
        }
    }
    if segs.is_empty() || min_x >= max_x || min_y >= max_y {
        return (Vec::new(), 0, 0, 0, 0);
    }
    let ix0 = (min_x.floor() as i32).max(0);
    let iy0 = (min_y.floor() as i32).max(0);
    let ix1 = (max_x.ceil() as i32).min(width as i32);
    let iy1 = (max_y.ceil() as i32).min(height as i32);
    (segs, ix0, iy0, ix1, iy1)
}

fn collect_scanline_crossings(segs: &[LineSegmentF32], sy: f32, out: &mut Vec<(f32, i32)>) {
    out.clear();
    for seg in segs {
        if seg.y0 <= sy && sy < seg.y1 {
            let t = (sy - seg.y0) / (seg.y1 - seg.y0);
            out.push((seg.x0 + t * (seg.x1 - seg.x0), 1));
        } else if seg.y1 <= sy && sy < seg.y0 {
            let t = (sy - seg.y0) / (seg.y1 - seg.y0);
            out.push((seg.x0 + t * (seg.x1 - seg.x0), -1));
        }
    }
    out.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
}

fn accumulate_scanline_spans(
    crossings: &[(f32, i32)],
    fill_rule: FillRule,
    ix0: i32,
    span_w: usize,
    row_cov: &mut [f32],
) {
    let mut winding = 0i32;
    let mut inside = false;
    let mut span_start = 0.0f32;

    for &(cx, dir) in crossings {
        let was_inside = inside;
        winding += dir;
        inside = match fill_rule {
            FillRule::NonZero => winding != 0,
            FillRule::EvenOdd => (winding & 1) != 0,
        };
        if !was_inside && inside {
            span_start = cx;
        } else if was_inside && !inside && cx > span_start {
            let c0 = ((span_start.floor() as i32) - ix0).max(0) as usize;
            let c1 = (((cx.ceil() as i32) - ix0).max(0) as usize).min(span_w);
            for (offset, cell) in row_cov[c0..c1].iter_mut().enumerate() {
                let px_l = (ix0 + (c0 + offset) as i32) as f32;
                let overlap = (cx.min(px_l + 1.0) - span_start.max(px_l)).max(0.0);
                *cell += overlap * 0.25;
            }
        }
    }
}

/// Fills `path` onto `pixmap` using analytical 4x coverage, `fill_rule`, and SWAR blending.
pub fn fill_vector_path(
    pixmap: &mut RgbaPixmap,
    path: &VectorPath,
    fill_rule: FillRule,
    rgba: [u8; 4],
) {
    if rgba[3] == 0 {
        return;
    }
    let subpaths = path.flatten(0.25);
    fill_flattened_subpaths(pixmap, &subpaths, fill_rule, rgba);
}

/// Strokes `path` onto `pixmap` by expanding caps, joins, and dashes into analytical coverage fill.
pub fn stroke_vector_path(
    pixmap: &mut RgbaPixmap,
    path: &VectorPath,
    style: &StrokeStyle,
    rgba: [u8; 4],
) {
    if rgba[3] == 0 || style.width <= 0.0 {
        return;
    }
    let polys = expand_path_stroke(path, style);
    let subpaths: Vec<FlattenedSubpath> = polys
        .into_iter()
        .map(|points| FlattenedSubpath {
            points,
            closed: true,
        })
        .collect();
    fill_flattened_subpaths(pixmap, &subpaths, FillRule::NonZero, rgba);
}

fn fill_flattened_subpaths(
    pixmap: &mut RgbaPixmap,
    subpaths: &[FlattenedSubpath],
    fill_rule: FillRule,
    rgba: [u8; 4],
) {
    let w = pixmap.width;
    let h = pixmap.height;
    let base_alpha = rgba[3] as u32;
    let pixels = &mut pixmap.pixels;
    rasterize_subpaths_coverage(subpaths, fill_rule, w, h, |px, py, cov| {
        let eff_a = ((base_alpha * (cov as u32) + 127) / 255) as u8;
        if eff_a == 0 {
            return;
        }
        let off = (((py as usize) * (w as usize)) + (px as usize)) * 4;
        let dst_px = u32::from_le_bytes([
            pixels[off],
            pixels[off + 1],
            pixels[off + 2],
            pixels[off + 3],
        ]);
        let src_px = pack_rgba_u32([rgba[0], rgba[1], rgba[2], eff_a]);
        let out = blend_over_packed_u32(dst_px, src_px).to_le_bytes();
        pixels[off..off + 4].copy_from_slice(&out);
    });
}

fn dedup_consecutive_points(pts: &[(f32, f32)]) -> Vec<(f32, f32)> {
    let mut out: Vec<(f32, f32)> = Vec::with_capacity(pts.len());
    for &p in pts {
        if let Some(&last) = out.last() {
            if hypot(p.0 - last.0, p.1 - last.1) <= 1e-4 {
                continue;
            }
        }
        out.push(p);
    }
    out
}

#[inline]
fn hypot(dx: f32, dy: f32) -> f32 {
    (dx * dx + dy * dy).sqrt()
}

#[inline]
fn unit_dir(a: (f32, f32), b: (f32, f32)) -> (f32, f32) {
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let len = hypot(dx, dy);
    if len <= 1e-6 {
        (1.0, 0.0)
    } else {
        (dx / len, dy / len)
    }
}

#[inline]
fn unit_left_normal(a: (f32, f32), b: (f32, f32)) -> (f32, f32) {
    let (dx, dy) = unit_dir(a, b);
    (-dy, dx)
}
