// SPDX-License-Identifier: MIT OR Apache-2.0
//! Pure-Rust SVG 1.1 path (`M/L/H/V/C/S/Q/T/A/Z`) parser, elliptical arc converter,
//! and 4x supersampled analytical scanline RGBA rasterizer.

use crate::budget::PixelBudget;
use crate::{DecodedImage, ImageDecodeError};

const MAX_SVG_SEGMENTS: usize = 250_000;
const MAX_BEZIER_DEPTH: u8 = 12;

/// 2D floating-point coordinate for SVG vector paths.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SvgPoint {
    pub x: f32,
    pub y: f32,
}

/// Normalized absolute SVG path segment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SvgSegment {
    MoveTo(SvgPoint),
    LineTo(SvgPoint),
    QuadTo(SvgPoint, SvgPoint),
    CubicTo(SvgPoint, SvgPoint, SvgPoint),
    Close,
}

/// Fill rule for SVG path scanline rasterization.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SvgFillRule {
    NonZero,
    EvenOdd,
}

/// Parses an SVG `d` attribute string supporting all commands (`M/L/H/V/C/S/Q/T/A/Z`, abs & rel).
pub fn parse_svg_path(d: &str) -> Result<Vec<SvgSegment>, ImageDecodeError> {
    let mut lexer = PathLexer::new(d);
    let mut state = PathBuildState::default();
    let mut segments = Vec::new();
    let mut cmd = b'\0';
    while let Some(next) = lexer.peek_non_sep() {
        if next.is_ascii_alphabetic() {
            cmd = lexer.next_byte().unwrap_or(0);
            if cmd == b'Z' || cmd == b'z' {
                push_segment(&mut segments, SvgSegment::Close)?;
                state.cur = state.subpath_start;
                state.last_cubic_ctrl = None;
                state.last_quad_ctrl = None;
                cmd = 0;
                continue;
            }
        } else if cmd == 0 {
            return Err(ImageDecodeError::InvalidHeader(
                "SVG path missing leading command",
            ));
        }
        dispatch_path_command(cmd, &mut lexer, &mut state, &mut segments)?;
        if cmd == b'M' {
            cmd = b'L';
        } else if cmd == b'm' {
            cmd = b'l';
        }
    }
    Ok(segments)
}

#[derive(Default)]
struct PathBuildState {
    cur: SvgPoint,
    subpath_start: SvgPoint,
    last_cubic_ctrl: Option<SvgPoint>,
    last_quad_ctrl: Option<SvgPoint>,
}

impl Default for SvgPoint {
    fn default() -> Self {
        Self { x: 0.0, y: 0.0 }
    }
}

fn push_segment(out: &mut Vec<SvgSegment>, seg: SvgSegment) -> Result<(), ImageDecodeError> {
    if out.len() >= MAX_SVG_SEGMENTS {
        return Err(ImageDecodeError::InvalidHeader(
            "SVG path segment limit exceeded",
        ));
    }
    out.push(seg);
    Ok(())
}

fn dispatch_path_command(
    cmd: u8,
    lexer: &mut PathLexer<'_>,
    st: &mut PathBuildState,
    out: &mut Vec<SvgSegment>,
) -> Result<(), ImageDecodeError> {
    let rel = cmd.is_ascii_lowercase();
    let ox = if rel { st.cur.x } else { 0.0 };
    let oy = if rel { st.cur.y } else { 0.0 };
    match cmd.to_ascii_uppercase() {
        b'M' => handle_linear_cmd(
            SvgPoint {
                x: ox + lexer.read_f32()?,
                y: oy + lexer.read_f32()?,
            },
            true,
            st,
            out,
        ),
        b'L' => handle_linear_cmd(
            SvgPoint {
                x: ox + lexer.read_f32()?,
                y: oy + lexer.read_f32()?,
            },
            false,
            st,
            out,
        ),
        b'H' => handle_linear_cmd(
            SvgPoint {
                x: ox + lexer.read_f32()?,
                y: st.cur.y,
            },
            false,
            st,
            out,
        ),
        b'V' => handle_linear_cmd(
            SvgPoint {
                x: st.cur.x,
                y: oy + lexer.read_f32()?,
            },
            false,
            st,
            out,
        ),
        b'C' => handle_cubic(lexer, st, ox, oy, out),
        b'S' => handle_smooth_cubic(lexer, st, ox, oy, out),
        b'Q' => handle_quad(lexer, st, ox, oy, out),
        b'T' => handle_smooth_quad(lexer, st, ox, oy, out),
        b'A' => handle_arc(lexer, st, ox, oy, out),
        _ => Err(ImageDecodeError::InvalidHeader(
            "unsupported SVG path command",
        )),
    }
}

