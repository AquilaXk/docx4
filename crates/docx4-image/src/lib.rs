// SPDX-License-Identifier: MIT OR Apache-2.0
//! Spec-compliant `#![forbid(unsafe_code)]` Pure-Rust PNG & Baseline JPEG (`SOF0`) Image Decoder
//! and Area-Box / Bilinear Subpixel Resampler for embedded `word/media/*` assets.
//!
//! - PNG: Supports `IHDR`, `PLTE`, `tRNS`, concatenated `IDAT` streams (inflated via `docx4_flate`),
//!   all 5 PNG scanline filters (`None`, `Sub`, `Up`, `Average`, `Paeth`), and color types `0`, `2`, `3`, `4`, `6`
//!   across bit depths `1`, `2`, `4`, `8`, `16`.
//! - JPEG: Supports `SOI`, `DQT`, `SOF0` (1-channel Grayscale & 3-channel YCbCr `4:4:4`, `4:2:2`, `4:2:0`, `4:4:0`),
//!   `DHT` with 8-bit prefix lookup table (`O(1)` fast Huffman decode), `DRI`/`RSTn`, `SOS` `0xFF 0x00`
//!   byte-unstuffing, 64-entry ZigZag, fixed-point 2D Integer Inverse DCT, and BT.601 YCbCr -> RGBA8.

#![forbid(unsafe_code)]

pub mod apng;
pub mod bmp;
pub mod budget;
pub mod color_mgmt;
pub mod color_quant_exif;
pub mod exif_ico;
pub mod gif;
pub mod ico_tga_pnm;
pub mod jpeg_chrominance;
pub mod jpeg_progressive;
pub mod resample;
pub mod svg_raster;
pub mod tiff;
pub mod webp_vp8l;

use docx4_flate as zlib_ffi;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedImage {
    pub width: u32,
    pub height: u32,
    /// Row-major straight RGBA8 (`width * height * 4` bytes).
    pub rgba: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ImageDecodeError {
    UnsupportedFormat,
    TruncatedData,
    InvalidHeader(&'static str),
    DecompressionError(String),
    DimensionsTooLarge { width: u32, height: u32 },
}

impl std::fmt::Display for ImageDecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnsupportedFormat => write!(f, "unsupported image format"),
            Self::TruncatedData => write!(f, "truncated image data"),
            Self::InvalidHeader(msg) => write!(f, "invalid image header: {}", msg),
            Self::DecompressionError(msg) => write!(f, "image decompression error: {}", msg),
            Self::DimensionsTooLarge { width, height } => {
                write!(
                    f,
                    "image dimensions {}x{} exceed safety limit",
                    width, height
                )
            }
        }
    }
}

impl std::error::Error for ImageDecodeError {}

const MAX_IMAGE_PIXELS: u64 = 64 * 1024 * 1024; // 64 MP safety cap

impl DecodedImage {
    pub fn decode_auto(bytes: &[u8]) -> Result<Self, ImageDecodeError> {
        Self::decode_auto_with_budget(bytes, &budget::PixelBudget::default())
    }

