// SPDX-License-Identifier: MIT OR Apache-2.0
//! Separable exact Gaussian blur, O(1)-per-pixel 3-pass sliding-window box blur approximation,
//! and DrawingML / OOXML visual effects (drop shadow, inner shadow, outer glow, soft edges,
//! and vertical reflection).

use crate::effects_compositor::{
    composite_pixmap, premultiply_rgba, unpremultiply_rgba, BlendMode, PorterDuffOp,
};
use crate::RgbaPixmap;

const MAX_BLUR_SIGMA: f32 = 64.0;

/// Builds a normalized symmetric 1D Gaussian kernel of length `2 * radius + 1`.
pub(crate) fn build_gaussian_kernel(sigma: f32) -> Vec<f32> {
    let s = sigma.clamp(0.1, MAX_BLUR_SIGMA);
    let radius = (s * 3.0).ceil() as usize;
    let len = radius * 2 + 1;
    let mut kernel = vec![0.0f32; len];
    let inv_2s2 = 1.0 / (2.0 * s * s);
    let mut sum = 0.0f32;

    for (i, slot) in kernel.iter_mut().enumerate() {
        let d = (i as isize - radius as isize) as f32;
        let w = (-d * d * inv_2s2).exp();
        *slot = w;
        sum += w;
    }
    if sum > 0.0 {
        for slot in &mut kernel {
            *slot /= sum;
        }
    }
    kernel
}

/// Computes optimal 3-pass integer box-blur widths approximating a Gaussian of std-dev `sigma`.
pub(crate) fn compute_box_blur_widths(sigma: f32) -> [u32; 3] {
    let s = sigma.clamp(0.1, MAX_BLUR_SIGMA);
    let w_ideal = ((12.0 * s * s / 3.0) + 1.0).sqrt();
    let mut wl = w_ideal.floor() as u32;
    if wl.is_multiple_of(2) {
        wl = wl.saturating_sub(1);
    }
    wl = wl.max(1);
    let wu = wl + 2;
    let m_ideal = (12.0 * s * s - 3.0 * (wl * wl) as f32 - 12.0 * (wl as f32) - 9.0)
        / (-4.0 * (wl as f32) - 4.0);
    let m = m_ideal.round().clamp(0.0, 3.0) as usize;
    [
        if 0 < m { wl } else { wu },
        if 1 < m { wl } else { wu },
        if 2 < m { wl } else { wu },
    ]
}

/// Applies an exact separable 2D Gaussian blur to a single-channel alpha buffer (`width x height`).
pub fn gaussian_blur_alpha(alpha: &[u8], width: u32, height: u32, sigma: f32) -> Vec<u8> {
    let w = width as usize;
    let h = height as usize;
    if w == 0 || h == 0 || alpha.len() < w * h || sigma <= 0.1 {
        return alpha.to_vec();
    }
    let kernel = build_gaussian_kernel(sigma);
    let rad = (kernel.len() / 2) as isize;
    let mut temp = vec![0.0f32; w * h];
    let mut out = vec![0u8; w * h];

    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            let mut acc = 0.0f32;
            for (ki, &kw) in kernel.iter().enumerate() {
                let sx = (x as isize + ki as isize - rad).clamp(0, (w - 1) as isize) as usize;
                acc += (alpha[row + sx] as f32) * kw;
            }
            temp[row + x] = acc;
        }
    }
    for y in 0..h {
        for x in 0..w {
            let mut acc = 0.0f32;
            for (ki, &kw) in kernel.iter().enumerate() {
                let sy = (y as isize + ki as isize - rad).clamp(0, (h - 1) as isize) as usize;
                acc += temp[sy * w + x] * kw;
            }
            out[y * w + x] = acc.clamp(0.0, 255.0).round() as u8;
        }
    }
    out
}

