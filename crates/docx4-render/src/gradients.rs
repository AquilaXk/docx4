// SPDX-License-Identifier: MIT OR Apache-2.0
//! Analytical gradient shaders (linear, two-circle focal radial, conical) with
//! `Pad`/`Reflect`/`Repeat` spread modes and sRGB/Linear RGB color interpolation,
//! plus anti-aliased procedural hatch, checkerboard, and polka-dot pattern shaders.

use std::f32::consts::TAU;

use crate::effects_compositor::{blend_over_packed_u32, pack_rgba_u32};
use crate::path_rasterizer::{rasterize_subpaths_coverage, FillRule, VectorPath};
use crate::RgbaPixmap;

/// Spread behavior when gradient parameter `t` falls outside `[0.0, 1.0]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SpreadMode {
    #[default]
    Pad,
    Reflect,
    Repeat,
}

/// Color interpolation space between adjacent gradient stops.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ColorInterpolation {
    #[default]
    Srgb,
    LinearRgb,
}

/// Single color stop at normalized position `offset` in `[0.0, 1.0]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GradientStop {
    pub offset: f32,
    pub rgba: [u8; 4],
}

/// Converts an 8-bit sRGB channel `[0..=255]` into linear light `[0.0, 1.0]`.
#[inline]
pub(crate) fn srgb_u8_to_linear(v: u8) -> f32 {
    let s = (v as f32) / 255.0;
    if s <= 0.04045 {
        s / 12.92
    } else {
        ((s + 0.055) / 1.055).powf(2.4)
    }
}

