// SPDX-License-Identifier: MIT OR Apache-2.0
//! Resolution-independent vector geometry synthesizers for stretched OMML delimiters,
//! wide stretchy accents, horizontal grouping braces/brackets/arrows, radical surds,
//! and large n-ary mathematical operators.

use docx4_units::{sin_cos_ooxml_60k_q16, PointTwip, Twip};

use crate::math_constants::MathConstantsProfile;
use crate::MathPrimitive;

/// Synthesized vector box metrics returned by stretched-operator generators.
#[derive(Debug, Clone)]
pub struct VectorMathPiece {
    pub width: i32,
    pub ascent: i32,
    pub descent: i32,
    pub italic_corr: i32,
    pub primitives: Vec<MathPrimitive>,
}

impl VectorMathPiece {
    /// Creates an empty vector math piece with explicit bounding metrics.
    pub fn new(width: i32, ascent: i32, descent: i32) -> Self {
        Self {
            width,
            ascent,
            descent,
            italic_corr: 0,
            primitives: Vec::new(),
        }
    }
}

/// Evaluates a cubic Bézier curve at parameter `t` in `[0.0, 1.0]`.
#[inline]
fn eval_cubic_pt(
    p0: (f64, f64),
    p1: (f64, f64),
    p2: (f64, f64),
    p3: (f64, f64),
    t: f64,
) -> PointTwip {
    let u = 1.0 - t;
    let uu = u * u;
    let tt = t * t;
    let x = uu * u * p0.0 + 3.0 * uu * t * p1.0 + 3.0 * u * tt * p2.0 + tt * t * p3.0;
    let y = uu * u * p0.1 + 3.0 * uu * t * p1.1 + 3.0 * u * tt * p2.1 + tt * t * p3.1;
    PointTwip::new(x.round() as i32, y.round() as i32)
}

/// Samples a cubic Bézier segment into `steps + 1` integer-twip points.
fn sample_cubic(
    p0: (f64, f64),
    p1: (f64, f64),
    p2: (f64, f64),
    p3: (f64, f64),
    steps: usize,
) -> Vec<PointTwip> {
    let n = steps.max(2);
    let mut pts = Vec::with_capacity(n + 1);
    for i in 0..=n {
        let t = (i as f64) / (n as f64);
        pts.push(eval_cubic_pt(p0, p1, p2, p3, t));
    }
    pts
}

/// Synthesizes a vertically stretched delimiter covering `[top_y, bot_y]`.
pub fn synthesize_stretched_delimiter_vec(
    chr: char,
    top_y: i32,
    bot_y: i32,
    em: i32,
    rule_t: i32,
    color_hex: &str,
) -> VectorMathPiece {
    let h = (bot_y - top_y).max(em / 2);
    let sw = ((rule_t * 115) / 100).max(14);
    let w = ((em * 34) / 100 + h / 18).min((em * 58) / 100).max(80);
    let mut piece = VectorMathPiece::new(w, (-top_y).max(em / 2), bot_y.max(em / 5));

    match chr {
        '(' => push_paren(&mut piece, true, top_y, bot_y, sw, color_hex),
        ')' => push_paren(&mut piece, false, top_y, bot_y, sw, color_hex),
        '[' => push_bracket(&mut piece, true, top_y, bot_y, sw, color_hex),
        ']' => push_bracket(&mut piece, false, top_y, bot_y, sw, color_hex),
        '{' => push_curly_brace(&mut piece, true, top_y, bot_y, sw, color_hex),
        '}' => push_curly_brace(&mut piece, false, top_y, bot_y, sw, color_hex),
        '⟨' | '\u{2329}' | '<' => push_angle(&mut piece, true, top_y, bot_y, sw, color_hex),
        '⟩' | '\u{232A}' | '>' => push_angle(&mut piece, false, top_y, bot_y, sw, color_hex),
        '⌊' => push_floor_ceil(&mut piece, true, false, top_y, bot_y, sw, color_hex),
        '⌋' => push_floor_ceil(&mut piece, false, false, top_y, bot_y, sw, color_hex),
        '⌈' => push_floor_ceil(&mut piece, true, true, top_y, bot_y, sw, color_hex),
        '⌉' => push_floor_ceil(&mut piece, false, true, top_y, bot_y, sw, color_hex),
        '‖' | '\u{2225}' => push_multi_bar(&mut piece, 2, top_y, bot_y, sw, color_hex),
        '\u{2980}' => push_multi_bar(&mut piece, 3, top_y, bot_y, sw, color_hex),
        '⟦' => push_double_bracket(&mut piece, true, top_y, bot_y, sw, color_hex),
        '⟧' => push_double_bracket(&mut piece, false, top_y, bot_y, sw, color_hex),
        '/' => push_diag_slash(&mut piece, true, top_y, bot_y, sw, color_hex),
        '\\' => push_diag_slash(&mut piece, false, top_y, bot_y, sw, color_hex),
        '↑' | '↓' | '↕' => push_vertical_arrow(&mut piece, chr, top_y, bot_y, sw, color_hex),
        _ => push_multi_bar(&mut piece, 1, top_y, bot_y, sw, color_hex),
    }
    piece
}

fn push_paren(
    piece: &mut VectorMathPiece,
    is_left: bool,
    top_y: i32,
    bot_y: i32,
    sw: i32,
    color: &str,
) {
    let w = piece.width;
    let xl = ((w * 20) / 100) as f64;
    let xr = ((w * 82) / 100) as f64;
    let h = (bot_y - top_y) as f64;
    let (x_end, x_ctrl) = if is_left {
        (xr, xl - (xr - xl) * 0.28)
    } else {
        (xl, xr + (xr - xl) * 0.28)
    };
    let pts = sample_cubic(
        (x_end, top_y as f64),
        (x_ctrl, (top_y as f64) + h * 0.25),
        (x_ctrl, (top_y as f64) + h * 0.75),
        (x_end, bot_y as f64),
        16,
    );
    piece.primitives.push(MathPrimitive::Polyline {
        points: pts,
        stroke_twip: Twip(sw),
        color_hex: color.to_string(),
    });
}