fn handle_linear_cmd(
    p: SvgPoint,
    is_move: bool,
    st: &mut PathBuildState,
    out: &mut Vec<SvgSegment>,
) -> Result<(), ImageDecodeError> {
    st.cur = p;
    st.last_cubic_ctrl = None;
    st.last_quad_ctrl = None;
    if is_move {
        st.subpath_start = p;
        push_segment(out, SvgSegment::MoveTo(p))
    } else {
        push_segment(out, SvgSegment::LineTo(p))
    }
}

fn handle_cubic(
    lexer: &mut PathLexer<'_>,
    st: &mut PathBuildState,
    ox: f32,
    oy: f32,
    out: &mut Vec<SvgSegment>,
) -> Result<(), ImageDecodeError> {
    let c1 = SvgPoint {
        x: ox + lexer.read_f32()?,
        y: oy + lexer.read_f32()?,
    };
    let c2 = SvgPoint {
        x: ox + lexer.read_f32()?,
        y: oy + lexer.read_f32()?,
    };
    let p = SvgPoint {
        x: ox + lexer.read_f32()?,
        y: oy + lexer.read_f32()?,
    };
    st.last_cubic_ctrl = Some(c2);
    st.last_quad_ctrl = None;
    st.cur = p;
    push_segment(out, SvgSegment::CubicTo(c1, c2, p))
}

fn handle_smooth_cubic(
    lexer: &mut PathLexer<'_>,
    st: &mut PathBuildState,
    ox: f32,
    oy: f32,
    out: &mut Vec<SvgSegment>,
) -> Result<(), ImageDecodeError> {
    let c1 = match st.last_cubic_ctrl {
        Some(prev) => SvgPoint {
            x: 2.0 * st.cur.x - prev.x,
            y: 2.0 * st.cur.y - prev.y,
        },
        None => st.cur,
    };
    let c2 = SvgPoint {
        x: ox + lexer.read_f32()?,
        y: oy + lexer.read_f32()?,
    };
    let p = SvgPoint {
        x: ox + lexer.read_f32()?,
        y: oy + lexer.read_f32()?,
    };
    st.last_cubic_ctrl = Some(c2);
    st.last_quad_ctrl = None;
    st.cur = p;
    push_segment(out, SvgSegment::CubicTo(c1, c2, p))
}

fn handle_quad(
    lexer: &mut PathLexer<'_>,
    st: &mut PathBuildState,
    ox: f32,
    oy: f32,
    out: &mut Vec<SvgSegment>,
) -> Result<(), ImageDecodeError> {
    let c = SvgPoint {
        x: ox + lexer.read_f32()?,
        y: oy + lexer.read_f32()?,
    };
    let p = SvgPoint {
        x: ox + lexer.read_f32()?,
        y: oy + lexer.read_f32()?,
    };
    st.last_quad_ctrl = Some(c);
    st.last_cubic_ctrl = None;
    st.cur = p;
    push_segment(out, SvgSegment::QuadTo(c, p))
}

fn handle_smooth_quad(
    lexer: &mut PathLexer<'_>,
    st: &mut PathBuildState,
    ox: f32,
    oy: f32,
    out: &mut Vec<SvgSegment>,
) -> Result<(), ImageDecodeError> {
    let c = match st.last_quad_ctrl {
        Some(prev) => SvgPoint {
            x: 2.0 * st.cur.x - prev.x,
            y: 2.0 * st.cur.y - prev.y,
        },
        None => st.cur,
    };
    let p = SvgPoint {
        x: ox + lexer.read_f32()?,
        y: oy + lexer.read_f32()?,
    };
    st.last_quad_ctrl = Some(c);
    st.last_cubic_ctrl = None;
    st.cur = p;
    push_segment(out, SvgSegment::QuadTo(c, p))
}