    pub fn decode_auto_with_budget(
        bytes: &[u8],
        pixel_budget: &budget::PixelBudget,
    ) -> Result<Self, ImageDecodeError> {
        if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            decode_png_with_budget(bytes, pixel_budget)
        } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
            if is_progressive_or_cmyk_jpeg(bytes) {
                jpeg_progressive::decode_jpeg_progressive_with_budget(bytes, pixel_budget)
            } else {
                match decode_jpeg_with_budget(bytes, pixel_budget) {
                    Ok(img) => Ok(img),
                    Err(e @ ImageDecodeError::DimensionsTooLarge { .. }) => Err(e),
                    Err(_) => {
                        jpeg_progressive::decode_jpeg_progressive_with_budget(bytes, pixel_budget)
                    }
                }
            }
        } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
            gif::decode_gif_with_budget(bytes, pixel_budget)
        } else if bytes.starts_with(b"II*\0") || bytes.starts_with(b"MM\0*") {
            tiff::decode_tiff_with_budget(bytes, pixel_budget)
        } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
            webp_vp8l::decode_webp_vp8l_with_budget(bytes, pixel_budget)
        } else if bytes.starts_with(b"BM") {
            bmp::decode_bmp_with_budget(bytes, pixel_budget)
        } else if bytes.len() >= 6
            && bytes[0..2] == [0, 0]
            && (bytes[2..4] == [1, 0] || bytes[2..4] == [2, 0])
        {
            ico_tga_pnm::decode_ico(bytes, pixel_budget)
        } else if bytes.len() >= 7 && bytes[0] == b'P' && (bytes[1] == b'5' || bytes[1] == b'6') {
            ico_tga_pnm::decode_pnm(bytes, pixel_budget)
        } else {
            Err(ImageDecodeError::UnsupportedFormat)
        }
    }

    /// High-quality area-averaged downsampler + bilinear upsampler mapping `(width, height)` -> `(dst_w, dst_h)`.
    pub fn resample(&self, dst_w: u32, dst_h: u32) -> Self {
        let dw = dst_w.max(1);
        let dh = dst_h.max(1);
        if dw == self.width && dh == self.height {
            return self.clone();
        }
        if dw <= self.width && dh <= self.height {
            return self.downsample_area_box(dw, dh);
        }
        self.resample_bilinear(dw, dh)
    }

    /// Resamples the image using a configurable separable kernel (`Nearest`, `Bilinear`,
    /// `BicubicCatmullRom`, `BicubicMitchellNetravali`, `Lanczos3`) with `PixelBudget` checks.
    pub fn resample_with_options(
        &self,
        dst_w: u32,
        dst_h: u32,
        opts: resample::ResampleOptions,
        pixel_budget: &budget::PixelBudget,
    ) -> Result<Self, ImageDecodeError> {
        resample::resample_image_with_options(self, dst_w, dst_h, opts, pixel_budget)
    }

    /// Applies any of the 8 EXIF dihedral D4 orientations (`1..=8`).
    pub fn apply_exif_orientation(&self, orientation: u8) -> Self {
        exif_ico::apply_exif_orientation_complete(self, orientation)
    }

    fn downsample_area_box(&self, dst_w: u32, dst_h: u32) -> Self {
        let mut out = vec![0u8; (dst_w as usize) * (dst_h as usize) * 4];
        let sx_scale = (self.width as f64) / (dst_w as f64);
        let sy_scale = (self.height as f64) / (dst_h as f64);

        for dy in 0..dst_h {
            let sy0 = ((dy as f64) * sy_scale).floor() as u32;
            let sy1 = ((((dy + 1) as f64) * sy_scale).ceil() as u32)
                .max(sy0 + 1)
                .min(self.height);
            for dx in 0..dst_w {
                let sx0 = ((dx as f64) * sx_scale).floor() as u32;
                let sx1 = ((((dx + 1) as f64) * sx_scale).ceil() as u32)
                    .max(sx0 + 1)
                    .min(self.width);
                let mut acc = [0u64; 4];
                let mut cnt = 0u64;
                for sy in sy0..sy1 {
                    let row = ((sy * self.width) as usize) * 4;
                    for sx in sx0..sx1 {
                        let off = row + (sx as usize) * 4;
                        acc[0] += self.rgba[off] as u64;
                        acc[1] += self.rgba[off + 1] as u64;
                        acc[2] += self.rgba[off + 2] as u64;
                        acc[3] += self.rgba[off + 3] as u64;
                        cnt += 1;
                    }
                }
                let dst_off = ((dy * dst_w + dx) as usize) * 4;
                let half = cnt / 2;
                for (dst, &sum) in out[dst_off..dst_off + 4].iter_mut().zip(&acc) {
                    if let Some(avg) = (sum + half).checked_div(cnt) {
                        *dst = avg as u8;
                    }
                }
            }
        }

        Self {
            width: dst_w,
            height: dst_h,
            rgba: out,
        }
    }

    fn resample_bilinear(&self, dst_w: u32, dst_h: u32) -> Self {
        let mut out = vec![0u8; (dst_w as usize) * (dst_h as usize) * 4];
        let x_ratio = (self.width as f32) / (dst_w as f32);
        let y_ratio = (self.height as f32) / (dst_h as f32);

        for dy in 0..dst_h {
            let fy = ((dy as f32) + 0.5) * y_ratio - 0.5;
            let y0 = fy.floor().max(0.0) as u32;
            let y1 = (y0 + 1).min(self.height - 1);
            let wy = (fy - (y0 as f32)).clamp(0.0, 1.0);

            for dx in 0..dst_w {
                let fx = ((dx as f32) + 0.5) * x_ratio - 0.5;
                let x0 = fx.floor().max(0.0) as u32;
                let x1 = (x0 + 1).min(self.width - 1);
                let wx = (fx - (x0 as f32)).clamp(0.0, 1.0);

                let p00 = ((y0 * self.width + x0) as usize) * 4;
                let p10 = ((y0 * self.width + x1) as usize) * 4;
                let p01 = ((y1 * self.width + x0) as usize) * 4;
                let p11 = ((y1 * self.width + x1) as usize) * 4;
                let dst = ((dy * dst_w + dx) as usize) * 4;

                for c in 0..4 {
                    let top =
                        (self.rgba[p00 + c] as f32) * (1.0 - wx) + (self.rgba[p10 + c] as f32) * wx;
                    let bot =
                        (self.rgba[p01 + c] as f32) * (1.0 - wx) + (self.rgba[p11 + c] as f32) * wx;
                    out[dst + c] = (top * (1.0 - wy) + bot * wy).round().clamp(0.0, 255.0) as u8;
                }
            }
        }

        Self {
            width: dst_w,
            height: dst_h,
            rgba: out,
        }
    }
}

// Pure-Rust PNG Decoder (RFC 2083 / ISO/IEC 15948)

pub fn decode_png(bytes: &[u8]) -> Result<DecodedImage, ImageDecodeError> {
    decode_png_with_budget(bytes, &budget::PixelBudget::default())
}

