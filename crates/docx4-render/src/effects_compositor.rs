// SPDX-License-Identifier: MIT OR Apache-2.0
//! Pixel filters, bit-packed `u32` SWAR alpha compositing fast paths, full Porter-Duff
//! compositing operators, and PDF/SVG separable blend modes.

use crate::RgbaPixmap;

/// Packs `[r, g, b, a]` bytes into a little-endian `u32` word (`0xAABBGGRR`).
#[inline]
pub const fn pack_rgba_u32(rgba: [u8; 4]) -> u32 {
    (rgba[0] as u32) | ((rgba[1] as u32) << 8) | ((rgba[2] as u32) << 16) | ((rgba[3] as u32) << 24)
}

/// Unpacks a little-endian `0xAABBGGRR` `u32` pixel word back into `[r, g, b, a]`.
#[inline]
pub const fn unpack_rgba_u32(px: u32) -> [u8; 4] {
    [
        (px & 0xFF) as u8,
        ((px >> 8) & 0xFF) as u8,
        ((px >> 16) & 0xFF) as u8,
        ((px >> 24) & 0xFF) as u8,
    ]
}

/// Bit-exact SWAR `u32` straight-alpha `SrcOver` blend matching `((s*a + d*(255-a) + 127) / 255)`
/// across all `256^3` channel inputs with two channels per 32-bit multiply-add and zero cross-lane carry.
#[inline]
pub const fn blend_over_packed_u32(dst_px: u32, src_px: u32) -> u32 {
    let sa = src_px >> 24;
    if sa == 255 {
        return src_px;
    }
    if sa == 0 {
        return dst_px;
    }
    let inv = 255 - sa;
    let src_rb = src_px & 0x00FF_00FF;
    let dst_rb = dst_px & 0x00FF_00FF;
    let rb_sum = src_rb * sa + dst_rb * inv + 0x0080_0080;
    let rb_div = ((rb_sum + ((rb_sum >> 8) & 0x00FF_00FF)) >> 8) & 0x00FF_00FF;

    let src_g = (src_px >> 8) & 0xFF;
    let dst_g = (dst_px >> 8) & 0xFF;
    let g_sum = src_g * sa + dst_g * inv + 128;
    let g_div = (g_sum + (g_sum >> 8)) >> 8;

    let dst_a = dst_px >> 24;
    let a_term = dst_a * inv + 128;
    let out_a_raw = sa + ((a_term + (a_term >> 8)) >> 8);
    let out_a = if out_a_raw > 255 { 255 } else { out_a_raw };

    rb_div | (g_div << 8) | (out_a << 24)
}

/// SWAR-accelerated solid-color RGBA scanline fill over a contiguous 4-byte-aligned slice.
pub fn blend_scanline_solid_rgba(dst_row: &mut [u8], rgba: [u8; 4]) {
    let sa = rgba[3];
    if sa == 0 {
        return;
    }
    let src_px = pack_rgba_u32(rgba);
    if sa == 255 {
        for px in dst_row.as_chunks_mut::<4>().0 {
            px.copy_from_slice(&rgba);
        }
        return;
    }
    for px in dst_row.as_chunks_mut::<4>().0 {
        let dst_px = u32::from_le_bytes([px[0], px[1], px[2], px[3]]);
        let blended = blend_over_packed_u32(dst_px, src_px).to_le_bytes();
        px.copy_from_slice(&blended);
    }
}

/// SWAR-accelerated alpha-mask scanline compositor for glyph and coverage mask blitting.
pub fn blend_alpha_mask_scanline_swar(dst_row: &mut [u8], alpha_row: &[u8], rgb: [u8; 3]) {
    let rgb_packed = (rgb[0] as u32) | ((rgb[1] as u32) << 8) | ((rgb[2] as u32) << 16);
    for (px, &a) in dst_row
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(alpha_row.iter())
    {
        if a == 0 {
            continue;
        }
        if a == 255 {
            px[0] = rgb[0];
            px[1] = rgb[1];
            px[2] = rgb[2];
            px[3] = 255;
            continue;
        }
        let dst_px = u32::from_le_bytes([px[0], px[1], px[2], px[3]]);
        let src_px = rgb_packed | ((a as u32) << 24);
        let out = blend_over_packed_u32(dst_px, src_px).to_le_bytes();
        px.copy_from_slice(&out);
    }
}

