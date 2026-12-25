// SPDX-License-Identifier: MIT OR Apache-2.0
//! Pure-Rust Windows & OS/2 `BMP` and headerless `DIB` (`1/4/8/16/24/32-bpp`, `BI_RLE4`, `BI_RLE8`, `BI_BITFIELDS`) codec.

use crate::budget::PixelBudget;
use crate::{DecodedImage, ImageDecodeError};

const BI_RGB: u32 = 0;
const BI_RLE8: u32 = 1;
const BI_RLE4: u32 = 2;
const BI_BITFIELDS: u32 = 3;
const BI_JPEG: u32 = 4;
const BI_PNG: u32 = 5;
const BI_ALPHABITFIELDS: u32 = 6;

fn r_u16_le(b: &[u8], off: usize) -> Result<u16, ImageDecodeError> {
    if off + 2 <= b.len() {
        Ok(u16::from_le_bytes([b[off], b[off + 1]]))
    } else {
        Err(ImageDecodeError::TruncatedData)
    }
}

fn r_u32_le(b: &[u8], off: usize) -> Result<u32, ImageDecodeError> {
    if off + 4 <= b.len() {
        Ok(u32::from_le_bytes([
            b[off],
            b[off + 1],
            b[off + 2],
            b[off + 3],
        ]))
    } else {
        Err(ImageDecodeError::TruncatedData)
    }
}

fn r_i32_le(b: &[u8], off: usize) -> Result<i32, ImageDecodeError> {
    r_u32_le(b, off).map(|v| v as i32)
}

pub fn decode_bmp(bytes: &[u8]) -> Result<DecodedImage, ImageDecodeError> {
    decode_bmp_with_budget(bytes, &PixelBudget::default())
}

pub(crate) fn decode_bmp_with_budget(
    bytes: &[u8],
    budget: &PixelBudget,
) -> Result<DecodedImage, ImageDecodeError> {
    if bytes.len() < 26 || &bytes[0..2] != b"BM" {
        return Err(ImageDecodeError::InvalidHeader("missing BM signature"));
    }
    let pixel_offset = r_u32_le(bytes, 10)? as usize;
    if pixel_offset > bytes.len() {
        return Err(ImageDecodeError::TruncatedData);
    }
    decode_dib_internal(&bytes[14..], Some(pixel_offset.saturating_sub(14)), budget)
}

pub fn decode_dib_headerless(
    dib: &[u8],
    budget: &PixelBudget,
) -> Result<DecodedImage, ImageDecodeError> {
    decode_dib_internal(dib, None, budget)
}

