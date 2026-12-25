// SPDX-License-Identifier: MIT OR Apache-2.0
//! High-quality 2-pass separable image resampling pipeline supporting Nearest, Bilinear,
//! Bicubic (Catmull-Rom & Mitchell-Netravali), Lanczos-3, premultiplied alpha, and linear-light mode.

use crate::budget::PixelBudget;
use crate::color_mgmt::{linear_to_srgb_f32, srgb_u8_to_linear_f32};
use crate::{DecodedImage, ImageDecodeError};

/// Resampling kernel selection for 2-pass separable image scaling.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResampleFilter {
    Nearest,
    Bilinear,
    BicubicCatmullRom,
    BicubicMitchellNetravali,
    Lanczos3,
}

impl ResampleFilter {
    /// Returns the base support radius of the kernel in sample units.
    pub fn radius(self) -> f32 {
        match self {
            Self::Nearest => 0.5,
            Self::Bilinear => 1.0,
            Self::BicubicCatmullRom | Self::BicubicMitchellNetravali => 2.0,
            Self::Lanczos3 => 3.0,
        }
    }

    /// Evaluates the unnormalized filter impulse response at distance `x`.
    pub fn evaluate(self, x: f32) -> f32 {
        let ax = x.abs();
        match self {
            Self::Nearest => {
                if ax < 0.5 {
                    1.0
                } else {
                    0.0
                }
            }
            Self::Bilinear => (1.0 - ax).max(0.0),
            Self::BicubicCatmullRom => eval_cubic_bc(ax, 0.0, 0.5),
            Self::BicubicMitchellNetravali => eval_cubic_bc(ax, 1.0 / 3.0, 1.0 / 3.0),
            Self::Lanczos3 => eval_lanczos(ax, 3.0),
        }
    }
}

/// Configuration options for the separable resampling pipeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResampleOptions {
    pub filter: ResampleFilter,
    pub premultiply_alpha: bool,
    pub linear_light: bool,
}

impl Default for ResampleOptions {
    fn default() -> Self {
        Self {
            filter: ResampleFilter::Lanczos3,
            premultiply_alpha: true,
            linear_light: false,
        }
    }
}

/// Resamples `src` to `(dst_w, dst_h)` using a separable horizontal + vertical pass,
/// enforcing `PixelBudget` prior to any intermediate or output allocation.
pub fn resample_image_with_options(
    src: &DecodedImage,
    dst_w: u32,
    dst_h: u32,
    opts: ResampleOptions,
    budget: &PixelBudget,
) -> Result<DecodedImage, ImageDecodeError> {
    if src.width == 0 || src.height == 0 {
        return Err(ImageDecodeError::InvalidHeader(
            "cannot resample zero-sized image",
        ));
    }
    budget.check_dimensions(dst_w, dst_h)?;
    if src.width == dst_w && src.height == dst_h {
        return Ok(src.clone());
    }
    if opts.filter == ResampleFilter::Nearest {
        return resample_nearest_with_budget(src, dst_w, dst_h, budget);
    }
    budget.check_dimensions(dst_w, src.height)?;
    let src_f32 = unpack_to_working_space(src, opts);
    let horiz_taps = build_tap_table(src.width, dst_w, opts.filter);
    let vert_taps = build_tap_table(src.height, dst_h, opts.filter);
    let mid = convolve_horizontal(
        &src_f32,
        src.width as usize,
        src.height as usize,
        &horiz_taps,
    );
    let dst_f32 = convolve_vertical(&mid, dst_w as usize, src.height as usize, &vert_taps);
    let rgba = pack_from_working_space(&dst_f32, dst_w, dst_h, opts, budget)?;
    Ok(DecodedImage {
        width: dst_w,
        height: dst_h,
        rgba,
    })
}

/// Convenience wrapper for nearest-neighbor scaling respecting `PixelBudget`.
pub fn resample_nearest_with_budget(
    src: &DecodedImage,
    dst_w: u32,
    dst_h: u32,
    budget: &PixelBudget,
) -> Result<DecodedImage, ImageDecodeError> {
    let mut rgba = budget.alloc_rgba8(dst_w, dst_h)?;
    let sw = src.width as usize;
    let dw = dst_w as usize;
    let x_scale = (src.width as f64) / (dst_w as f64);
    let y_scale = (src.height as f64) / (dst_h as f64);
    for dy in 0..(dst_h as usize) {
        let sy = ((((dy as f64) + 0.5) * y_scale).floor() as usize).min((src.height as usize) - 1);
        for dx in 0..dw {
            let sx = ((((dx as f64) + 0.5) * x_scale).floor() as usize).min(sw - 1);
            let s = (sy * sw + sx) * 4;
            let d = (dy * dw + dx) * 4;
            rgba[d..d + 4].copy_from_slice(&src.rgba[s..s + 4]);
        }
    }
    Ok(DecodedImage {
        width: dst_w,
        height: dst_h,
        rgba,
    })
}

