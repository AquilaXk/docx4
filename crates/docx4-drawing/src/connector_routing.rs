//! DrawingML connector geometry (`bentConnector2..5`, `curvedConnector2..5`, `straightConnector1`),
//! obstacle-avoiding A* orthogonal channel router, and exact trimmed line-end arrowhead synthesis.

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};

use docx4_units::{sin_cos_ooxml_60k_q16, AabbTwip, PointTwip, Twip};

use crate::{ArrowEndSpec, ArrowHeadKind};

/// Connector routing topology family matching ECMA-376 connector presets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectorTopology {
    Straight,
    Bent2,
    Bent3,
    Bent4,
    Bent5,
    Curved2,
    Curved3,
    Curved4,
    Curved5,
}

impl ConnectorTopology {
    /// Parses an OOXML connector `prst` attribute into a `ConnectorTopology`.
    pub(crate) fn from_prst_name(name: &str) -> Option<Self> {
        let topo = match name {
            "line" | "straightConnector1" => Self::Straight,
            "bentConnector2" => Self::Bent2,
            "bentConnector3" => Self::Bent3,
            "bentConnector4" => Self::Bent4,
            "bentConnector5" => Self::Bent5,
            "curvedConnector2" => Self::Curved2,
            "curvedConnector3" => Self::Curved3,
            "curvedConnector4" => Self::Curved4,
            "curvedConnector5" => Self::Curved5,
            _ => return None,
        };
        Some(topo)
    }
}

/// Cardinal connection port side on a shape bounding box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortSide {
    Top,
    Right,
    Bottom,
    Left,
    Auto,
}

/// Anchor point and outward exit normal for obstacle-avoiding connector routing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ConnectorPort {
    pub point: PointTwip,
    pub side: PortSide,
}

impl ConnectorPort {
    /// Returns the unit outward escape direction for this port side.
    pub fn normal(self) -> (i32, i32) {
        match self.side {
            PortSide::Top => (0, -1),
            PortSide::Right => (1, 0),
            PortSide::Bottom => (0, 1),
            PortSide::Left => (-1, 0),
            PortSide::Auto => (0, 0),
        }
    }
}

/// Evaluates local `(0..w, 0..h)` polyline vertices for any OOXML straight/bent/curved connector.
pub fn tessellate_connector_topology(
    topo: ConnectorTopology,
    w: i32,
    h: i32,
    adjustments: &[(String, i32)],
) -> Vec<PointTwip> {
    let a1 = lookup_adj(adjustments, "adj1", 50_000).clamp(0, 100_000);
    let a2 = lookup_adj(adjustments, "adj2", 50_000).clamp(0, 100_000);
    let a3 = lookup_adj(adjustments, "adj3", 50_000).clamp(0, 100_000);
    let x1 = scale_adj(w, a1);
    let y2 = scale_adj(h, a2);
    let x3 = scale_adj(w, a3);
    match topo {
        ConnectorTopology::Straight => vec![PointTwip::new(0, 0), PointTwip::new(w, h)],
        ConnectorTopology::Bent2 => vec![
            PointTwip::new(0, 0),
            PointTwip::new(w, 0),
            PointTwip::new(w, h),
        ],
        ConnectorTopology::Bent3 => vec![
            PointTwip::new(0, 0),
            PointTwip::new(x1, 0),
            PointTwip::new(x1, h),
            PointTwip::new(w, h),
        ],
        ConnectorTopology::Bent4 => vec![
            PointTwip::new(0, 0),
            PointTwip::new(x1, 0),
            PointTwip::new(x1, y2),
            PointTwip::new(w, y2),
            PointTwip::new(w, h),
        ],
        ConnectorTopology::Bent5 => vec![
            PointTwip::new(0, 0),
            PointTwip::new(x1, 0),
            PointTwip::new(x1, y2),
            PointTwip::new(x3, y2),
            PointTwip::new(x3, h),
            PointTwip::new(w, h),
        ],
        ConnectorTopology::Curved2 => eval_curved_connector2(w, h),
        ConnectorTopology::Curved3 => eval_curved_connector3(w, h, x1),
        ConnectorTopology::Curved4 => eval_curved_connector4(w, h, x1, y2),
        ConnectorTopology::Curved5 => eval_curved_connector5(w, h, x1, y2, x3),
    }
}

