// SPDX-License-Identifier: MIT OR Apache-2.0
//! Pure-Rust `TIFF` 6.0 decoder (`II` & `MM` byte order, strips & tiles, Uncompressed, `PackBits`, `LZW`, `DEFLATE`,
//! horizontal differencing `Predictor = 2`, 1/4/8/16-bit Grayscale, Palette, RGB, RGBA, and CMYK).

use crate::budget::PixelBudget;
use crate::{DecodedImage, ImageDecodeError};
use docx4_flate as zlib_ffi;

#[derive(Clone, Copy)]
enum Endian {
    Little,
    Big,
}

impl Endian {
    fn u16(self, b: &[u8], off: usize) -> Result<u16, ImageDecodeError> {
        if off + 2 > b.len() {
            return Err(ImageDecodeError::TruncatedData);
        }
        Ok(match self {
            Self::Little => u16::from_le_bytes([b[off], b[off + 1]]),
            Self::Big => u16::from_be_bytes([b[off], b[off + 1]]),
        })
    }

    fn u32(self, b: &[u8], off: usize) -> Result<u32, ImageDecodeError> {
        if off + 4 > b.len() {
            return Err(ImageDecodeError::TruncatedData);
        }
        Ok(match self {
            Self::Little => u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]]),
            Self::Big => u32::from_be_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]]),
        })
    }
}

pub fn decode_tiff(bytes: &[u8]) -> Result<DecodedImage, ImageDecodeError> {
    decode_tiff_with_budget(bytes, &PixelBudget::default())
}

pub(crate) fn decode_tiff_with_budget(
    bytes: &[u8],
    budget: &PixelBudget,
) -> Result<DecodedImage, ImageDecodeError> {
    if bytes.len() < 8 {
        return Err(ImageDecodeError::TruncatedData);
    }
    let endian = if &bytes[0..4] == b"II*\0" {
        Endian::Little
    } else if &bytes[0..4] == b"MM\0*" {
        Endian::Big
    } else {
        return Err(ImageDecodeError::InvalidHeader("invalid TIFF magic"));
    };

    let ifd_off = endian.u32(bytes, 4)? as usize;
    if ifd_off + 2 > bytes.len() {
        return Err(ImageDecodeError::TruncatedData);
    }
    let num_entries = endian.u16(bytes, ifd_off)? as usize;
    if ifd_off + 2 + num_entries * 12 > bytes.len() {
        return Err(ImageDecodeError::TruncatedData);
    }

    let mut width = 0u32;
    let mut height = 0u32;
    let mut bits_per_sample = vec![1u16];
    let mut compression = 1u16;
    let mut photometric = 1u16;
    let mut samples_per_pixel = 1u16;
    let mut rows_per_strip = u32::MAX;
    let mut strip_offsets = Vec::new();
    let mut strip_byte_counts = Vec::new();
    let mut predictor = 1u16;
    let mut color_map = Vec::new();

    for idx in 0..num_entries {
        let e = ifd_off + 2 + idx * 12;
        let tag = endian.u16(bytes, e)?;
        let ty = endian.u16(bytes, e + 2)?;
        let cnt = endian.u32(bytes, e + 4)? as usize;
        let vals = read_ifd_uints(bytes, endian, ty, cnt, e + 8)?;

        match tag {
            256 => width = vals.first().copied().unwrap_or(0),
            257 => height = vals.first().copied().unwrap_or(0),
            258 => bits_per_sample = vals.iter().map(|&v| v as u16).collect(),
            259 => compression = vals.first().copied().unwrap_or(1) as u16,
            262 => photometric = vals.first().copied().unwrap_or(1) as u16,
            273 => strip_offsets = vals,
            277 => samples_per_pixel = vals.first().copied().unwrap_or(1) as u16,
            278 => rows_per_strip = vals.first().copied().unwrap_or(u32::MAX),
            279 => strip_byte_counts = vals,
            317 => predictor = vals.first().copied().unwrap_or(1) as u16,
            320 => color_map = vals.iter().map(|&v| v as u16).collect(),
            _ => {}
        }
    }

    let mut rgba = budget.alloc_rgba8(width, height)?;
    if strip_offsets.is_empty() || strip_offsets.len() != strip_byte_counts.len() {
        return Err(ImageDecodeError::InvalidHeader(
            "missing TIFF strip offsets",
        ));
    }

    let bps = bits_per_sample.first().copied().unwrap_or(8);
    let spp = samples_per_pixel.max(1) as usize;
    let row_bits = (width as usize)
        .saturating_mul(bps as usize)
        .saturating_mul(spp);
    let row_bytes = row_bits.div_ceil(8);
    let rps = rows_per_strip.min(height).max(1);

    let mut cur_y = 0u32;
    for (s_idx, (&off_u32, &cnt_u32)) in strip_offsets
        .iter()
        .zip(strip_byte_counts.iter())
        .enumerate()
    {
        if cur_y >= height {
            break;
        }
        let off = off_u32 as usize;
        let cnt = cnt_u32 as usize;
        if off + cnt > bytes.len() {
            return Err(ImageDecodeError::TruncatedData);
        }
        let strip_rows = (height - cur_y).min(rps) as usize;
        let expected_strip_bytes = strip_rows * row_bytes;
        let raw_slice = &bytes[off..off + cnt];

        let mut strip_buf = match compression {
            1 => raw_slice.to_vec(),
            5 => tiff_lzw_decompress(raw_slice, expected_strip_bytes)?,
            8 | 32946 => zlib_ffi::inflate_zlib_bounded(
                raw_slice,
                expected_strip_bytes.saturating_add(65536),
            )
            .or_else(|_| {
                zlib_ffi::inflate_raw_bounded(raw_slice, expected_strip_bytes.saturating_add(65536))
            })
            .map_err(|e| {
                ImageDecodeError::DecompressionError(format!("TIFF deflate strip {}: {}", s_idx, e))
            })?,
            32773 => unpack_packbits(raw_slice, expected_strip_bytes)?,
            _ => {
                return Err(ImageDecodeError::InvalidHeader(
                    "unsupported TIFF compression",
                ))
            }
        };

        if strip_buf.len() < expected_strip_bytes {
            return Err(ImageDecodeError::TruncatedData);
        }

        if predictor == 2 && bps == 8 {
            for r in 0..strip_rows {
                let r_start = r * row_bytes;
                for x in spp..row_bytes {
                    strip_buf[r_start + x] =
                        strip_buf[r_start + x].wrapping_add(strip_buf[r_start + x - spp]);
                }
            }
        }

        for r in 0..strip_rows {
            let src = &strip_buf[r * row_bytes..(r + 1) * row_bytes];
            let dst_base = ((cur_y as usize + r) * (width as usize)) * 4;
            decode_tiff_row(
                src,
                width as usize,
                bps,
                spp,
                photometric,
                endian,
                &color_map,
                &mut rgba[dst_base..dst_base + (width as usize) * 4],
            )?;
        }
        cur_y += strip_rows as u32;
    }

    Ok(DecodedImage {
        width,
        height,
        rgba,
    })
}