/// Upsamples 4:2:0 or 4:2:2 chrominance planes using triangle (bilinear) 3:1 / 9:3:3:1 filtering.
pub fn upsample_chroma_triangle(
    plane: &[u8],
    chroma_w: usize,
    chroma_h: usize,
    dst_w: usize,
    dst_h: usize,
) -> Vec<u8> {
    if chroma_w == 0 || chroma_h == 0 || dst_w == 0 || dst_h == 0 {
        return Vec::new();
    }
    let mut out = vec![0u8; dst_w * dst_h];
    let sx_ratio = (chroma_w as f32) / (dst_w as f32);
    let sy_ratio = (chroma_h as f32) / (dst_h as f32);
    for dy in 0..dst_h {
        let fy = ((dy as f32) + 0.5) * sy_ratio - 0.5;
        let y0 = fy.floor().max(0.0) as usize;
        let y1 = (y0 + 1).min(chroma_h - 1);
        let wy = (fy - (y0 as f32)).clamp(0.0, 1.0);
        for dx in 0..dst_w {
            let fx = ((dx as f32) + 0.5) * sx_ratio - 0.5;
            let x0 = fx.floor().max(0.0) as usize;
            let x1 = (x0 + 1).min(chroma_w - 1);
            let wx = (fx - (x0 as f32)).clamp(0.0, 1.0);
            let p00 = plane[y0 * chroma_w + x0] as f32;
            let p10 = plane[y0 * chroma_w + x1] as f32;
            let p01 = plane[y1 * chroma_w + x0] as f32;
            let p11 = plane[y1 * chroma_w + x1] as f32;
            let top = p00 * (1.0 - wx) + p10 * wx;
            let bot = p01 * (1.0 - wx) + p11 * wx;
            out[dy * dst_w + dx] = (top * (1.0 - wy) + bot * wy).round().clamp(0.0, 255.0) as u8;
        }
    }
    out
}

struct TapRow {
    start: usize,
    weights: Vec<f32>,
}

fn build_tap_table(src_len: u32, dst_len: u32, filter: ResampleFilter) -> Vec<TapRow> {
    let ratio = (src_len as f32) / (dst_len as f32);
    let scale = ratio.max(1.0);
    let support = filter.radius() * scale;
    let mut rows = Vec::with_capacity(dst_len as usize);
    for dst_i in 0..(dst_len as usize) {
        let center = ((dst_i as f32) + 0.5) * ratio - 0.5;
        let left = (center - support).floor().max(0.0) as usize;
        let right = (center + support)
            .ceil()
            .min((src_len - 1) as f32)
            .max(left as f32) as usize;
        let mut weights = Vec::with_capacity(right - left + 1);
        let mut sum = 0.0f32;
        for src_i in left..=right {
            let w = filter.evaluate(((src_i as f32) - center) / scale);
            weights.push(w);
            sum += w;
        }
        if sum.abs() > 1e-8 {
            let inv = 1.0 / sum;
            for w in &mut weights {
                *w *= inv;
            }
        } else if let Some(first) = weights.first_mut() {
            *first = 1.0;
        }
        rows.push(TapRow {
            start: left,
            weights,
        });
    }
    rows
}

fn convolve_horizontal(
    src: &[[f32; 4]],
    src_w: usize,
    src_h: usize,
    taps: &[TapRow],
) -> Vec<[f32; 4]> {
    let dst_w = taps.len();
    let mut out = vec![[0.0f32; 4]; dst_w * src_h];
    for y in 0..src_h {
        let s_row = &src[y * src_w..(y + 1) * src_w];
        let d_row = &mut out[y * dst_w..(y + 1) * dst_w];
        for (dx, tap) in taps.iter().enumerate() {
            let mut acc = [0.0f32; 4];
            for (k, &w) in tap.weights.iter().enumerate() {
                let p = s_row[tap.start + k];
                acc[0] += p[0] * w;
                acc[1] += p[1] * w;
                acc[2] += p[2] * w;
                acc[3] += p[3] * w;
            }
            d_row[dx] = acc;
        }
    }
    out
}

fn convolve_vertical(
    mid: &[[f32; 4]],
    dst_w: usize,
    _src_h: usize,
    taps: &[TapRow],
) -> Vec<[f32; 4]> {
    let dst_h = taps.len();
    let mut out = vec![[0.0f32; 4]; dst_w * dst_h];
    for (dy, tap) in taps.iter().enumerate() {
        let d_row = &mut out[dy * dst_w..(dy + 1) * dst_w];
        for (k, &w) in tap.weights.iter().enumerate() {
            let s_row = &mid[(tap.start + k) * dst_w..(tap.start + k + 1) * dst_w];
            for dx in 0..dst_w {
                d_row[dx][0] += s_row[dx][0] * w;
                d_row[dx][1] += s_row[dx][1] * w;
                d_row[dx][2] += s_row[dx][2] * w;
                d_row[dx][3] += s_row[dx][3] * w;
            }
        }
    }
    out
}

