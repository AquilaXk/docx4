// SPDX-License-Identifier: MIT OR Apache-2.0
//! General convex polygon clipping (Sutherland-Hodgman), Greiner-Hormann style boolean
//! polygon set operations (`Intersection`, `Union`, `Difference`), Douglas-Peucker simplification,
//! and orientation / convexity / simplicity predicates.

use crate::bezier_clip::{point_in_polygon, polygon_signed_area, FillRuleKind, Point2F};

/// Boolean set operation between two simple 2D polygons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PolyBoolOp {
    Intersection,
    Union,
    Difference,
}

/// Ensures a polygon's vertex ring is counter-clockwise (positive signed area).
pub fn orient_ccw(poly: &[Point2F]) -> Vec<Point2F> {
    let mut out = poly.to_vec();
    if polygon_signed_area(&out) < 0.0 {
        out.reverse();
    }
    out
}

/// Computes total perimeter length of a closed polygon.
pub fn polygon_perimeter(poly: &[Point2F]) -> f64 {
    if poly.len() < 2 {
        return 0.0;
    }
    let mut sum = 0.0;
    for i in 0..poly.len() {
        sum += poly[i].distance(poly[(i + 1) % poly.len()]);
    }
    sum
}

/// Tests whether a simple polygon is convex (consistent cross-product sign along all vertices).
pub fn polygon_is_convex(poly: &[Point2F]) -> bool {
    if poly.len() < 3 {
        return false;
    }
    let mut sign = 0.0f64;
    let n = poly.len();
    for i in 0..n {
        let a = poly[i];
        let b = poly[(i + 1) % n];
        let c = poly[(i + 2) % n];
        let cross = b.sub(a).cross(c.sub(b));
        if cross.abs() <= 1e-10 {
            continue;
        }
        if sign == 0.0 {
            sign = cross;
        } else if sign * cross < 0.0 {
            return false;
        }
    }
    sign != 0.0
}

/// Tests whether a polygon has no non-adjacent self-intersecting edges.
pub fn polygon_is_simple(poly: &[Point2F]) -> bool {
    let n = poly.len();
    if n < 3 {
        return false;
    }
    for i in 0..n {
        let a0 = poly[i];
        let a1 = poly[(i + 1) % n];
        for j in (i + 2)..n {
            if i == 0 && j == n - 1 {
                continue;
            }
            let b0 = poly[j];
            let b1 = poly[(j + 1) % n];
            if segment_intersection_params(a0, a1, b0, b1).is_some() {
                return false;
            }
        }
    }
    true
}

/// Clips `subject` against an arbitrary convex `clip_poly` using Sutherland-Hodgman.
pub fn clip_polygon_convex(subject: &[Point2F], clip_poly: &[Point2F]) -> Vec<Point2F> {
    if subject.len() < 3 || clip_poly.len() < 3 {
        return Vec::new();
    }
    let clip = orient_ccw(clip_poly);
    let mut output = subject.to_vec();
    for i in 0..clip.len() {
        if output.is_empty() {
            break;
        }
        let edge_a = clip[i];
        let edge_b = clip[(i + 1) % clip.len()];
        output = clip_against_edge(&output, edge_a, edge_b);
    }
    dedup_polygon_ring(output)
}

fn clip_against_edge(poly: &[Point2F], edge_a: Point2F, edge_b: Point2F) -> Vec<Point2F> {
    let edge_dir = edge_b.sub(edge_a);
    let mut out = Vec::with_capacity(poly.len() + 2);
    let mut prev = poly[poly.len() - 1];
    let mut prev_in = edge_dir.cross(prev.sub(edge_a)) >= -1e-10;
    for &curr in poly {
        let curr_in = edge_dir.cross(curr.sub(edge_a)) >= -1e-10;
        if curr_in {
            if !prev_in {
                out.push(line_edge_intersection(prev, curr, edge_a, edge_b));
            }
            out.push(curr);
        } else if prev_in {
            out.push(line_edge_intersection(prev, curr, edge_a, edge_b));
        }
        prev = curr;
        prev_in = curr_in;
    }
    out
}