/// Standard Porter-Duff alpha compositing operators.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PorterDuffOp {
    Clear,
    Src,
    Dst,
    #[default]
    SrcOver,
    DstOver,
    SrcIn,
    DstIn,
    SrcOut,
    DstOut,
    SrcAtop,
    DstAtop,
    Xor,
}

/// W3C Compositing / PDF 1.7 separable blend modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BlendMode {
    #[default]
    Normal,
    Multiply,
    Screen,
    Overlay,
    Darken,
    Lighten,
    ColorDodge,
    ColorBurn,
    HardLight,
    SoftLight,
    Difference,
    Exclusion,
}

/// Evaluates the W3C/PDF separable blend function `B(cb, cs)` for normalized `[0.0, 1.0]` channels.
#[inline]
pub(crate) fn eval_blend_channel(mode: BlendMode, cb: f32, cs: f32) -> f32 {
    match mode {
        BlendMode::Normal => cs,
        BlendMode::Multiply => cb * cs,
        BlendMode::Screen => cb + cs - cb * cs,
        BlendMode::Overlay => eval_hard_light(cs, cb),
        BlendMode::Darken => cb.min(cs),
        BlendMode::Lighten => cb.max(cs),
        BlendMode::ColorDodge => eval_color_dodge(cb, cs),
        BlendMode::ColorBurn => eval_color_burn(cb, cs),
        BlendMode::HardLight => eval_hard_light(cb, cs),
        BlendMode::SoftLight => eval_soft_light(cb, cs),
        BlendMode::Difference => (cb - cs).abs(),
        BlendMode::Exclusion => cb + cs - 2.0 * cb * cs,
    }
}

#[inline]
fn eval_color_dodge(cb: f32, cs: f32) -> f32 {
    if cb <= 0.0 {
        0.0
    } else if cs >= 1.0 {
        1.0
    } else {
        (cb / (1.0 - cs)).min(1.0)
    }
}

#[inline]
fn eval_color_burn(cb: f32, cs: f32) -> f32 {
    if cb >= 1.0 {
        1.0
    } else if cs <= 0.0 {
        0.0
    } else {
        1.0 - ((1.0 - cb) / cs).min(1.0)
    }
}

#[inline]
fn eval_hard_light(cb: f32, cs: f32) -> f32 {
    if cs <= 0.5 {
        cb * (2.0 * cs)
    } else {
        let s2 = 2.0 * cs - 1.0;
        cb + s2 - cb * s2
    }
}

#[inline]
fn eval_soft_light(cb: f32, cs: f32) -> f32 {
    if cs <= 0.5 {
        cb - (1.0 - 2.0 * cs) * cb * (1.0 - cb)
    } else {
        let d = if cb <= 0.25 {
            ((16.0 * cb - 12.0) * cb + 4.0) * cb
        } else {
            cb.sqrt()
        };
        cb + (2.0 * cs - 1.0) * (d - cb)
    }
}

/// Evaluates Porter-Duff `(Fa, Fb)` blending factors for `(as_, ab)`.
#[inline]
fn porter_duff_factors(op: PorterDuffOp, as_: f32, ab: f32) -> (f32, f32) {
    match op {
        PorterDuffOp::Clear => (0.0, 0.0),
        PorterDuffOp::Src => (1.0, 0.0),
        PorterDuffOp::Dst => (0.0, 1.0),
        PorterDuffOp::SrcOver => (1.0, 1.0 - as_),
        PorterDuffOp::DstOver => (1.0 - ab, 1.0),
        PorterDuffOp::SrcIn => (ab, 0.0),
        PorterDuffOp::DstIn => (0.0, as_),
        PorterDuffOp::SrcOut => (1.0 - ab, 0.0),
        PorterDuffOp::DstOut => (0.0, 1.0 - as_),
        PorterDuffOp::SrcAtop => (ab, 1.0 - as_),
        PorterDuffOp::DstAtop => (1.0 - ab, as_),
        PorterDuffOp::Xor => (1.0 - ab, 1.0 - as_),
    }
}