pub fn decode_png_with_budget(
    bytes: &[u8],
    pixel_budget: &budget::PixelBudget,
) -> Result<DecodedImage, ImageDecodeError> {
    if bytes.len() < 33 || !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err(ImageDecodeError::InvalidHeader("bad PNG signature"));
    }

    let mut pos = 8usize;
    let mut width = 0u32;
    let mut height = 0u32;
    let mut bit_depth = 0u8;
    let mut color_type = 0u8;
    let mut interlace = 0u8;
    let mut seen_ihdr = false;
    let mut palette: Vec<[u8; 3]> = Vec::new();
    let mut trns: Vec<u8> = Vec::new();
    let mut idat_concat = Vec::new();

    while pos + 12 <= bytes.len() {
        let len = u32::from_be_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]])
            as usize;
        let tag = &bytes[pos + 4..pos + 8];
        let data_start = pos + 8;
        let data_end = data_start
            .checked_add(len)
            .ok_or(ImageDecodeError::TruncatedData)?;
        if data_end + 4 > bytes.len() {
            return Err(ImageDecodeError::TruncatedData);
        }
        let chunk = &bytes[data_start..data_end];
        let expected_crc = u32::from_be_bytes([
            bytes[data_end],
            bytes[data_end + 1],
            bytes[data_end + 2],
            bytes[data_end + 3],
        ]);
        if matches!(tag, b"IHDR" | b"PLTE" | b"tRNS" | b"IDAT" | b"IEND") {
            let actual_crc = docx4_flate::crc32_ieee(&bytes[pos + 4..data_end]);
            if actual_crc != expected_crc {
                return Err(ImageDecodeError::InvalidHeader("PNG chunk CRC32 mismatch"));
            }
        }

        match tag {
            b"IHDR" => {
                if seen_ihdr || chunk.len() != 13 {
                    return Err(ImageDecodeError::InvalidHeader(
                        "invalid or duplicate PNG IHDR",
                    ));
                }
                width = u32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
                height = u32::from_be_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
                pixel_budget.check_dimensions(width, height)?;
                if (width as u64) * (height as u64) > MAX_IMAGE_PIXELS {
                    return Err(ImageDecodeError::DimensionsTooLarge { width, height });
                }
                bit_depth = chunk[8];
                color_type = chunk[9];
                let valid_color_depth = matches!(
                    (color_type, bit_depth),
                    (0, 1 | 2 | 4 | 8 | 16)
                        | (2, 8 | 16)
                        | (3, 1 | 2 | 4 | 8)
                        | (4, 8 | 16)
                        | (6, 8 | 16)
                );
                if !valid_color_depth {
                    return Err(ImageDecodeError::InvalidHeader(
                        "invalid PNG color_type and bit_depth combination",
                    ));
                }
                if chunk[10] != 0 || chunk[11] != 0 {
                    return Err(ImageDecodeError::InvalidHeader(
                        "unsupported PNG compression/filter",
                    ));
                }
                interlace = chunk[12];
                seen_ihdr = true;
            }
            b"PLTE" => {
                if !chunk.len().is_multiple_of(3) || chunk.len() > 256 * 3 {
                    return Err(ImageDecodeError::InvalidHeader("invalid PNG PLTE length"));
                }
                for rgb in chunk.as_chunks::<3>().0 {
                    palette.push([rgb[0], rgb[1], rgb[2]]);
                }
            }
            b"tRNS" => {
                if chunk.len() > 256 {
                    return Err(ImageDecodeError::InvalidHeader("invalid PNG tRNS length"));
                }
                trns = chunk.to_vec();
            }
            b"IDAT" => {
                const MAX_PNG_IDAT_BYTES: usize = 64 * 1024 * 1024;
                let new_idat_len = idat_concat
                    .len()
                    .checked_add(chunk.len())
                    .ok_or(ImageDecodeError::InvalidHeader("PNG IDAT size overflow"))?;
                if new_idat_len > MAX_PNG_IDAT_BYTES {
                    return Err(ImageDecodeError::InvalidHeader(
                        "PNG IDAT exceeds 64 MiB cap",
                    ));
                }
                idat_concat.extend_from_slice(chunk);
            }
            b"IEND" => break,
            _ => {}
        }
        pos = data_end + 4;
    }

    if !seen_ihdr || idat_concat.is_empty() {
        return Err(ImageDecodeError::InvalidHeader("missing IHDR or IDAT"));
    }
    if interlace > 1 {
        return Err(ImageDecodeError::InvalidHeader(
            "invalid PNG interlace method",
        ));
    }

    let channels: usize = match color_type {
        0 => 1,
        2 => 3,
        3 => 1,
        4 => 2,
        6 => 4,
        _ => return Err(ImageDecodeError::InvalidHeader("invalid PNG color_type")),
    };

    let bits_per_pixel = channels * (bit_depth as usize);
    let bpp_filter_stride = bits_per_pixel.div_ceil(8).max(1);
    let w_usize = width as usize;
    let h_usize = height as usize;

    if interlace == 0 {
        let row_bits = w_usize
            .checked_mul(bits_per_pixel)
            .ok_or(ImageDecodeError::DimensionsTooLarge { width, height })?;
        let row_bytes = row_bits.div_ceil(8);
        let expected_raw = row_bytes
            .checked_add(1)
            .and_then(|stride| stride.checked_mul(h_usize))
            .ok_or(ImageDecodeError::DimensionsTooLarge { width, height })?;

        let raw = zlib_ffi::inflate_zlib_bounded(&idat_concat, expected_raw + 4096)
            .map_err(|e| ImageDecodeError::DecompressionError(e.to_string()))?;
        if raw.len() < expected_raw {
            return Err(ImageDecodeError::TruncatedData);
        }

        let mut prev_row = vec![0u8; row_bytes];
        let mut cur_row = vec![0u8; row_bytes];
        let mut rgba = Vec::with_capacity(w_usize * h_usize * 4);

        for y in 0..h_usize {
            let off = y * (row_bytes + 1);
            unfilter_png_row(
                raw[off],
                &raw[off + 1..off + 1 + row_bytes],
                &prev_row,
                &mut cur_row,
                bpp_filter_stride,
            )?;
            expand_png_scanline_to_rgba(
                &cur_row, w_usize, bit_depth, color_type, &palette, &trns, &mut rgba,
            )?;
            std::mem::swap(&mut prev_row, &mut cur_row);
        }

        return Ok(DecodedImage {
            width,
            height,
            rgba,
        });
    }

    const X0: [usize; 7] = [0, 4, 0, 2, 0, 1, 0];
    const DX: [usize; 7] = [8, 8, 4, 4, 2, 2, 1];
    const Y0: [usize; 7] = [0, 0, 4, 0, 2, 0, 1];
    const DY: [usize; 7] = [8, 8, 8, 4, 4, 2, 2];

    let mut expected_raw = 0usize;
    for p in 0..7 {
        if w_usize > X0[p] && h_usize > Y0[p] {
            let pw = (w_usize - X0[p]).div_ceil(DX[p]);
            let ph = (h_usize - Y0[p]).div_ceil(DY[p]);
            let prb = (pw * bits_per_pixel).div_ceil(8);
            expected_raw += (prb + 1) * ph;
        }
    }

    let raw = zlib_ffi::inflate_zlib_bounded(&idat_concat, expected_raw + 4096)
        .map_err(|e| ImageDecodeError::DecompressionError(e.to_string()))?;
    if raw.len() < expected_raw {
        return Err(ImageDecodeError::TruncatedData);
    }

    let mut rgba = vec![0u8; w_usize * h_usize * 4];
    let mut pass_rgba = Vec::new();
    let mut cursor = 0usize;

    for p in 0..7 {
        if w_usize <= X0[p] || h_usize <= Y0[p] {
            continue;
        }
        let pw = (w_usize - X0[p]).div_ceil(DX[p]);
        let ph = (h_usize - Y0[p]).div_ceil(DY[p]);
        let prb = (pw * bits_per_pixel).div_ceil(8);
        let mut prev_row = vec![0u8; prb];
        let mut cur_row = vec![0u8; prb];

        for py in 0..ph {
            let filter = raw[cursor];
            let src = &raw[cursor + 1..cursor + 1 + prb];
            cursor += 1 + prb;
            unfilter_png_row(filter, src, &prev_row, &mut cur_row, bpp_filter_stride)?;
            pass_rgba.clear();
            expand_png_scanline_to_rgba(
                &cur_row,
                pw,
                bit_depth,
                color_type,
                &palette,
                &trns,
                &mut pass_rgba,
            )?;
            let dst_y = Y0[p] + py * DY[p];
            for px in 0..pw {
                let dst_x = X0[p] + px * DX[p];
                let dst_off = (dst_y * w_usize + dst_x) * 4;
                let src_off = px * 4;
                rgba[dst_off..dst_off + 4].copy_from_slice(&pass_rgba[src_off..src_off + 4]);
            }
            std::mem::swap(&mut prev_row, &mut cur_row);
        }
    }

    Ok(DecodedImage {
        width,
        height,
        rgba,
    })
}