/// Applies an exact separable 2D Gaussian blur to `src` in premultiplied RGBA space
/// so transparent borders never bleed dark fringes.
pub fn gaussian_blur_rgba(src: &RgbaPixmap, sigma: f32) -> RgbaPixmap {
    let w = src.width as usize;
    let h = src.height as usize;
    if w == 0 || h == 0 || sigma <= 0.1 {
        return src.clone();
    }
    let kernel = build_gaussian_kernel(sigma);
    let rad = (kernel.len() / 2) as isize;
    let mut premul = vec![0.0f32; w * h * 4];
    for i in 0..(w * h) {
        let o = i * 4;
        let pm = premultiply_rgba([
            src.pixels[o],
            src.pixels[o + 1],
            src.pixels[o + 2],
            src.pixels[o + 3],
        ]);
        premul[o] = pm[0] as f32;
        premul[o + 1] = pm[1] as f32;
        premul[o + 2] = pm[2] as f32;
        premul[o + 3] = pm[3] as f32;
    }

    let mut horiz = vec![0.0f32; w * h * 4];
    convolve_rgba_horizontal(&premul, &mut horiz, w, h, &kernel, rad);
    let mut vert = vec![0.0f32; w * h * 4];
    convolve_rgba_vertical(&horiz, &mut vert, w, h, &kernel, rad);

    let mut pixels = vec![0u8; w * h * 4];
    for i in 0..(w * h) {
        let o = i * 4;
        let pm = [
            vert[o].clamp(0.0, 255.0).round() as u8,
            vert[o + 1].clamp(0.0, 255.0).round() as u8,
            vert[o + 2].clamp(0.0, 255.0).round() as u8,
            vert[o + 3].clamp(0.0, 255.0).round() as u8,
        ];
        let straight = unpremultiply_rgba(pm);
        pixels[o..o + 4].copy_from_slice(&straight);
    }
    RgbaPixmap {
        width: src.width,
        height: src.height,
        pixels,
    }
}

fn convolve_rgba_horizontal(
    src: &[f32],
    dst: &mut [f32],
    w: usize,
    h: usize,
    kernel: &[f32],
    rad: isize,
) {
    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            let mut acc = [0.0f32; 4];
            for (ki, &kw) in kernel.iter().enumerate() {
                let sx = (x as isize + ki as isize - rad).clamp(0, (w - 1) as isize) as usize;
                let so = (row + sx) * 4;
                acc[0] += src[so] * kw;
                acc[1] += src[so + 1] * kw;
                acc[2] += src[so + 2] * kw;
                acc[3] += src[so + 3] * kw;
            }
            let doff = (row + x) * 4;
            dst[doff..doff + 4].copy_from_slice(&acc);
        }
    }
}

fn convolve_rgba_vertical(
    src: &[f32],
    dst: &mut [f32],
    w: usize,
    h: usize,
    kernel: &[f32],
    rad: isize,
) {
    for y in 0..h {
        for x in 0..w {
            let mut acc = [0.0f32; 4];
            for (ki, &kw) in kernel.iter().enumerate() {
                let sy = (y as isize + ki as isize - rad).clamp(0, (h - 1) as isize) as usize;
                let so = (sy * w + x) * 4;
                acc[0] += src[so] * kw;
                acc[1] += src[so + 1] * kw;
                acc[2] += src[so + 2] * kw;
                acc[3] += src[so + 3] * kw;
            }
            let doff = (y * w + x) * 4;
            dst[doff..doff + 4].copy_from_slice(&acc);
        }
    }
}

/// Fast O(1)-per-pixel 3-pass sliding-window box blur approximating a Gaussian on an alpha mask.
pub fn box_blur_3pass_alpha(alpha: &[u8], width: u32, height: u32, sigma: f32) -> Vec<u8> {
    let w = width as usize;
    let h = height as usize;
    if w == 0 || h == 0 || alpha.len() < w * h || sigma <= 0.1 {
        return alpha.to_vec();
    }
    let widths = compute_box_blur_widths(sigma);
    let mut cur: Vec<f32> = alpha.iter().map(|&v| v as f32).collect();
    let mut tmp = vec![0.0f32; w * h];

    for &bw in &widths {
        let rad = (bw / 2) as usize;
        if rad == 0 {
            continue;
        }
        box_pass_h_1ch(&cur, &mut tmp, w, h, rad);
        box_pass_v_1ch(&tmp, &mut cur, w, h, rad);
    }
    cur.into_iter()
        .map(|v| v.clamp(0.0, 255.0).round() as u8)
        .collect()
}

