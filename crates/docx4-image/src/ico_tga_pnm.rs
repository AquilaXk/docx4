// SPDX-License-Identifier: MIT OR Apache-2.0
//! Windows `ICO`/`CUR` (OLE package icon & PNG-in-ICO), Truevision `TGA` (raw & RLE),
//! Netpbm (`PBM`/`PGM`/`PPM`), and pure-Rust RGBA8 `PNG` encoder.

use crate::bmp::decode_dib_headerless;
use crate::budget::PixelBudget;
use crate::{DecodedImage, ImageDecodeError};
use docx4_flate::{self as zlib_ffi, crc32_ieee};

pub(crate) fn decode_ico(
    bytes: &[u8],
    budget: &PixelBudget,
) -> Result<DecodedImage, ImageDecodeError> {
    if bytes.len() < 6 {
        return Err(ImageDecodeError::TruncatedData);
    }
    let rsv = u16::from_le_bytes([bytes[0], bytes[1]]);
    let itype = u16::from_le_bytes([bytes[2], bytes[3]]);
    let count = u16::from_le_bytes([bytes[4], bytes[5]]) as usize;
    if rsv != 0 || (itype != 1 && itype != 2) || count == 0 {
        return Err(ImageDecodeError::InvalidHeader(
            "invalid ICO/CUR directory header",
        ));
    }
    if bytes.len() < 6 + count * 16 {
        return Err(ImageDecodeError::TruncatedData);
    }

    let mut best_idx = 0usize;
    let mut best_score = 0u64;
    for i in 0..count {
        let e = 6 + i * 16;
        let w = if bytes[e] == 0 {
            256u64
        } else {
            bytes[e] as u64
        };
        let h = if bytes[e + 1] == 0 {
            256u64
        } else {
            bytes[e + 1] as u64
        };
        let bpp = u16::from_le_bytes([bytes[e + 6], bytes[e + 7]]) as u64;
        let score = w * h * 64 + bpp;
        if score > best_score {
            best_score = score;
            best_idx = i;
        }
    }

    let e = 6 + best_idx * 16;
    let size =
        u32::from_le_bytes([bytes[e + 8], bytes[e + 9], bytes[e + 10], bytes[e + 11]]) as usize;
    let offset =
        u32::from_le_bytes([bytes[e + 12], bytes[e + 13], bytes[e + 14], bytes[e + 15]]) as usize;
    if offset + size > bytes.len() || size < 12 {
        return Err(ImageDecodeError::TruncatedData);
    }
    let payload = &bytes[offset..offset + size];
    if payload.starts_with(b"\x89PNG\r\n\x1a\n") {
        return DecodedImage::decode_auto_with_budget(payload, budget);
    }

    let mut patched = payload.to_vec();
    if patched.len() >= 16 {
        let hdr_sz = u32::from_le_bytes([patched[0], patched[1], patched[2], patched[3]]);
        if hdr_sz >= 40 {
            let raw_h = i32::from_le_bytes([patched[8], patched[9], patched[10], patched[11]]);
            let real_h = raw_h / 2;
            patched[8..12].copy_from_slice(&real_h.to_le_bytes());
        }
    }
    decode_dib_headerless(&patched, budget)
}

pub fn decode_tga(bytes: &[u8], budget: &PixelBudget) -> Result<DecodedImage, ImageDecodeError> {
    if bytes.len() < 18 {
        return Err(ImageDecodeError::TruncatedData);
    }
    let id_len = bytes[0] as usize;
    let cmap_type = bytes[1];
    let img_type = bytes[2];
    if cmap_type != 0 || !matches!(img_type, 2 | 3 | 10 | 11) {
        return Err(ImageDecodeError::InvalidHeader(
            "unsupported TGA image type",
        ));
    }
    let width = u16::from_le_bytes([bytes[12], bytes[13]]) as u32;
    let height = u16::from_le_bytes([bytes[14], bytes[15]]) as u32;
    let bpp = bytes[16];
    let desc = bytes[17];
    if !matches!(bpp, 8 | 24 | 32) {
        return Err(ImageDecodeError::InvalidHeader("unsupported TGA bit depth"));
    }
    let top_origin = (desc & 0x20) != 0;
    let mut rgba = budget.alloc_rgba8(width, height)?;
    let mut pos = 18 + id_len;
    if pos > bytes.len() {
        return Err(ImageDecodeError::TruncatedData);
    }

    let total_px = (width as usize) * (height as usize);
    let bytes_per_px = (bpp / 8) as usize;
    let is_rle = img_type >= 10;
    let mut flat = Vec::with_capacity(total_px * 4);

    let read_px = |src: &[u8], p: usize| -> Result<[u8; 4], ImageDecodeError> {
        if p + bytes_per_px > src.len() {
            return Err(ImageDecodeError::TruncatedData);
        }
        Ok(match bytes_per_px {
            1 => [src[p], src[p], src[p], 255],
            3 => [src[p + 2], src[p + 1], src[p], 255],
            _ => [src[p + 2], src[p + 1], src[p], src[p + 3]],
        })
    };

    let mut emitted = 0usize;
    if is_rle {
        while emitted < total_px {
            if pos >= bytes.len() {
                return Err(ImageDecodeError::TruncatedData);
            }
            let hdr = bytes[pos];
            pos += 1;
            let count = ((hdr & 0x7F) as usize) + 1;
            if (hdr & 0x80) != 0 {
                let px = read_px(bytes, pos)?;
                pos += bytes_per_px;
                for _ in 0..count.min(total_px - emitted) {
                    flat.extend_from_slice(&px);
                    emitted += 1;
                }
            } else {
                for _ in 0..count.min(total_px - emitted) {
                    let px = read_px(bytes, pos)?;
                    pos += bytes_per_px;
                    flat.extend_from_slice(&px);
                    emitted += 1;
                }
            }
        }
    } else {
        for _ in 0..total_px {
            let px = read_px(bytes, pos)?;
            pos += bytes_per_px;
            flat.extend_from_slice(&px);
        }
    }

    let row_bytes = (width as usize) * 4;
    for y in 0..(height as usize) {
        let dst_y = if top_origin {
            y
        } else {
            (height as usize) - 1 - y
        };
        rgba[dst_y * row_bytes..(dst_y + 1) * row_bytes]
            .copy_from_slice(&flat[y * row_bytes..(y + 1) * row_bytes]);
    }
    Ok(DecodedImage {
        width,
        height,
        rgba,
    })
}