fn unfilter_png_row(
    filter: u8,
    src: &[u8],
    prev_row: &[u8],
    cur_row: &mut [u8],
    bpp_filter_stride: usize,
) -> Result<(), ImageDecodeError> {
    for i in 0..src.len() {
        let a = if i >= bpp_filter_stride {
            cur_row[i - bpp_filter_stride]
        } else {
            0
        };
        let b = prev_row[i];
        let c = if i >= bpp_filter_stride {
            prev_row[i - bpp_filter_stride]
        } else {
            0
        };
        cur_row[i] = match filter {
            0 => src[i],
            1 => src[i].wrapping_add(a),
            2 => src[i].wrapping_add(b),
            3 => src[i].wrapping_add((((a as u16) + (b as u16)) >> 1) as u8),
            4 => src[i].wrapping_add(paeth_predictor(a, b, c)),
            _ => {
                return Err(ImageDecodeError::InvalidHeader(
                    "unknown PNG scanline filter",
                ))
            }
        };
    }
    Ok(())
}

#[inline]
fn paeth_predictor(a: u8, b: u8, c: u8) -> u8 {
    let p = (a as i32) + (b as i32) - (c as i32);
    let pa = (p - (a as i32)).abs();
    let pb = (p - (b as i32)).abs();
    let pc = (p - (c as i32)).abs();
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

fn expand_png_scanline_to_rgba(
    row: &[u8],
    width: usize,
    bit_depth: u8,
    color_type: u8,
    palette: &[[u8; 3]],
    trns: &[u8],
    out: &mut Vec<u8>,
) -> Result<(), ImageDecodeError> {
    match (color_type, bit_depth) {
        (6, 8) => {
            out.extend_from_slice(&row[..width * 4]);
        }
        (6, 16) => {
            for px in row.as_chunks::<8>().0.iter().take(width) {
                out.extend_from_slice(&[px[0], px[2], px[4], px[6]]);
            }
        }
        (2, 8) => {
            let trns_rgb = if trns.len() >= 6 {
                Some([trns[1], trns[3], trns[5]])
            } else {
                None
            };
            for px in row.as_chunks::<3>().0.iter().take(width) {
                let a = if Some([px[0], px[1], px[2]]) == trns_rgb {
                    0
                } else {
                    255
                };
                out.extend_from_slice(&[px[0], px[1], px[2], a]);
            }
        }
        (2, 16) => {
            for px in row.as_chunks::<6>().0.iter().take(width) {
                out.extend_from_slice(&[px[0], px[2], px[4], 255]);
            }
        }
        (4, 8) => {
            for px in row.as_chunks::<2>().0.iter().take(width) {
                out.extend_from_slice(&[px[0], px[0], px[0], px[1]]);
            }
        }
        (4, 16) => {
            for px in row.as_chunks::<4>().0.iter().take(width) {
                out.extend_from_slice(&[px[0], px[0], px[0], px[2]]);
            }
        }
        (0, 8) => {
            let trns_g = if trns.len() >= 2 { Some(trns[1]) } else { None };
            for &g in row.iter().take(width) {
                let a = if Some(g) == trns_g { 0 } else { 255 };
                out.extend_from_slice(&[g, g, g, a]);
            }
        }
        (0, 16) => {
            for px in row.as_chunks::<2>().0.iter().take(width) {
                out.extend_from_slice(&[px[0], px[0], px[0], 255]);
            }
        }
        (0, 1 | 2 | 4) => {
            let mask = (1u8 << bit_depth) - 1;
            let scale = 255u8 / mask;
            let per_byte = (8 / bit_depth) as usize;
            for x in 0..width {
                let byte = row[x / per_byte];
                let shift = 8 - bit_depth * (((x % per_byte) as u8) + 1);
                let g = ((byte >> shift) & mask) * scale;
                out.extend_from_slice(&[g, g, g, 255]);
            }
        }
        (3, 1 | 2 | 4 | 8) => {
            let mask = ((1u16 << bit_depth) - 1) as u8;
            let per_byte = (8 / bit_depth) as usize;
            for x in 0..width {
                let idx = if bit_depth == 8 {
                    row[x] as usize
                } else {
                    let byte = row[x / per_byte];
                    let shift = 8 - bit_depth * (((x % per_byte) as u8) + 1);
                    ((byte >> shift) & mask) as usize
                };
                let rgb = palette.get(idx).copied().unwrap_or([0, 0, 0]);
                let a = trns.get(idx).copied().unwrap_or(255);
                out.extend_from_slice(&[rgb[0], rgb[1], rgb[2], a]);
            }
        }
        _ => {
            return Err(ImageDecodeError::InvalidHeader(
                "unsupported PNG bit_depth/color_type",
            ))
        }
    }
    Ok(())
}

// Pure-Rust Baseline JPEG (`SOF0`) Decoder (ITU-T T.81 / ISO/IEC 10918-1)

const ZIGZAG: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20,
    13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59,
    52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];