/// Converts a linear-light channel `[0.0, 1.0]` back to 8-bit sRGB `[0..=255]`.
#[inline]
pub(crate) fn linear_to_srgb_u8(v: f32) -> u8 {
    let c = v.clamp(0.0, 1.0);
    let s = if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    };
    (s.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

/// Maps an unbounded gradient parameter `t` into `[0.0, 1.0]` according to `spread`.
#[inline]
pub(crate) fn apply_spread_mode(t: f32, spread: SpreadMode) -> f32 {
    match spread {
        SpreadMode::Pad => t.clamp(0.0, 1.0),
        SpreadMode::Repeat => t.rem_euclid(1.0),
        SpreadMode::Reflect => {
            let m = t.rem_euclid(2.0);
            if m <= 1.0 {
                m
            } else {
                2.0 - m
            }
        }
    }
}

/// Evaluates sorted gradient stops at normalized parameter `t` using `interp` color space.
pub fn sample_gradient_stops(
    stops: &[GradientStop],
    t_raw: f32,
    spread: SpreadMode,
    interp: ColorInterpolation,
) -> [u8; 4] {
    if stops.is_empty() {
        return [0, 0, 0, 0];
    }
    if stops.len() == 1 {
        return stops[0].rgba;
    }
    let t = apply_spread_mode(t_raw, spread);
    if t <= stops[0].offset {
        return stops[0].rgba;
    }
    let last = stops[stops.len() - 1];
    if t >= last.offset {
        return last.rgba;
    }
    for pair in stops.windows(2) {
        let a = pair[0];
        let b = pair[1];
        if t <= b.offset {
            let span = (b.offset - a.offset).max(1e-6);
            let frac = ((t - a.offset) / span).clamp(0.0, 1.0);
            return lerp_rgba(a.rgba, b.rgba, frac, interp);
        }
    }
    last.rgba
}

#[inline]
fn lerp_rgba(a: [u8; 4], b: [u8; 4], t: f32, interp: ColorInterpolation) -> [u8; 4] {
    let inv = 1.0 - t;
    let alpha = ((a[3] as f32) * inv + (b[3] as f32) * t + 0.5).clamp(0.0, 255.0) as u8;
    match interp {
        ColorInterpolation::Srgb => [
            ((a[0] as f32) * inv + (b[0] as f32) * t + 0.5).clamp(0.0, 255.0) as u8,
            ((a[1] as f32) * inv + (b[1] as f32) * t + 0.5).clamp(0.0, 255.0) as u8,
            ((a[2] as f32) * inv + (b[2] as f32) * t + 0.5).clamp(0.0, 255.0) as u8,
            alpha,
        ],
        ColorInterpolation::LinearRgb => [
            linear_to_srgb_u8(srgb_u8_to_linear(a[0]) * inv + srgb_u8_to_linear(b[0]) * t),
            linear_to_srgb_u8(srgb_u8_to_linear(a[1]) * inv + srgb_u8_to_linear(b[1]) * t),
            linear_to_srgb_u8(srgb_u8_to_linear(a[2]) * inv + srgb_u8_to_linear(b[2]) * t),
            alpha,
        ],
    }
}

/// Linear gradient shader defined between `(x0, y0)` and `(x1, y1)`.
#[derive(Debug, Clone, PartialEq)]
pub struct LinearGradient {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
    pub spread: SpreadMode,
    pub interp: ColorInterpolation,
    pub stops: Vec<GradientStop>,
}

impl LinearGradient {
    /// Evaluates the RGBA color at pixel coordinate `(x, y)`.
    #[inline]
    pub fn sample(&self, x: f32, y: f32) -> [u8; 4] {
        let dx = self.x1 - self.x0;
        let dy = self.y1 - self.y0;
        let len_sq = dx * dx + dy * dy;
        let t = if len_sq <= 1e-8 {
            0.0
        } else {
            ((x - self.x0) * dx + (y - self.y0) * dy) / len_sq
        };
        sample_gradient_stops(&self.stops, t, self.spread, self.interp)
    }
}

/// Two-circle focal radial gradient shader (PDF Type 3 / SVG radialGradient specification).
#[derive(Debug, Clone, PartialEq)]
pub struct RadialGradient {
    pub cx0: f32,
    pub cy0: f32,
    pub r0: f32,
    pub cx1: f32,
    pub cy1: f32,
    pub r1: f32,
    pub spread: SpreadMode,
    pub interp: ColorInterpolation,
    pub stops: Vec<GradientStop>,
}

impl RadialGradient {
    /// Creates a concentric radial gradient centered at `(cx, cy)` with outer `radius`.
    pub fn concentric(cx: f32, cy: f32, radius: f32, stops: Vec<GradientStop>) -> Self {
        Self {
            cx0: cx,
            cy0: cy,
            r0: 0.0,
            cx1: cx,
            cy1: cy,
            r1: radius.max(1e-3),
            spread: SpreadMode::Pad,
            interp: ColorInterpolation::Srgb,
            stops,
        }
    }

    /// Evaluates the two-circle focal radial gradient at `(x, y)` via exact quadratic solver.
    pub fn sample(&self, x: f32, y: f32) -> [u8; 4] {
        let dx = self.cx1 - self.cx0;
        let dy = self.cy1 - self.cy0;
        let dr = self.r1 - self.r0;
        let px = x - self.cx0;
        let py = y - self.cy0;

        let a = dx * dx + dy * dy - dr * dr;
        let b = -2.0 * (px * dx + py * dy + self.r0 * dr);
        let c = px * px + py * py - self.r0 * self.r0;

        let t_opt = if a.abs() < 1e-6 {
            if b.abs() < 1e-6 {
                None
            } else {
                let t = -c / b;
                (self.r0 + t * dr >= 0.0).then_some(t)
            }
        } else {
            let disc = b * b - 4.0 * a * c;
            if disc < 0.0 {
                None
            } else {
                let sqrt_d = disc.sqrt();
                let t_hi = (-b + sqrt_d) / (2.0 * a);
                let t_lo = (-b - sqrt_d) / (2.0 * a);
                let (t1, t2) = if t_hi >= t_lo {
                    (t_hi, t_lo)
                } else {
                    (t_lo, t_hi)
                };
                if self.r0 + t1 * dr >= 0.0 {
                    Some(t1)
                } else if self.r0 + t2 * dr >= 0.0 {
                    Some(t2)
                } else {
                    None
                }
            }
        };

        match t_opt {
            Some(t) => sample_gradient_stops(&self.stops, t, self.spread, self.interp),
            None => [0, 0, 0, 0],
        }
    }
}

/// Conical (sweep / angular) gradient centered at `(cx, cy)`.
#[derive(Debug, Clone, PartialEq)]
pub struct ConicalGradient {
    pub cx: f32,
    pub cy: f32,
    pub start_angle_rad: f32,
    pub sweep_angle_rad: f32,
    pub spread: SpreadMode,
    pub interp: ColorInterpolation,
    pub stops: Vec<GradientStop>,
}

impl ConicalGradient {
    /// Evaluates the angular sweep gradient at `(x, y)`.
    #[inline]
    pub fn sample(&self, x: f32, y: f32) -> [u8; 4] {
        let ang = (y - self.cy).atan2(x - self.cx) - self.start_angle_rad;
        let norm_ang = ang.rem_euclid(TAU);
        let sweep = self.sweep_angle_rad.abs().max(1e-4);
        let t = norm_ang / sweep;
        sample_gradient_stops(&self.stops, t, self.spread, self.interp)
    }
}

/// Procedural pattern family for vector/chart/DrawingML pattern fills.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatternKind {
    HatchHorizontal,
    HatchVertical,
    HatchDiag45,
    HatchDiag135,
    CrossHatch,
    DiagCrossHatch,
    Checkerboard,
    PolkaDots,
}

/// Anti-aliased procedural pattern shader.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProceduralPattern {
    pub kind: PatternKind,
    pub fg_rgba: [u8; 4],
    pub bg_rgba: [u8; 4],
    pub spacing_px: f32,
    pub stroke_px: f32,
}

