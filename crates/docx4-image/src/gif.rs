// SPDX-License-Identifier: MIT OR Apache-2.0
//! Pure-Rust `GIF87a` and `GIF89a` variable-width LZW decoder (with GCE transparency and 4-pass interlace)
//! and uncompressed/clear-code GIF89a test/thumbnail encoder.

use crate::budget::PixelBudget;
use crate::{DecodedImage, ImageDecodeError};

pub fn decode_gif(bytes: &[u8]) -> Result<DecodedImage, ImageDecodeError> {
    decode_gif_with_budget(bytes, &PixelBudget::default())
}

pub fn decode_gif_with_budget(
    bytes: &[u8],
    budget: &PixelBudget,
) -> Result<DecodedImage, ImageDecodeError> {
    if bytes.len() < 13 || (&bytes[0..6] != b"GIF87a" && &bytes[0..6] != b"GIF89a") {
        return Err(ImageDecodeError::InvalidHeader(
            "missing GIF87a/GIF89a signature",
        ));
    }
    let screen_w = u16::from_le_bytes([bytes[6], bytes[7]]) as u32;
    let screen_h = u16::from_le_bytes([bytes[8], bytes[9]]) as u32;
    let packed = bytes[10];
    let has_gct = (packed & 0x80) != 0;
    let gct_len = 1usize << ((packed & 0x07) as usize + 1);
    let mut pos = 13usize;

    let mut gct = Vec::new();
    if has_gct {
        if pos + gct_len * 3 > bytes.len() {
            return Err(ImageDecodeError::TruncatedData);
        }
        gct.reserve(gct_len);
        for i in 0..gct_len {
            let off = pos + i * 3;
            gct.push([bytes[off], bytes[off + 1], bytes[off + 2], 255]);
        }
        pos += gct_len * 3;
    }

    let mut canvas = budget.alloc_rgba8(screen_w, screen_h)?;
    let mut transparent_idx: Option<u8> = None;
    let mut decoded_frame = false;

    while pos < bytes.len() {
        let introducer = bytes[pos];
        pos += 1;
        match introducer {
            0x3B => break,
            0x21 => {
                if pos >= bytes.len() {
                    return Err(ImageDecodeError::TruncatedData);
                }
                let label = bytes[pos];
                pos += 1;
                if label == 0xF9 {
                    if pos >= bytes.len() {
                        return Err(ImageDecodeError::TruncatedData);
                    }
                    let blk_len = bytes[pos] as usize;
                    pos += 1;
                    if blk_len >= 4 && pos + blk_len <= bytes.len() {
                        let gce_packed = bytes[pos];
                        let t_idx = bytes[pos + 3];
                        if (gce_packed & 0x01) != 0 {
                            transparent_idx = Some(t_idx);
                        } else {
                            transparent_idx = None;
                        }
                    }
                    pos += blk_len;
                    while pos < bytes.len() {
                        let sub = bytes[pos] as usize;
                        pos += 1;
                        if sub == 0 {
                            break;
                        }
                        pos = pos.saturating_add(sub);
                    }
                } else {
                    while pos < bytes.len() {
                        let sub = bytes[pos] as usize;
                        pos += 1;
                        if sub == 0 {
                            break;
                        }
                        if pos + sub > bytes.len() {
                            return Err(ImageDecodeError::TruncatedData);
                        }
                        pos += sub;
                    }
                }
            }
            0x2C => {
                if pos + 9 > bytes.len() {
                    return Err(ImageDecodeError::TruncatedData);
                }
                let left = u16::from_le_bytes([bytes[pos], bytes[pos + 1]]) as u32;
                let top = u16::from_le_bytes([bytes[pos + 2], bytes[pos + 3]]) as u32;
                let fw = u16::from_le_bytes([bytes[pos + 4], bytes[pos + 5]]) as u32;
                let fh = u16::from_le_bytes([bytes[pos + 6], bytes[pos + 7]]) as u32;
                let img_packed = bytes[pos + 8];
                pos += 9;

                let has_lct = (img_packed & 0x80) != 0;
                let interlaced = (img_packed & 0x40) != 0;
                let lct_len = 1usize << ((img_packed & 0x07) as usize + 1);
                let mut lct = Vec::new();
                if has_lct {
                    if pos + lct_len * 3 > bytes.len() {
                        return Err(ImageDecodeError::TruncatedData);
                    }
                    lct.reserve(lct_len);
                    for i in 0..lct_len {
                        let off = pos + i * 3;
                        lct.push([bytes[off], bytes[off + 1], bytes[off + 2], 255]);
                    }
                    pos += lct_len * 3;
                }
                let palette = if has_lct { &lct } else { &gct };

                if pos >= bytes.len() {
                    return Err(ImageDecodeError::TruncatedData);
                }
                let min_code_size = bytes[pos];
                pos += 1;
                if !(2..=11).contains(&min_code_size) {
                    return Err(ImageDecodeError::InvalidHeader(
                        "invalid GIF LZW minimum code size",
                    ));
                }

                let mut lzw_stream = Vec::new();
                while pos < bytes.len() {
                    let sub_len = bytes[pos] as usize;
                    pos += 1;
                    if sub_len == 0 {
                        break;
                    }
                    if pos + sub_len > bytes.len() {
                        return Err(ImageDecodeError::TruncatedData);
                    }
                    lzw_stream.extend_from_slice(&bytes[pos..pos + sub_len]);
                    pos += sub_len;
                }

                let expected_pixels = (fw as usize).saturating_mul(fh as usize);
                if expected_pixels > (budget.max_raster_pixels as usize) {
                    return Err(ImageDecodeError::DimensionsTooLarge {
                        width: fw,
                        height: fh,
                    });
                }
                let indices = gif_lzw_decompress(&lzw_stream, min_code_size, expected_pixels)?;
                paint_gif_frame(
                    &mut canvas,
                    screen_w,
                    screen_h,
                    left,
                    top,
                    fw,
                    fh,
                    interlaced,
                    transparent_idx,
                    palette,
                    &indices,
                );
                decoded_frame = true;
                break;
            }
            0x00 => {}
            _ => {
                return Err(ImageDecodeError::InvalidHeader(
                    "unknown GIF block introducer",
                ))
            }
        }
    }

    if !decoded_frame {
        return Err(ImageDecodeError::InvalidHeader(
            "GIF contains no image descriptor",
        ));
    }

    Ok(DecodedImage {
        width: screen_w,
        height: screen_h,
        rgba: canvas,
    })
}