/// Synthesizes head and tail arrowheads on a transformed open connector polyline and cleanly trims
/// the polyline shaft so neither solid nor dashed strokes poke through tips or distort notches.
#[allow(clippy::too_many_arguments)]
pub fn apply_line_ends_and_trim(
    pts: &mut Vec<PointTwip>,
    stroke_w: Twip,
    color_hex: &str,
    head_end: ArrowEndSpec,
    tail_end: ArrowEndSpec,
    filled_heads: &mut Vec<(Vec<PointTwip>, String)>,
    open_heads: &mut Vec<(Vec<PointTwip>, String, Twip)>,
    bounds: &mut AabbTwip,
) {
    if pts.len() < 2 {
        return;
    }
    let head_trim = if head_end.kind != ArrowHeadKind::None {
        extract_start_tangent(pts).map(|(from, tip)| {
            build_single_arrowhead(
                from,
                tip,
                stroke_w,
                color_hex,
                head_end,
                filled_heads,
                open_heads,
                bounds,
            )
        })
    } else {
        None
    };
    let tail_trim = if tail_end.kind != ArrowHeadKind::None {
        extract_end_tangent(pts).map(|(from, tip)| {
            build_single_arrowhead(
                from,
                tip,
                stroke_w,
                color_hex,
                tail_end,
                filled_heads,
                open_heads,
                bounds,
            )
        })
    } else {
        None
    };
    let total_len = polyline_arc_length(pts);
    let max_each = (total_len * 0.46).max(0.0);
    if let Some(trim) = head_trim {
        trim_polyline_start(pts, trim.min(max_each));
    }
    if let Some(trim) = tail_trim {
        trim_polyline_end(pts, trim.min(max_each));
    }
}