fn handle_arc(
    lexer: &mut PathLexer<'_>,
    st: &mut PathBuildState,
    ox: f32,
    oy: f32,
    out: &mut Vec<SvgSegment>,
) -> Result<(), ImageDecodeError> {
    let rx = lexer.read_f32()?.abs();
    let ry = lexer.read_f32()?.abs();
    let x_rot = lexer.read_f32()?;
    let large_arc = lexer.read_flag()?;
    let sweep = lexer.read_flag()?;
    let end = SvgPoint {
        x: ox + lexer.read_f32()?,
        y: oy + lexer.read_f32()?,
    };
    let cubics = arc_to_cubics(st.cur, end, rx, ry, x_rot, large_arc, sweep);
    for seg in cubics {
        push_segment(out, seg)?;
    }
    st.cur = end;
    st.last_cubic_ctrl = None;
    st.last_quad_ctrl = None;
    Ok(())
}

/// Converts an SVG elliptical arc (W3C SVG 1.1 Appendix F.6.5-F.6.6) into cubic Bezier segments.
pub fn arc_to_cubics(
    start: SvgPoint,
    end: SvgPoint,
    mut rx: f32,
    mut ry: f32,
    x_rot_deg: f32,
    large_arc: bool,
    sweep: bool,
) -> Vec<SvgSegment> {
    if (start.x - end.x).abs() < 1e-6 && (start.y - end.y).abs() < 1e-6 {
        return Vec::new();
    }
    if rx < 1e-6 || ry < 1e-6 {
        return vec![SvgSegment::LineTo(end)];
    }
    let phi = (x_rot_deg as f64).to_radians();
    let (sin_p, cos_p) = phi.sin_cos();
    let dx2 = ((start.x - end.x) as f64) * 0.5;
    let dy2 = ((start.y - end.y) as f64) * 0.5;
    let x1p = cos_p * dx2 + sin_p * dy2;
    let y1p = -sin_p * dx2 + cos_p * dy2;
    let lambda =
        (x1p * x1p) / ((rx as f64) * (rx as f64)) + (y1p * y1p) / ((ry as f64) * (ry as f64));
    if lambda > 1.0 {
        let s = lambda.sqrt() as f32;
        rx *= s;
        ry *= s;
    }
    let (cx, cy, theta1, dtheta) = compute_arc_center_angles(
        x1p, y1p, rx as f64, ry as f64, cos_p, sin_p, start, end, large_arc, sweep,
    );
    subdivide_arc_to_cubics(cx, cy, rx as f64, ry as f64, cos_p, sin_p, theta1, dtheta)
}

#[allow(clippy::too_many_arguments)]
fn compute_arc_center_angles(
    x1p: f64,
    y1p: f64,
    rx: f64,
    ry: f64,
    cos_p: f64,
    sin_p: f64,
    start: SvgPoint,
    end: SvgPoint,
    large_arc: bool,
    sweep: bool,
) -> (f64, f64, f64, f64) {
    let rx2 = rx * rx;
    let ry2 = ry * ry;
    let num = (rx2 * ry2 - rx2 * y1p * y1p - ry2 * x1p * x1p).max(0.0);
    let den = (rx2 * y1p * y1p + ry2 * x1p * x1p).max(1e-12);
    let sign = if large_arc == sweep { -1.0 } else { 1.0 };
    let coef = sign * (num / den).sqrt();
    let cxp = coef * (rx * y1p / ry);
    let cyp = coef * (-ry * x1p / rx);
    let cx = cos_p * cxp - sin_p * cyp + ((start.x + end.x) as f64) * 0.5;
    let cy = sin_p * cxp + cos_p * cyp + ((start.y + end.y) as f64) * 0.5;
    let ux = (x1p - cxp) / rx;
    let uy = (y1p - cyp) / ry;
    let vx = (-x1p - cxp) / rx;
    let vy = (-y1p - cyp) / ry;
    let theta1 = vector_angle(1.0, 0.0, ux, uy);
    let mut dtheta = vector_angle(ux, uy, vx, vy);
    if !sweep && dtheta > 0.0 {
        dtheta -= std::f64::consts::TAU;
    } else if sweep && dtheta < 0.0 {
        dtheta += std::f64::consts::TAU;
    }
    (cx, cy, theta1, dtheta)
}