fn line_edge_intersection(p0: Point2F, p1: Point2F, e0: Point2F, e1: Point2F) -> Point2F {
    let d1 = p1.sub(p0);
    let d2 = e1.sub(e0);
    let denom = d1.cross(d2);
    if denom.abs() <= 1e-12 {
        return p0.lerp(p1, 0.5);
    }
    let t = (e0.sub(p0).cross(d2) / denom).clamp(0.0, 1.0);
    p0.lerp(p1, t)
}

fn dedup_polygon_ring(raw: Vec<Point2F>) -> Vec<Point2F> {
    let mut out: Vec<Point2F> = Vec::with_capacity(raw.len());
    for pt in raw {
        if out.last().is_none_or(|p| p.distance_sq(pt) > 1e-10) {
            out.push(pt);
        }
    }
    while out.len() > 1 {
        let same_end = out
            .last()
            .map(|&l| l.distance_sq(out[0]) <= 1e-10)
            .unwrap_or(false);
        if same_end {
            out.pop();
        } else {
            break;
        }
    }
    if out.len() < 3 {
        Vec::new()
    } else {
        out
    }
}

/// Computes `(t_a, t_b, intersection_point)` if segments `(a0, a1)` and `(b0, b1)` intersect strictly inside `[0, 1]`.
pub(crate) fn segment_intersection_params(
    a0: Point2F,
    a1: Point2F,
    b0: Point2F,
    b1: Point2F,
) -> Option<(f64, f64, Point2F)> {
    let da = a1.sub(a0);
    let db = b1.sub(b0);
    let denom = da.cross(db);
    if denom.abs() <= 1e-12 {
        return None;
    }
    let diff = b0.sub(a0);
    let ta = diff.cross(db) / denom;
    let tb = diff.cross(da) / denom;
    if (0.0..=1.0).contains(&ta) && (0.0..=1.0).contains(&tb) {
        Some((ta, tb, a0.lerp(a1, ta)))
    } else {
        None
    }
}

#[derive(Debug, Clone)]
struct GhVertex {
    pt: Point2F,
    intersect: bool,
    entry: bool,
    neighbor: Option<usize>,
    visited: bool,
}

/// Computes Greiner-Hormann polygon boolean set operation (`Intersection`, `Union`, `Difference`)
/// for two simple polygons, returning zero or more resulting contours.
pub fn polygon_boolean_op(
    subject_raw: &[Point2F],
    clip_raw: &[Point2F],
    op: PolyBoolOp,
) -> Vec<Vec<Point2F>> {
    if subject_raw.len() < 3 || clip_raw.len() < 3 {
        return handle_empty_boolean(subject_raw, clip_raw, op);
    }
    let subj = orient_ccw(subject_raw);
    let clip = orient_ccw(clip_raw);
    let (mut s_nodes, mut c_nodes, cross_count) = build_gh_lists(&subj, &clip);
    if cross_count == 0 {
        return resolve_no_crossing_boolean(&subj, &clip, op);
    }
    mark_gh_entry_exit(&mut s_nodes, &clip, op == PolyBoolOp::Intersection);
    mark_gh_entry_exit(
        &mut c_nodes,
        &subj,
        matches!(op, PolyBoolOp::Intersection | PolyBoolOp::Difference),
    );
    trace_gh_contours(&mut s_nodes, &mut c_nodes)
}

fn handle_empty_boolean(subj: &[Point2F], clip: &[Point2F], op: PolyBoolOp) -> Vec<Vec<Point2F>> {
    match op {
        PolyBoolOp::Intersection => Vec::new(),
        PolyBoolOp::Union => {
            let mut res = Vec::new();
            if subj.len() >= 3 {
                res.push(orient_ccw(subj));
            }
            if clip.len() >= 3 {
                res.push(orient_ccw(clip));
            }
            res
        }
        PolyBoolOp::Difference => {
            if subj.len() >= 3 {
                vec![orient_ccw(subj)]
            } else {
                Vec::new()
            }
        }
    }
}