fn decode_dib_internal(
    dib: &[u8],
    explicit_pixel_off: Option<usize>,
    budget: &PixelBudget,
) -> Result<DecodedImage, ImageDecodeError> {
    let hdr_size = r_u32_le(dib, 0)? as usize;
    if hdr_size < 12 || hdr_size > dib.len() {
        return Err(ImageDecodeError::InvalidHeader("invalid DIB header size"));
    }

    let (width, height_signed, bpp, compression, clr_used, is_os2_core) = if hdr_size == 12 {
        let w = r_u16_le(dib, 4)? as u32;
        let h = r_u16_le(dib, 6)? as i32;
        let planes = r_u16_le(dib, 8)?;
        if planes != 1 {
            return Err(ImageDecodeError::InvalidHeader("BMP planes != 1"));
        }
        let bits = r_u16_le(dib, 10)?;
        (w, h, bits, BI_RGB, 0u32, true)
    } else if hdr_size >= 40 {
        let w_i = r_i32_le(dib, 4)?;
        if w_i <= 0 {
            return Err(ImageDecodeError::InvalidHeader("BMP width <= 0"));
        }
        let h_i = r_i32_le(dib, 8)?;
        let planes = r_u16_le(dib, 12)?;
        if planes != 1 {
            return Err(ImageDecodeError::InvalidHeader("BMP planes != 1"));
        }
        let bits = r_u16_le(dib, 14)?;
        let comp = r_u32_le(dib, 16)?;
        let used = r_u32_le(dib, 32)?;
        (w_i as u32, h_i, bits, comp, used, false)
    } else {
        return Err(ImageDecodeError::InvalidHeader(
            "unsupported DIB header variant",
        ));
    };

    let top_down = height_signed < 0;
    let height = height_signed.unsigned_abs();
    let mut rgba = budget.alloc_rgba8(width, height)?;

    if compression == BI_PNG || compression == BI_JPEG {
        let start = explicit_pixel_off.unwrap_or(hdr_size);
        if start >= dib.len() {
            return Err(ImageDecodeError::TruncatedData);
        }
        return DecodedImage::decode_auto(&dib[start..]);
    }

    let mut cursor = hdr_size;
    let mut masks = (0x00FF0000u32, 0x0000FF00u32, 0x000000FFu32, 0x00000000u32);
    if (compression == BI_BITFIELDS || compression == BI_ALPHABITFIELDS) && hdr_size == 40 {
        let mask_count = if compression == BI_ALPHABITFIELDS {
            4
        } else {
            3
        };
        if cursor + mask_count * 4 > dib.len() {
            return Err(ImageDecodeError::TruncatedData);
        }
        masks.0 = r_u32_le(dib, cursor)?;
        masks.1 = r_u32_le(dib, cursor + 4)?;
        masks.2 = r_u32_le(dib, cursor + 8)?;
        if mask_count == 4 {
            masks.3 = r_u32_le(dib, cursor + 12)?;
        }
        cursor += mask_count * 4;
    } else if hdr_size >= 56 && (compression == BI_BITFIELDS || compression == BI_ALPHABITFIELDS) {
        masks.0 = r_u32_le(dib, 40)?;
        masks.1 = r_u32_le(dib, 44)?;
        masks.2 = r_u32_le(dib, 48)?;
        masks.3 = r_u32_le(dib, 52)?;
    } else if bpp == 16 && compression == BI_RGB {
        masks = (0x7C00, 0x03E0, 0x001F, 0);
    }

    let mut palette = Vec::new();
    if bpp <= 8 {
        let max_entries = 1usize << (bpp as usize);
        let entry_count = if clr_used == 0 {
            max_entries
        } else {
            (clr_used as usize).min(max_entries)
        };
        let step = if is_os2_core { 3 } else { 4 };
        if cursor + entry_count * step > dib.len() {
            return Err(ImageDecodeError::TruncatedData);
        }
        palette.reserve(entry_count);
        for i in 0..entry_count {
            let off = cursor + i * step;
            let b = dib[off];
            let g = dib[off + 1];
            let r = dib[off + 2];
            palette.push([r, g, b, 255]);
        }
        cursor += entry_count * step;
    }

    let pix_off = explicit_pixel_off.unwrap_or(cursor);
    if pix_off > dib.len() {
        return Err(ImageDecodeError::TruncatedData);
    }
    let pix = &dib[pix_off..];

    match compression {
        BI_RLE8 if bpp == 8 => decode_rle8(pix, width, height, top_down, &palette, &mut rgba)?,
        BI_RLE4 if bpp == 4 => decode_rle4(pix, width, height, top_down, &palette, &mut rgba)?,
        BI_RGB | BI_BITFIELDS | BI_ALPHABITFIELDS => {
            decode_uncompressed_scanlines(
                pix, width, height, bpp, top_down, &palette, masks, &mut rgba,
            )?;
        }
        _ => {
            return Err(ImageDecodeError::InvalidHeader(
                "unsupported BMP compression",
            ))
        }
    }

    Ok(DecodedImage {
        width,
        height,
        rgba,
    })
}

fn map_row(y: u32, height: u32, top_down: bool) -> usize {
    if top_down {
        y as usize
    } else {
        (height - 1 - y) as usize
    }
}

fn extract_channel(val: u32, mask: u32) -> u8 {
    if mask == 0 {
        return 255;
    }
    let shift = mask.trailing_zeros();
    let shifted_mask = mask >> shift;
    let raw = (val >> shift) & shifted_mask;
    if shifted_mask == 0 {
        0
    } else if shifted_mask >= 255 {
        let bits = 32 - shifted_mask.leading_zeros();
        (raw >> (bits - 8)) as u8
    } else {
        ((raw * 255 + shifted_mask / 2) / shifted_mask) as u8
    }
}