fn push_bracket(
    piece: &mut VectorMathPiece,
    is_left: bool,
    top_y: i32,
    bot_y: i32,
    sw: i32,
    color: &str,
) {
    let w = piece.width;
    let xl = (w * 20) / 100;
    let xr = (w * 82) / 100;
    let (tip_x, spine_x) = if is_left {
        (xr, xl + sw / 2)
    } else {
        (xl, xr - sw / 2)
    };
    piece.primitives.push(MathPrimitive::Polyline {
        points: vec![
            PointTwip::new(tip_x, top_y + sw / 2),
            PointTwip::new(spine_x, top_y + sw / 2),
            PointTwip::new(spine_x, bot_y - sw / 2),
            PointTwip::new(tip_x, bot_y - sw / 2),
        ],
        stroke_twip: Twip(sw),
        color_hex: color.to_string(),
    });
}

fn push_double_bracket(
    piece: &mut VectorMathPiece,
    is_left: bool,
    top_y: i32,
    bot_y: i32,
    sw: i32,
    color: &str,
) {
    push_bracket(piece, is_left, top_y, bot_y, sw, color);
    let w = piece.width;
    let inner_x = if is_left {
        (w * 46) / 100
    } else {
        (w * 54) / 100
    };
    piece.primitives.push(MathPrimitive::RuleRect {
        x: Twip(inner_x - sw / 2),
        y: Twip(top_y),
        w: Twip(sw),
        h: Twip((bot_y - top_y).max(sw)),
        color_hex: color.to_string(),
    });
}

fn push_floor_ceil(
    piece: &mut VectorMathPiece,
    is_left: bool,
    is_ceil: bool,
    top_y: i32,
    bot_y: i32,
    sw: i32,
    color: &str,
) {
    let w = piece.width;
    let xl = (w * 22) / 100;
    let xr = (w * 82) / 100;
    let (tip_x, spine_x) = if is_left {
        (xr, xl + sw / 2)
    } else {
        (xl, xr - sw / 2)
    };
    let pts = if is_ceil {
        vec![
            PointTwip::new(tip_x, top_y + sw / 2),
            PointTwip::new(spine_x, top_y + sw / 2),
            PointTwip::new(spine_x, bot_y),
        ]
    } else {
        vec![
            PointTwip::new(spine_x, top_y),
            PointTwip::new(spine_x, bot_y - sw / 2),
            PointTwip::new(tip_x, bot_y - sw / 2),
        ]
    };
    piece.primitives.push(MathPrimitive::Polyline {
        points: pts,
        stroke_twip: Twip(sw),
        color_hex: color.to_string(),
    });
}

fn push_curly_brace(
    piece: &mut VectorMathPiece,
    is_left: bool,
    top_y: i32,
    bot_y: i32,
    sw: i32,
    color: &str,
) {
    let w = piece.width;
    let h = (bot_y - top_y).max(40);
    let mid_y = (top_y + bot_y) / 2;
    let xl = ((w * 16) / 100) as f64;
    let xr = ((w * 84) / 100) as f64;
    let xm = (w as f64) * 0.5;
    let (tip_x, cusp_x) = if is_left { (xr, xl) } else { (xl, xr) };
    let c = ((h as f64) * 0.14).min((w as f64) * 0.42).max(18.0);
    let ty = (top_y + sw / 2) as f64;
    let by = (bot_y - sw / 2) as f64;
    let my = mid_y as f64;

    let mut pts = sample_cubic((tip_x, ty), (xm, ty), (xm, ty + c * 0.45), (xm, ty + c), 6);
    let upper_cusp = sample_cubic(
        (xm, my - c),
        (xm, my - c * 0.3),
        (cusp_x + (xm - cusp_x) * 0.35, my),
        (cusp_x, my),
        6,
    );
    pts.extend_from_slice(&upper_cusp);
    let lower_cusp = sample_cubic(
        (cusp_x, my),
        (cusp_x + (xm - cusp_x) * 0.35, my),
        (xm, my + c * 0.3),
        (xm, my + c),
        6,
    );
    pts.extend_from_slice(&lower_cusp[1..]);
    let bot_arc = sample_cubic((xm, by - c), (xm, by - c * 0.45), (xm, by), (tip_x, by), 6);
    pts.extend_from_slice(&bot_arc);

    piece.primitives.push(MathPrimitive::Polyline {
        points: pts,
        stroke_twip: Twip(sw),
        color_hex: color.to_string(),
    });
}

fn push_angle(
    piece: &mut VectorMathPiece,
    is_left: bool,
    top_y: i32,
    bot_y: i32,
    sw: i32,
    color: &str,
) {
    let w = piece.width;
    let xl = (w * 18) / 100;
    let xr = (w * 82) / 100;
    let mid_y = (top_y + bot_y) / 2;
    let (end_x, apex_x) = if is_left { (xr, xl) } else { (xl, xr) };
    piece.primitives.push(MathPrimitive::Polyline {
        points: vec![
            PointTwip::new(end_x, top_y + sw / 2),
            PointTwip::new(apex_x, mid_y),
            PointTwip::new(end_x, bot_y - sw / 2),
        ],
        stroke_twip: Twip(sw),
        color_hex: color.to_string(),
    });
}

fn push_multi_bar(
    piece: &mut VectorMathPiece,
    count: i32,
    top_y: i32,
    bot_y: i32,
    sw: i32,
    color: &str,
) {
    let h = (bot_y - top_y).max(sw);
    let gap = (sw * 24) / 10;
    let total_w = (count * sw) + ((count - 1).max(0) * gap) + sw * 3;
    piece.width = total_w.max(60);
    let start_x = (piece.width - (count * sw + (count - 1).max(0) * gap)) / 2;
    for i in 0..count {
        let bx = start_x + i * (sw + gap);
        piece.primitives.push(MathPrimitive::RuleRect {
            x: Twip(bx),
            y: Twip(top_y),
            w: Twip(sw),
            h: Twip(h),
            color_hex: color.to_string(),
        });
    }
}

