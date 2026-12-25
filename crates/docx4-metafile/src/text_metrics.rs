// SPDX-License-Identifier: MIT OR Apache-2.0
//! Font & text metrics, GDI escapement rotation pipeline, `ExtTextOutW` `dx`-array glyph layout,
//! rotated bounding boxes, and vector stroke-font fallback outlines.

use crate::gdi_state::XForm2D;
use crate::{MetafileFontSpec, PathVerb, PointF, RectF};

/// Horizontal text alignment (`TA_LEFT` / `TA_CENTER` / `TA_RIGHT`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextAlignH {
    Left,
    Center,
    Right,
}

/// Vertical text alignment (`TA_TOP` / `TA_BASELINE` / `TA_BOTTOM`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextAlignV {
    Top,
    Baseline,
    Bottom,
}

/// Derived typographic metrics in twips for a `MetafileFontSpec`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FontMetrics {
    pub em_height: f32,
    pub ascent: f32,
    pub descent: f32,
    pub internal_leading: f32,
    pub line_height: f32,
    pub underline_offset: f32,
    pub underline_thickness: f32,
    pub strikeout_offset: f32,
    pub avg_char_width: f32,
    pub is_monospace: bool,
}

/// Single positioned glyph in local unrotated run space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PositionedGlyph {
    pub ch: char,
    pub x_offset: f32,
    pub advance: f32,
}

/// Complete laid-out text run with escapement transform and bounding boxes.
#[derive(Debug, Clone, PartialEq)]
pub struct TextLayoutRun {
    pub metrics: FontMetrics,
    pub glyphs: Vec<PositionedGlyph>,
    pub total_advance: f32,
    pub transform: XForm2D,
    pub local_bounds: RectF,
    pub world_corners: [PointF; 4],
    pub world_aabb: RectF,
}

/// Computes deterministic typographic metrics in twips for a `MetafileFontSpec`.
pub fn compute_font_metrics(font: &MetafileFontSpec) -> FontMetrics {
    let em = font.size_twip.abs().max(20.0);
    let fam = font.family.to_ascii_lowercase();
    let is_mono = fam.contains("courier")
        || fam.contains("consolas")
        || fam.contains("mono")
        || fam.contains("menlo")
        || fam.contains("fixed");
    let is_serif = fam.contains("times") || fam.contains("georgia") || fam.contains("serif");
    let ascent_ratio = if is_serif { 0.89 } else { 0.905 };
    let descent_ratio = if is_serif { 0.22 } else { 0.212 };
    let avg_ratio = if is_mono {
        0.60
    } else if is_serif {
        0.48
    } else {
        0.52
    };
    let bold_scale = if font.bold { 1.06 } else { 1.0 };
    FontMetrics {
        em_height: em,
        ascent: em * ascent_ratio,
        descent: em * descent_ratio,
        internal_leading: em * 0.117,
        line_height: em * (ascent_ratio + descent_ratio),
        underline_offset: em * 0.12,
        underline_thickness: (em * if font.bold { 0.08 } else { 0.055 }).max(4.0),
        strikeout_offset: -em * 0.30,
        avg_char_width: em * avg_ratio * bold_scale,
        is_monospace: is_mono,
    }
}

/// Estimates deterministic advance width (in twips) for a single Unicode scalar value.
pub fn estimate_glyph_advance(ch: char, font: &MetafileFontSpec, metrics: &FontMetrics) -> f32 {
    if is_zero_width_char(ch) {
        return 0.0;
    }
    if metrics.is_monospace {
        return if is_wide_cjk(ch) {
            metrics.em_height
        } else {
            metrics.avg_char_width
        };
    }
    if is_wide_cjk(ch) {
        return metrics.em_height * if font.bold { 1.03 } else { 1.0 };
    }
    let ratio = proportional_ascii_width_ratio(ch);
    let bold_mult = if font.bold { 1.06 } else { 1.0 };
    let italic_mult = if font.italic { 1.01 } else { 1.0 };
    metrics.em_height * ratio * bold_mult * italic_mult
}