#[derive(Clone)]
struct HuffTable {
    /// 8-bit fast prefix lookup: `(bit_len, symbol)`. `bit_len == 0` means code > 8 bits.
    fast8: [(u8, u8); 256],
    max_code: [i32; 17],
    val_offset: [i32; 17],
    symbols: Vec<u8>,
}

impl Default for HuffTable {
    fn default() -> Self {
        Self {
            fast8: [(0, 0); 256],
            max_code: [-1; 17],
            val_offset: [0; 17],
            symbols: Vec::new(),
        }
    }
}

impl HuffTable {
    fn build(counts: &[u8; 16], syms: &[u8]) -> Self {
        let mut ht = Self {
            symbols: syms.to_vec(),
            ..Self::default()
        };
        let mut code = 0i32;
        let mut k = 0usize;
        for bits in 1..=16usize {
            let cnt = counts[bits - 1] as usize;
            if cnt == 0 {
                ht.max_code[bits] = -1;
            } else {
                ht.val_offset[bits] = (k as i32) - code;
                for _ in 0..cnt {
                    if bits <= 8 && k < syms.len() {
                        let pad = 8 - bits;
                        let prefix = (code as usize) << pad;
                        for fill in 0..(1usize << pad) {
                            ht.fast8[prefix | fill] = (bits as u8, syms[k]);
                        }
                    }
                    code += 1;
                    k += 1;
                }
                ht.max_code[bits] = code - 1;
            }
            code <<= 1;
        }
        ht
    }
}

#[derive(Clone, Copy, Default)]
struct JpegComp {
    id: u8,
    h_samp: u8,
    v_samp: u8,
    qt_id: u8,
    dc_id: u8,
    ac_id: u8,
}

struct JpegBitReader<'a> {
    data: &'a [u8],
    pos: usize,
    bit_buf: u32,
    bit_cnt: u8,
    hit_marker: u8,
}

impl<'a> JpegBitReader<'a> {
    fn new(data: &'a [u8], start: usize) -> Self {
        Self {
            data,
            pos: start,
            bit_buf: 0,
            bit_cnt: 0,
            hit_marker: 0,
        }
    }

    fn align_and_consume_restart(&mut self) {
        self.bit_buf = 0;
        self.bit_cnt = 0;
        if (0xD0..=0xD7).contains(&self.hit_marker) {
            self.hit_marker = 0;
            return;
        }
        while self.pos + 1 < self.data.len() {
            if self.data[self.pos] == 0xFF {
                let m = self.data[self.pos + 1];
                if (0xD0..=0xD7).contains(&m) {
                    self.pos += 2;
                    return;
                } else if m != 0x00 && m != 0xFF {
                    return;
                }
            }
            self.pos += 1;
        }
    }

    #[inline]
    fn ensure_bits(&mut self, need: u8) {
        while self.bit_cnt < need {
            if self.hit_marker != 0 || self.pos >= self.data.len() {
                self.bit_buf <<= 8;
                self.bit_cnt += 8;
                continue;
            }
            let b = self.data[self.pos];
            self.pos += 1;
            if b == 0xFF {
                while self.pos < self.data.len() && self.data[self.pos] == 0xFF {
                    self.pos += 1;
                }
                if self.pos >= self.data.len() {
                    self.hit_marker = 0xD9;
                    self.bit_buf <<= 8;
                    self.bit_cnt += 8;
                    continue;
                }
                let nxt = self.data[self.pos];
                if nxt == 0x00 {
                    self.pos += 1;
                    self.bit_buf = (self.bit_buf << 8) | 0xFF;
                    self.bit_cnt += 8;
                } else {
                    self.pos += 1;
                    self.hit_marker = nxt;
                    self.bit_buf <<= 8;
                    self.bit_cnt += 8;
                }
            } else {
                self.bit_buf = (self.bit_buf << 8) | (b as u32);
                self.bit_cnt += 8;
            }
        }
    }

    #[inline]
    fn peek_u8(&mut self) -> u8 {
        self.ensure_bits(8);
        ((self.bit_buf >> (self.bit_cnt - 8)) & 0xFF) as u8
    }

    #[inline]
    fn drop_bits(&mut self, n: u8) {
        self.bit_cnt -= n;
    }

    #[inline]
    fn read_bits(&mut self, n: u8) -> i32 {
        if n == 0 {
            return 0;
        }
        self.ensure_bits(n);
        let shift = self.bit_cnt - n;
        let val = (self.bit_buf >> shift) & ((1u32 << n) - 1);
        self.bit_cnt -= n;
        val as i32
    }

    #[inline]
    fn receive_extend(&mut self, ssss: u8) -> i32 {
        if ssss == 0 {
            return 0;
        }
        let v = self.read_bits(ssss);
        let vt = 1i32 << (ssss - 1);
        if v < vt {
            v - ((1i32 << ssss) - 1)
        } else {
            v
        }
    }

    #[inline]
    fn decode_huff(&mut self, ht: &HuffTable) -> Result<u8, ImageDecodeError> {
        let look = self.peek_u8();
        let (fast_len, fast_sym) = ht.fast8[look as usize];
        if fast_len > 0 {
            self.drop_bits(fast_len);
            return Ok(fast_sym);
        }
        let mut code = self.read_bits(8);
        for bits in 9..=16usize {
            code = (code << 1) | self.read_bits(1);
            if code <= ht.max_code[bits] {
                let idx = (code + ht.val_offset[bits]) as usize;
                return ht
                    .symbols
                    .get(idx)
                    .copied()
                    .ok_or(ImageDecodeError::InvalidHeader("bad Huffman symbol index"));
            }
        }
        Err(ImageDecodeError::InvalidHeader(
            "unmatched JPEG Huffman code",
        ))
    }
}