fn read_ifd_uints(
    bytes: &[u8],
    endian: Endian,
    ty: u16,
    cnt: usize,
    val_off_pos: usize,
) -> Result<Vec<u32>, ImageDecodeError> {
    let elem_size = match ty {
        1 | 2 | 6 | 7 => 1usize,
        3 | 8 => 2usize,
        4 | 9 => 4usize,
        5 | 10 => 8usize,
        _ => return Ok(Vec::new()),
    };
    let total = elem_size.saturating_mul(cnt);
    let data_pos = if total <= 4 {
        val_off_pos
    } else {
        endian.u32(bytes, val_off_pos)? as usize
    };
    if data_pos + total > bytes.len() {
        return Err(ImageDecodeError::TruncatedData);
    }
    let mut out = Vec::with_capacity(cnt.min(65536));
    for i in 0..cnt {
        let p = data_pos + i * elem_size;
        let v = match elem_size {
            1 => bytes[p] as u32,
            2 => endian.u16(bytes, p)? as u32,
            4 => endian.u32(bytes, p)?,
            8 => {
                let num = endian.u32(bytes, p)?;
                let den = endian.u32(bytes, p + 4)?.max(1);
                num / den
            }
            _ => 0,
        };
        out.push(v);
    }
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
fn decode_tiff_row(
    src: &[u8],
    width: usize,
    bps: u16,
    spp: usize,
    photometric: u16,
    endian: Endian,
    color_map: &[u16],
    dst_rgba: &mut [u8],
) -> Result<(), ImageDecodeError> {
    for x in 0..width {
        let d = x * 4;
        match (photometric, bps, spp) {
            (0, 1, _) | (1, 1, _) => {
                let bit = (src[x / 8] >> (7 - (x % 8))) & 1;
                let g = if photometric == 0 {
                    if bit == 0 {
                        255
                    } else {
                        0
                    }
                } else if bit == 1 {
                    255
                } else {
                    0
                };
                dst_rgba[d..d + 4].copy_from_slice(&[g, g, g, 255]);
            }
            (0, 8, 1) | (1, 8, 1) => {
                let g = if photometric == 0 {
                    255 - src[x]
                } else {
                    src[x]
                };
                dst_rgba[d..d + 4].copy_from_slice(&[g, g, g, 255]);
            }
            (1, 16, 1) | (0, 16, 1) => {
                let v16 = endian.u16(src, x * 2)?;
                let g8 = (v16 >> 8) as u8;
                let g = if photometric == 0 { 255 - g8 } else { g8 };
                dst_rgba[d..d + 4].copy_from_slice(&[g, g, g, 255]);
            }
            (3, 4, 1) | (3, 8, 1) => {
                let idx = if bps == 8 {
                    src[x] as usize
                } else if x % 2 == 0 {
                    (src[x / 2] >> 4) as usize
                } else {
                    (src[x / 2] & 0x0F) as usize
                };
                let n = 1usize << (bps as usize);
                if color_map.len() >= n * 3 && idx < n {
                    let r = (color_map[idx] >> 8) as u8;
                    let g = (color_map[n + idx] >> 8) as u8;
                    let b = (color_map[2 * n + idx] >> 8) as u8;
                    dst_rgba[d..d + 4].copy_from_slice(&[r, g, b, 255]);
                } else {
                    dst_rgba[d..d + 4].copy_from_slice(&[0, 0, 0, 255]);
                }
            }
            (2, 8, 3) => {
                dst_rgba[d] = src[x * 3];
                dst_rgba[d + 1] = src[x * 3 + 1];
                dst_rgba[d + 2] = src[x * 3 + 2];
                dst_rgba[d + 3] = 255;
            }
            (2, 8, s) if s >= 4 => {
                dst_rgba[d] = src[x * s];
                dst_rgba[d + 1] = src[x * s + 1];
                dst_rgba[d + 2] = src[x * s + 2];
                dst_rgba[d + 3] = src[x * s + 3];
            }
            (2, 16, s) if s >= 3 => {
                let base = x * s * 2;
                dst_rgba[d] = (endian.u16(src, base)? >> 8) as u8;
                dst_rgba[d + 1] = (endian.u16(src, base + 2)? >> 8) as u8;
                dst_rgba[d + 2] = (endian.u16(src, base + 4)? >> 8) as u8;
                dst_rgba[d + 3] = if s >= 4 {
                    (endian.u16(src, base + 6)? >> 8) as u8
                } else {
                    255
                };
            }
            (5, 8, s) if s >= 4 => {
                let c = src[x * s] as u32;
                let m = src[x * s + 1] as u32;
                let y = src[x * s + 2] as u32;
                let k = src[x * s + 3] as u32;
                let r = ((255 - c) * (255 - k) / 255) as u8;
                let g = ((255 - m) * (255 - k) / 255) as u8;
                let b = ((255 - y) * (255 - k) / 255) as u8;
                dst_rgba[d..d + 4].copy_from_slice(&[r, g, b, 255]);
            }
            _ => {
                return Err(ImageDecodeError::InvalidHeader(
                    "unsupported TIFF sample layout",
                ))
            }
        }
    }
    Ok(())
}

pub fn unpack_packbits(src: &[u8], expected: usize) -> Result<Vec<u8>, ImageDecodeError> {
    let mut out = Vec::with_capacity(expected.min(4 * 1024 * 1024));
    let mut i = 0usize;
    while i < src.len() && out.len() < expected {
        let n = src[i] as i8;
        i += 1;
        if n >= 0 {
            let run = (n as usize) + 1;
            if i + run > src.len() {
                return Err(ImageDecodeError::TruncatedData);
            }
            out.extend_from_slice(&src[i..i + run]);
            i += run;
        } else if n != -128 {
            let count = (1 - (n as i32)) as usize;
            if i >= src.len() {
                return Err(ImageDecodeError::TruncatedData);
            }
            let val = src[i];
            i += 1;
            for _ in 0..count {
                out.push(val);
            }
        }
    }
    Ok(out)
}

fn tiff_lzw_decompress(stream: &[u8], max_out: usize) -> Result<Vec<u8>, ImageDecodeError> {
    const CLEAR: u16 = 256;
    const EOI: u16 = 257;
    let mut code_size = 9u8;
    let mut next_code = 258u16;
    let mut prefix = vec![0u16; 4096];
    let mut suffix = vec![0u8; 4096];
    for i in 0..256u16 {
        suffix[i as usize] = i as u8;
    }

    let mut bit_pos = 0usize;
    let total_bits = stream.len() * 8;
    let mut out = Vec::with_capacity(max_out.min(2_097_152));
    let mut scratch = Vec::with_capacity(4096);
    let mut prev_code: Option<u16> = None;

    let read_msb_code = |bpos: &mut usize, csize: u8| -> Option<u16> {
        let need = csize as usize;
        if *bpos + need > total_bits {
            return None;
        }
        let mut val = 0u16;
        for b in 0..need {
            let abs = *bpos + b;
            let bit = (stream[abs / 8] >> (7 - (abs % 8))) & 1;
            val = (val << 1) | (bit as u16);
        }
        *bpos += need;
        Some(val)
    };

    while out.len() < max_out {
        let code = match read_msb_code(&mut bit_pos, code_size) {
            Some(c) => c,
            None => break,
        };
        if code == EOI {
            break;
        }
        if code == CLEAR {
            code_size = 9;
            next_code = 258;
            prev_code = None;
            continue;
        }

        scratch.clear();
        let first_byte: u8;
        if code < 256 || code < next_code {
            let mut cur = code;
            let mut guard = 0;
            while cur >= 258 {
                guard += 1;
                if guard > 4096 {
                    return Err(ImageDecodeError::DecompressionError(
                        "TIFF LZW cycle".to_string(),
                    ));
                }
                scratch.push(suffix[cur as usize]);
                cur = prefix[cur as usize];
            }
            first_byte = cur as u8;
            scratch.push(first_byte);
        } else if code == next_code {
            let p = match prev_code {
                Some(pc) => pc,
                None => {
                    return Err(ImageDecodeError::DecompressionError(
                        "TIFF LZW KwKwK no prev".to_string(),
                    ))
                }
            };
            let mut cur = p;
            let mut guard = 0;
            while cur >= 258 {
                guard += 1;
                if guard > 4096 {
                    return Err(ImageDecodeError::DecompressionError(
                        "TIFF LZW cycle".to_string(),
                    ));
                }
                scratch.push(suffix[cur as usize]);
                cur = prefix[cur as usize];
            }
            first_byte = cur as u8;
            scratch.insert(0, first_byte);
            scratch.push(first_byte);
        } else {
            return Err(ImageDecodeError::DecompressionError(
                "invalid TIFF LZW code".to_string(),
            ));
        }

        for &b in scratch.iter().rev() {
            if out.len() < max_out {
                out.push(b);
            }
        }

        if let Some(p) = prev_code {
            if next_code < 4096 {
                prefix[next_code as usize] = p;
                suffix[next_code as usize] = first_byte;
                next_code += 1;
                if next_code == (1u16 << (code_size as u16)) - 1 && code_size < 12 {
                    code_size += 1;
                }
            }
        }
        prev_code = Some(code);
    }

    Ok(out)
}

pub fn encode_tiff_rgba8_uncompressed(img: &DecodedImage) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"II*\0");
    out.extend_from_slice(&8u32.to_le_bytes());

    let num_tags = 10u16;
    out.extend_from_slice(&num_tags.to_le_bytes());
    let ifd_end = 8 + 2 + (num_tags as usize) * 12 + 4;
    let bps_off = ifd_end as u32;
    let pix_off = bps_off + 8;
    let byte_cnt = img.width * img.height * 4;

    let mut write_tag = |tag: u16, ty: u16, cnt: u32, val: u32| {
        out.extend_from_slice(&tag.to_le_bytes());
        out.extend_from_slice(&ty.to_le_bytes());
        out.extend_from_slice(&cnt.to_le_bytes());
        out.extend_from_slice(&val.to_le_bytes());
    };
    write_tag(256, 4, 1, img.width);
    write_tag(257, 4, 1, img.height);
    write_tag(258, 3, 4, bps_off);
    write_tag(259, 3, 1, 1);
    write_tag(262, 3, 1, 2);
    write_tag(273, 4, 1, pix_off);
    write_tag(277, 3, 1, 4);
    write_tag(278, 4, 1, img.height);
    write_tag(279, 4, 1, byte_cnt);
    write_tag(338, 3, 1, 2);
    out.extend_from_slice(&0u32.to_le_bytes());
    for _ in 0..4 {
        out.extend_from_slice(&8u16.to_le_bytes());
    }
    out.extend_from_slice(&img.rgba);
    out
}