/// Fast O(1)-per-pixel 3-pass box blur approximation on premultiplied RGBA pixmaps.
pub fn box_blur_3pass_rgba(src: &RgbaPixmap, sigma: f32) -> RgbaPixmap {
    let w = src.width as usize;
    let h = src.height as usize;
    if w == 0 || h == 0 || sigma <= 0.1 {
        return src.clone();
    }
    let widths = compute_box_blur_widths(sigma);
    let mut ch = [
        vec![0.0f32; w * h],
        vec![0.0f32; w * h],
        vec![0.0f32; w * h],
        vec![0.0f32; w * h],
    ];
    for (i, px) in src.pixels.as_chunks::<4>().0.iter().take(w * h).enumerate() {
        let pm = premultiply_rgba(*px);
        for (plane, &val) in ch.iter_mut().zip(&pm) {
            plane[i] = val as f32;
        }
    }
    let mut tmp = vec![0.0f32; w * h];
    for plane in &mut ch {
        for &bw in &widths {
            let rad = (bw / 2) as usize;
            if rad == 0 {
                continue;
            }
            box_pass_h_1ch(plane, &mut tmp, w, h, rad);
            box_pass_v_1ch(&tmp, plane, w, h, rad);
        }
    }

    let mut pixels = vec![0u8; w * h * 4];
    for i in 0..(w * h) {
        let pm = [
            ch[0][i].clamp(0.0, 255.0).round() as u8,
            ch[1][i].clamp(0.0, 255.0).round() as u8,
            ch[2][i].clamp(0.0, 255.0).round() as u8,
            ch[3][i].clamp(0.0, 255.0).round() as u8,
        ];
        let st = unpremultiply_rgba(pm);
        pixels[i * 4..i * 4 + 4].copy_from_slice(&st);
    }
    RgbaPixmap {
        width: src.width,
        height: src.height,
        pixels,
    }
}

fn box_pass_h_1ch(src: &[f32], dst: &mut [f32], w: usize, h: usize, rad: usize) {
    let inv = 1.0 / ((2 * rad + 1) as f32);
    for y in 0..h {
        let row = y * w;
        let first = src[row];
        let last = src[row + w - 1];
        let mut sum = first * ((rad + 1) as f32);
        for x in 1..=rad {
            sum += src[row + x.min(w - 1)];
        }
        for x in 0..w {
            dst[row + x] = sum * inv;
            let add_x = x + rad + 1;
            let add_v = if add_x < w { src[row + add_x] } else { last };
            let sub_v = if x >= rad { src[row + x - rad] } else { first };
            sum += add_v - sub_v;
        }
    }
}

fn box_pass_v_1ch(src: &[f32], dst: &mut [f32], w: usize, h: usize, rad: usize) {
    let inv = 1.0 / ((2 * rad + 1) as f32);
    for x in 0..w {
        let first = src[x];
        let last = src[(h - 1) * w + x];
        let mut sum = first * ((rad + 1) as f32);
        for y in 1..=rad {
            sum += src[y.min(h - 1) * w + x];
        }
        for y in 0..h {
            dst[y * w + x] = sum * inv;
            let add_y = y + rad + 1;
            let add_v = if add_y < h { src[add_y * w + x] } else { last };
            let sub_v = if y >= rad {
                src[(y - rad) * w + x]
            } else {
                first
            };
            sum += add_v - sub_v;
        }
    }
}

/// Parameters for a DrawingML / CSS outer drop shadow effect.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DropShadowSpec {
    pub offset_x: i32,
    pub offset_y: i32,
    pub blur_sigma: f32,
    pub spread_px: u32,
    pub color: [u8; 4],
}

/// Parameters for an inner shadow effect clipped inside the source alpha mask.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InnerShadowSpec {
    pub offset_x: i32,
    pub offset_y: i32,
    pub blur_sigma: f32,
    pub color: [u8; 4],
}

/// Parameters for an isotropic outer glow halo behind the source alpha silhouette.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OuterGlowSpec {
    pub radius_px: u32,
    pub blur_sigma: f32,
    pub color: [u8; 4],
}

/// Parameters for inward soft-edge alpha feathering (`a:softEdge`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SoftEdgeSpec {
    pub radius_px: u32,
    pub blur_sigma: f32,
}

/// Parameters for vertical mirror reflection (`a:reflection`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReflectionSpec {
    pub distance_px: u32,
    pub start_alpha: f32,
    pub end_alpha: f32,
    pub fade_fraction: f32,
    pub blur_sigma: f32,
}

/// Renders `src` with an outer drop shadow composited underneath on an expanded canvas.
pub fn apply_drop_shadow(src: &RgbaPixmap, spec: DropShadowSpec) -> RgbaPixmap {
    let pad = ((spec.blur_sigma.clamp(0.0, MAX_BLUR_SIGMA) * 3.0).ceil() as i32)
        + (spec.spread_px as i32)
        + spec.offset_x.abs().max(spec.offset_y.abs())
        + 2;
    let out_w = (src.width as i32 + pad * 2).max(1) as u32;
    let out_h = (src.height as i32 + pad * 2).max(1) as u32;

    let mut mask = vec![0u8; (out_w as usize) * (out_h as usize)];
    blit_source_alpha_to_mask(
        src,
        &mut mask,
        out_w,
        out_h,
        pad + spec.offset_x,
        pad + spec.offset_y,
    );
    if spec.spread_px > 0 {
        mask = dilate_alpha_mask(&mask, out_w, out_h, spec.spread_px);
    }
    let blurred = gaussian_blur_alpha(&mask, out_w, out_h, spec.blur_sigma);
    let mut canvas = tinted_alpha_pixmap(&blurred, out_w, out_h, spec.color);
    composite_pixmap(
        &mut canvas,
        src,
        pad,
        pad,
        1.0,
        PorterDuffOp::SrcOver,
        BlendMode::Normal,
    );
    canvas
}