pub fn decode_jpeg(bytes: &[u8]) -> Result<DecodedImage, ImageDecodeError> {
    decode_jpeg_with_budget(bytes, &budget::PixelBudget::default())
}

pub fn decode_jpeg_with_budget(
    bytes: &[u8],
    pixel_budget: &budget::PixelBudget,
) -> Result<DecodedImage, ImageDecodeError> {
    if bytes.len() < 4 || bytes[0] != 0xFF || bytes[1] != 0xD8 {
        return Err(ImageDecodeError::InvalidHeader("missing JPEG SOI"));
    }

    let mut pos = 2usize;
    let mut qtables = [[1i32; 64]; 4];
    let mut dc_tables: [Option<HuffTable>; 4] = [None, None, None, None];
    let mut ac_tables: [Option<HuffTable>; 4] = [None, None, None, None];
    let mut comps = [JpegComp::default(); 4];
    let mut num_comps = 0usize;
    let mut width = 0u32;
    let mut height = 0u32;
    let mut restart_interval = 0u16;
    let mut sos_data_start = None;

    while pos + 2 <= bytes.len() {
        if bytes[pos] != 0xFF {
            pos += 1;
            continue;
        }
        while pos < bytes.len() && bytes[pos] == 0xFF {
            pos += 1;
        }
        if pos >= bytes.len() {
            break;
        }
        let marker = bytes[pos];
        pos += 1;
        if marker == 0xD9 || marker == 0x00 {
            break;
        }
        if (0xD0..=0xD8).contains(&marker) {
            continue;
        }
        if pos + 2 > bytes.len() {
            return Err(ImageDecodeError::TruncatedData);
        }
        let seg_len = u16::from_be_bytes([bytes[pos], bytes[pos + 1]]) as usize;
        if seg_len < 2 || pos + seg_len > bytes.len() {
            return Err(ImageDecodeError::TruncatedData);
        }
        let seg = &bytes[pos + 2..pos + seg_len];
        pos += seg_len;

        match marker {
            0xDB => {
                let mut sp = 0usize;
                while sp < seg.len() {
                    let pq_tq = seg[sp];
                    sp += 1;
                    let prec = pq_tq >> 4;
                    let tq = (pq_tq & 0x0F) as usize;
                    if tq >= 4 {
                        return Err(ImageDecodeError::InvalidHeader("DQT index >= 4"));
                    }
                    if prec == 0 {
                        if sp + 64 > seg.len() {
                            return Err(ImageDecodeError::TruncatedData);
                        }
                        for i in 0..64 {
                            qtables[tq][ZIGZAG[i]] = seg[sp + i] as i32;
                        }
                        sp += 64;
                    } else {
                        if sp + 128 > seg.len() {
                            return Err(ImageDecodeError::TruncatedData);
                        }
                        for i in 0..64 {
                            qtables[tq][ZIGZAG[i]] =
                                u16::from_be_bytes([seg[sp + i * 2], seg[sp + i * 2 + 1]]) as i32;
                        }
                        sp += 128;
                    }
                }
            }
            0xC0 | 0xC1 => {
                if seg.len() < 6 {
                    return Err(ImageDecodeError::InvalidHeader("short SOF0"));
                }
                height = u16::from_be_bytes([seg[1], seg[2]]) as u32;
                width = u16::from_be_bytes([seg[3], seg[4]]) as u32;
                pixel_budget.check_dimensions(width, height)?;
                num_comps = seg[5] as usize;
                if width == 0
                    || height == 0
                    || !(num_comps == 1 || num_comps == 3)
                    || (width as u64) * (height as u64) > MAX_IMAGE_PIXELS
                {
                    return Err(ImageDecodeError::InvalidHeader(
                        "unsupported SOF0 dimensions/channels",
                    ));
                }
                if seg.len() < 6 + num_comps * 3 {
                    return Err(ImageDecodeError::TruncatedData);
                }
                for (c, comp) in comps.iter_mut().enumerate().take(num_comps) {
                    let base = 6 + c * 3;
                    *comp = JpegComp {
                        id: seg[base],
                        h_samp: (seg[base + 1] >> 4).max(1),
                        v_samp: (seg[base + 1] & 0x0F).max(1),
                        qt_id: seg[base + 2].min(3),
                        dc_id: 0,
                        ac_id: 0,
                    };
                }
            }
            0xC2 => {
                return Err(ImageDecodeError::InvalidHeader(
                    "progressive SOF2 JPEG unsupported",
                ));
            }
            0xC4 => {
                let mut sp = 0usize;
                while sp + 17 <= seg.len() {
                    let tc_th = seg[sp];
                    sp += 1;
                    let tc = tc_th >> 4;
                    let th = (tc_th & 0x0F) as usize;
                    if th >= 4 {
                        return Err(ImageDecodeError::InvalidHeader("DHT index >= 4"));
                    }
                    let mut counts = [0u8; 16];
                    counts.copy_from_slice(&seg[sp..sp + 16]);
                    sp += 16;
                    let total_syms: usize = counts.iter().map(|&c| c as usize).sum();
                    if sp + total_syms > seg.len() {
                        return Err(ImageDecodeError::TruncatedData);
                    }
                    let ht = HuffTable::build(&counts, &seg[sp..sp + total_syms]);
                    sp += total_syms;
                    if tc == 0 {
                        dc_tables[th] = Some(ht);
                    } else {
                        ac_tables[th] = Some(ht);
                    }
                }
            }
            0xDD => {
                if seg.len() >= 2 {
                    restart_interval = u16::from_be_bytes([seg[0], seg[1]]);
                }
            }
            0xDA => {
                if seg.is_empty() {
                    return Err(ImageDecodeError::TruncatedData);
                }
                let ns = seg[0] as usize;
                if seg.len() < 1 + ns * 2 {
                    return Err(ImageDecodeError::TruncatedData);
                }
                for s in 0..ns {
                    let cid = seg[1 + s * 2];
                    let td_ta = seg[2 + s * 2];
                    for c in comps.iter_mut().take(num_comps) {
                        if c.id == cid {
                            c.dc_id = (td_ta >> 4).min(3);
                            c.ac_id = (td_ta & 0x0F).min(3);
                        }
                    }
                }
                sos_data_start = Some(pos);
                break;
            }
            _ => {}
        }
    }

    let scan_start = sos_data_start.ok_or(ImageDecodeError::InvalidHeader("missing JPEG SOS"))?;
    if num_comps == 0 {
        return Err(ImageDecodeError::InvalidHeader("missing JPEG SOF0"));
    }

    let max_h = comps[..num_comps]
        .iter()
        .map(|c| c.h_samp as u32)
        .max()
        .unwrap_or(1);
    let max_v = comps[..num_comps]
        .iter()
        .map(|c| c.v_samp as u32)
        .max()
        .unwrap_or(1);
    let mcu_w = max_h * 8;
    let mcu_h = max_v * 8;
    let mcus_x = width.div_ceil(mcu_w);
    let mcus_y = height.div_ceil(mcu_h);

    let mut reader = JpegBitReader::new(bytes, scan_start);
    let mut prev_dc = [0i32; 4];
    let mut rgba = vec![255u8; (width as usize) * (height as usize) * 4];
    let mut mcu_counter = 0u32;

    let mut comp_planes = vec![vec![128u8; (mcu_w * mcu_h) as usize]; num_comps];

    for my in 0..mcus_y {
        for mx in 0..mcus_x {
            if restart_interval > 0
                && mcu_counter > 0
                && mcu_counter.is_multiple_of(restart_interval as u32)
            {
                reader.align_and_consume_restart();
                prev_dc = [0; 4];
            }
            mcu_counter += 1;

            for c_idx in 0..num_comps {
                let comp = comps[c_idx];
                let dc_ht = dc_tables[comp.dc_id as usize]
                    .as_ref()
                    .ok_or(ImageDecodeError::InvalidHeader("missing DC Huffman table"))?;
                let ac_ht = ac_tables[comp.ac_id as usize]
                    .as_ref()
                    .ok_or(ImageDecodeError::InvalidHeader("missing AC Huffman table"))?;
                let qt = &qtables[comp.qt_id as usize];

                let scale_x = (max_h / (comp.h_samp as u32)).max(1) as usize;
                let scale_y = (max_v / (comp.v_samp as u32)).max(1) as usize;

                for by in 0..comp.v_samp as usize {
                    for bx in 0..comp.h_samp as usize {
                        let mut coeffs = [0i32; 64];
                        let ssss = reader.decode_huff(dc_ht)?;
                        let diff = reader.receive_extend(ssss & 0x0F);
                        prev_dc[c_idx] += diff;
                        coeffs[0] = prev_dc[c_idx] * qt[0];

                        let mut k = 1usize;
                        while k < 64 {
                            let rs = reader.decode_huff(ac_ht)?;
                            let rrrr = (rs >> 4) as usize;
                            let s = rs & 0x0F;
                            if s == 0 {
                                if rrrr == 15 {
                                    k += 16;
                                    continue;
                                } else {
                                    break;
                                }
                            }
                            k += rrrr;
                            if k >= 64 {
                                break;
                            }
                            let ac_val = reader.receive_extend(s);
                            let pos_2d = ZIGZAG[k];
                            coeffs[pos_2d] = ac_val * qt[pos_2d];
                            k += 1;
                        }

                        let mut spatial = [0u8; 64];
                        idct_8x8_fixed(&coeffs, &mut spatial);

                        for py in 0..8usize {
                            for px in 0..8usize {
                                let sample = spatial[py * 8 + px];
                                for uy in 0..scale_y {
                                    let dst_y = (by * 8 + py) * scale_y + uy;
                                    for ux in 0..scale_x {
                                        let dst_x = (bx * 8 + px) * scale_x + ux;
                                        comp_planes[c_idx][dst_y * (mcu_w as usize) + dst_x] =
                                            sample;
                                    }
                                }
                            }
                        }
                    }
                }
            }

            let base_x = mx * mcu_w;
            let base_y = my * mcu_h;
            for ly in 0..mcu_h {
                let gy = base_y + ly;
                if gy >= height {
                    break;
                }
                for lx in 0..mcu_w {
                    let gx = base_x + lx;
                    if gx >= width {
                        break;
                    }
                    let m_off = (ly * mcu_w + lx) as usize;
                    let dst = ((gy * width + gx) as usize) * 4;
                    if num_comps == 1 {
                        let y = comp_planes[0][m_off];
                        rgba[dst] = y;
                        rgba[dst + 1] = y;
                        rgba[dst + 2] = y;
                        rgba[dst + 3] = 255;
                    } else {
                        let y = comp_planes[0][m_off] as i32;
                        let cb = (comp_planes[1][m_off] as i32) - 128;
                        let cr = (comp_planes[2][m_off] as i32) - 128;
                        let r = (y + ((91881 * cr + 32768) >> 16)).clamp(0, 255) as u8;
                        let g = (y - ((22554 * cb + 46802 * cr + 32768) >> 16)).clamp(0, 255) as u8;
                        let b = (y + ((116130 * cb + 32768) >> 16)).clamp(0, 255) as u8;
                        rgba[dst] = r;
                        rgba[dst + 1] = g;
                        rgba[dst + 2] = b;
                        rgba[dst + 3] = 255;
                    }
                }
            }
        }
    }

    Ok(DecodedImage {
        width,
        height,
        rgba,
    })
}