fn resolve_no_crossing_boolean(
    subj: &[Point2F],
    clip: &[Point2F],
    op: PolyBoolOp,
) -> Vec<Vec<Point2F>> {
    let s_in_c = point_in_polygon(clip, subj[0], FillRuleKind::NonZeroWinding);
    let c_in_s = point_in_polygon(subj, clip[0], FillRuleKind::NonZeroWinding);
    match op {
        PolyBoolOp::Intersection => {
            if s_in_c {
                vec![subj.to_vec()]
            } else if c_in_s {
                vec![clip.to_vec()]
            } else {
                Vec::new()
            }
        }
        PolyBoolOp::Union => {
            if s_in_c {
                vec![clip.to_vec()]
            } else if c_in_s {
                vec![subj.to_vec()]
            } else {
                vec![subj.to_vec(), clip.to_vec()]
            }
        }
        PolyBoolOp::Difference => {
            if s_in_c {
                Vec::new()
            } else if c_in_s {
                let mut hole = clip.to_vec();
                hole.reverse();
                vec![subj.to_vec(), hole]
            } else {
                vec![subj.to_vec()]
            }
        }
    }
}

fn build_gh_lists(subj: &[Point2F], clip: &[Point2F]) -> (Vec<GhVertex>, Vec<GhVertex>, usize) {
    let mut s_splits: Vec<Vec<(f64, Point2F, usize)>> = vec![Vec::new(); subj.len()];
    let mut c_splits: Vec<Vec<(f64, Point2F, usize)>> = vec![Vec::new(); clip.len()];
    let mut pairs: Vec<(usize, f64, usize, f64, Point2F)> = Vec::new();
    for i in 0..subj.len() {
        let a0 = subj[i];
        let a1 = subj[(i + 1) % subj.len()];
        for j in 0..clip.len() {
            let b0 = clip[j];
            let b1 = clip[(j + 1) % clip.len()];
            if let Some((ta, tb, pt)) = segment_intersection_params(a0, a1, b0, b1) {
                if ta > 1e-9 && ta < 1.0 - 1e-9 && tb > 1e-9 && tb < 1.0 - 1e-9 {
                    let pid = pairs.len();
                    pairs.push((i, ta, j, tb, pt));
                    s_splits[i].push((ta, pt, pid));
                    c_splits[j].push((tb, pt, pid));
                }
            }
        }
    }
    let (mut s_nodes, s_pair_pos) = materialize_ring(subj, &mut s_splits, pairs.len());
    let (mut c_nodes, c_pair_pos) = materialize_ring(clip, &mut c_splits, pairs.len());
    for pid in 0..pairs.len() {
        let si = s_pair_pos[pid];
        let ci = c_pair_pos[pid];
        s_nodes[si].neighbor = Some(ci);
        c_nodes[ci].neighbor = Some(si);
    }
    (s_nodes, c_nodes, pairs.len())
}

fn materialize_ring(
    poly: &[Point2F],
    splits: &mut [Vec<(f64, Point2F, usize)>],
    pair_count: usize,
) -> (Vec<GhVertex>, Vec<usize>) {
    let mut nodes = Vec::with_capacity(poly.len() + pair_count);
    let mut pair_pos = vec![0usize; pair_count];
    for (i, &pt) in poly.iter().enumerate() {
        nodes.push(GhVertex {
            pt,
            intersect: false,
            entry: false,
            neighbor: None,
            visited: false,
        });
        splits[i].sort_by(|a, b| a.0.total_cmp(&b.0));
        for &(_alpha, ipt, pid) in &splits[i] {
            pair_pos[pid] = nodes.len();
            nodes.push(GhVertex {
                pt: ipt,
                intersect: true,
                entry: false,
                neighbor: None,
                visited: false,
            });
        }
    }
    (nodes, pair_pos)
}

fn mark_gh_entry_exit(nodes: &mut [GhVertex], other: &[Point2F], invert_status: bool) {
    let inside0 = point_in_polygon(other, nodes[0].pt, FillRuleKind::NonZeroWinding);
    let mut status = if invert_status { !inside0 } else { inside0 };
    for node in nodes.iter_mut() {
        if node.intersect {
            node.entry = status;
            status = !status;
        }
    }
}