#[allow(clippy::too_many_arguments)]
fn paint_gif_frame(
    canvas: &mut [u8],
    screen_w: u32,
    screen_h: u32,
    left: u32,
    top: u32,
    fw: u32,
    fh: u32,
    interlaced: bool,
    transparent_idx: Option<u8>,
    palette: &[[u8; 4]],
    indices: &[u8],
) {
    let mut row_map = Vec::with_capacity(fh as usize);
    if interlaced {
        for &(start, step) in &[(0u32, 8u32), (4, 8), (2, 4), (1, 2)] {
            let mut y = start;
            while y < fh {
                row_map.push(y);
                y += step;
            }
        }
    } else {
        for y in 0..fh {
            row_map.push(y);
        }
    }

    for (src_row_idx, &dst_rel_y) in row_map.iter().enumerate() {
        let sy = top + dst_rel_y;
        if sy >= screen_h {
            continue;
        }
        let row_start = src_row_idx * (fw as usize);
        for fx in 0..fw {
            let sx = left + fx;
            if sx >= screen_w {
                continue;
            }
            let p_idx = row_start + (fx as usize);
            if p_idx >= indices.len() {
                break;
            }
            let idx = indices[p_idx];
            if Some(idx) == transparent_idx {
                continue;
            }
            let color = palette.get(idx as usize).copied().unwrap_or([0, 0, 0, 255]);
            let dst_off = ((sy * screen_w + sx) as usize) * 4;
            canvas[dst_off..dst_off + 4].copy_from_slice(&color);
        }
    }
}