/// Composites a single straight-alpha `src` pixel over `dst` using Porter-Duff `op` and `blend_mode`.
pub fn composite_pixel(
    dst: [u8; 4],
    src: [u8; 4],
    op: PorterDuffOp,
    blend_mode: BlendMode,
) -> [u8; 4] {
    if op == PorterDuffOp::SrcOver && blend_mode == BlendMode::Normal {
        let out = blend_over_packed_u32(pack_rgba_u32(dst), pack_rgba_u32(src));
        return unpack_rgba_u32(out);
    }
    let ab = (dst[3] as f32) / 255.0;
    let as_ = (src[3] as f32) / 255.0;
    let (fa, fb) = porter_duff_factors(op, as_, ab);
    let ao = (as_ * fa + ab * fb).clamp(0.0, 1.0);
    if ao <= 1e-6 {
        return [0, 0, 0, 0];
    }

    let mut out = [0u8; 4];
    for c in 0..3 {
        let cb = (dst[c] as f32) / 255.0;
        let cs = (src[c] as f32) / 255.0;
        let blended_s = if blend_mode == BlendMode::Normal {
            cs
        } else {
            (1.0 - ab) * cs + ab * eval_blend_channel(blend_mode, cb, cs)
        };
        let premul_o = as_ * fa * blended_s + ab * fb * cb;
        let unpremul = (premul_o / ao).clamp(0.0, 1.0);
        out[c] = (unpremul * 255.0 + 0.5) as u8;
    }
    out[3] = (ao * 255.0 + 0.5) as u8;
    out
}

/// Composites `src` onto `dst` at pixel offset `(dst_x, dst_y)` with global `opacity`,
/// Porter-Duff operator `op`, and PDF/SVG `blend_mode`.
pub fn composite_pixmap(
    dst: &mut RgbaPixmap,
    src: &RgbaPixmap,
    dst_x: i32,
    dst_y: i32,
    opacity: f32,
    op: PorterDuffOp,
    blend_mode: BlendMode,
) {
    let op_clamped = opacity.clamp(0.0, 1.0);
    if op_clamped <= 0.0 && op == PorterDuffOp::SrcOver {
        return;
    }
    let x0 = dst_x.max(0);
    let y0 = dst_y.max(0);
    let x1 = (dst_x + src.width as i32).min(dst.width as i32);
    let y1 = (dst_y + src.height as i32).min(dst.height as i32);
    if x0 >= x1 || y0 >= y1 {
        return;
    }

    let op_u32 = (op_clamped * 256.0).round() as u32;
    for py in y0..y1 {
        let sy = (py - dst_y) as usize;
        let src_row = sy * (src.width as usize) * 4;
        let dst_row = (py as usize) * (dst.width as usize) * 4;
        for px in x0..x1 {
            let sx = (px - dst_x) as usize;
            let so = src_row + sx * 4;
            let doff = dst_row + (px as usize) * 4;
            let scaled_a = (((src.pixels[so + 3] as u32) * op_u32) >> 8).min(255) as u8;
            let s_rgba = [
                src.pixels[so],
                src.pixels[so + 1],
                src.pixels[so + 2],
                scaled_a,
            ];
            let d_rgba = [
                dst.pixels[doff],
                dst.pixels[doff + 1],
                dst.pixels[doff + 2],
                dst.pixels[doff + 3],
            ];
            let out = composite_pixel(d_rgba, s_rgba, op, blend_mode);
            dst.pixels[doff..doff + 4].copy_from_slice(&out);
        }
    }
}

/// Converts `pix` in-place to ITU-R BT.601 luminance grayscale while preserving alpha.
pub(crate) fn apply_grayscale_in_place(pix: &mut RgbaPixmap) {
    for px in pix.pixels.as_chunks_mut::<4>().0 {
        let lum = (((px[0] as u32) * 299 + (px[1] as u32) * 587 + (px[2] as u32) * 114 + 500)
            / 1000) as u8;
        px[0] = lum;
        px[1] = lum;
        px[2] = lum;
    }
}