fn unpack_to_working_space(src: &DecodedImage, opts: ResampleOptions) -> Vec<[f32; 4]> {
    let n = (src.width as usize) * (src.height as usize);
    let mut out = Vec::with_capacity(n);
    for px in src.rgba.as_chunks::<4>().0 {
        let mut r = if opts.linear_light {
            srgb_u8_to_linear_f32(px[0])
        } else {
            (px[0] as f32) / 255.0
        };
        let mut g = if opts.linear_light {
            srgb_u8_to_linear_f32(px[1])
        } else {
            (px[1] as f32) / 255.0
        };
        let mut b = if opts.linear_light {
            srgb_u8_to_linear_f32(px[2])
        } else {
            (px[2] as f32) / 255.0
        };
        let a = (px[3] as f32) / 255.0;
        if opts.premultiply_alpha {
            r *= a;
            g *= a;
            b *= a;
        }
        out.push([r, g, b, a]);
    }
    out
}

fn pack_from_working_space(
    buf: &[[f32; 4]],
    width: u32,
    height: u32,
    opts: ResampleOptions,
    budget: &PixelBudget,
) -> Result<Vec<u8>, ImageDecodeError> {
    let mut rgba = budget.alloc_rgba8(width, height)?;
    for (i, &p) in buf.iter().enumerate() {
        let a = p[3].clamp(0.0, 1.0);
        let (mut r, mut g, mut b) = if opts.premultiply_alpha {
            if a > 1e-6 {
                (p[0] / a, p[1] / a, p[2] / a)
            } else {
                (0.0, 0.0, 0.0)
            }
        } else {
            (p[0], p[1], p[2])
        };
        r = r.clamp(0.0, 1.0);
        g = g.clamp(0.0, 1.0);
        b = b.clamp(0.0, 1.0);
        if opts.linear_light {
            r = linear_to_srgb_f32(r);
            g = linear_to_srgb_f32(g);
            b = linear_to_srgb_f32(b);
        }
        let o = i * 4;
        rgba[o] = (r * 255.0).round().clamp(0.0, 255.0) as u8;
        rgba[o + 1] = (g * 255.0).round().clamp(0.0, 255.0) as u8;
        rgba[o + 2] = (b * 255.0).round().clamp(0.0, 255.0) as u8;
        rgba[o + 3] = (a * 255.0).round().clamp(0.0, 255.0) as u8;
    }
    Ok(rgba)
}

fn eval_cubic_bc(ax: f32, b: f32, c: f32) -> f32 {
    if ax < 1.0 {
        let x2 = ax * ax;
        let x3 = x2 * ax;
        ((12.0 - 9.0 * b - 6.0 * c) * x3 + (-18.0 + 12.0 * b + 6.0 * c) * x2 + (6.0 - 2.0 * b))
            / 6.0
    } else if ax < 2.0 {
        let x2 = ax * ax;
        let x3 = x2 * ax;
        ((-b - 6.0 * c) * x3
            + (6.0 * b + 30.0 * c) * x2
            + (-12.0 * b - 48.0 * c) * ax
            + (8.0 * b + 24.0 * c))
            / 6.0
    } else {
        0.0
    }
}

fn eval_lanczos(ax: f32, lobes: f32) -> f32 {
    if ax < 1e-6 {
        return 1.0;
    }
    if ax >= lobes {
        return 0.0;
    }
    let pi_x = std::f32::consts::PI * ax;
    let pi_x_a = pi_x / lobes;
    (pi_x.sin() / pi_x) * (pi_x_a.sin() / pi_x_a)
}

/// Computes the peak signal-to-noise ratio (PSNR in dB) between two equal-sized images.
pub fn compute_psnr_db(a: &DecodedImage, b: &DecodedImage) -> Option<f64> {
    if a.width != b.width
        || a.height != b.height
        || a.rgba.len() != b.rgba.len()
        || a.rgba.is_empty()
    {
        return None;
    }
    let mut mse = 0.0f64;
    for (&x, &y) in a.rgba.iter().zip(b.rgba.iter()) {
        let d = (x as f64) - (y as f64);
        mse += d * d;
    }
    mse /= a.rgba.len() as f64;
    if mse <= 1e-12 {
        return Some(f64::INFINITY);
    }
    Some(10.0 * (255.0f64 * 255.0f64 / mse).log10())
}

/// Crops a rectangular sub-region from an image while enforcing `PixelBudget`.
pub fn crop_image_with_budget(
    src: &DecodedImage,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    budget: &PixelBudget,
) -> Result<DecodedImage, ImageDecodeError> {
    if w == 0 || h == 0 || x.saturating_add(w) > src.width || y.saturating_add(h) > src.height {
        return Err(ImageDecodeError::InvalidHeader(
            "crop rectangle out of image bounds",
        ));
    }
    let mut out = budget.alloc_rgba8(w, h)?;
    let sw = src.width as usize;
    let dw = w as usize;
    for row in 0..(h as usize) {
        let s_off = (((y as usize) + row) * sw + (x as usize)) * 4;
        let d_off = row * dw * 4;
        out[d_off..d_off + dw * 4].copy_from_slice(&src.rgba[s_off..s_off + dw * 4]);
    }
    Ok(DecodedImage {
        width: w,
        height: h,
        rgba: out,
    })
}