#[allow(clippy::too_many_arguments)]
fn subdivide_arc_to_cubics(
    cx: f64,
    cy: f64,
    rx: f64,
    ry: f64,
    cos_p: f64,
    sin_p: f64,
    theta1: f64,
    dtheta: f64,
) -> Vec<SvgSegment> {
    let segs = (dtheta.abs() / (std::f64::consts::FRAC_PI_2))
        .ceil()
        .max(1.0) as usize;
    let step = dtheta / (segs as f64);
    let alpha = (4.0 / 3.0) * (step * 0.25).tan();
    let map = |x: f64, y: f64| -> SvgPoint {
        SvgPoint {
            x: (cx + cos_p * rx * x - sin_p * ry * y) as f32,
            y: (cy + sin_p * rx * x + cos_p * ry * y) as f32,
        }
    };
    let mut out = Vec::with_capacity(segs);
    for i in 0..segs {
        let a0 = theta1 + (i as f64) * step;
        let a1 = a0 + step;
        let (s0, c0) = a0.sin_cos();
        let (s1, c1) = a1.sin_cos();
        let c1_pt = map(c0 - alpha * s0, s0 + alpha * c0);
        let c2_pt = map(c1 + alpha * s1, s1 - alpha * c1);
        let end_pt = map(c1, s1);
        out.push(SvgSegment::CubicTo(c1_pt, c2_pt, end_pt));
    }
    out
}

fn vector_angle(ux: f64, uy: f64, vx: f64, vy: f64) -> f64 {
    let dot =
        (ux * vx + uy * vy) / ((ux * ux + uy * uy).sqrt() * (vx * vx + vy * vy).sqrt()).max(1e-12);
    let ang = dot.clamp(-1.0, 1.0).acos();
    if ux * vy - uy * vx < 0.0 {
        -ang
    } else {
        ang
    }
}

/// Flattens parsed SVG segments into closed/open polylines with adaptive flatness tolerance.
pub fn flatten_svg_segments(segments: &[SvgSegment], tolerance: f32) -> Vec<Vec<SvgPoint>> {
    let tol = tolerance.max(0.05);
    let mut contours = Vec::new();
    let mut cur: Vec<SvgPoint> = Vec::new();
    let mut pen = SvgPoint::default();
    let mut start = SvgPoint::default();
    for &seg in segments {
        match seg {
            SvgSegment::MoveTo(p) => {
                flush_contour(&mut contours, &mut cur);
                cur.push(p);
                pen = p;
                start = p;
            }
            SvgSegment::LineTo(p) => {
                cur.push(p);
                pen = p;
            }
            SvgSegment::QuadTo(c, p) => {
                let c1 = SvgPoint {
                    x: pen.x + (2.0 / 3.0) * (c.x - pen.x),
                    y: pen.y + (2.0 / 3.0) * (c.y - pen.y),
                };
                let c2 = SvgPoint {
                    x: p.x + (2.0 / 3.0) * (c.x - p.x),
                    y: p.y + (2.0 / 3.0) * (c.y - p.y),
                };
                flatten_cubic_rec(pen, c1, c2, p, tol, 0, &mut cur);
                pen = p;
            }
            SvgSegment::CubicTo(c1, c2, p) => {
                flatten_cubic_rec(pen, c1, c2, p, tol, 0, &mut cur);
                pen = p;
            }
            SvgSegment::Close => {
                if cur.len() >= 2 {
                    cur.push(start);
                }
                flush_contour(&mut contours, &mut cur);
                pen = start;
            }
        }
    }
    flush_contour(&mut contours, &mut cur);
    contours
}

fn flush_contour(contours: &mut Vec<Vec<SvgPoint>>, cur: &mut Vec<SvgPoint>) {
    if cur.len() >= 2 {
        contours.push(std::mem::take(cur));
    } else {
        cur.clear();
    }
}

