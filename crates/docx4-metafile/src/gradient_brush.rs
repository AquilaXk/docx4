// SPDX-License-Identifier: MIT OR Apache-2.0
//! Multi-stop linear/radial/path/conic gradient evaluators, GDI hatch brush compositor,
//! complete 256-entry ROP3 / 16-entry ROP2 raster-op engine, and Porter-Duff blending.

use crate::hatch_rop::{eval_rop2_channel, eval_rop3_rgba, sample_gdiplus_hatch};
use crate::{ColorRgba, HatchKind, PointF};
use docx4_image::color_mgmt::{linear_f32_to_srgb_u8, srgb_u8_to_linear_f32};

/// Out-of-range gradient parameter behavior (`[0.0, 1.0]` clamping, reflection, or tiling).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GradientSpread {
    Pad,
    Reflect,
    Repeat,
}

/// Interpolation color space for multi-stop gradients.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GradientColorSpace {
    Srgb,
    LinearLight,
}

/// Single color stop along a normalized `[0.0, 1.0]` gradient ramp.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GradientStop {
    pub offset: f32,
    pub color: ColorRgba,
}

/// Evaluates a sorted stop list at parameter `raw_t` with spread mode and color space.
pub fn sample_gradient_stops(
    stops: &[GradientStop],
    raw_t: f32,
    spread: GradientSpread,
    space: GradientColorSpace,
) -> ColorRgba {
    if stops.is_empty() {
        return ColorRgba::TRANSPARENT;
    }
    if stops.len() == 1 {
        return stops[0].color;
    }
    let t = apply_spread(raw_t, spread);
    if t <= stops[0].offset {
        return stops[0].color;
    }
    let last = stops[stops.len() - 1];
    if t >= last.offset {
        return last.color;
    }
    for pair in stops.windows(2) {
        let a = pair[0];
        let b = pair[1];
        if t >= a.offset && t <= b.offset {
            let span = (b.offset - a.offset).max(1e-6);
            let frac = ((t - a.offset) / span).clamp(0.0, 1.0);
            return interpolate_color(a.color, b.color, frac, space);
        }
    }
    last.color
}

/// Applies `Pad`, `Reflect`, or `Repeat` wrapping to an unbounded gradient parameter.
#[inline]
pub fn apply_spread(t: f32, spread: GradientSpread) -> f32 {
    match spread {
        GradientSpread::Pad => t.clamp(0.0, 1.0),
        GradientSpread::Repeat => t.rem_euclid(1.0),
        GradientSpread::Reflect => {
            let m = t.rem_euclid(2.0);
            if m <= 1.0 {
                m
            } else {
                2.0 - m
            }
        }
    }
}

fn interpolate_color(a: ColorRgba, b: ColorRgba, t: f32, space: GradientColorSpace) -> ColorRgba {
    let alpha = ((a.a as f32) * (1.0 - t) + (b.a as f32) * t)
        .round()
        .clamp(0.0, 255.0) as u8;
    match space {
        GradientColorSpace::Srgb => ColorRgba {
            r: ((a.r as f32) * (1.0 - t) + (b.r as f32) * t)
                .round()
                .clamp(0.0, 255.0) as u8,
            g: ((a.g as f32) * (1.0 - t) + (b.g as f32) * t)
                .round()
                .clamp(0.0, 255.0) as u8,
            b: ((a.b as f32) * (1.0 - t) + (b.b as f32) * t)
                .round()
                .clamp(0.0, 255.0) as u8,
            a: alpha,
        },
        GradientColorSpace::LinearLight => {
            let lr = srgb_u8_to_linear_f32(a.r) * (1.0 - t) + srgb_u8_to_linear_f32(b.r) * t;
            let lg = srgb_u8_to_linear_f32(a.g) * (1.0 - t) + srgb_u8_to_linear_f32(b.g) * t;
            let lb = srgb_u8_to_linear_f32(a.b) * (1.0 - t) + srgb_u8_to_linear_f32(b.b) * t;
            ColorRgba {
                r: linear_f32_to_srgb_u8(lr),
                g: linear_f32_to_srgb_u8(lg),
                b: linear_f32_to_srgb_u8(lb),
                a: alpha,
            }
        }
    }
}