fn push_diag_slash(
    piece: &mut VectorMathPiece,
    forward: bool,
    top_y: i32,
    bot_y: i32,
    sw: i32,
    color: &str,
) {
    let w = piece.width;
    let xl = (w * 15) / 100;
    let xr = (w * 85) / 100;
    let (x0, x1) = if forward { (xr, xl) } else { (xl, xr) };
    piece.primitives.push(MathPrimitive::Polyline {
        points: vec![
            PointTwip::new(x0, top_y + sw / 2),
            PointTwip::new(x1, bot_y - sw / 2),
        ],
        stroke_twip: Twip(sw),
        color_hex: color.to_string(),
    });
}

fn push_vertical_arrow(
    piece: &mut VectorMathPiece,
    chr: char,
    top_y: i32,
    bot_y: i32,
    sw: i32,
    color: &str,
) {
    let xm = piece.width / 2;
    let ah = ((piece.width * 34) / 100).max(sw * 2);
    piece.primitives.push(MathPrimitive::RuleRect {
        x: Twip(xm - sw / 2),
        y: Twip(top_y + sw),
        w: Twip(sw),
        h: Twip((bot_y - top_y - sw * 2).max(sw)),
        color_hex: color.to_string(),
    });
    if chr == '↑' || chr == '↕' {
        piece.primitives.push(MathPrimitive::Polyline {
            points: vec![
                PointTwip::new(xm - ah, top_y + ah),
                PointTwip::new(xm, top_y),
                PointTwip::new(xm + ah, top_y + ah),
            ],
            stroke_twip: Twip(sw),
            color_hex: color.to_string(),
        });
    }
    if chr == '↓' || chr == '↕' {
        piece.primitives.push(MathPrimitive::Polyline {
            points: vec![
                PointTwip::new(xm - ah, bot_y - ah),
                PointTwip::new(xm, bot_y),
                PointTwip::new(xm + ah, bot_y - ah),
            ],
            stroke_twip: Twip(sw),
            color_hex: color.to_string(),
        });
    }
}

/// Synthesizes wide or narrow accent primitives spanning `[x_l, x_r]` above `base_top_y`.
/// Returns `(primitives, extra_ascent_twip)`.
pub fn synthesize_accent_primitives(
    chr: char,
    x_l: i32,
    x_r: i32,
    base_top_y: i32,
    em: i32,
    rule_t: i32,
    color_hex: &str,
) -> (Vec<MathPrimitive>, i32) {
    let span = (x_r - x_l).max(em / 3);
    let xm = x_l + span / 2;
    let gap = (em * 12) / 100;
    let y_base = base_top_y - gap;
    let mut prims = Vec::new();
    let extra = match chr {
        '^' | '\u{0302}' => {
            push_accent_hat(&mut prims, x_l, x_r, xm, y_base, em, rule_t, color_hex)
        }
        '~' | '\u{0303}' => push_accent_tilde(&mut prims, x_l, x_r, y_base, em, rule_t, color_hex),
        '→' | '\u{20D7}' => push_accent_arrow(
            &mut prims, x_l, x_r, y_base, em, rule_t, color_hex, false, true,
        ),
        '←' | '\u{20D6}' => push_accent_arrow(
            &mut prims, x_l, x_r, y_base, em, rule_t, color_hex, true, false,
        ),
        '↔' | '\u{20E1}' => push_accent_arrow(
            &mut prims, x_l, x_r, y_base, em, rule_t, color_hex, true, true,
        ),
        '⇀' | '\u{20D1}' => {
            push_accent_harpoon(&mut prims, x_l, x_r, y_base, em, rule_t, color_hex, true)
        }
        '↽' | '\u{20D0}' => {
            push_accent_harpoon(&mut prims, x_l, x_r, y_base, em, rule_t, color_hex, false)
        }
        '\u{0307}' | '.' => push_accent_dots(&mut prims, xm, y_base, em, rule_t, 1, color_hex),
        '\u{0308}' => push_accent_dots(&mut prims, xm, y_base, em, rule_t, 2, color_hex),
        '\u{20DB}' => push_accent_dots(&mut prims, xm, y_base, em, rule_t, 3, color_hex),
        '\u{030C}' | 'ˇ' => {
            push_accent_check(&mut prims, x_l, x_r, xm, y_base, em, rule_t, color_hex)
        }
        '\u{0306}' | '˘' => push_accent_breve(&mut prims, x_l, x_r, y_base, em, rule_t, color_hex),
        '\u{0301}' | '´' => push_accent_tick(&mut prims, xm, y_base, em, rule_t, true, color_hex),
        '\u{0300}' | '`' => push_accent_tick(&mut prims, xm, y_base, em, rule_t, false, color_hex),
        '⏞' => {
            let (b_prims, h) =
                synthesize_horizontal_group_chr('⏞', x_l, x_r, y_base, true, em, rule_t, color_hex);
            prims.extend(b_prims);
            gap + h
        }
        _ => {
            prims.push(MathPrimitive::RuleRect {
                x: Twip(x_l),
                y: Twip(y_base - rule_t),
                w: Twip(span.max(30)),
                h: Twip(rule_t),
                color_hex: color_hex.to_string(),
            });
            gap + rule_t * 2
        }
    };
    (prims, extra)
}