/// Returns a deterministic kerning adjustment in twips for common Latin pairs.
pub fn kerning_adjustment(prev: char, next: char, font: &MetafileFontSpec) -> f32 {
    if compute_font_metrics(font).is_monospace {
        return 0.0;
    }
    let kern_em = match (prev, next) {
        ('A', 'V') | ('V', 'A') | ('A', 'W') | ('W', 'A') | ('A', 'Y') | ('Y', 'A') => -0.075,
        ('T', 'o') | ('T', 'a') | ('T', 'e') | ('T', 'r') | ('T', 'y') => -0.065,
        ('L', 'T') | ('L', 'V') | ('L', 'W') | ('L', 'Y') => -0.07,
        ('F', 'a') | ('F', 'o') | ('P', 'a') | ('P', 'o') | ('W', 'a') | ('W', 'o') => -0.05,
        ('T', '.') | ('V', '.') | ('W', '.') | ('Y', '.') | ('P', '.') => -0.09,
        _ => 0.0,
    };
    font.size_twip.abs().max(20.0) * kern_em
}

/// Builds the GDI world transform rotating text around `origin` by `escapement_tenths_deg` (CCW).
pub fn escapement_transform(origin: PointF, escapement_tenths_deg: i32) -> XForm2D {
    let rad = -((escapement_tenths_deg as f32) / 10.0).to_radians();
    let (s, c) = rad.sin_cos();
    XForm2D {
        m11: c,
        m12: s,
        m21: -s,
        m22: c,
        dx: origin.x,
        dy: origin.y,
    }
}

/// Lays out a text run at `origin` with optional GDI `ExtTextOutW` explicit `dx` spacing array.
pub fn layout_text_run(
    origin: PointF,
    text: &str,
    font: &MetafileFontSpec,
    align_h: TextAlignH,
    align_v: TextAlignV,
    explicit_dx: Option<&[f32]>,
) -> TextLayoutRun {
    let metrics = compute_font_metrics(font);
    let (mut glyphs, total_advance) = position_glyphs(text, font, &metrics, explicit_dx);
    let shift_x = match align_h {
        TextAlignH::Left => 0.0,
        TextAlignH::Center => -total_advance * 0.5,
        TextAlignH::Right => -total_advance,
    };
    let baseline_y = match align_v {
        TextAlignV::Top => metrics.ascent,
        TextAlignV::Baseline => 0.0,
        TextAlignV::Bottom => -metrics.descent,
    };
    for g in &mut glyphs {
        g.x_offset += shift_x;
    }
    let local_bounds = RectF {
        left: shift_x,
        top: baseline_y - metrics.ascent,
        right: shift_x + total_advance,
        bottom: baseline_y + metrics.descent,
    };
    let transform = escapement_transform(origin, font.escapement_tenths_deg);
    let world_corners = transform_rect_corners(local_bounds, transform);
    let world_aabb = aabb_of_points(&world_corners);
    TextLayoutRun {
        metrics,
        glyphs,
        total_advance,
        transform,
        local_bounds,
        world_corners,
        world_aabb,
    }
}

fn position_glyphs(
    text: &str,
    font: &MetafileFontSpec,
    metrics: &FontMetrics,
    explicit_dx: Option<&[f32]>,
) -> (Vec<PositionedGlyph>, f32) {
    let mut glyphs = Vec::with_capacity(text.chars().count());
    let mut cursor = 0.0f32;
    let mut prev_ch: Option<char> = None;
    for (idx, ch) in text.chars().enumerate() {
        if explicit_dx.is_none() {
            cursor += prev_ch.map_or(0.0, |p| kerning_adjustment(p, ch, font));
        }
        let adv = explicit_dx
            .and_then(|arr| arr.get(idx).copied())
            .unwrap_or_else(|| estimate_glyph_advance(ch, font, metrics));
        glyphs.push(PositionedGlyph {
            ch,
            x_offset: cursor,
            advance: adv,
        });
        cursor += adv;
        prev_ch = Some(ch);
    }
    (glyphs, cursor.max(0.0))
}

fn transform_rect_corners(bounds: RectF, xf: XForm2D) -> [PointF; 4] {
    let apply_pt = |x: f32, y: f32| -> PointF {
        let (wx, wy) = xf.apply(x, y);
        PointF { x: wx, y: wy }
    };
    [
        apply_pt(bounds.left, bounds.top),
        apply_pt(bounds.right, bounds.top),
        apply_pt(bounds.right, bounds.bottom),
        apply_pt(bounds.left, bounds.bottom),
    ]
}