impl ProceduralPattern {
    /// Evaluates the procedural pattern color at pixel center `(x, y)` with smooth edge AA.
    pub fn sample(&self, x: f32, y: f32) -> [u8; 4] {
        let sp = self.spacing_px.max(2.0);
        let half_s = (self.stroke_px.max(0.5)) * 0.5;
        let cov = match self.kind {
            PatternKind::HatchHorizontal => stripe_cov(y, sp, half_s),
            PatternKind::HatchVertical => stripe_cov(x, sp, half_s),
            PatternKind::HatchDiag45 => stripe_cov((x - y) * 0.707_106_77, sp, half_s),
            PatternKind::HatchDiag135 => stripe_cov((x + y) * 0.707_106_77, sp, half_s),
            PatternKind::CrossHatch => stripe_cov(x, sp, half_s).max(stripe_cov(y, sp, half_s)),
            PatternKind::DiagCrossHatch => {
                let c1 = stripe_cov((x - y) * 0.707_106_77, sp, half_s);
                let c2 = stripe_cov((x + y) * 0.707_106_77, sp, half_s);
                c1.max(c2)
            }
            PatternKind::Checkerboard => {
                let cx = (x / sp).floor() as i32;
                let cy = (y / sp).floor() as i32;
                if ((cx + cy) & 1) == 0 {
                    1.0
                } else {
                    0.0
                }
            }
            PatternKind::PolkaDots => {
                let lx = x.rem_euclid(sp) - sp * 0.5;
                let ly = y.rem_euclid(sp) - sp * 0.5;
                let dist = (lx * lx + ly * ly).sqrt();
                (half_s + 0.5 - dist).clamp(0.0, 1.0)
            }
        };
        lerp_rgba(self.bg_rgba, self.fg_rgba, cov, ColorInterpolation::Srgb)
    }
}

#[inline]
fn stripe_cov(coord: f32, spacing: f32, half_stroke: f32) -> f32 {
    let m = coord.rem_euclid(spacing);
    let dist = m.min(spacing - m);
    (half_stroke + 0.5 - dist).clamp(0.0, 1.0)
}

/// Unified paint shader covering solid color, linear/radial/conical gradients, and patterns.
#[derive(Debug, Clone, PartialEq)]
pub enum PaintShader {
    Solid([u8; 4]),
    Linear(LinearGradient),
    Radial(RadialGradient),
    Conical(ConicalGradient),
    Pattern(ProceduralPattern),
}

impl PaintShader {
    /// Evaluates the shader color at pixel coordinate `(x, y)`.
    #[inline]
    pub fn sample(&self, x: f32, y: f32) -> [u8; 4] {
        match self {
            Self::Solid(rgba) => *rgba,
            Self::Linear(g) => g.sample(x, y),
            Self::Radial(g) => g.sample(x, y),
            Self::Conical(g) => g.sample(x, y),
            Self::Pattern(p) => p.sample(x, y),
        }
    }
}

/// Fills an axis-aligned rectangle `(x0, y0, w, h)` on `pixmap` using `shader` and SWAR blending.
pub fn fill_rect_with_shader(
    pixmap: &mut RgbaPixmap,
    x0: i32,
    y0: i32,
    w: i32,
    h: i32,
    shader: &PaintShader,
) {
    if w <= 0 || h <= 0 {
        return;
    }
    let sx = x0.max(0) as u32;
    let sy = y0.max(0) as u32;
    let ex = (x0 + w).max(0).min(pixmap.width as i32) as u32;
    let ey = (y0 + h).max(0).min(pixmap.height as i32) as u32;
    if sx >= ex || sy >= ey {
        return;
    }

    for py in sy..ey {
        let fy = (py as f32) + 0.5;
        let row_off = (py as usize) * (pixmap.width as usize);
        for px in sx..ex {
            let rgba = shader.sample((px as f32) + 0.5, fy);
            if rgba[3] == 0 {
                continue;
            }
            let off = (row_off + (px as usize)) * 4;
            let dst_px = u32::from_le_bytes([
                pixmap.pixels[off],
                pixmap.pixels[off + 1],
                pixmap.pixels[off + 2],
                pixmap.pixels[off + 3],
            ]);
            let out = blend_over_packed_u32(dst_px, pack_rgba_u32(rgba)).to_le_bytes();
            pixmap.pixels[off..off + 4].copy_from_slice(&out);
        }
    }
}

/// Fills a `VectorPath` on `pixmap` using analytical 4x coverage multiplied by `shader`.
pub fn fill_path_with_shader(
    pixmap: &mut RgbaPixmap,
    path: &VectorPath,
    fill_rule: FillRule,
    shader: &PaintShader,
) {
    let subpaths = path.flatten(0.25);
    let w = pixmap.width;
    let h = pixmap.height;
    let pixels = &mut pixmap.pixels;

    rasterize_subpaths_coverage(&subpaths, fill_rule, w, h, |px, py, cov| {
        let mut rgba = shader.sample((px as f32) + 0.5, (py as f32) + 0.5);
        rgba[3] = (((rgba[3] as u32) * (cov as u32) + 127) / 255) as u8;
        if rgba[3] == 0 {
            return;
        }
        let off = (((py as usize) * (w as usize)) + (px as usize)) * 4;
        let dst_px = u32::from_le_bytes([
            pixels[off],
            pixels[off + 1],
            pixels[off + 2],
            pixels[off + 3],
        ]);
        let out = blend_over_packed_u32(dst_px, pack_rgba_u32(rgba)).to_le_bytes();
        pixels[off..off + 4].copy_from_slice(&out);
    });
}