#[allow(clippy::too_many_arguments)]
fn push_accent_hat(
    prims: &mut Vec<MathPrimitive>,
    x_l: i32,
    x_r: i32,
    xm: i32,
    y_base: i32,
    em: i32,
    rule_t: i32,
    color: &str,
) -> i32 {
    let rise = ((em * 16) / 100).max(rule_t * 2);
    prims.push(MathPrimitive::Polyline {
        points: vec![
            PointTwip::new(x_l, y_base),
            PointTwip::new(xm, y_base - rise),
            PointTwip::new(x_r, y_base),
        ],
        stroke_twip: Twip(rule_t),
        color_hex: color.to_string(),
    });
    rise + (em * 18) / 100
}

#[allow(clippy::too_many_arguments)]
fn push_accent_check(
    prims: &mut Vec<MathPrimitive>,
    x_l: i32,
    x_r: i32,
    xm: i32,
    y_base: i32,
    em: i32,
    rule_t: i32,
    color: &str,
) -> i32 {
    let rise = ((em * 15) / 100).max(rule_t * 2);
    prims.push(MathPrimitive::Polyline {
        points: vec![
            PointTwip::new(x_l, y_base - rise),
            PointTwip::new(xm, y_base),
            PointTwip::new(x_r, y_base - rise),
        ],
        stroke_twip: Twip(rule_t),
        color_hex: color.to_string(),
    });
    rise + (em * 18) / 100
}

fn push_accent_tilde(
    prims: &mut Vec<MathPrimitive>,
    x_l: i32,
    x_r: i32,
    y_base: i32,
    em: i32,
    rule_t: i32,
    color: &str,
) -> i32 {
    let amp = ((em * 8) / 100).max(rule_t);
    let y_mid = y_base - amp;
    let span = (x_r - x_l) as f64;
    let pts = sample_cubic(
        (x_l as f64, y_mid as f64),
        ((x_l as f64) + span * 0.33, (y_mid - amp * 2) as f64),
        ((x_l as f64) + span * 0.67, (y_mid + amp * 2) as f64),
        (x_r as f64, y_mid as f64),
        12,
    );
    prims.push(MathPrimitive::Polyline {
        points: pts,
        stroke_twip: Twip(rule_t),
        color_hex: color.to_string(),
    });
    amp * 2 + (em * 16) / 100
}

fn push_accent_breve(
    prims: &mut Vec<MathPrimitive>,
    x_l: i32,
    x_r: i32,
    y_base: i32,
    em: i32,
    rule_t: i32,
    color: &str,
) -> i32 {
    let depth = ((em * 13) / 100).max(rule_t * 2);
    let y_top = (y_base - depth) as f64;
    let y_ctrl = (y_base + depth / 2) as f64;
    let pts = sample_cubic(
        (x_l as f64, y_top),
        ((x_l as f64) + ((x_r - x_l) as f64) * 0.28, y_ctrl),
        ((x_l as f64) + ((x_r - x_l) as f64) * 0.72, y_ctrl),
        (x_r as f64, y_top),
        10,
    );
    prims.push(MathPrimitive::Polyline {
        points: pts,
        stroke_twip: Twip(rule_t),
        color_hex: color.to_string(),
    });
    depth + (em * 16) / 100
}

#[allow(clippy::too_many_arguments)]
fn push_accent_arrow(
    prims: &mut Vec<MathPrimitive>,
    x_l: i32,
    x_r: i32,
    y_base: i32,
    em: i32,
    rule_t: i32,
    color: &str,
    left_head: bool,
    right_head: bool,
) -> i32 {
    let ah = ((em * 11) / 100).max(rule_t * 2);
    let y_line = y_base - ah / 2;
    prims.push(MathPrimitive::Polyline {
        points: vec![PointTwip::new(x_l, y_line), PointTwip::new(x_r, y_line)],
        stroke_twip: Twip(rule_t),
        color_hex: color.to_string(),
    });
    if right_head {
        prims.push(MathPrimitive::Polyline {
            points: vec![
                PointTwip::new(x_r - ah, y_line - (ah * 2) / 3),
                PointTwip::new(x_r, y_line),
                PointTwip::new(x_r - ah, y_line + (ah * 2) / 3),
            ],
            stroke_twip: Twip(rule_t),
            color_hex: color.to_string(),
        });
    }
    if left_head {
        prims.push(MathPrimitive::Polyline {
            points: vec![
                PointTwip::new(x_l + ah, y_line - (ah * 2) / 3),
                PointTwip::new(x_l, y_line),
                PointTwip::new(x_l + ah, y_line + (ah * 2) / 3),
            ],
            stroke_twip: Twip(rule_t),
            color_hex: color.to_string(),
        });
    }
    ah + (em * 18) / 100
}

#[allow(clippy::too_many_arguments)]
fn push_accent_harpoon(
    prims: &mut Vec<MathPrimitive>,
    x_l: i32,
    x_r: i32,
    y_base: i32,
    em: i32,
    rule_t: i32,
    color: &str,
    point_right: bool,
) -> i32 {
    let ah = ((em * 11) / 100).max(rule_t * 2);
    let y_line = y_base - rule_t;
    prims.push(MathPrimitive::Polyline {
        points: vec![PointTwip::new(x_l, y_line), PointTwip::new(x_r, y_line)],
        stroke_twip: Twip(rule_t),
        color_hex: color.to_string(),
    });
    let barb = if point_right {
        vec![
            PointTwip::new(x_r - ah, y_line - (ah * 2) / 3),
            PointTwip::new(x_r, y_line),
        ]
    } else {
        vec![
            PointTwip::new(x_l + ah, y_line - (ah * 2) / 3),
            PointTwip::new(x_l, y_line),
        ]
    };
    prims.push(MathPrimitive::Polyline {
        points: barb,
        stroke_twip: Twip(rule_t),
        color_hex: color.to_string(),
    });
    ah + (em * 16) / 100
}