/// Exact 8x8 2D Inverse DCT using precomputed fixed-point (`Q13` = `8192`) cosine basis matrix.
/// Fast-paths all-DC blocks in `O(1)`!
fn idct_8x8_fixed(coeffs: &[i32; 64], out: &mut [u8; 64]) {
    if coeffs[1..].iter().all(|&c| c == 0) {
        let dc = (((coeffs[0] + 4) >> 3) + 128).clamp(0, 255) as u8;
        out.fill(dc);
        return;
    }

    const BASIS_Q13: [[i64; 8]; 8] = [
        [2896, 2896, 2896, 2896, 2896, 2896, 2896, 2896],
        [4017, 3406, 2276, 799, -799, -2276, -3406, -4017],
        [3784, 1567, -1567, -3784, -3784, -1567, 1567, 3784],
        [3406, -799, -4017, -2276, 2276, 4017, 799, -3406],
        [2896, -2896, -2896, 2896, 2896, -2896, -2896, 2896],
        [2276, -4017, 799, 3406, -3406, -799, 4017, -2276],
        [1567, -3784, 3784, -1567, -1567, 3784, -3784, 1567],
        [799, -2276, 3406, -4017, 4017, -3406, 2276, -799],
    ];

    let mut tmp = [[0i64; 8]; 8];
    for y in 0..8 {
        let row = &coeffs[y * 8..y * 8 + 8];
        for x in 0..8 {
            let mut s = 0i64;
            for u in 0..8 {
                let c = row[u] as i64;
                if c != 0 {
                    s += c * BASIS_Q13[u][x];
                }
            }
            tmp[y][x] = s;
        }
    }

    for x in 0..8 {
        for y in 0..8 {
            let mut s = 0i64;
            for v in 0..8 {
                s += tmp[v][x] * BASIS_Q13[v][y];
            }
            let sample = ((s + (1i64 << 25)) >> 26) + 128;
            out[y * 8 + x] = sample.clamp(0, 255) as u8;
        }
    }
}