#[allow(clippy::too_many_arguments)]
fn decode_uncompressed_scanlines(
    pix: &[u8],
    width: u32,
    height: u32,
    bpp: u16,
    top_down: bool,
    palette: &[[u8; 4]],
    masks: (u32, u32, u32, u32),
    rgba: &mut [u8],
) -> Result<(), ImageDecodeError> {
    let bits_per_row = (width as usize).saturating_mul(bpp as usize);
    let stride = bits_per_row.div_ceil(32) * 4;
    if pix.len() < stride.saturating_mul(height as usize) {
        return Err(ImageDecodeError::TruncatedData);
    }

    let mut any_non_zero_alpha = false;
    for y in 0..height {
        let src_row = &pix[(y as usize) * stride..(y as usize + 1) * stride];
        let dst_y = map_row(y, height, top_down);
        let dst_base = dst_y * (width as usize) * 4;
        for x in 0..(width as usize) {
            let d = dst_base + x * 4;
            match bpp {
                1 => {
                    let idx = ((src_row[x / 8] >> (7 - (x % 8))) & 1) as usize;
                    let c = palette.get(idx).copied().unwrap_or([0, 0, 0, 255]);
                    rgba[d..d + 4].copy_from_slice(&c);
                }
                4 => {
                    let byte = src_row[x / 2];
                    let idx = if x % 2 == 0 { byte >> 4 } else { byte & 0x0F } as usize;
                    let c = palette.get(idx).copied().unwrap_or([0, 0, 0, 255]);
                    rgba[d..d + 4].copy_from_slice(&c);
                }
                8 => {
                    let idx = src_row[x] as usize;
                    let c = palette.get(idx).copied().unwrap_or([0, 0, 0, 255]);
                    rgba[d..d + 4].copy_from_slice(&c);
                }
                16 => {
                    let v = u16::from_le_bytes([src_row[x * 2], src_row[x * 2 + 1]]) as u32;
                    rgba[d] = extract_channel(v, masks.0);
                    rgba[d + 1] = extract_channel(v, masks.1);
                    rgba[d + 2] = extract_channel(v, masks.2);
                    rgba[d + 3] = if masks.3 != 0 {
                        extract_channel(v, masks.3)
                    } else {
                        255
                    };
                }
                24 => {
                    rgba[d] = src_row[x * 3 + 2];
                    rgba[d + 1] = src_row[x * 3 + 1];
                    rgba[d + 2] = src_row[x * 3];
                    rgba[d + 3] = 255;
                }
                32 => {
                    if masks.3 != 0 || masks.0 != 0x00FF0000 {
                        let v = u32::from_le_bytes([
                            src_row[x * 4],
                            src_row[x * 4 + 1],
                            src_row[x * 4 + 2],
                            src_row[x * 4 + 3],
                        ]);
                        rgba[d] = extract_channel(v, masks.0);
                        rgba[d + 1] = extract_channel(v, masks.1);
                        rgba[d + 2] = extract_channel(v, masks.2);
                        let a = if masks.3 != 0 {
                            extract_channel(v, masks.3)
                        } else {
                            src_row[x * 4 + 3]
                        };
                        if a != 0 {
                            any_non_zero_alpha = true;
                        }
                        rgba[d + 3] = a;
                    } else {
                        rgba[d] = src_row[x * 4 + 2];
                        rgba[d + 1] = src_row[x * 4 + 1];
                        rgba[d + 2] = src_row[x * 4];
                        let a = src_row[x * 4 + 3];
                        if a != 0 {
                            any_non_zero_alpha = true;
                        }
                        rgba[d + 3] = a;
                    }
                }
                _ => return Err(ImageDecodeError::InvalidHeader("unsupported BMP bit depth")),
            }
        }
    }

    if bpp == 32 && !any_non_zero_alpha {
        for px in rgba.as_chunks_mut::<4>().0 {
            px[3] = 255;
        }
    }
    Ok(())
}