fn push_accent_dots(
    prims: &mut Vec<MathPrimitive>,
    xm: i32,
    y_base: i32,
    em: i32,
    rule_t: i32,
    count: i32,
    color: &str,
) -> i32 {
    let d = ((rule_t * 16) / 10).max(20);
    let pitch = d * 2;
    let start_x = xm - ((count - 1) * pitch) / 2;
    for i in 0..count {
        prims.push(MathPrimitive::RuleRect {
            x: Twip(start_x + i * pitch - d / 2),
            y: Twip(y_base - d),
            w: Twip(d),
            h: Twip(d),
            color_hex: color.to_string(),
        });
    }
    d + (em * 16) / 100
}

fn push_accent_tick(
    prims: &mut Vec<MathPrimitive>,
    xm: i32,
    y_base: i32,
    em: i32,
    rule_t: i32,
    is_acute: bool,
    color: &str,
) -> i32 {
    let dx = (em * 10) / 100;
    let dy = (em * 14) / 100;
    let (x0, x1) = if is_acute {
        (xm - dx / 2, xm + dx)
    } else {
        (xm + dx / 2, xm - dx)
    };
    prims.push(MathPrimitive::Polyline {
        points: vec![PointTwip::new(x0, y_base), PointTwip::new(x1, y_base - dy)],
        stroke_twip: Twip(rule_t),
        color_hex: color.to_string(),
    });
    dy + (em * 14) / 100
}

/// Synthesizes horizontal stretchy grouping symbols (`⏞`, `⏟`, `⎴`, `⎵`, `⏜`, `⏝`, arrows)
/// spanning `[x_l, x_r]`. Returns `(primitives, height_twip)`.
#[allow(clippy::too_many_arguments)]
pub fn synthesize_horizontal_group_chr(
    chr: char,
    x_l: i32,
    x_r: i32,
    anchor_y: i32,
    above: bool,
    em: i32,
    rule_t: i32,
    color_hex: &str,
) -> (Vec<MathPrimitive>, i32) {
    let span = (x_r - x_l).max(em / 2);
    let h = ((em * 22) / 100).max(rule_t * 3);
    let mut prims = Vec::new();
    match chr {
        '⏞' | '⏟' | '{' | '}' => {
            let point_up = matches!(chr, '⏞' | '{') || (above && chr != '⏟');
            push_horizontal_brace(
                &mut prims,
                x_l,
                x_l + span,
                anchor_y,
                h,
                point_up,
                rule_t,
                color_hex,
            );
        }
        '⎴' | '⎵' | '[' | ']' => {
            let open_down = chr == '⎴' || (above && chr != '⎵');
            let (y_edge, y_bar) = if open_down {
                (anchor_y, anchor_y - h)
            } else {
                (anchor_y, anchor_y + h)
            };
            prims.push(MathPrimitive::Polyline {
                points: vec![
                    PointTwip::new(x_l, y_edge),
                    PointTwip::new(x_l, y_bar),
                    PointTwip::new(x_l + span, y_bar),
                    PointTwip::new(x_l + span, y_edge),
                ],
                stroke_twip: Twip(rule_t),
                color_hex: color_hex.to_string(),
            });
        }
        '⏜' | '⏝' => {
            let arch_up = chr == '⏜' || (above && chr != '⏝');
            let y_ctrl = if arch_up {
                anchor_y - (h * 4) / 3
            } else {
                anchor_y + (h * 4) / 3
            };
            let pts = sample_cubic(
                (x_l as f64, anchor_y as f64),
                ((x_l as f64) + (span as f64) * 0.25, y_ctrl as f64),
                ((x_l as f64) + (span as f64) * 0.75, y_ctrl as f64),
                ((x_l + span) as f64, anchor_y as f64),
                14,
            );
            prims.push(MathPrimitive::Polyline {
                points: pts,
                stroke_twip: Twip(rule_t),
                color_hex: color_hex.to_string(),
            });
        }
        '→' | '←' | '↔' | '⇒' | '⇐' | '⇔' => {
            let y_mid = if above {
                anchor_y - h / 2
            } else {
                anchor_y + h / 2
            };
            let left_h = matches!(chr, '←' | '↔' | '⇐' | '⇔');
            let right_h = matches!(chr, '→' | '↔' | '⇒' | '⇔');
            let arrow_h = push_accent_arrow(
                &mut prims,
                x_l,
                x_l + span,
                y_mid + h / 4,
                em,
                rule_t,
                color_hex,
                left_h,
                right_h,
            );
            return (prims, h.max(arrow_h));
        }
        _ => {
            let y_bar = if above { anchor_y - rule_t } else { anchor_y };
            prims.push(MathPrimitive::RuleRect {
                x: Twip(x_l),
                y: Twip(y_bar),
                w: Twip(span),
                h: Twip(rule_t),
                color_hex: color_hex.to_string(),
            });
        }
    }
    (prims, h)
}

#[allow(clippy::too_many_arguments)]
fn push_horizontal_brace(
    prims: &mut Vec<MathPrimitive>,
    x_l: i32,
    x_r: i32,
    anchor_y: i32,
    h: i32,
    point_up: bool,
    rule_t: i32,
    color: &str,
) {
    let span = (x_r - x_l).max(40) as f64;
    let xm = (x_l as f64) + span * 0.5;
    let c = (span * 0.14).min((h as f64) * 1.1).max(16.0);
    let y_edge = anchor_y as f64;
    let (y_mid, y_cusp) = if point_up {
        ((anchor_y - h / 2) as f64, (anchor_y - h) as f64)
    } else {
        ((anchor_y + h / 2) as f64, (anchor_y + h) as f64)
    };

    let mut pts = sample_cubic(
        (x_l as f64, y_edge),
        (x_l as f64, y_mid),
        ((x_l as f64) + c * 0.45, y_mid),
        ((x_l as f64) + c, y_mid),
        5,
    );
    let left_cusp = sample_cubic(
        (xm - c, y_mid),
        (xm - c * 0.3, y_mid),
        (xm, y_cusp + (y_mid - y_cusp) * 0.35),
        (xm, y_cusp),
        5,
    );
    pts.extend_from_slice(&left_cusp);
    let right_cusp = sample_cubic(
        (xm, y_cusp),
        (xm, y_cusp + (y_mid - y_cusp) * 0.35),
        (xm + c * 0.3, y_mid),
        (xm + c, y_mid),
        5,
    );
    pts.extend_from_slice(&right_cusp[1..]);
    let right_end = sample_cubic(
        ((x_r as f64) - c, y_mid),
        ((x_r as f64) - c * 0.45, y_mid),
        (x_r as f64, y_mid),
        (x_r as f64, y_edge),
        5,
    );
    pts.extend_from_slice(&right_end);

    prims.push(MathPrimitive::Polyline {
        points: pts,
        stroke_twip: Twip(rule_t),
        color_hex: color.to_string(),
    });
}