fn gif_lzw_decompress(
    stream: &[u8],
    min_code_size: u8,
    max_out: usize,
) -> Result<Vec<u8>, ImageDecodeError> {
    let clear_code = 1u16 << (min_code_size as u16);
    let end_code = clear_code + 1;
    let mut code_size = min_code_size + 1;
    let mut next_code = end_code + 1;

    let mut prefix = vec![0u16; 4096];
    let mut suffix = vec![0u8; 4096];
    for i in 0..clear_code {
        suffix[i as usize] = i as u8;
    }

    let mut bit_pos = 0usize;
    let total_bits = stream.len() * 8;
    let mut out = Vec::with_capacity(max_out.min(1_048_576));
    let mut scratch = Vec::with_capacity(4096);
    let mut prev_code: Option<u16> = None;

    let read_code = |bpos: &mut usize, csize: u8| -> Option<u16> {
        let need = csize as usize;
        if *bpos + need > total_bits {
            return None;
        }
        let mut val = 0u16;
        for b in 0..need {
            let abs = *bpos + b;
            let bit = (stream[abs / 8] >> (abs % 8)) & 1;
            val |= (bit as u16) << b;
        }
        *bpos += need;
        Some(val)
    };

    while out.len() < max_out {
        let code = match read_code(&mut bit_pos, code_size) {
            Some(c) => c,
            None => break,
        };
        if code == clear_code {
            code_size = min_code_size + 1;
            next_code = end_code + 1;
            prev_code = None;
            continue;
        }
        if code == end_code {
            break;
        }

        scratch.clear();
        let first_byte: u8;
        if (code < clear_code) || (code < next_code) {
            let mut cur = code;
            let mut guard = 0usize;
            while cur >= clear_code {
                guard += 1;
                if guard > 4096 {
                    return Err(ImageDecodeError::DecompressionError(
                        "GIF LZW cycle".to_string(),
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
                        "KwKwK without prev".to_string(),
                    ))
                }
            };
            let mut cur = p;
            let mut guard = 0usize;
            while cur >= clear_code {
                guard += 1;
                if guard > 4096 {
                    return Err(ImageDecodeError::DecompressionError(
                        "GIF LZW cycle".to_string(),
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
                "invalid GIF LZW code".to_string(),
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
                if next_code == (1u16 << (code_size as u16)) && code_size < 12 {
                    code_size += 1;
                }
            }
        }
        prev_code = Some(code);
    }

    if out.len() < max_out {
        out.resize(max_out, 0);
    }
    Ok(out)
}

pub fn encode_gif89a_indexed(
    width: u16,
    height: u16,
    palette_rgb: &[[u8; 3]],
    indices: &[u8],
    transparent_idx: Option<u8>,
) -> Vec<u8> {
    let mut pow = 1u8;
    while (1usize << (pow as usize)) < palette_rgb.len().max(2) && pow < 8 {
        pow += 1;
    }
    let table_len = 1usize << (pow as usize);
    let mut out = Vec::new();
    out.extend_from_slice(b"GIF89a");
    out.extend_from_slice(&width.to_le_bytes());
    out.extend_from_slice(&height.to_le_bytes());
    out.push(0x80 | ((pow - 1) & 0x07));
    out.push(0);
    out.push(0);
    for i in 0..table_len {
        let c = palette_rgb.get(i).copied().unwrap_or([0, 0, 0]);
        out.extend_from_slice(&c);
    }
    if let Some(t) = transparent_idx {
        out.extend_from_slice(&[0x21, 0xF9, 0x04, 0x01, 0x00, 0x00, t, 0x00]);
    }
    out.push(0x2C);
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&width.to_le_bytes());
    out.extend_from_slice(&height.to_le_bytes());
    out.push(0x00);

    let min_code_size = pow.max(2);
    out.push(min_code_size);
    let clear_code = 1u16 << (min_code_size as u16);
    let end_code = clear_code + 1;
    let code_bits = min_code_size + 1;

    let mut bit_buf = 0u32;
    let mut bit_cnt = 0u8;
    let mut lzw_bytes = Vec::new();
    let mut emit_code = |c: u16| {
        bit_buf |= (c as u32) << bit_cnt;
        bit_cnt += code_bits;
        while bit_cnt >= 8 {
            lzw_bytes.push((bit_buf & 0xFF) as u8);
            bit_buf >>= 8;
            bit_cnt -= 8;
        }
    };

    let reset_period = ((1usize << (min_code_size as usize)) - 2).max(1);
    for (idx, &px) in indices.iter().enumerate() {
        if idx % reset_period == 0 {
            emit_code(clear_code);
        }
        emit_code((px as u16) & (clear_code - 1));
    }
    emit_code(end_code);
    if bit_cnt > 0 {
        lzw_bytes.push((bit_buf & 0xFF) as u8);
    }

    for chunk in lzw_bytes.chunks(255) {
        out.push(chunk.len() as u8);
        out.extend_from_slice(chunk);
    }
    out.push(0);
    out.push(0x3B);
    out
}