/// Builds a single arrowhead marker at `tip` pointing along `(tip - from)` and returns exact shaft trim length.
#[allow(clippy::too_many_arguments)]
pub fn build_single_arrowhead(
    from: PointTwip,
    tip: PointTwip,
    stroke_w: Twip,
    color_hex: &str,
    spec: ArrowEndSpec,
    filled_heads: &mut Vec<(Vec<PointTwip>, String)>,
    open_heads: &mut Vec<(Vec<PointTwip>, String, Twip)>,
    bounds: &mut AabbTwip,
) -> f64 {
    let dx = (tip.x.0 - from.x.0) as f64;
    let dy = (tip.y.0 - from.y.0) as f64;
    let seg_len = (dx * dx + dy * dy).sqrt();
    if seg_len < 1e-3 {
        return 0.0;
    }
    let (ux, uy) = (dx / seg_len, dy / seg_len);
    let (nx, ny) = (-uy, ux);
    let base_sw = stroke_w.0.max(18);
    let head_len = (((base_sw * 5 + 70) * spec.len_size.multiplier_q8()) >> 8).max(90) as f64;
    let half_w = (((base_sw * 3 + 45) * spec.width_size.multiplier_q8()) >> 8).max(56) as f64;
    let (tx, ty) = (tip.x.0 as f64, tip.y.0 as f64);

    match spec.kind {
        ArrowHeadKind::None => 0.0,
        ArrowHeadKind::Triangle => emit_triangle_head(
            tip,
            tx,
            ty,
            ux,
            uy,
            nx,
            ny,
            head_len,
            half_w,
            color_hex,
            filled_heads,
            bounds,
        ),
        ArrowHeadKind::Stealth => emit_stealth_head(
            tip,
            tx,
            ty,
            ux,
            uy,
            nx,
            ny,
            head_len,
            half_w,
            color_hex,
            filled_heads,
            bounds,
        ),
        ArrowHeadKind::Diamond => emit_diamond_head(
            tip,
            tx,
            ty,
            ux,
            uy,
            nx,
            ny,
            head_len,
            half_w,
            color_hex,
            filled_heads,
            bounds,
        ),
        ArrowHeadKind::Oval => emit_oval_head(
            tx,
            ty,
            ux,
            uy,
            nx,
            ny,
            head_len,
            half_w,
            color_hex,
            filled_heads,
            bounds,
        ),
        ArrowHeadKind::OpenArrow => emit_open_arrow_head(
            tip, tx, ty, ux, uy, nx, ny, head_len, half_w, stroke_w, color_hex, open_heads, bounds,
        ),
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_triangle_head(
    tip: PointTwip,
    tx: f64,
    ty: f64,
    ux: f64,
    uy: f64,
    nx: f64,
    ny: f64,
    head_len: f64,
    half_w: f64,
    color_hex: &str,
    filled_heads: &mut Vec<(Vec<PointTwip>, String)>,
    bounds: &mut AabbTwip,
) -> f64 {
    let (bx, by) = (tx - ux * head_len, ty - uy * head_len);
    let left = PointTwip::new(
        (bx + nx * half_w).round() as i32,
        (by + ny * half_w).round() as i32,
    );
    let right = PointTwip::new(
        (bx - nx * half_w).round() as i32,
        (by - ny * half_w).round() as i32,
    );
    let poly = vec![tip, left, right];
    expand_bounds_slice(bounds, &poly);
    filled_heads.push((poly, color_hex.to_string()));
    head_len * 0.92
}

#[allow(clippy::too_many_arguments)]
fn emit_stealth_head(
    tip: PointTwip,
    tx: f64,
    ty: f64,
    ux: f64,
    uy: f64,
    nx: f64,
    ny: f64,
    head_len: f64,
    half_w: f64,
    color_hex: &str,
    filled_heads: &mut Vec<(Vec<PointTwip>, String)>,
    bounds: &mut AabbTwip,
) -> f64 {
    let (bx, by) = (tx - ux * head_len, ty - uy * head_len);
    let notch_dist = head_len * 0.72;
    let notch = PointTwip::new(
        (tx - ux * notch_dist).round() as i32,
        (ty - uy * notch_dist).round() as i32,
    );
    let left = PointTwip::new(
        (bx + nx * half_w).round() as i32,
        (by + ny * half_w).round() as i32,
    );
    let right = PointTwip::new(
        (bx - nx * half_w).round() as i32,
        (by - ny * half_w).round() as i32,
    );
    let poly = vec![tip, left, notch, right];
    expand_bounds_slice(bounds, &poly);
    filled_heads.push((poly, color_hex.to_string()));
    notch_dist
}

#[allow(clippy::too_many_arguments)]
fn emit_diamond_head(
    tip: PointTwip,
    tx: f64,
    ty: f64,
    ux: f64,
    uy: f64,
    nx: f64,
    ny: f64,
    head_len: f64,
    half_w: f64,
    color_hex: &str,
    filled_heads: &mut Vec<(Vec<PointTwip>, String)>,
    bounds: &mut AabbTwip,
) -> f64 {
    let (mx, my) = (tx - ux * (head_len * 0.5), ty - uy * (head_len * 0.5));
    let back = PointTwip::new(
        (tx - ux * head_len).round() as i32,
        (ty - uy * head_len).round() as i32,
    );
    let left = PointTwip::new(
        (mx + nx * half_w).round() as i32,
        (my + ny * half_w).round() as i32,
    );
    let right = PointTwip::new(
        (mx - nx * half_w).round() as i32,
        (my - ny * half_w).round() as i32,
    );
    let poly = vec![tip, left, back, right];
    expand_bounds_slice(bounds, &poly);
    filled_heads.push((poly, color_hex.to_string()));
    head_len * 0.90
}

#[allow(clippy::too_many_arguments)]
fn emit_oval_head(
    tx: f64,
    ty: f64,
    ux: f64,
    uy: f64,
    nx: f64,
    ny: f64,
    head_len: f64,
    half_w: f64,
    color_hex: &str,
    filled_heads: &mut Vec<(Vec<PointTwip>, String)>,
    bounds: &mut AabbTwip,
) -> f64 {
    let rx = (head_len * 0.44).max(36.0);
    let ry = (half_w * 0.78).max(36.0);
    let cx = tx - ux * rx;
    let cy = ty - uy * rx;
    let mut poly = Vec::with_capacity(16);
    for k in 0..16 {
        let (s_q16, c_q16) = sin_cos_ooxml_60k_q16(((k as i64) * 360 * 60_000) / 16);
        let lc = (c_q16 as f64) / 65_536.0;
        let ls = (s_q16 as f64) / 65_536.0;
        let px = cx + ux * (rx * lc) + nx * (ry * ls);
        let py = cy + uy * (rx * lc) + ny * (ry * ls);
        let p = PointTwip::new(px.round() as i32, py.round() as i32);
        bounds.expand_point(p);
        poly.push(p);
    }
    filled_heads.push((poly, color_hex.to_string()));
    rx * 1.45
}

#[allow(clippy::too_many_arguments)]
fn emit_open_arrow_head(
    tip: PointTwip,
    tx: f64,
    ty: f64,
    ux: f64,
    uy: f64,
    nx: f64,
    ny: f64,
    head_len: f64,
    half_w: f64,
    stroke_w: Twip,
    color_hex: &str,
    open_heads: &mut Vec<(Vec<PointTwip>, String, Twip)>,
    bounds: &mut AabbTwip,
) -> f64 {
    let (bx, by) = (tx - ux * head_len, ty - uy * head_len);
    let left = PointTwip::new(
        (bx + nx * half_w).round() as i32,
        (by + ny * half_w).round() as i32,
    );
    let right = PointTwip::new(
        (bx - nx * half_w).round() as i32,
        (by - ny * half_w).round() as i32,
    );
    bounds.expand_point(tip);
    bounds.expand_point(left);
    bounds.expand_point(right);
    open_heads.push((vec![left, tip, right], color_hex.to_string(), stroke_w));
    ((stroke_w.0 as f64) * 0.75).max(head_len * 0.14)
}

/// Trims `dist` twips from the start of an open polyline, collapsing consumed leading segments.
pub fn trim_polyline_start(pts: &mut Vec<PointTwip>, dist: f64) {
    if pts.len() < 2 || dist <= 1e-3 {
        return;
    }
    let mut rem = dist;
    while pts.len() >= 2 {
        let seg = segment_len(pts[0], pts[1]);
        if seg <= 1e-6 {
            pts.remove(0);
            continue;
        }
        if rem < seg - 1e-3 {
            let t = rem / seg;
            pts[0] = lerp_pt(pts[0], pts[1], t);
            return;
        }
        if pts.len() == 2 {
            pts[0] = lerp_pt(pts[0], pts[1], 0.92);
            return;
        }
        rem -= seg;
        pts.remove(0);
    }
}

/// Trims `dist` twips from the end of an open polyline, collapsing consumed trailing segments.
pub fn trim_polyline_end(pts: &mut Vec<PointTwip>, dist: f64) {
    if pts.len() < 2 || dist <= 1e-3 {
        return;
    }
    pts.reverse();
    trim_polyline_start(pts, dist);
    pts.reverse();
}

/// Routes an obstacle-avoiding orthogonal polyline between two ports using A* on a Hanan channel grid.
pub fn route_orthogonal_avoiding_obstacles(
    start: ConnectorPort,
    end: ConnectorPort,
    obstacles: &[AabbTwip],
    clearance_twip: i32,
) -> Vec<PointTwip> {
    let pad = clearance_twip.max(40);
    let s_esc = escape_point(start, pad);
    let e_esc = escape_point(end, pad);
    let (xs, ys) = build_channel_grid_coords(start.point, end.point, s_esc, e_esc, obstacles, pad);
    let (Some(si), Some(ei)) = (
        find_grid_index(&xs, &ys, s_esc),
        find_grid_index(&xs, &ys, e_esc),
    ) else {
        return simplify_orthogonal_path(vec![start.point, s_esc, e_esc, end.point]);
    };
    let raw = match astar_orthogonal_grid(&xs, &ys, si, ei, obstacles, pad / 2) {
        Some(mut mid) => {
            let mut full = Vec::with_capacity(mid.len() + 2);
            full.push(start.point);
            full.append(&mut mid);
            full.push(end.point);
            full
        }
        None => vec![
            start.point,
            s_esc,
            PointTwip::new(e_esc.x.0, s_esc.y.0),
            e_esc,
            end.point,
        ],
    };
    simplify_orthogonal_path(raw)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct GridState {
    f_score: i64,
    g_score: i64,
    gx: usize,
    gy: usize,
    dir: u8,
}

impl Ord for GridState {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .f_score
            .cmp(&self.f_score)
            .then_with(|| other.g_score.cmp(&self.g_score))
    }
}

impl PartialOrd for GridState {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn astar_orthogonal_grid(
    xs: &[i32],
    ys: &[i32],
    start: (usize, usize),
    goal: (usize, usize),
    obstacles: &[AabbTwip],
    infl: i32,
) -> Option<Vec<PointTwip>> {
    let mut heap = BinaryHeap::new();
    let mut best_g: HashMap<(usize, usize, u8), i64> = HashMap::new();
    let mut parent: HashMap<(usize, usize, u8), (usize, usize, u8)> = HashMap::new();
    let h0 = manhattan_grid(xs, ys, start, goal);
    heap.push(GridState {
        f_score: h0,
        g_score: 0,
        gx: start.0,
        gy: start.1,
        dir: 0,
    });
    best_g.insert((start.0, start.1, 0), 0);

    let mut expansions = 0usize;
    while let Some(cur) = heap.pop() {
        if (cur.gx, cur.gy) == goal {
            return Some(reconstruct_grid_path(
                xs,
                ys,
                (cur.gx, cur.gy, cur.dir),
                &parent,
            ));
        }
        expansions += 1;
        if expansions > 4096 {
            break;
        }
        if cur.g_score > *best_g.get(&(cur.gx, cur.gy, cur.dir)).unwrap_or(&i64::MAX) {
            continue;
        }
        expand_grid_neighbors(
            cur,
            xs,
            ys,
            goal,
            obstacles,
            infl,
            &mut best_g,
            &mut parent,
            &mut heap,
        );
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn expand_grid_neighbors(
    cur: GridState,
    xs: &[i32],
    ys: &[i32],
    goal: (usize, usize),
    obstacles: &[AabbTwip],
    infl: i32,
    best_g: &mut HashMap<(usize, usize, u8), i64>,
    parent: &mut HashMap<(usize, usize, u8), (usize, usize, u8)>,
    heap: &mut BinaryHeap<GridState>,
) {
    let p_cur = PointTwip::new(xs[cur.gx], ys[cur.gy]);
    let dirs: [(isize, isize, u8); 4] = [(1, 0, 1), (-1, 0, 2), (0, 1, 3), (0, -1, 4)];
    for (dx, dy, ndir) in dirs {
        let (nx, ny) = (cur.gx as isize + dx, cur.gy as isize + dy);
        if nx < 0 || ny < 0 || (nx as usize) >= xs.len() || (ny as usize) >= ys.len() {
            continue;
        }
        let (ux, uy) = (nx as usize, ny as usize);
        let p_nxt = PointTwip::new(xs[ux], ys[uy]);
        if segment_blocked_by_any(p_cur, p_nxt, obstacles, infl) {
            continue;
        }
        let step_cost = ((p_nxt.x.0 - p_cur.x.0).abs() + (p_nxt.y.0 - p_cur.y.0).abs()) as i64;
        let bend_cost = if cur.dir != 0 && cur.dir != ndir {
            240
        } else {
            0
        };
        let ng = cur.g_score + step_cost + bend_cost;
        let key = (ux, uy, ndir);
        if ng < *best_g.get(&key).unwrap_or(&i64::MAX) {
            best_g.insert(key, ng);
            parent.insert(key, (cur.gx, cur.gy, cur.dir));
            let nf = ng + manhattan_grid(xs, ys, (ux, uy), goal);
            heap.push(GridState {
                f_score: nf,
                g_score: ng,
                gx: ux,
                gy: uy,
                dir: ndir,
            });
        }
    }
}

fn reconstruct_grid_path(
    xs: &[i32],
    ys: &[i32],
    mut key: (usize, usize, u8),
    parent: &HashMap<(usize, usize, u8), (usize, usize, u8)>,
) -> Vec<PointTwip> {
    let mut rev = vec![PointTwip::new(xs[key.0], ys[key.1])];
    while let Some(&prev) = parent.get(&key) {
        key = prev;
        rev.push(PointTwip::new(xs[key.0], ys[key.1]));
    }
    rev.reverse();
    rev
}

fn build_channel_grid_coords(
    s: PointTwip,
    e: PointTwip,
    s_esc: PointTwip,
    e_esc: PointTwip,
    obstacles: &[AabbTwip],
    pad: i32,
) -> (Vec<i32>, Vec<i32>) {
    let mut xs = vec![
        s.x.0,
        e.x.0,
        s_esc.x.0,
        e_esc.x.0,
        (s_esc.x.0 + e_esc.x.0) / 2,
    ];
    let mut ys = vec![
        s.y.0,
        e.y.0,
        s_esc.y.0,
        e_esc.y.0,
        (s_esc.y.0 + e_esc.y.0) / 2,
    ];
    for obs in obstacles {
        xs.push(obs.min_x.0 - pad);
        xs.push(obs.max_x.0 + pad);
        ys.push(obs.min_y.0 - pad);
        ys.push(obs.max_y.0 + pad);
    }
    xs.sort_unstable();
    xs.dedup();
    ys.sort_unstable();
    ys.dedup();
    (xs, ys)
}

fn find_grid_index(xs: &[i32], ys: &[i32], pt: PointTwip) -> Option<(usize, usize)> {
    let xi = xs.binary_search(&pt.x.0).ok()?;
    let yi = ys.binary_search(&pt.y.0).ok()?;
    Some((xi, yi))
}

fn segment_blocked_by_any(a: PointTwip, b: PointTwip, obstacles: &[AabbTwip], infl: i32) -> bool {
    let seg_min_x = a.x.0.min(b.x.0);
    let seg_max_x = a.x.0.max(b.x.0);
    let seg_min_y = a.y.0.min(b.y.0);
    let seg_max_y = a.y.0.max(b.y.0);
    for obs in obstacles {
        let min_x = obs.min_x.0 - infl;
        let max_x = obs.max_x.0 + infl;
        let min_y = obs.min_y.0 - infl;
        let max_y = obs.max_y.0 + infl;
        if seg_max_x > min_x && seg_min_x < max_x && seg_max_y > min_y && seg_min_y < max_y {
            return true;
        }
    }
    false
}

fn escape_point(port: ConnectorPort, pad: i32) -> PointTwip {
    let (nx, ny) = port.normal();
    PointTwip::new(port.point.x.0 + nx * pad, port.point.y.0 + ny * pad)
}

fn simplify_orthogonal_path(pts: Vec<PointTwip>) -> Vec<PointTwip> {
    let mut out: Vec<PointTwip> = Vec::with_capacity(pts.len());
    for p in pts {
        if out.last().copied() == Some(p) {
            continue;
        }
        if out.len() >= 2 {
            let a = out[out.len() - 2];
            let b = out[out.len() - 1];
            let same_x = a.x == b.x && b.x == p.x;
            let same_y = a.y == b.y && b.y == p.y;
            if same_x || same_y {
                out.pop();
            }
        }
        out.push(p);
    }
    out
}

fn eval_curved_connector2(w: i32, h: i32) -> Vec<PointTwip> {
    sample_cubic(
        (0.0, 0.0),
        (w as f64 * 0.5, 0.0),
        (w as f64, h as f64 * 0.5),
        (w as f64, h as f64),
        16,
    )
}

fn eval_curved_connector3(w: i32, h: i32, x1: i32) -> Vec<PointTwip> {
    let mut pts = sample_cubic(
        (0.0, 0.0),
        (x1 as f64 * 0.75, 0.0),
        (x1 as f64, h as f64 * 0.25),
        (x1 as f64, h as f64 * 0.5),
        10,
    );
    let mut second = sample_cubic(
        (x1 as f64, h as f64 * 0.5),
        (x1 as f64, h as f64 * 0.75),
        (x1 as f64 + (w - x1) as f64 * 0.25, h as f64),
        (w as f64, h as f64),
        10,
    );
    pts.extend(second.drain(1..));
    pts
}

fn eval_curved_connector4(w: i32, h: i32, x1: i32, y2: i32) -> Vec<PointTwip> {
    let mut pts = sample_cubic(
        (0.0, 0.0),
        (x1 as f64, 0.0),
        (x1 as f64, y2 as f64 * 0.5),
        (x1 as f64, y2 as f64 * 0.5),
        8,
    );
    let mut s2 = sample_cubic(
        (x1 as f64, y2 as f64 * 0.5),
        (x1 as f64, y2 as f64),
        ((x1 + w) as f64 * 0.5, y2 as f64),
        ((x1 + w) as f64 * 0.5, y2 as f64),
        8,
    );
    let mut s3 = sample_cubic(
        ((x1 + w) as f64 * 0.5, y2 as f64),
        (w as f64, y2 as f64),
        (w as f64, (y2 + h) as f64 * 0.5),
        (w as f64, h as f64),
        8,
    );
    pts.extend(s2.drain(1..));
    pts.extend(s3.drain(1..));
    pts
}

fn eval_curved_connector5(w: i32, h: i32, x1: i32, y2: i32, x3: i32) -> Vec<PointTwip> {
    let mut pts = sample_cubic(
        (0.0, 0.0),
        (x1 as f64, 0.0),
        (x1 as f64, y2 as f64),
        ((x1 + x3) as f64 * 0.5, y2 as f64),
        10,
    );
    let mut s2 = sample_cubic(
        ((x1 + x3) as f64 * 0.5, y2 as f64),
        (x3 as f64, y2 as f64),
        (x3 as f64, h as f64),
        (w as f64, h as f64),
        10,
    );
    pts.extend(s2.drain(1..));
    pts
}

fn sample_cubic(
    p0: (f64, f64),
    p1: (f64, f64),
    p2: (f64, f64),
    p3: (f64, f64),
    steps: usize,
) -> Vec<PointTwip> {
    let n = steps.max(4);
    (0..=n)
        .map(|i| {
            let t = (i as f64) / (n as f64);
            let inv = 1.0 - t;
            let (inv2, t2) = (inv * inv, t * t);
            let x =
                inv2 * inv * p0.0 + 3.0 * inv2 * t * p1.0 + 3.0 * inv * t2 * p2.0 + t2 * t * p3.0;
            let y =
                inv2 * inv * p0.1 + 3.0 * inv2 * t * p1.1 + 3.0 * inv * t2 * p2.1 + t2 * t * p3.1;
            PointTwip::new(x.round() as i32, y.round() as i32)
        })
        .collect()
}

fn extract_start_tangent(pts: &[PointTwip]) -> Option<(PointTwip, PointTwip)> {
    let tip = *pts.first()?;
    for &p in pts.iter().skip(1) {
        if segment_len(tip, p) >= 1.0 {
            return Some((p, tip));
        }
    }
    None
}

fn extract_end_tangent(pts: &[PointTwip]) -> Option<(PointTwip, PointTwip)> {
    let tip = *pts.last()?;
    for &p in pts.iter().rev().skip(1) {
        if segment_len(tip, p) >= 1.0 {
            return Some((p, tip));
        }
    }
    None
}

fn polyline_arc_length(pts: &[PointTwip]) -> f64 {
    pts.windows(2).map(|w| segment_len(w[0], w[1])).sum()
}

fn segment_len(a: PointTwip, b: PointTwip) -> f64 {
    let dx = (b.x.0 - a.x.0) as f64;
    let dy = (b.y.0 - a.y.0) as f64;
    (dx * dx + dy * dy).sqrt()
}

fn lerp_pt(a: PointTwip, b: PointTwip, t: f64) -> PointTwip {
    PointTwip::new(
        ((a.x.0 as f64) + ((b.x.0 - a.x.0) as f64) * t).round() as i32,
        ((a.y.0 as f64) + ((b.y.0 - a.y.0) as f64) * t).round() as i32,
    )
}

fn expand_bounds_slice(bounds: &mut AabbTwip, pts: &[PointTwip]) {
    for &p in pts {
        bounds.expand_point(p);
    }
}

fn manhattan_grid(xs: &[i32], ys: &[i32], a: (usize, usize), b: (usize, usize)) -> i64 {
    ((xs[a.0] - xs[b.0]).abs() + (ys[a.1] - ys[b.1]).abs()) as i64
}

fn lookup_adj(adjustments: &[(String, i32)], name: &str, def: i32) -> i32 {
    adjustments
        .iter()
        .find(|(k, _)| k == name)
        .map(|(_, v)| *v)
        .unwrap_or(def)
}

fn scale_adj(span: i32, adj: i32) -> i32 {
    (((span as i64) * (adj as i64)) / 100_000) as i32
}