/// Geometry result for a stretched radical surd + vinculum bar.
#[derive(Debug, Clone)]
pub struct RadicalSurdLayout {
    pub surd_width: i32,
    pub bar_top_y: i32,
    pub valley_y: i32,
    pub radicand_x: i32,
    pub degree_x: i32,
    pub degree_y: i32,
    pub primitives: Vec<MathPrimitive>,
}

/// Computes OpenType-`MATH` guided stretched radical surd, vinculum bar, and degree anchor.
#[allow(clippy::too_many_arguments)]
pub fn synthesize_radical_surd(
    rad_width: i32,
    rad_ascent: i32,
    rad_descent: i32,
    deg_width: Option<i32>,
    deg_descent: i32,
    em: i32,
    display_style: bool,
    profile: &MathConstantsProfile,
    color_hex: &str,
) -> RadicalSurdLayout {
    let rule_t = profile
        .scale_twip(profile.radical_rule_thickness, em)
        .max(12);
    let v_gap = if display_style {
        profile.scale_twip(profile.radical_display_style_vertical_gap, em)
    } else {
        profile.scale_twip(profile.radical_vertical_gap, em)
    };
    let bar_bottom_y = -(rad_ascent + v_gap.max(rule_t));
    let bar_top_y = bar_bottom_y - rule_t;
    let valley_y = (rad_descent - (em * 5) / 100).max(em / 8);

    let total_h = (valley_y - bar_top_y).max(em);
    let surd_w = (((em * 54) / 100) + total_h / 18).max(110);

    let kern_before = profile
        .scale_twip(profile.radical_kern_before_degree, em)
        .max(0);
    let kern_after = profile.scale_twip(profile.radical_kern_after_degree, em);
    let (x_surd_left, degree_x) = if let Some(dw) = deg_width {
        let shift = (kern_before + dw + kern_after).max(0);
        let dx = (shift - dw - kern_after).max(kern_before / 2);
        (shift, dx.min((shift + (surd_w * 46) / 100 - dw).max(0)))
    } else {
        (0, 0)
    };

    let raise_pct = (profile.radical_degree_bottom_raise_percent as i32).clamp(40, 75);
    let degree_y = valley_y - ((total_h * raise_pct) / 100) - deg_descent;

    let hook_start_x = x_surd_left + (surd_w * 8) / 100;
    let hook_peak_x = x_surd_left + (surd_w * 25) / 100;
    let valley_x = x_surd_left + (surd_w * 53) / 100;
    let top_join_x = x_surd_left + surd_w;
    let hook_mid_y = bar_top_y + ((valley_y - bar_top_y) * 58) / 100;

    let mut prims = Vec::with_capacity(2);
    prims.push(MathPrimitive::Polyline {
        points: vec![
            PointTwip::new(hook_start_x, hook_mid_y + rule_t * 2),
            PointTwip::new(hook_peak_x, hook_mid_y),
            PointTwip::new(valley_x, valley_y),
            PointTwip::new(top_join_x, bar_top_y + rule_t / 2),
        ],
        stroke_twip: Twip((rule_t * 13) / 10),
        color_hex: color_hex.to_string(),
    });

    let rad_pad_l = (em * 4) / 100;
    let rad_pad_r = (em * 10) / 100;
    let bar_w = (rad_width + rad_pad_l + rad_pad_r).max(60);
    prims.push(MathPrimitive::RuleRect {
        x: Twip(top_join_x - rule_t / 2),
        y: Twip(bar_top_y),
        w: Twip(bar_w + rule_t / 2),
        h: Twip(rule_t),
        color_hex: color_hex.to_string(),
    });

    RadicalSurdLayout {
        surd_width: top_join_x + rad_pad_l,
        bar_top_y,
        valley_y,
        radicand_x: top_join_x + rad_pad_l,
        degree_x,
        degree_y,
        primitives: prims,
    }
}

/// Synthesizes large n-ary operators (`∑`, `∏`, `∐`, `∫`, `∬`, `∭`, `∮`, `⋃`, `⋂`, `⋁`, `⋀`, `⨁`, `⨂`).
pub fn synthesize_nary_operator_vec(
    chr: char,
    em: i32,
    display_style: bool,
    profile: &MathConstantsProfile,
    color_hex: &str,
) -> VectorMathPiece {
    let axis_h = profile.axis_height_twip(em);
    let min_display_h = profile.scale_u16_twip(profile.display_operator_min_height, em);
    let half_h = if display_style {
        ((em * 86) / 100).max(min_display_h / 2)
    } else {
        (em * 58) / 100
    };
    let top_y = -axis_h - half_h;
    let bot_y = -axis_h + half_h;
    let sw = ((em * 75) / 1000).max(16);

    match chr {
        '∫' | '∬' | '∭' | '∮' | '∯' | '∰' => {
            synth_integral(chr, em, display_style, axis_h, top_y, bot_y, sw, color_hex)
        }
        '∏' => synth_product(false, em, display_style, top_y, bot_y, sw, color_hex),
        '∐' => synth_product(true, em, display_style, top_y, bot_y, sw, color_hex),
        '⋃' | '⊎' => synth_cup_cap(
            true,
            chr == '⊎',
            em,
            display_style,
            top_y,
            bot_y,
            sw,
            color_hex,
        ),
        '⋂' => synth_cup_cap(false, false, em, display_style, top_y, bot_y, sw, color_hex),
        '⋁' => synth_wedge_vee(false, em, display_style, top_y, bot_y, sw, color_hex),
        '⋀' => synth_wedge_vee(true, em, display_style, top_y, bot_y, sw, color_hex),
        '⨁' | '⨂' | '⨀' => {
            synth_circled_nary(chr, em, display_style, axis_h, top_y, bot_y, sw, color_hex)
        }
        _ => synth_sigma(em, display_style, axis_h, top_y, bot_y, sw, color_hex),
    }
}