/// Generates vector stroke paths (`PathVerb`) for a laid-out text run (including underline/strikeout).
pub fn build_text_stroke_paths(run: &TextLayoutRun, font: &MetafileFontSpec) -> Vec<PathVerb> {
    let mut verbs = Vec::new();
    let baseline_y = run.local_bounds.top + run.metrics.ascent;
    let cap_h = run.metrics.ascent * 0.78;
    let italic_shear = if font.italic { 0.20 } else { 0.0 };
    for g in &run.glyphs {
        let strokes = ascii_glyph_strokes(g.ch);
        let gw = (g.advance * 0.78).max(run.metrics.em_height * 0.18);
        for &(x0, y0, x1, y1) in strokes {
            let p0 = map_glyph_pt(
                g.x_offset,
                baseline_y,
                gw,
                cap_h,
                italic_shear,
                x0,
                y0,
                &run.transform,
            );
            let p1 = map_glyph_pt(
                g.x_offset,
                baseline_y,
                gw,
                cap_h,
                italic_shear,
                x1,
                y1,
                &run.transform,
            );
            verbs.push(PathVerb::MoveTo(p0));
            verbs.push(PathVerb::LineTo(p1));
        }
    }
    if font.underline && run.total_advance > 0.0 {
        let uy = baseline_y + run.metrics.underline_offset;
        let (ax, ay) = run.transform.apply(run.local_bounds.left, uy);
        let (bx, by) = run.transform.apply(run.local_bounds.right, uy);
        verbs.push(PathVerb::MoveTo(PointF { x: ax, y: ay }));
        verbs.push(PathVerb::LineTo(PointF { x: bx, y: by }));
    }
    if font.strikeout && run.total_advance > 0.0 {
        let sy = baseline_y + run.metrics.strikeout_offset;
        let (ax, ay) = run.transform.apply(run.local_bounds.left, sy);
        let (bx, by) = run.transform.apply(run.local_bounds.right, sy);
        verbs.push(PathVerb::MoveTo(PointF { x: ax, y: ay }));
        verbs.push(PathVerb::LineTo(PointF { x: bx, y: by }));
    }
    verbs
}

#[allow(clippy::too_many_arguments)]
fn map_glyph_pt(
    x_off: f32,
    baseline_y: f32,
    gw: f32,
    cap_h: f32,
    italic_shear: f32,
    nx: f32,
    ny: f32,
    xf: &XForm2D,
) -> PointF {
    let lx = x_off + nx * gw + ny * cap_h * italic_shear;
    let ly = baseline_y - ny * cap_h;
    let (x, y) = xf.apply(lx, ly);
    PointF { x, y }
}

fn aabb_of_points(pts: &[PointF]) -> RectF {
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for &p in pts {
        min_x = min_x.min(p.x);
        min_y = min_y.min(p.y);
        max_x = max_x.max(p.x);
        max_y = max_y.max(p.y);
    }
    RectF {
        left: min_x,
        top: min_y,
        right: max_x,
        bottom: max_y,
    }
}

fn is_zero_width_char(ch: char) -> bool {
    let c = ch as u32;
    matches!(c, 0x0300..=0x036F | 0x200B..=0x200F | 0xFEFF)
}

fn is_wide_cjk(ch: char) -> bool {
    let c = ch as u32;
    matches!(
        c,
        0x1100..=0x115F
            | 0x2E80..=0x9FFF
            | 0xAC00..=0xD7AF
            | 0xF900..=0xFAFF
            | 0xFF01..=0xFF60
    )
}

fn proportional_ascii_width_ratio(ch: char) -> f32 {
    match ch {
        ' ' => 0.28,
        '!' | '\'' | ',' | '.' | ':' | ';' | 'i' | 'l' | '|' => 0.26,
        'I' | 'j' | 'f' | 't' | '(' | ')' | '[' | ']' | '/' | '\\' => 0.34,
        'r' | '-' | '"' => 0.38,
        'm' | 'w' | 'M' | 'W' | '@' | '%' => 0.84,
        'A'..='Z' => 0.66,
        '0'..='9' => 0.56,
        'a'..='z' => 0.52,
        _ => 0.56,
    }
}