pub fn decode_pnm(bytes: &[u8], budget: &PixelBudget) -> Result<DecodedImage, ImageDecodeError> {
    if bytes.len() < 7 || bytes[0] != b'P' || !matches!(bytes[1], b'5' | b'6') {
        return Err(ImageDecodeError::InvalidHeader("unsupported PNM magic"));
    }
    let magic = bytes[1];
    let mut pos = 2usize;

    let next_token = |p: &mut usize| -> Result<u32, ImageDecodeError> {
        while *p < bytes.len() {
            if bytes[*p] == b'#' {
                while *p < bytes.len() && bytes[*p] != b'\n' {
                    *p += 1;
                }
            } else if bytes[*p].is_ascii_whitespace() {
                *p += 1;
            } else {
                break;
            }
        }
        let start = *p;
        while *p < bytes.len() && bytes[*p].is_ascii_digit() {
            *p += 1;
        }
        if start == *p {
            return Err(ImageDecodeError::InvalidHeader("invalid PNM header token"));
        }
        std::str::from_utf8(&bytes[start..*p])
            .ok()
            .and_then(|s| s.parse::<u32>().ok())
            .ok_or(ImageDecodeError::InvalidHeader("invalid PNM integer"))
    };

    let width = next_token(&mut pos)?;
    let height = next_token(&mut pos)?;
    let maxval = next_token(&mut pos)?;
    if maxval == 0 || maxval > 65535 || pos >= bytes.len() {
        return Err(ImageDecodeError::InvalidHeader("invalid PNM maxval"));
    }
    pos += 1;

    let mut rgba = budget.alloc_rgba8(width, height)?;
    let total_px = (width as usize) * (height as usize);
    let ch = if magic == b'5' { 1usize } else { 3usize };
    if pos + total_px * ch > bytes.len() {
        return Err(ImageDecodeError::TruncatedData);
    }
    for i in 0..total_px {
        let d = i * 4;
        if ch == 1 {
            let g = ((bytes[pos + i] as u32 * 255) / maxval) as u8;
            rgba[d..d + 4].copy_from_slice(&[g, g, g, 255]);
        } else {
            let s = pos + i * 3;
            rgba[d] = ((bytes[s] as u32 * 255) / maxval) as u8;
            rgba[d + 1] = ((bytes[s + 1] as u32 * 255) / maxval) as u8;
            rgba[d + 2] = ((bytes[s + 2] as u32 * 255) / maxval) as u8;
            rgba[d + 3] = 255;
        }
    }
    Ok(DecodedImage {
        width,
        height,
        rgba,
    })
}

pub fn encode_png_rgba8(img: &DecodedImage) -> Result<Vec<u8>, ImageDecodeError> {
    let row_bytes = (img.width as usize) * 4;
    let mut raw = Vec::with_capacity((row_bytes + 1) * (img.height as usize));
    for y in 0..(img.height as usize) {
        raw.push(0u8);
        raw.extend_from_slice(&img.rgba[y * row_bytes..(y + 1) * row_bytes]);
    }
    let z = zlib_ffi::deflate_zlib(&raw, 6)
        .map_err(|e| ImageDecodeError::DecompressionError(e.to_string()))?;
    let mut png = Vec::from(&b"\x89PNG\r\n\x1a\n"[..]);
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&img.width.to_be_bytes());
    ihdr.extend_from_slice(&img.height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    for (tag, data) in [
        (b"IHDR", ihdr.as_slice()),
        (b"IDAT", z.as_slice()),
        (b"IEND", &[][..]),
    ] {
        png.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let start = png.len();
        png.extend_from_slice(tag);
        png.extend_from_slice(data);
        let crc = crc32_ieee(&png[start..]);
        png.extend_from_slice(&crc.to_be_bytes());
    }
    Ok(png)
}