/// Multi-stop linear gradient brush evaluator.
#[derive(Debug, Clone, PartialEq)]
pub struct LinearGradientEval {
    pub start: PointF,
    pub end: PointF,
    pub stops: Vec<GradientStop>,
    pub spread: GradientSpread,
    pub space: GradientColorSpace,
}

impl LinearGradientEval {
    /// Evaluates the gradient color at world coordinate `pt`.
    pub fn sample(&self, pt: PointF) -> ColorRgba {
        let dx = self.end.x - self.start.x;
        let dy = self.end.y - self.start.y;
        let len_sq = dx * dx + dy * dy;
        let t = if len_sq <= 1e-6 {
            0.0
        } else {
            ((pt.x - self.start.x) * dx + (pt.y - self.start.y) * dy) / len_sq
        };
        sample_gradient_stops(&self.stops, t, self.spread, self.space)
    }
}

/// Two-circle radial gradient evaluator (supports SVG/Canvas2D focal point + outer circle).
#[derive(Debug, Clone, PartialEq)]
pub struct RadialGradientEval {
    pub focal: PointF,
    pub focal_radius: f32,
    pub center: PointF,
    pub outer_radius: f32,
    pub stops: Vec<GradientStop>,
    pub spread: GradientSpread,
    pub space: GradientColorSpace,
}

impl RadialGradientEval {
    /// Solves the two-circle radial parameter `t` at `pt` and returns the interpolated color.
    pub fn sample(&self, pt: PointF) -> ColorRgba {
        let t = match self.solve_parameter(pt) {
            Some(v) => v,
            None => return ColorRgba::TRANSPARENT,
        };
        sample_gradient_stops(&self.stops, t, self.spread, self.space)
    }

    fn solve_parameter(&self, pt: PointF) -> Option<f32> {
        let r0 = self.focal_radius.max(0.0);
        let r1 = self.outer_radius.max(1e-5);
        let cdx = self.center.x - self.focal.x;
        let cdy = self.center.y - self.focal.y;
        let dr = r1 - r0;
        let px = pt.x - self.focal.x;
        let py = pt.y - self.focal.y;
        let a = cdx * cdx + cdy * cdy - dr * dr;
        let b = -2.0 * (px * cdx + py * cdy + r0 * dr);
        let c = px * px + py * py - r0 * r0;
        if a.abs() < 1e-6 {
            if b.abs() < 1e-6 {
                return Some(0.0);
            }
            let t = -c / b;
            return if r0 + t * dr >= 0.0 { Some(t) } else { None };
        }
        let disc = b * b - 4.0 * a * c;
        if disc < 0.0 {
            return None;
        }
        let sqrt_d = disc.sqrt();
        let t1 = (-b + sqrt_d) / (2.0 * a);
        let t2 = (-b - sqrt_d) / (2.0 * a);
        let hi = t1.max(t2);
        let lo = t1.min(t2);
        if r0 + hi * dr >= 0.0 {
            Some(hi)
        } else if r0 + lo * dr >= 0.0 {
            Some(lo)
        } else {
            None
        }
    }
}

/// GDI+ `PathGradientBrush` evaluator: blends from a center color radially toward surround vertices.
#[derive(Debug, Clone, PartialEq)]
pub struct PathGradientEval {
    pub center: PointF,
    pub center_color: ColorRgba,
    pub boundary: Vec<(PointF, ColorRgba)>,
    pub focus_scale_x: f32,
    pub focus_scale_y: f32,
    pub space: GradientColorSpace,
}