impl DecodedImage {
    pub fn inspect_and_orient(
        raw_file_bytes: &[u8],
        img: &DecodedImage,
    ) -> (crate::color_quant_exif::ImagePhysicalMetadata, DecodedImage) {
        let meta = crate::color_quant_exif::inspect_physical_metadata(raw_file_bytes);
        let oriented = crate::color_quant_exif::apply_exif_orientation(img, meta.exif_orientation);
        (meta, oriented)
    }
}

fn is_progressive_or_cmyk_jpeg(bytes: &[u8]) -> bool {
    let mut pos = 2usize;
    while pos + 4 <= bytes.len() {
        if bytes[pos] != 0xFF {
            pos += 1;
            continue;
        }
        while pos < bytes.len() && bytes[pos] == 0xFF {
            pos += 1;
        }
        if pos >= bytes.len() {
            break;
        }
        let m = bytes[pos];
        pos += 1;
        if m == 0xD9 || m == 0xDA {
            break;
        }
        if (0xD0..=0xD8).contains(&m) || m == 0x01 {
            continue;
        }
        if pos + 2 > bytes.len() {
            break;
        }
        let len = u16::from_be_bytes([bytes[pos], bytes[pos + 1]]) as usize;
        if len < 2 || pos + len > bytes.len() {
            break;
        }
        if m == 0xC2 || m == 0xC1 {
            return true;
        }
        if m == 0xC0 && len >= 8 && bytes[pos + 7] == 4 {
            return true;
        }
        pos += len;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use docx4_flate::crc32_ieee;

    fn write_test_png_rgba_paeth(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
        let row_bytes = (w as usize) * 4;
        let mut raw = Vec::with_capacity((row_bytes + 1) * (h as usize));
        let mut prev = vec![0u8; row_bytes];
        for y in 0..h as usize {
            raw.push(4u8); // Paeth filter!
            let cur = &rgba[y * row_bytes..(y + 1) * row_bytes];
            for i in 0..row_bytes {
                let a = if i >= 4 { cur[i - 4] } else { 0 };
                let b = prev[i];
                let c = if i >= 4 { prev[i - 4] } else { 0 };
                raw.push(cur[i].wrapping_sub(paeth_predictor(a, b, c)));
            }
            prev.copy_from_slice(cur);
        }
        let z = zlib_ffi::deflate_zlib(&raw, 6).unwrap();
        let mut png = Vec::from(&b"\x89PNG\r\n\x1a\n"[..]);
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&w.to_be_bytes());
        ihdr.extend_from_slice(&h.to_be_bytes());
        ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
        for (tag, data) in [
            (b"IHDR", ihdr.as_slice()),
            (b"IDAT", z.as_slice()),
            (b"IEND", &[][..]),
        ] {
            png.extend_from_slice(&(data.len() as u32).to_be_bytes());
            let s = png.len();
            png.extend_from_slice(tag);
            png.extend_from_slice(data);
            let crc = crc32_ieee(&png[s..]);
            png.extend_from_slice(&crc.to_be_bytes());
        }
        png
    }

    #[test]
    fn png_paeth_filter_roundtrips_pixel_for_pixel_and_resamples() {
        let mut pixels = Vec::with_capacity(16 * 16 * 4);
        for y in 0..16u8 {
            for x in 0..16u8 {
                pixels.extend_from_slice(&[x * 15, y * 15, (x ^ y) * 12, 255]);
            }
        }
        let png = write_test_png_rgba_paeth(16, 16, &pixels);
        let decoded = DecodedImage::decode_auto(&png).unwrap();
        assert_eq!(decoded.width, 16);
        assert_eq!(decoded.height, 16);
        assert_eq!(decoded.rgba, pixels);

        let down = decoded.resample(8, 8);
        assert_eq!((down.width, down.height), (8, 8));
        let up = decoded.resample(24, 24);
        assert_eq!((up.width, up.height), (24, 24));
    }
}