#[allow(clippy::too_many_arguments)]
fn synth_integral(
    chr: char,
    em: i32,
    display_style: bool,
    axis_h: i32,
    top_y: i32,
    bot_y: i32,
    sw: i32,
    color: &str,
) -> VectorMathPiece {
    let count = match chr {
        '∬' | '∯' => 2,
        '∭' | '∰' => 3,
        _ => 1,
    };
    let is_contour = matches!(chr, '∮' | '∯' | '∰');
    let single_w = if display_style {
        (em * 56) / 100
    } else {
        (em * 44) / 100
    };
    let step_x = (single_w * 56) / 100;
    let total_w = single_w + (count - 1) * step_x;
    let mut piece = VectorMathPiece::new(total_w, (-top_y).max(em), bot_y.max(em / 3));
    piece.italic_corr = if display_style {
        (em * 20) / 100
    } else {
        (em * 12) / 100
    };

    for k in 0..count {
        let ox = k * step_x;
        let hook_r = (single_w * 24) / 100;
        let x_bl = ox + hook_r;
        let x_m = ox + single_w / 2;
        let x_tr = ox + single_w - hook_r;
        let pts = vec![
            PointTwip::new(x_bl - hook_r / 2, bot_y - hook_r),
            PointTwip::new(x_bl, bot_y),
            PointTwip::new(x_bl + hook_r, bot_y - hook_r / 2),
            PointTwip::new(x_m - sw / 3, (-axis_h + bot_y) / 2),
            PointTwip::new(x_m, -axis_h),
            PointTwip::new(x_m + sw / 3, (-axis_h + top_y) / 2),
            PointTwip::new(x_tr - hook_r, top_y + hook_r / 2),
            PointTwip::new(x_tr, top_y),
            PointTwip::new(x_tr + hook_r / 2, top_y + hook_r),
        ];
        piece.primitives.push(MathPrimitive::Polyline {
            points: pts,
            stroke_twip: Twip((sw * 115) / 100),
            color_hex: color.to_string(),
        });
    }
    if is_contour {
        let rx = (total_w * 36) / 100;
        let ry = (single_w * 30) / 100;
        let cx = total_w / 2;
        let mut loop_pts = Vec::with_capacity(17);
        for a in 0..=16 {
            let (s, c) = sin_cos_ooxml_60k_q16((a as i64) * 360 * 60_000 / 16);
            loop_pts.push(PointTwip::new(
                cx + (((rx as i64) * c) >> 16) as i32,
                -axis_h + (((ry as i64) * s) >> 16) as i32,
            ));
        }
        piece.primitives.push(MathPrimitive::Polyline {
            points: loop_pts,
            stroke_twip: Twip((sw * 85) / 100),
            color_hex: color.to_string(),
        });
    }
    piece
}

#[allow(clippy::too_many_arguments)]
fn synth_sigma(
    em: i32,
    display_style: bool,
    axis_h: i32,
    top_y: i32,
    bot_y: i32,
    sw: i32,
    color: &str,
) -> VectorMathPiece {
    let w = if display_style {
        (em * 104) / 100
    } else {
        (em * 82) / 100
    };
    let half_h = (bot_y - top_y) / 2;
    let serif_h = (half_h * 22) / 100;
    let xl = (w * 8) / 100;
    let xr = w - xl;
    let x_mid = xl + ((xr - xl) * 52) / 100;
    let mut piece = VectorMathPiece::new(w, (-top_y).max(em), bot_y.max(em / 3));
    piece.primitives.push(MathPrimitive::Polyline {
        points: vec![
            PointTwip::new(xr, top_y + serif_h),
            PointTwip::new(xr, top_y + sw / 2),
            PointTwip::new(xl, top_y + sw / 2),
            PointTwip::new(x_mid, -axis_h),
            PointTwip::new(xl, bot_y - sw / 2),
            PointTwip::new(xr, bot_y - sw / 2),
            PointTwip::new(xr, bot_y - serif_h),
        ],
        stroke_twip: Twip((sw * 115) / 100),
        color_hex: color.to_string(),
    });
    piece
}

fn synth_product(
    inverted: bool,
    em: i32,
    display_style: bool,
    top_y: i32,
    bot_y: i32,
    sw: i32,
    color: &str,
) -> VectorMathPiece {
    let w = if display_style {
        (em * 104) / 100
    } else {
        (em * 82) / 100
    };
    let leg_inset = (w * 20) / 100;
    let foot = (w * 10) / 100;
    let bar_h = (sw * 12) / 10;
    let mut piece = VectorMathPiece::new(w, (-top_y).max(em), bot_y.max(em / 3));
    let bar_y = if inverted { bot_y - bar_h } else { top_y };
    let foot_y = if inverted { top_y } else { bot_y - sw };

    piece.primitives.push(MathPrimitive::RuleRect {
        x: Twip(foot / 2),
        y: Twip(bar_y),
        w: Twip(w - foot),
        h: Twip(bar_h),
        color_hex: color.to_string(),
    });
    for lx in [leg_inset, w - leg_inset - bar_h] {
        piece.primitives.push(MathPrimitive::RuleRect {
            x: Twip(lx),
            y: Twip(top_y),
            w: Twip(bar_h),
            h: Twip(bot_y - top_y),
            color_hex: color.to_string(),
        });
        piece.primitives.push(MathPrimitive::RuleRect {
            x: Twip(lx - foot),
            y: Twip(foot_y),
            w: Twip(bar_h + foot * 2),
            h: Twip(sw),
            color_hex: color.to_string(),
        });
    }
    piece
}