fn decode_rle8(
    pix: &[u8],
    width: u32,
    height: u32,
    top_down: bool,
    palette: &[[u8; 4]],
    rgba: &mut [u8],
) -> Result<(), ImageDecodeError> {
    let mut x = 0u32;
    let mut y = 0u32;
    let mut i = 0usize;
    while i + 1 < pix.len() && y < height {
        let count = pix[i];
        let val = pix[i + 1];
        i += 2;
        if count > 0 {
            let color = palette.get(val as usize).copied().unwrap_or([0, 0, 0, 255]);
            for _ in 0..count {
                if x < width && y < height {
                    let dy = map_row(y, height, top_down);
                    let off = (dy * (width as usize) + (x as usize)) * 4;
                    rgba[off..off + 4].copy_from_slice(&color);
                }
                x += 1;
            }
        } else {
            match val {
                0 => {
                    x = 0;
                    y += 1;
                }
                1 => break,
                2 => {
                    if i + 1 >= pix.len() {
                        return Err(ImageDecodeError::TruncatedData);
                    }
                    x += pix[i] as u32;
                    y += pix[i + 1] as u32;
                    i += 2;
                }
                n => {
                    let run = n as usize;
                    if i + run > pix.len() {
                        return Err(ImageDecodeError::TruncatedData);
                    }
                    for k in 0..run {
                        if x < width && y < height {
                            let c = palette
                                .get(pix[i + k] as usize)
                                .copied()
                                .unwrap_or([0, 0, 0, 255]);
                            let dy = map_row(y, height, top_down);
                            let off = (dy * (width as usize) + (x as usize)) * 4;
                            rgba[off..off + 4].copy_from_slice(&c);
                        }
                        x += 1;
                    }
                    i += run + (run & 1);
                }
            }
        }
    }
    Ok(())
}

fn decode_rle4(
    pix: &[u8],
    width: u32,
    height: u32,
    top_down: bool,
    palette: &[[u8; 4]],
    rgba: &mut [u8],
) -> Result<(), ImageDecodeError> {
    let mut x = 0u32;
    let mut y = 0u32;
    let mut i = 0usize;
    while i + 1 < pix.len() && y < height {
        let count = pix[i];
        let val = pix[i + 1];
        i += 2;
        if count > 0 {
            let hi = palette
                .get((val >> 4) as usize)
                .copied()
                .unwrap_or([0, 0, 0, 255]);
            let lo = palette
                .get((val & 0x0F) as usize)
                .copied()
                .unwrap_or([0, 0, 0, 255]);
            for k in 0..count {
                if x < width && y < height {
                    let dy = map_row(y, height, top_down);
                    let off = (dy * (width as usize) + (x as usize)) * 4;
                    rgba[off..off + 4].copy_from_slice(if k % 2 == 0 { &hi } else { &lo });
                }
                x += 1;
            }
        } else {
            match val {
                0 => {
                    x = 0;
                    y += 1;
                }
                1 => break,
                2 => {
                    if i + 1 >= pix.len() {
                        return Err(ImageDecodeError::TruncatedData);
                    }
                    x += pix[i] as u32;
                    y += pix[i + 1] as u32;
                    i += 2;
                }
                n => {
                    let nibbles = n as usize;
                    let bytes_needed = nibbles.div_ceil(2);
                    if i + bytes_needed > pix.len() {
                        return Err(ImageDecodeError::TruncatedData);
                    }
                    for k in 0..nibbles {
                        let b = pix[i + k / 2];
                        let idx = if k % 2 == 0 { b >> 4 } else { b & 0x0F } as usize;
                        if x < width && y < height {
                            let c = palette.get(idx).copied().unwrap_or([0, 0, 0, 255]);
                            let dy = map_row(y, height, top_down);
                            let off = (dy * (width as usize) + (x as usize)) * 4;
                            rgba[off..off + 4].copy_from_slice(&c);
                        }
                        x += 1;
                    }
                    i += bytes_needed + (bytes_needed & 1);
                }
            }
        }
    }
    Ok(())
}

pub fn encode_bmp_rgba32(img: &DecodedImage) -> Vec<u8> {
    let pixel_bytes = (img.width as usize) * (img.height as usize) * 4;
    let file_size = 14 + 40 + pixel_bytes;
    let mut out = Vec::with_capacity(file_size);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&(file_size as u32).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&54u32.to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(img.width as i32).to_le_bytes());
    out.extend_from_slice(&(img.height as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&BI_RGB.to_le_bytes());
    out.extend_from_slice(&(pixel_bytes as u32).to_le_bytes());
    out.extend_from_slice(&2835i32.to_le_bytes());
    out.extend_from_slice(&2835i32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());

    for y in (0..img.height).rev() {
        let row = (y as usize) * (img.width as usize) * 4;
        for x in 0..(img.width as usize) {
            let off = row + x * 4;
            out.push(img.rgba[off + 2]);
            out.push(img.rgba[off + 1]);
            out.push(img.rgba[off]);
            out.push(img.rgba[off + 3]);
        }
    }
    out
}