/// Applies an inner shadow along the interior perimeter of `src`'s opaque alpha region.
pub fn apply_inner_shadow(src: &RgbaPixmap, spec: InnerShadowSpec) -> RgbaPixmap {
    let w = src.width;
    let h = src.height;
    let mut inv_mask = vec![255u8; (w as usize) * (h as usize)];
    for y in 0..h as i32 {
        for x in 0..w as i32 {
            let sx = x - spec.offset_x;
            let sy = y - spec.offset_y;
            let src_a = if sx >= 0 && sx < w as i32 && sy >= 0 && sy < h as i32 {
                src.pixels[((sy as usize) * (w as usize) + (sx as usize)) * 4 + 3]
            } else {
                0
            };
            inv_mask[(y as usize) * (w as usize) + (x as usize)] = 255 - src_a;
        }
    }
    let blurred = gaussian_blur_alpha(&inv_mask, w, h, spec.blur_sigma);
    let mut shadow_pix = tinted_alpha_pixmap(&blurred, w, h, spec.color);
    for i in 0..((w as usize) * (h as usize)) {
        let src_a = src.pixels[i * 4 + 3] as u32;
        let sh_a = shadow_pix.pixels[i * 4 + 3] as u32;
        shadow_pix.pixels[i * 4 + 3] = ((sh_a * src_a + 127) / 255) as u8;
    }
    let mut out = src.clone();
    composite_pixmap(
        &mut out,
        &shadow_pix,
        0,
        0,
        1.0,
        PorterDuffOp::SrcOver,
        BlendMode::Normal,
    );
    out
}

/// Applies an isotropic outer glow halo behind `src` on an expanded canvas.
pub fn apply_outer_glow(src: &RgbaPixmap, spec: OuterGlowSpec) -> RgbaPixmap {
    apply_drop_shadow(
        src,
        DropShadowSpec {
            offset_x: 0,
            offset_y: 0,
            blur_sigma: spec.blur_sigma,
            spread_px: spec.radius_px,
            color: spec.color,
        },
    )
}

/// Applies inward soft-edge alpha feathering by eroding and blurring the source alpha silhouette.
pub fn apply_soft_edges(src: &RgbaPixmap, spec: SoftEdgeSpec) -> RgbaPixmap {
    let w = src.width;
    let h = src.height;
    let mut alpha = extract_alpha_channel(src);
    if spec.radius_px > 0 {
        alpha = erode_alpha_mask(&alpha, w, h, spec.radius_px);
    }
    let feathered = gaussian_blur_alpha(&alpha, w, h, spec.blur_sigma);
    let mut out = src.clone();
    for (px, &f_a) in out.pixels.as_chunks_mut::<4>().0.iter_mut().zip(&feathered) {
        px[3] = px[3].min(f_a);
    }
    out
}

/// Generates a vertical reflection beneath `src` with linear alpha falloff and optional Gaussian blur.
pub fn apply_vertical_reflection(src: &RgbaPixmap, spec: ReflectionSpec) -> RgbaPixmap {
    let refl_h = (((src.height as f32) * spec.fade_fraction.clamp(0.05, 1.0)).ceil() as u32)
        .clamp(1, src.height.max(1));
    let mut refl = RgbaPixmap::new_solid(src.width, refl_h, [0, 0, 0, 0]);
    let s_a = spec.start_alpha.clamp(0.0, 1.0);
    let e_a = spec.end_alpha.clamp(0.0, 1.0);

    for ry in 0..refl_h {
        let src_y = src.height.saturating_sub(1 + ry);
        let t = (ry as f32) / (refl_h.max(1) as f32);
        let fade = s_a + (e_a - s_a) * t;
        for x in 0..src.width {
            let so = ((src_y as usize) * (src.width as usize) + (x as usize)) * 4;
            let doff = ((ry as usize) * (src.width as usize) + (x as usize)) * 4;
            let a = ((src.pixels[so + 3] as f32) * fade)
                .clamp(0.0, 255.0)
                .round() as u8;
            refl.pixels[doff] = src.pixels[so];
            refl.pixels[doff + 1] = src.pixels[so + 1];
            refl.pixels[doff + 2] = src.pixels[so + 2];
            refl.pixels[doff + 3] = a;
        }
    }
    if spec.blur_sigma > 0.1 {
        refl = box_blur_3pass_rgba(&refl, spec.blur_sigma);
    }

    let total_h = src.height + spec.distance_px + refl_h;
    let mut out = RgbaPixmap::new_solid(src.width, total_h, [0, 0, 0, 0]);
    composite_pixmap(
        &mut out,
        src,
        0,
        0,
        1.0,
        PorterDuffOp::SrcOver,
        BlendMode::Normal,
    );
    composite_pixmap(
        &mut out,
        &refl,
        0,
        (src.height + spec.distance_px) as i32,
        1.0,
        PorterDuffOp::SrcOver,
        BlendMode::Normal,
    );
    out
}