fn flatten_cubic_rec(
    p0: SvgPoint,
    p1: SvgPoint,
    p2: SvgPoint,
    p3: SvgPoint,
    tol: f32,
    depth: u8,
    out: &mut Vec<SvgPoint>,
) {
    if depth >= MAX_BEZIER_DEPTH || cubic_flatness(p0, p1, p2, p3) <= tol {
        out.push(p3);
        return;
    }
    let m01 = mid(p0, p1);
    let m12 = mid(p1, p2);
    let m23 = mid(p2, p3);
    let m012 = mid(m01, m12);
    let m123 = mid(m12, m23);
    let m0123 = mid(m012, m123);
    flatten_cubic_rec(p0, m01, m012, m0123, tol, depth + 1, out);
    flatten_cubic_rec(m0123, m123, m23, p3, tol, depth + 1, out);
}

#[inline]
fn mid(a: SvgPoint, b: SvgPoint) -> SvgPoint {
    SvgPoint {
        x: 0.5 * (a.x + b.x),
        y: 0.5 * (a.y + b.y),
    }
}

fn cubic_flatness(p0: SvgPoint, p1: SvgPoint, p2: SvgPoint, p3: SvgPoint) -> f32 {
    let ux = 3.0 * p1.x - 2.0 * p0.x - p3.x;
    let uy = 3.0 * p1.y - 2.0 * p0.y - p3.y;
    let vx = 3.0 * p2.x - 2.0 * p3.x - p0.x;
    let vy = 3.0 * p2.y - 2.0 * p3.y - p0.y;
    ((ux * ux).max(vx * vx) + (uy * uy).max(vy * vy)).sqrt() / 4.0
}

/// Rasterizes a parsed SVG path into an RGBA8 image using 4x4 supersampled scanline coverage.
pub fn rasterize_svg_path(
    segments: &[SvgSegment],
    width: u32,
    height: u32,
    fill_rgba: [u8; 4],
    fill_rule: SvgFillRule,
    budget: &PixelBudget,
) -> Result<DecodedImage, ImageDecodeError> {
    let mut rgba = budget.alloc_rgba8(width, height)?;
    let contours = flatten_svg_segments(segments, 0.25);
    rasterize_contours_into(&contours, width, height, fill_rgba, fill_rule, &mut rgba);
    Ok(DecodedImage {
        width,
        height,
        rgba,
    })
}

fn rasterize_contours_into(
    contours: &[Vec<SvgPoint>],
    width: u32,
    height: u32,
    fill_rgba: [u8; 4],
    fill_rule: SvgFillRule,
    rgba: &mut [u8],
) {
    let edges = build_scan_edges(contours);
    if edges.is_empty() {
        return;
    }
    let w = width as usize;
    let mut crossings: Vec<(f32, i32)> = Vec::new();
    let mut cov_row = vec![0u8; w];
    for py in 0..(height as usize) {
        cov_row.fill(0);
        for sy in 0..4 {
            let y = (py as f32) + (sy as f32 + 0.5) * 0.25;
            collect_scanline_crossings(&edges, y, &mut crossings);
            accumulate_subrow_coverage(&crossings, w, fill_rule, &mut cov_row);
        }
        blend_coverage_row(&mut rgba[py * w * 4..(py + 1) * w * 4], &cov_row, fill_rgba);
    }
}

struct ScanEdge {
    y_min: f32,
    y_max: f32,
    x0: f32,
    y0: f32,
    inv_slope: f32,
    dir: i32,
}