/// Applies a warm sepia tone matrix to `pix` in-place while preserving alpha.
pub fn apply_sepia_in_place(pix: &mut RgbaPixmap) {
    for px in pix.pixels.as_chunks_mut::<4>().0 {
        let (r, g, b) = (px[0] as u32, px[1] as u32, px[2] as u32);
        px[0] = ((r * 393 + g * 769 + b * 189) / 1000).min(255) as u8;
        px[1] = ((r * 349 + g * 686 + b * 168) / 1000).min(255) as u8;
        px[2] = ((r * 272 + g * 534 + b * 131) / 1000).min(255) as u8;
    }
}

/// Adjusts brightness (`brightness_delta`) and contrast (`contrast_pct`) in-place.
pub fn apply_brightness_contrast_in_place(
    pix: &mut RgbaPixmap,
    brightness_delta: i16,
    contrast_pct: i16,
) {
    let factor = ((100 + contrast_pct).max(0) as i32 * 256) / 100;
    for px in pix.pixels.as_chunks_mut::<4>().0 {
        for ch in &mut px[..3] {
            let centered = (*ch as i32) - 128;
            let scaled = ((centered * factor) / 256) + 128 + (brightness_delta as i32);
            *ch = scaled.clamp(0, 255) as u8;
        }
    }
}

/// Applies an arbitrary 4x5 RGBA color matrix (`[row][col]` with 5th column bias in `[-255, 255]`).
pub fn apply_color_matrix_in_place(pix: &mut RgbaPixmap, matrix: &[[f32; 5]; 4]) {
    for px in pix.pixels.as_chunks_mut::<4>().0 {
        let r = px[0] as f32;
        let g = px[1] as f32;
        let b = px[2] as f32;
        let a = px[3] as f32;
        for (c, row) in matrix.iter().enumerate() {
            let v = row[0] * r + row[1] * g + row[2] * b + row[3] * a + row[4];
            px[c] = v.clamp(0.0, 255.0).round() as u8;
        }
    }
}

/// Extracts a sub-rectangle `(x, y, w, h)` clamped to `pix` bounds.
pub(crate) fn crop_pixmap_rect(pix: &RgbaPixmap, x: u32, y: u32, w: u32, h: u32) -> RgbaPixmap {
    let cx = x.min(pix.width);
    let cy = y.min(pix.height);
    let cw = w.min(pix.width - cx).max(1);
    let ch = h.min(pix.height - cy).max(1);
    let mut out = RgbaPixmap::new_solid(cw, ch, [255, 255, 255, 0]);
    for row in 0..ch {
        let src_off = (((cy + row) * pix.width + cx) as usize) * 4;
        let dst_off = ((row * cw) as usize) * 4;
        let bytes = (cw as usize) * 4;
        out.pixels[dst_off..dst_off + bytes].copy_from_slice(&pix.pixels[src_off..src_off + bytes]);
    }
    out
}

/// Premultiplies straight RGBA channels into `[r*a, g*a, b*a, a]` normalized to `0..=255`.
#[inline]
pub fn premultiply_rgba(rgba: [u8; 4]) -> [u8; 4] {
    let a = rgba[3] as u32;
    if a == 255 {
        return rgba;
    }
    if a == 0 {
        return [0, 0, 0, 0];
    }
    [
        ((rgba[0] as u32 * a + 127) / 255) as u8,
        ((rgba[1] as u32 * a + 127) / 255) as u8,
        ((rgba[2] as u32 * a + 127) / 255) as u8,
        rgba[3],
    ]
}

/// Converts a premultiplied RGBA pixel back to straight alpha.
#[inline]
pub(crate) fn unpremultiply_rgba(premul: [u8; 4]) -> [u8; 4] {
    let a = premul[3] as u32;
    if a == 255 {
        return premul;
    }
    if a == 0 {
        return [0, 0, 0, 0];
    }
    [
        ((premul[0] as u32 * 255 + a / 2) / a).min(255) as u8,
        ((premul[1] as u32 * 255 + a / 2) / a).min(255) as u8,
        ((premul[2] as u32 * 255 + a / 2) / a).min(255) as u8,
        premul[3],
    ]
}
