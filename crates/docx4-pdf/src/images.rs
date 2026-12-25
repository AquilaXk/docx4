// SPDX-License-Identifier: MIT OR Apache-2.0
//! PDF Image XObject encoder supporting raw `/DCTDecode` JPEG passthrough, PNG Predictor 15 `/FlateDecode`,
//! `/SMask` soft-mask alpha channels, 1-bit monochrome `/ImageMask` stencils, and FNV-1a content deduplication.

use docx4_image::DecodedImage;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JpegColorSpace {
    DeviceGray,
    DeviceRgb,
    DeviceCmyk { adobe_inverted: bool },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JpegStreamInfo {
    pub width: u16,
    pub height: u16,
    pub bits_per_component: u8,
    pub color_space: JpegColorSpace,
    pub is_progressive: bool,
}

pub fn probe_jpeg_stream(bytes: &[u8]) -> Result<JpegStreamInfo, crate::PdfError> {
    probe_jpeg_stream_inner(bytes).map_err(crate::PdfError::from)
}

fn probe_jpeg_stream_inner(bytes: &[u8]) -> Result<JpegStreamInfo, String> {
    if bytes.len() < 4 || bytes[0] != 0xFF || bytes[1] != 0xD8 {
        return Err(String::from("missing JPEG SOI marker 0xFFD8"));
    }
    let mut pos = 2usize;
    let mut adobe_transform: Option<u8> = None;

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
        let marker = bytes[pos];
        pos += 1;

        if marker == 0xD9 || marker == 0xDA {
            break;
        }
        if marker == 0x01 || (0xD0..=0xD8).contains(&marker) {
            continue;
        }
        if pos + 2 > bytes.len() {
            return Err(String::from("truncated JPEG segment length"));
        }
        let seg_len = u16::from_be_bytes([bytes[pos], bytes[pos + 1]]) as usize;
        if seg_len < 2 || pos + seg_len > bytes.len() {
            return Err(String::from("JPEG segment extends past EOF"));
        }
        let payload = &bytes[pos + 2..pos + seg_len];

        if marker == 0xEE && payload.len() >= 12 && &payload[0..5] == b"Adobe" {
            adobe_transform = Some(payload[11]);
        }

        if matches!(marker, 0xC0..=0xC3) {
            if payload.len() < 6 {
                return Err(String::from("JPEG SOF payload shorter than 6 bytes"));
            }
            let precision = payload[0];
            let height = u16::from_be_bytes([payload[1], payload[2]]);
            let width = u16::from_be_bytes([payload[3], payload[4]]);
            let components = payload[5];
            if width == 0 || height == 0 {
                return Err(String::from("JPEG dimensions must be non-zero"));
            }
            let color_space = match components {
                1 => JpegColorSpace::DeviceGray,
                3 => JpegColorSpace::DeviceRgb,
                4 => JpegColorSpace::DeviceCmyk {
                    adobe_inverted: adobe_transform.unwrap_or(1) != 0,
                },
                _ => return Err(format!("unsupported JPEG component count {}", components)),
            };
            return Ok(JpegStreamInfo {
                width,
                height,
                bits_per_component: precision.max(8),
                color_space,
                is_progressive: marker == 0xC2,
            });
        }
        pos += seg_len;
    }
    Err(String::from(
        "no SOF0..SOF3 frame header found in JPEG stream",
    ))
}

pub fn format_jpeg_xobject_dict(info: &JpegStreamInfo) -> String {
    let (cs_name, decode_clause) = match info.color_space {
        JpegColorSpace::DeviceGray => ("/DeviceGray", ""),
        JpegColorSpace::DeviceRgb => ("/DeviceRGB", ""),
        JpegColorSpace::DeviceCmyk { adobe_inverted } => (
            "/DeviceCMYK",
            if adobe_inverted {
                " /Decode [1 0 1 0 1 0 1 0]"
            } else {
                ""
            },
        ),
    };
    format!(
        "/Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace {} /BitsPerComponent {}{} /Filter /DCTDecode",
        info.width, info.height, cs_name, info.bits_per_component, decode_clause
    )
}