fn extract_alpha_channel(src: &RgbaPixmap) -> Vec<u8> {
    let count = (src.width as usize) * (src.height as usize);
    let mut alpha = Vec::with_capacity(count);
    for i in 0..count {
        alpha.push(src.pixels[i * 4 + 3]);
    }
    alpha
}

fn blit_source_alpha_to_mask(
    src: &RgbaPixmap,
    dst: &mut [u8],
    dst_w: u32,
    dst_h: u32,
    ox: i32,
    oy: i32,
) {
    for sy in 0..src.height as i32 {
        let dy = sy + oy;
        if dy < 0 || dy >= dst_h as i32 {
            continue;
        }
        for sx in 0..src.width as i32 {
            let dx = sx + ox;
            if dx < 0 || dx >= dst_w as i32 {
                continue;
            }
            let a = src.pixels[((sy as usize) * (src.width as usize) + (sx as usize)) * 4 + 3];
            dst[(dy as usize) * (dst_w as usize) + (dx as usize)] = a;
        }
    }
}

fn tinted_alpha_pixmap(alpha: &[u8], w: u32, h: u32, color: [u8; 4]) -> RgbaPixmap {
    let mut pixels = vec![0u8; (w as usize) * (h as usize) * 4];
    let ca = color[3] as u32;
    for (i, &a) in alpha.iter().enumerate() {
        let o = i * 4;
        pixels[o] = color[0];
        pixels[o + 1] = color[1];
        pixels[o + 2] = color[2];
        pixels[o + 3] = (((a as u32) * ca + 127) / 255) as u8;
    }
    RgbaPixmap {
        width: w,
        height: h,
        pixels,
    }
}

fn dilate_alpha_mask(src: &[u8], w: u32, h: u32, radius: u32) -> Vec<u8> {
    let r = radius.min(32) as isize;
    let (wi, hi) = (w as usize, h as usize);
    let mut horiz = vec![0u8; wi * hi];
    for y in 0..hi {
        let row = y * wi;
        for x in 0..wi {
            let x0 = (x as isize - r).max(0) as usize;
            let x1 = (x as isize + r).min((wi - 1) as isize) as usize;
            let mut m = 0u8;
            for sx in x0..=x1 {
                m = m.max(src[row + sx]);
            }
            horiz[row + x] = m;
        }
    }
    let mut out = vec![0u8; wi * hi];
    for y in 0..hi {
        let y0 = (y as isize - r).max(0) as usize;
        let y1 = (y as isize + r).min((hi - 1) as isize) as usize;
        for x in 0..wi {
            let mut m = 0u8;
            for sy in y0..=y1 {
                m = m.max(horiz[sy * wi + x]);
            }
            out[y * wi + x] = m;
        }
    }
    out
}

fn erode_alpha_mask(src: &[u8], w: u32, h: u32, radius: u32) -> Vec<u8> {
    let r = radius.min(32) as isize;
    let (wi, hi) = (w as usize, h as usize);
    let mut horiz = vec![255u8; wi * hi];
    for y in 0..hi {
        let row = y * wi;
        for x in 0..wi {
            let x0 = (x as isize - r).max(0) as usize;
            let x1 = (x as isize + r).min((wi - 1) as isize) as usize;
            let mut m = 255u8;
            for sx in x0..=x1 {
                m = m.min(src[row + sx]);
            }
            horiz[row + x] = m;
        }
    }
    let mut out = vec![255u8; wi * hi];
    for y in 0..hi {
        let y0 = (y as isize - r).max(0) as usize;
        let y1 = (y as isize + r).min((hi - 1) as isize) as usize;
        for x in 0..wi {
            let mut m = 255u8;
            for sy in y0..=y1 {
                m = m.min(horiz[sy * wi + x]);
            }
            out[y * wi + x] = m;
        }
    }
    out
}