fn trace_gh_contours(s_nodes: &mut [GhVertex], c_nodes: &mut [GhVertex]) -> Vec<Vec<Point2F>> {
    let mut contours = Vec::new();
    for start in 0..s_nodes.len() {
        if !s_nodes[start].intersect || s_nodes[start].visited {
            continue;
        }
        let ring = walk_single_contour(s_nodes, c_nodes, start);
        let cleaned = dedup_polygon_ring(ring);
        if cleaned.len() >= 3 && polygon_signed_area(&cleaned).abs() > 1e-6 {
            contours.push(cleaned);
        }
    }
    contours
}

fn walk_single_contour(
    s_nodes: &mut [GhVertex],
    c_nodes: &mut [GhVertex],
    start: usize,
) -> Vec<Point2F> {
    let mut ring = Vec::new();
    let mut on_subj = true;
    let mut idx = start;
    let limit = (s_nodes.len() + c_nodes.len()) * 2 + 4;
    for _ in 0..limit {
        let cur = if on_subj {
            &mut s_nodes[idx]
        } else {
            &mut c_nodes[idx]
        };
        let (pt, entry, already) = (cur.pt, cur.entry, cur.visited);
        cur.visited = true;
        if already && on_subj && idx == start && !ring.is_empty() {
            break;
        }
        ring.push(pt);
        let active = if on_subj {
            &mut *s_nodes
        } else {
            &mut *c_nodes
        };
        idx = advance_until_intersect(active, idx, active.len(), entry, &mut ring);
        active[idx].visited = true;
        let Some(nb) = active[idx].neighbor else {
            break;
        };
        on_subj = !on_subj;
        idx = nb;
        if on_subj && idx == start {
            break;
        }
    }
    ring
}

fn advance_until_intersect(
    nodes: &[GhVertex],
    mut idx: usize,
    len: usize,
    forward: bool,
    ring: &mut Vec<Point2F>,
) -> usize {
    for _ in 0..len {
        idx = if forward {
            (idx + 1) % len
        } else {
            (idx + len - 1) % len
        };
        if nodes[idx].intersect {
            return idx;
        }
        ring.push(nodes[idx].pt);
    }
    idx
}

/// Simplifies a polyline using the Ramer-Douglas-Peucker algorithm with tolerance `epsilon`.
pub fn simplify_douglas_peucker(points: &[Point2F], epsilon: f64) -> Vec<Point2F> {
    if points.len() <= 2 || epsilon <= 0.0 {
        return points.to_vec();
    }
    let eps_sq = epsilon * epsilon;
    let mut keep = vec![false; points.len()];
    keep[0] = true;
    keep[points.len() - 1] = true;
    let mut stack = vec![(0usize, points.len() - 1)];
    while let Some((lo, hi)) = stack.pop() {
        if hi <= lo + 1 {
            continue;
        }
        let (max_idx, max_d2) = farthest_vertex_sq(points, lo, hi);
        if max_d2 > eps_sq {
            keep[max_idx] = true;
            stack.push((lo, max_idx));
            stack.push((max_idx, hi));
        }
    }
    points
        .iter()
        .enumerate()
        .filter_map(|(i, &p)| if keep[i] { Some(p) } else { None })
        .collect()
}

fn farthest_vertex_sq(points: &[Point2F], lo: usize, hi: usize) -> (usize, f64) {
    let a = points[lo];
    let b = points[hi];
    let mut best_idx = lo;
    let mut best_d2 = -1.0;
    for (idx, &p) in points.iter().enumerate().take(hi).skip(lo + 1) {
        let d2 = point_to_segment_dist_sq(p, a, b);
        if d2 > best_d2 {
            best_d2 = d2;
            best_idx = idx;
        }
    }
    (best_idx, best_d2)
}

fn point_to_segment_dist_sq(p: Point2F, a: Point2F, b: Point2F) -> f64 {
    let ab = b.sub(a);
    let len_sq = ab.dot(ab);
    if len_sq <= 1e-12 {
        return p.distance_sq(a);
    }
    let t = (p.sub(a).dot(ab) / len_sq).clamp(0.0, 1.0);
    p.distance_sq(a.lerp(b, t))
}