impl PathGradientEval {
    /// Samples the path gradient at `pt` by intersecting the ray from `center` through `pt`
    /// with the surround polygon edges and interpolating edge vertex colors.
    pub fn sample(&self, pt: PointF) -> ColorRgba {
        if self.boundary.len() < 3 {
            return self.center_color;
        }
        let dx = pt.x - self.center.x;
        let dy = pt.y - self.center.y;
        let dist_pt = (dx * dx + dy * dy).sqrt();
        if dist_pt <= 1e-5 {
            return self.center_color;
        }
        let Some((edge_dist, edge_color)) = self.intersect_ray_with_boundary(dx, dy) else {
            return self.center_color;
        };
        let scale = (self.focus_scale_x.abs().max(self.focus_scale_y.abs())).clamp(0.0, 0.99);
        let raw_t = (dist_pt / edge_dist.max(1e-5)).clamp(0.0, 1.0);
        let t = if raw_t <= scale {
            0.0
        } else {
            ((raw_t - scale) / (1.0 - scale)).clamp(0.0, 1.0)
        };
        interpolate_color(self.center_color, edge_color, t, self.space)
    }

    fn intersect_ray_with_boundary(&self, dx: f32, dy: f32) -> Option<(f32, ColorRgba)> {
        let n = self.boundary.len();
        let mut best: Option<(f32, ColorRgba)> = None;
        for i in 0..n {
            let (a, ca) = self.boundary[i];
            let (b, cb) = self.boundary[(i + 1) % n];
            let ex = b.x - a.x;
            let ey = b.y - a.y;
            let denom = dx * ey - dy * ex;
            if denom.abs() < 1e-6 {
                continue;
            }
            let rx = a.x - self.center.x;
            let ry = a.y - self.center.y;
            let ray_t = (rx * ey - ry * ex) / denom;
            let edge_u = (rx * dy - ry * dx) / denom;
            if ray_t > 0.0 && (-1e-4..=1.0001).contains(&edge_u) {
                let hit_dist = ray_t * (dx * dx + dy * dy).sqrt();
                let u = edge_u.clamp(0.0, 1.0);
                let col = interpolate_color(ca, cb, u, self.space);
                if best.is_none_or(|(d, _)| hit_dist < d) {
                    best = Some((hit_dist, col));
                }
            }
        }
        best
    }
}

/// Angular sweep (conic) gradient evaluator centered at `center` starting at `start_angle_rad`.
#[derive(Debug, Clone, PartialEq)]
pub struct ConicGradientEval {
    pub center: PointF,
    pub start_angle_rad: f32,
    pub stops: Vec<GradientStop>,
    pub spread: GradientSpread,
    pub space: GradientColorSpace,
}

impl ConicGradientEval {
    /// Evaluates the angular sweep gradient color at `pt`.
    pub fn sample(&self, pt: PointF) -> ColorRgba {
        let ang = (pt.y - self.center.y).atan2(pt.x - self.center.x) - self.start_angle_rad;
        let t = ang.rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU;
        sample_gradient_stops(&self.stops, t, self.spread, self.space)
    }
}

/// GDI / GDI+ 8x8 stipple hatch pattern compositor with brush origin offset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HatchCompositor {
    pub style_id: u8,
    pub fg: ColorRgba,
    pub bg: Option<ColorRgba>,
    pub origin_x: i32,
    pub origin_y: i32,
}

impl HatchCompositor {
    /// Creates a hatch compositor from a standard GDI `HatchKind`.
    pub fn from_gdi_kind(kind: HatchKind, fg: ColorRgba, bg: Option<ColorRgba>) -> Self {
        let style_id = match kind {
            HatchKind::Horizontal => 0,
            HatchKind::Vertical => 1,
            HatchKind::FDiagonal => 2,
            HatchKind::BDiagonal => 3,
            HatchKind::Cross => 4,
            HatchKind::DiagCross => 5,
        };
        Self {
            style_id,
            fg,
            bg,
            origin_x: 0,
            origin_y: 0,
        }
    }