pub fn encode_png_predictor_rows(raw_pixels: &[u8], width: u32, channels: usize) -> Vec<u8> {
    let stride = (width as usize) * channels;
    if stride == 0 || raw_pixels.is_empty() {
        return Vec::new();
    }
    let rows = raw_pixels.len() / stride;
    let mut out = Vec::with_capacity(rows * (stride + 1));
    let mut prev_row = vec![0u8; stride];
    let mut cand_sub = vec![0u8; stride];
    let mut cand_up = vec![0u8; stride];
    let mut cand_paeth = vec![0u8; stride];

    for r in 0..rows {
        let row = &raw_pixels[r * stride..(r + 1) * stride];
        let mut score_none: u64 = 0;
        let mut score_sub: u64 = 0;
        let mut score_up: u64 = 0;
        let mut score_paeth: u64 = 0;

        for i in 0..stride {
            let cur = row[i];
            let left = if i >= channels { row[i - channels] } else { 0 };
            let up = prev_row[i];
            let up_left = if i >= channels {
                prev_row[i - channels]
            } else {
                0
            };

            let d_sub = cur.wrapping_sub(left);
            let d_up = cur.wrapping_sub(up);
            let d_paeth = cur.wrapping_sub(paeth_predictor(left, up, up_left));

            cand_sub[i] = d_sub;
            cand_up[i] = d_up;
            cand_paeth[i] = d_paeth;

            score_none += (cur as i8).unsigned_abs() as u64;
            score_sub += (d_sub as i8).unsigned_abs() as u64;
            score_up += (d_up as i8).unsigned_abs() as u64;
            score_paeth += (d_paeth as i8).unsigned_abs() as u64;
        }

        let min_score = score_none.min(score_sub).min(score_up).min(score_paeth);
        if min_score == score_paeth {
            out.push(4);
            out.extend_from_slice(&cand_paeth);
        } else if min_score == score_up {
            out.push(2);
            out.extend_from_slice(&cand_up);
        } else if min_score == score_sub {
            out.push(1);
            out.extend_from_slice(&cand_sub);
        } else {
            out.push(0);
            out.extend_from_slice(row);
        }
        prev_row.copy_from_slice(row);
    }
    out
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

pub fn split_rgba_to_rgb_and_alpha(img: &DecodedImage) -> (Vec<u8>, Option<Vec<u8>>) {
    let px_count = (img.width as usize) * (img.height as usize);
    let mut rgb = Vec::with_capacity(px_count * 3);
    let mut alpha = Vec::with_capacity(px_count);
    let mut has_transparency = false;

    for chunk in img.rgba.as_chunks::<4>().0 {
        rgb.push(chunk[0]);
        rgb.push(chunk[1]);
        rgb.push(chunk[2]);
        let a = chunk[3];
        if a < 255 {
            has_transparency = true;
        }
        alpha.push(a);
    }
    if has_transparency {
        (rgb, Some(alpha))
    } else {
        (rgb, None)
    }
}

pub fn encode_1bit_stencil_mask(alpha: &[u8], width: u32, height: u32, threshold: u8) -> Vec<u8> {
    let w = width as usize;
    let h = height as usize;
    let row_bytes = w.div_ceil(8);
    let mut out = vec![0u8; row_bytes * h];
    for y in 0..h {
        for x in 0..w {
            let idx = y * w + x;
            if idx < alpha.len() && alpha[idx] < threshold {
                out[y * row_bytes + (x / 8)] |= 0x80 >> (x % 8);
            }
        }
    }
    out
}

pub fn hash_image_rgba64(img: &DecodedImage) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in img.width.to_le_bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    for b in img.height.to_le_bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    for &b in &img.rgba {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}