#[allow(clippy::too_many_arguments)]
fn synth_cup_cap(
    is_cup: bool,
    with_plus: bool,
    em: i32,
    display_style: bool,
    top_y: i32,
    bot_y: i32,
    sw: i32,
    color: &str,
) -> VectorMathPiece {
    let w = if display_style {
        (em * 92) / 100
    } else {
        (em * 74) / 100
    };
    let xl = (w * 14) / 100;
    let xr = w - xl;
    let r = (xr - xl) / 2;
    let mut piece = VectorMathPiece::new(w, (-top_y).max(em), bot_y.max(em / 3));

    let (y_open, y_arc) = if is_cup {
        (top_y, bot_y - r)
    } else {
        (bot_y, top_y + r)
    };
    let y_ctrl = if is_cup { bot_y + r / 3 } else { top_y - r / 3 };
    let mut pts = vec![PointTwip::new(xl, y_open)];
    let arc = sample_cubic(
        (xl as f64, y_arc as f64),
        (xl as f64, y_ctrl as f64),
        (xr as f64, y_ctrl as f64),
        (xr as f64, y_arc as f64),
        12,
    );
    pts.extend(arc);
    pts.push(PointTwip::new(xr, y_open));
    piece.primitives.push(MathPrimitive::Polyline {
        points: pts,
        stroke_twip: Twip((sw * 115) / 100),
        color_hex: color.to_string(),
    });
    if with_plus {
        let xm = w / 2;
        let ym = (top_y + bot_y) / 2;
        let arm = (r * 48) / 100;
        piece.primitives.push(MathPrimitive::RuleRect {
            x: Twip(xm - arm),
            y: Twip(ym - sw / 2),
            w: Twip(arm * 2),
            h: Twip(sw),
            color_hex: color.to_string(),
        });
        piece.primitives.push(MathPrimitive::RuleRect {
            x: Twip(xm - sw / 2),
            y: Twip(ym - arm),
            w: Twip(sw),
            h: Twip(arm * 2),
            color_hex: color.to_string(),
        });
    }
    piece
}

fn synth_wedge_vee(
    is_wedge: bool,
    em: i32,
    display_style: bool,
    top_y: i32,
    bot_y: i32,
    sw: i32,
    color: &str,
) -> VectorMathPiece {
    let w = if display_style {
        (em * 92) / 100
    } else {
        (em * 74) / 100
    };
    let xl = (w * 12) / 100;
    let xr = w - xl;
    let xm = w / 2;
    let (y_end, y_apex) = if is_wedge {
        (bot_y, top_y)
    } else {
        (top_y, bot_y)
    };
    let mut piece = VectorMathPiece::new(w, (-top_y).max(em), bot_y.max(em / 3));
    piece.primitives.push(MathPrimitive::Polyline {
        points: vec![
            PointTwip::new(xl, y_end),
            PointTwip::new(xm, y_apex),
            PointTwip::new(xr, y_end),
        ],
        stroke_twip: Twip((sw * 115) / 100),
        color_hex: color.to_string(),
    });
    piece
}

#[allow(clippy::too_many_arguments)]
fn synth_circled_nary(
    chr: char,
    em: i32,
    display_style: bool,
    axis_h: i32,
    top_y: i32,
    bot_y: i32,
    sw: i32,
    color: &str,
) -> VectorMathPiece {
    let r = if display_style {
        (em * 56) / 100
    } else {
        (em * 42) / 100
    };
    let w = r * 2 + (em * 16) / 100;
    let cx = w / 2;
    let cy = -axis_h;
    let mut piece = VectorMathPiece::new(w, (-top_y).max(axis_h + r), bot_y.max(r - axis_h));
    let mut ring = Vec::with_capacity(25);
    for a in 0..=24 {
        let (s, c) = sin_cos_ooxml_60k_q16((a as i64) * 360 * 60_000 / 24);
        ring.push(PointTwip::new(
            cx + (((r as i64) * c) >> 16) as i32,
            cy + (((r as i64) * s) >> 16) as i32,
        ));
    }
    piece.primitives.push(MathPrimitive::Polyline {
        points: ring,
        stroke_twip: Twip(sw),
        color_hex: color.to_string(),
    });
    if chr == '⨁' {
        piece.primitives.push(MathPrimitive::RuleRect {
            x: Twip(cx - r),
            y: Twip(cy - sw / 2),
            w: Twip(r * 2),
            h: Twip(sw),
            color_hex: color.to_string(),
        });
        piece.primitives.push(MathPrimitive::RuleRect {
            x: Twip(cx - sw / 2),
            y: Twip(cy - r),
            w: Twip(sw),
            h: Twip(r * 2),
            color_hex: color.to_string(),
        });
    } else if chr == '⨂' {
        let d = (r * 70) / 100;
        piece.primitives.push(MathPrimitive::Polyline {
            points: vec![
                PointTwip::new(cx - d, cy - d),
                PointTwip::new(cx + d, cy + d),
            ],
            stroke_twip: Twip(sw),
            color_hex: color.to_string(),
        });
        piece.primitives.push(MathPrimitive::Polyline {
            points: vec![
                PointTwip::new(cx - d, cy + d),
                PointTwip::new(cx + d, cy - d),
            ],
            stroke_twip: Twip(sw),
            color_hex: color.to_string(),
        });
    } else {
        let dot = (sw * 18) / 10;
        piece.primitives.push(MathPrimitive::RuleRect {
            x: Twip(cx - dot / 2),
            y: Twip(cy - dot / 2),
            w: Twip(dot),
            h: Twip(dot),
            color_hex: color.to_string(),
        });
    }
    piece
}