    /// Evaluates the hatch brush pixel at `(x, y)` returning `None` for transparent background.
    pub fn sample(&self, x: i32, y: i32) -> Option<ColorRgba> {
        let tx = x.wrapping_sub(self.origin_x).rem_euclid(8) as u32;
        let ty = y.wrapping_sub(self.origin_y).rem_euclid(8) as u32;
        if sample_gdiplus_hatch(self.style_id, tx, ty) {
            Some(self.fg)
        } else {
            self.bg
        }
    }
}

/// Porter-Duff alpha compositing modes for GDI+ / SVG / EMF+ blending.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlendMode {
    SrcOver,
    SrcIn,
    DstOver,
    SrcAtop,
    Xor,
    Clear,
    Copy,
}

/// Composites `src` over `dst` using the selected Porter-Duff `BlendMode`.
pub fn blend_porter_duff(src: ColorRgba, dst: ColorRgba, mode: BlendMode) -> ColorRgba {
    match mode {
        BlendMode::Clear => ColorRgba::TRANSPARENT,
        BlendMode::Copy => src,
        _ => {
            let sa = (src.a as f32) / 255.0;
            let da = (dst.a as f32) / 255.0;
            let (fs, fd) = match mode {
                BlendMode::SrcOver => (1.0, 1.0 - sa),
                BlendMode::SrcIn => (da, 0.0),
                BlendMode::DstOver => (1.0 - da, 1.0),
                BlendMode::SrcAtop => (da, 1.0 - sa),
                BlendMode::Xor => (1.0 - da, 1.0 - sa),
                BlendMode::Clear | BlendMode::Copy => (0.0, 0.0),
            };
            let out_a = sa * fs + da * fd;
            if out_a <= 1e-6 {
                return ColorRgba::TRANSPARENT;
            }
            let ch = |sc: u8, dc: u8| -> u8 {
                let num = (sc as f32) * sa * fs + (dc as f32) * da * fd;
                (num / out_a).round().clamp(0.0, 255.0) as u8
            };
            ColorRgba {
                r: ch(src.r, dst.r),
                g: ch(src.g, dst.g),
                b: ch(src.b, dst.b),
                a: (out_a * 255.0).round().clamp(0.0, 255.0) as u8,
            }
        }
    }
}

/// Evaluates GDI binary ROP2 (`1..=16`) across RGB channels of `dst` and `pen`.
pub fn eval_rop2_rgba(rop2: u16, dst: ColorRgba, pen: ColorRgba) -> ColorRgba {
    ColorRgba {
        r: eval_rop2_channel(rop2, dst.r, pen.r),
        g: eval_rop2_channel(rop2, dst.g, pen.g),
        b: eval_rop2_channel(rop2, dst.b, pen.b),
        a: dst.a.max(pen.a),
    }
}

/// Applies a GDI ternary ROP3 code (`0x00..=0xFF` in bits 16..24) across equal-length RGBA buffers.
pub fn composite_rop3_buffer(
    rop3: u32,
    dst: &mut [u8],
    src: &[u8],
    pat: &[u8],
) -> Result<(), crate::MetafileError> {
    if dst.len() != src.len() || dst.len() != pat.len() || !dst.len().is_multiple_of(4) {
        return Err(crate::MetafileError::MalformedHeader(
            "ROP3 buffer length mismatch or not RGBA-aligned",
        ));
    }
    for i in (0..dst.len()).step_by(4) {
        let d = ColorRgba {
            r: dst[i],
            g: dst[i + 1],
            b: dst[i + 2],
            a: dst[i + 3],
        };
        let s = ColorRgba {
            r: src[i],
            g: src[i + 1],
            b: src[i + 2],
            a: src[i + 3],
        };
        let p = ColorRgba {
            r: pat[i],
            g: pat[i + 1],
            b: pat[i + 2],
            a: pat[i + 3],
        };
        let res = eval_rop3_rgba(rop3, d, s, p);
        dst[i] = res.r;
        dst[i + 1] = res.g;
        dst[i + 2] = res.b;
        dst[i + 3] = res.a;
    }
    Ok(())
}