fn ascii_glyph_strokes(ch: char) -> &'static [(f32, f32, f32, f32)] {
    match ch.to_ascii_uppercase() {
        'A' => &[
            (0.0, 0.0, 0.5, 1.0),
            (0.5, 1.0, 1.0, 0.0),
            (0.2, 0.4, 0.8, 0.4),
        ],
        'B' => &[
            (0.0, 0.0, 0.0, 1.0),
            (0.0, 1.0, 0.8, 1.0),
            (0.8, 1.0, 0.8, 0.55),
            (0.0, 0.55, 0.85, 0.55),
            (0.85, 0.55, 0.85, 0.0),
            (0.0, 0.0, 0.85, 0.0),
        ],
        'C' => &[
            (1.0, 0.9, 0.2, 1.0),
            (0.2, 1.0, 0.0, 0.5),
            (0.0, 0.5, 0.2, 0.0),
            (0.2, 0.0, 1.0, 0.1),
        ],
        'D' => &[
            (0.0, 0.0, 0.0, 1.0),
            (0.0, 1.0, 0.7, 1.0),
            (0.7, 1.0, 1.0, 0.5),
            (1.0, 0.5, 0.7, 0.0),
            (0.7, 0.0, 0.0, 0.0),
        ],
        'E' => &[
            (0.0, 0.0, 0.0, 1.0),
            (0.0, 1.0, 0.9, 1.0),
            (0.0, 0.5, 0.7, 0.5),
            (0.0, 0.0, 0.9, 0.0),
        ],
        'F' => &[
            (0.0, 0.0, 0.0, 1.0),
            (0.0, 1.0, 0.9, 1.0),
            (0.0, 0.5, 0.7, 0.5),
        ],
        'G' => &[
            (1.0, 0.9, 0.2, 1.0),
            (0.2, 1.0, 0.0, 0.5),
            (0.0, 0.5, 0.2, 0.0),
            (0.2, 0.0, 1.0, 0.0),
            (1.0, 0.0, 1.0, 0.45),
            (0.5, 0.45, 1.0, 0.45),
        ],
        'H' => &[
            (0.0, 0.0, 0.0, 1.0),
            (1.0, 0.0, 1.0, 1.0),
            (0.0, 0.5, 1.0, 0.5),
        ],
        'I' => &[
            (0.5, 0.0, 0.5, 1.0),
            (0.2, 1.0, 0.8, 1.0),
            (0.2, 0.0, 0.8, 0.0),
        ],
        'J' => &[
            (0.8, 1.0, 0.8, 0.2),
            (0.8, 0.2, 0.4, 0.0),
            (0.4, 0.0, 0.0, 0.2),
        ],
        'K' => &[
            (0.0, 0.0, 0.0, 1.0),
            (0.9, 1.0, 0.0, 0.45),
            (0.25, 0.6, 0.95, 0.0),
        ],
        'L' => &[(0.0, 1.0, 0.0, 0.0), (0.0, 0.0, 0.9, 0.0)],
        'M' => &[
            (0.0, 0.0, 0.0, 1.0),
            (0.0, 1.0, 0.5, 0.35),
            (0.5, 0.35, 1.0, 1.0),
            (1.0, 1.0, 1.0, 0.0),
        ],
        'N' => &[
            (0.0, 0.0, 0.0, 1.0),
            (0.0, 1.0, 1.0, 0.0),
            (1.0, 0.0, 1.0, 1.0),
        ],
        'O' | '0' => &[
            (0.2, 1.0, 0.8, 1.0),
            (0.8, 1.0, 1.0, 0.5),
            (1.0, 0.5, 0.8, 0.0),
            (0.8, 0.0, 0.2, 0.0),
            (0.2, 0.0, 0.0, 0.5),
            (0.0, 0.5, 0.2, 1.0),
        ],
        'P' => &[
            (0.0, 0.0, 0.0, 1.0),
            (0.0, 1.0, 0.85, 1.0),
            (0.85, 1.0, 0.85, 0.5),
            (0.85, 0.5, 0.0, 0.5),
        ],
        'Q' => &[
            (0.2, 1.0, 0.8, 1.0),
            (0.8, 1.0, 1.0, 0.5),
            (1.0, 0.5, 0.8, 0.0),
            (0.8, 0.0, 0.2, 0.0),
            (0.2, 0.0, 0.0, 0.5),
            (0.0, 0.5, 0.2, 1.0),
            (0.6, 0.3, 1.0, -0.1),
        ],
        'R' => &[
            (0.0, 0.0, 0.0, 1.0),
            (0.0, 1.0, 0.85, 1.0),
            (0.85, 1.0, 0.85, 0.5),
            (0.85, 0.5, 0.0, 0.5),
            (0.4, 0.5, 0.95, 0.0),
        ],
        'S' | '5' => &[
            (0.9, 0.9, 0.2, 1.0),
            (0.2, 1.0, 0.0, 0.7),
            (0.0, 0.7, 0.9, 0.35),
            (0.9, 0.35, 0.8, 0.0),
            (0.8, 0.0, 0.0, 0.1),
        ],
        'T' => &[(0.0, 1.0, 1.0, 1.0), (0.5, 1.0, 0.5, 0.0)],
        'U' => &[
            (0.0, 1.0, 0.0, 0.2),
            (0.0, 0.2, 0.3, 0.0),
            (0.3, 0.0, 0.7, 0.0),
            (0.7, 0.0, 1.0, 0.2),
            (1.0, 0.2, 1.0, 1.0),
        ],
        'V' => &[(0.0, 1.0, 0.5, 0.0), (0.5, 0.0, 1.0, 1.0)],
        'W' => &[
            (0.0, 1.0, 0.25, 0.0),
            (0.25, 0.0, 0.5, 0.6),
            (0.5, 0.6, 0.75, 0.0),
            (0.75, 0.0, 1.0, 1.0),
        ],
        'X' => &[(0.0, 1.0, 1.0, 0.0), (0.0, 0.0, 1.0, 1.0)],
        'Y' => &[
            (0.0, 1.0, 0.5, 0.5),
            (1.0, 1.0, 0.5, 0.5),
            (0.5, 0.5, 0.5, 0.0),
        ],
        'Z' => &[
            (0.0, 1.0, 1.0, 1.0),
            (1.0, 1.0, 0.0, 0.0),
            (0.0, 0.0, 1.0, 0.0),
        ],
        '1' => &[
            (0.3, 0.8, 0.55, 1.0),
            (0.55, 1.0, 0.55, 0.0),
            (0.2, 0.0, 0.85, 0.0),
        ],
        '2' => &[
            (0.1, 0.8, 0.5, 1.0),
            (0.5, 1.0, 0.9, 0.75),
            (0.9, 0.75, 0.0, 0.0),
            (0.0, 0.0, 0.95, 0.0),
        ],
        '3' => &[
            (0.1, 1.0, 0.9, 1.0),
            (0.9, 1.0, 0.45, 0.55),
            (0.45, 0.55, 0.9, 0.25),
            (0.9, 0.25, 0.1, 0.0),
        ],
        '4' => &[
            (0.7, 0.0, 0.7, 1.0),
            (0.7, 1.0, 0.0, 0.35),
            (0.0, 0.35, 1.0, 0.35),
        ],
        '6' => &[
            (0.8, 1.0, 0.1, 0.6),
            (0.1, 0.6, 0.1, 0.0),
            (0.1, 0.0, 0.9, 0.0),
            (0.9, 0.0, 0.9, 0.5),
            (0.9, 0.5, 0.1, 0.5),
        ],
        '7' => &[(0.0, 1.0, 0.95, 1.0), (0.95, 1.0, 0.3, 0.0)],
        '8' => &[
            (0.1, 1.0, 0.9, 1.0),
            (0.9, 1.0, 0.1, 0.0),
            (0.1, 0.0, 0.9, 0.0),
            (0.9, 0.0, 0.1, 1.0),
        ],
        '9' => &[
            (0.9, 0.5, 0.1, 0.5),
            (0.1, 0.5, 0.1, 1.0),
            (0.1, 1.0, 0.9, 1.0),
            (0.9, 1.0, 0.9, 0.0),
        ],
        '-' => &[(0.15, 0.5, 0.85, 0.5)],
        '.' => &[(0.45, 0.0, 0.55, 0.1)],
        ' ' => &[],
        _ => &[
            (0.1, 0.1, 0.9, 0.1),
            (0.9, 0.1, 0.9, 0.9),
            (0.9, 0.9, 0.1, 0.9),
            (0.1, 0.9, 0.1, 0.1),
        ],
    }
}