fn build_scan_edges(contours: &[Vec<SvgPoint>]) -> Vec<ScanEdge> {
    let mut edges = Vec::new();
    for poly in contours {
        if poly.len() < 2 {
            continue;
        }
        let n = poly.len();
        for i in 0..n {
            let a = poly[i];
            let b = poly[(i + 1) % n];
            if (a.y - b.y).abs() < 1e-6 {
                continue;
            }
            let (p0, p1, dir) = if a.y < b.y { (a, b, 1) } else { (b, a, -1) };
            edges.push(ScanEdge {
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

fn collect_scanline_crossings(edges: &[ScanEdge], y: f32, out: &mut Vec<(f32, i32)>) {
    out.clear();
    for e in edges {
        if y >= e.y_min && y < e.y_max {
            let x = e.x0 + (y - e.y0) * e.inv_slope;
            out.push((x, e.dir));
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
}

fn accumulate_subrow_coverage(
    crossings: &[(f32, i32)],
    width: usize,
    fill_rule: SvgFillRule,
    cov_row: &mut [u8],
) {
    let mut winding = 0i32;
    for pair in crossings.windows(2) {
        winding += pair[0].1;
        let inside = match fill_rule {
            SvgFillRule::NonZero => winding != 0,
            SvgFillRule::EvenOdd => (winding & 1) != 0,
        };
        if !inside {
            continue;
        }
        let x0 = pair[0].0.max(0.0);
        let x1 = pair[1].0.min(width as f32);
        if x1 <= x0 {
            continue;
        }
        let px0 = x0.floor() as usize;
        let px1 = (x1.ceil() as usize).min(width);
        for (px, cov) in cov_row.iter_mut().enumerate().take(px1).skip(px0) {
            for sx in 0..4 {
                let sample_x = (px as f32) + (sx as f32 + 0.5) * 0.25;
                if sample_x >= x0 && sample_x < x1 {
                    *cov = cov.saturating_add(1);
                }
            }
        }
    }
}

fn blend_coverage_row(dst_row: &mut [u8], cov_row: &[u8], color: [u8; 4]) {
    let base_a = (color[3] as f32) / 255.0;
    for (x, &cov) in cov_row.iter().enumerate() {
        if cov == 0 {
            continue;
        }
        let sa = base_a * ((cov as f32) / 16.0);
        let o = x * 4;
        let da = (dst_row[o + 3] as f32) / 255.0;
        let out_a = sa + da * (1.0 - sa);
        if out_a <= 1e-6 {
            continue;
        }
        for c in 0..3 {
            let num = (color[c] as f32) * sa + (dst_row[o + c] as f32) * da * (1.0 - sa);
            dst_row[o + c] = (num / out_a).round().clamp(0.0, 255.0) as u8;
        }
        dst_row[o + 3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
    }
}

/// Computes the tight axis-aligned bounding box `(min_x, min_y, max_x, max_y)` of flattened segments.
pub fn compute_svg_path_bounds(segments: &[SvgSegment]) -> Option<(f32, f32, f32, f32)> {
    let contours = flatten_svg_segments(segments, 0.5);
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    let mut any = false;
    for c in &contours {
        for p in c {
            min_x = min_x.min(p.x);
            min_y = min_y.min(p.y);
            max_x = max_x.max(p.x);
            max_y = max_y.max(p.y);
            any = true;
        }
    }
    if any {
        Some((min_x, min_y, max_x, max_y))
    } else {
        None
    }
}

/// Rasterizes a minimal `<svg>` XML document containing `<path>` elements with `fill` and `d`.
pub fn rasterize_svg_document(
    svg_xml: &str,
    width: u32,
    height: u32,
    budget: &PixelBudget,
) -> Result<DecodedImage, ImageDecodeError> {
    let mut rgba = budget.alloc_rgba8(width, height)?;
    let (vx, vy, vw, vh) =
        parse_svg_viewbox(svg_xml).unwrap_or((0.0, 0.0, width as f32, height as f32));
    let sx = (width as f32) / vw.max(1e-3);
    let sy = (height as f32) / vh.max(1e-3);
    let mut pos = 0usize;
    while let Some(rel_idx) = svg_xml[pos..].find("<path") {
        let start = pos + rel_idx;
        let end = svg_xml[start..]
            .find('>')
            .map(|e| start + e + 1)
            .ok_or(ImageDecodeError::InvalidHeader("unterminated <path> tag"))?;
        let tag = &svg_xml[start..end];
        if let Some(d_str) = extract_xml_attr(tag, "d") {
            let color = extract_xml_attr(tag, "fill")
                .and_then(|c| parse_svg_hex_color(&c))
                .unwrap_or([0, 0, 0, 255]);
            let rule = match extract_xml_attr(tag, "fill-rule").as_deref() {
                Some("evenodd") => SvgFillRule::EvenOdd,
                _ => SvgFillRule::NonZero,
            };
            let segs = parse_svg_path(&d_str)?;
            let mut contours = flatten_svg_segments(&segs, 0.25);
            for poly in &mut contours {
                for p in poly.iter_mut() {
                    p.x = (p.x - vx) * sx;
                    p.y = (p.y - vy) * sy;
                }
            }
            rasterize_contours_into(&contours, width, height, color, rule, &mut rgba);
        }
        pos = end;
    }
    Ok(DecodedImage {
        width,
        height,
        rgba,
    })
}

fn parse_svg_viewbox(xml: &str) -> Option<(f32, f32, f32, f32)> {
    let vb = extract_xml_attr(xml, "viewBox")?;
    let vals: Vec<f32> = vb
        .split(|c: char| c.is_ascii_whitespace() || c == ',')
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse::<f32>().ok())
        .collect();
    if vals.len() == 4 {
        Some((vals[0], vals[1], vals[2], vals[3]))
    } else {
        None
    }
}

fn extract_xml_attr(tag: &str, name: &str) -> Option<String> {
    let pat = format!("{}=\"", name);
    let idx = tag.find(&pat)?;
    let rest = &tag[idx + pat.len()..];
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

fn parse_svg_hex_color(raw: &str) -> Option<[u8; 4]> {
    let s = raw.trim();
    if let Some(hex) = s.strip_prefix('#') {
        if hex.len() == 6 {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            return Some([r, g, b, 255]);
        }
        if hex.len() == 3 {
            let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
            let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
            let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
            return Some([r, g, b, 255]);
        }
    }
    match s.to_ascii_lowercase().as_str() {
        "red" => Some([255, 0, 0, 255]),
        "green" => Some([0, 128, 0, 255]),
        "blue" => Some([0, 0, 255, 255]),
        "white" => Some([255, 255, 255, 255]),
        "black" => Some([0, 0, 0, 255]),
        "none" => Some([0, 0, 0, 0]),
        _ => None,
    }
}

struct PathLexer<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> PathLexer<'a> {
    fn new(s: &'a str) -> Self {
        Self {
            bytes: s.as_bytes(),
            pos: 0,
        }
    }

    fn skip_sep(&mut self) {
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b.is_ascii_whitespace() || b == b',' {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn peek_non_sep(&mut self) -> Option<u8> {
        self.skip_sep();
        self.bytes.get(self.pos).copied()
    }

    fn next_byte(&mut self) -> Option<u8> {
        let b = self.bytes.get(self.pos).copied()?;
        self.pos += 1;
        Some(b)
    }

    fn read_flag(&mut self) -> Result<bool, ImageDecodeError> {
        self.skip_sep();
        let b = self.next_byte().ok_or(ImageDecodeError::TruncatedData)?;
        match b {
            b'0' => Ok(false),
            b'1' => Ok(true),
            _ => Err(ImageDecodeError::InvalidHeader("invalid SVG arc flag")),
        }
    }

    fn read_f32(&mut self) -> Result<f32, ImageDecodeError> {
        self.skip_sep();
        let start = self.pos;
        if self.pos < self.bytes.len() && matches!(self.bytes[self.pos], b'+' | b'-') {
            self.pos += 1;
        }
        let mut seen_dot = false;
        let mut seen_exp = false;
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b.is_ascii_digit() {
                self.pos += 1;
            } else if b == b'.' && !seen_dot && !seen_exp {
                seen_dot = true;
                self.pos += 1;
            } else if (b == b'e' || b == b'E') && !seen_exp && self.pos > start {
                seen_exp = true;
                self.pos += 1;
                if self.pos < self.bytes.len() && matches!(self.bytes[self.pos], b'+' | b'-') {
                    self.pos += 1;
                }
            } else {
                break;
            }
        }
        let slice = std::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| ImageDecodeError::InvalidHeader("bad UTF-8 in SVG number"))?;
        slice
            .parse::<f32>()
            .map_err(|_| ImageDecodeError::InvalidHeader("malformed SVG path number"))
    }
}
