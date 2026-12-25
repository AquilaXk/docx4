// SPDX-License-Identifier: MIT OR Apache-2.0
//! Camera JPEG `EXIF` orientation (`1..=8`) normalizer, physical DPI metadata reader,
//! and 256-color quantization with Floyd-Steinberg error-diffusion dithering.

use crate::DecodedImage;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ImagePhysicalMetadata {
    pub dpi_x: f32,
    pub dpi_y: f32,
    pub exif_orientation: u8,
}

impl Default for ImagePhysicalMetadata {
    fn default() -> Self {
        Self {
            dpi_x: 96.0,
            dpi_y: 96.0,
            exif_orientation: 1,
        }
    }
}

pub fn inspect_physical_metadata(bytes: &[u8]) -> ImagePhysicalMetadata {
    let mut meta = ImagePhysicalMetadata::default();
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        let mut pos = 8usize;
        while pos + 12 <= bytes.len() {
            let len =
                u32::from_be_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]])
                    as usize;
            let tag = &bytes[pos + 4..pos + 8];
            if pos + 12 + len > bytes.len() {
                break;
            }
            if tag == b"pHYs" && len == 9 {
                let d = &bytes[pos + 8..pos + 17];
                let px = u32::from_be_bytes([d[0], d[1], d[2], d[3]]) as f32;
                let py = u32::from_be_bytes([d[4], d[5], d[6], d[7]]) as f32;
                if d[8] == 1 && px > 10.0 && py > 10.0 {
                    meta.dpi_x = px * 0.0254;
                    meta.dpi_y = py * 0.0254;
                }
                break;
            }
            if tag == b"IEND" {
                break;
            }
            pos += 12 + len;
        }
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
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
            if m == 0xDA || m == 0xD9 {
                break;
            }
            if (0xD0..=0xD8).contains(&m) || pos + 2 > bytes.len() {
                continue;
            }
            let len = u16::from_be_bytes([bytes[pos], bytes[pos + 1]]) as usize;
            if len < 2 || pos + len > bytes.len() {
                break;
            }
            let seg = &bytes[pos + 2..pos + len];
            pos += len;
            if m == 0xE0 && seg.len() >= 14 && &seg[0..5] == b"JFIF\0" {
                let units = seg[7];
                let xd = u16::from_be_bytes([seg[8], seg[9]]) as f32;
                let yd = u16::from_be_bytes([seg[10], seg[11]]) as f32;
                if units == 1 && xd > 1.0 && yd > 1.0 {
                    meta.dpi_x = xd;
                    meta.dpi_y = yd;
                } else if units == 2 && xd > 1.0 && yd > 1.0 {
                    meta.dpi_x = xd * 2.54;
                    meta.dpi_y = yd * 2.54;
                }
            } else if m == 0xE1 && seg.len() >= 14 && &seg[0..6] == b"Exif\0\0" {
                if let Some(ori) = parse_exif_orientation(&seg[6..]) {
                    meta.exif_orientation = ori;
                }
            }
        }
    } else if bytes.starts_with(b"BM") && bytes.len() >= 46 {
        let xp = i32::from_le_bytes([bytes[38], bytes[39], bytes[40], bytes[41]]) as f32;
        let yp = i32::from_le_bytes([bytes[42], bytes[43], bytes[44], bytes[45]]) as f32;
        if xp > 100.0 && yp > 100.0 {
            meta.dpi_x = xp * 0.0254;
            meta.dpi_y = yp * 0.0254;
        }
    }
    meta
}

fn parse_exif_orientation(tiff: &[u8]) -> Option<u8> {
    if tiff.len() < 8 {
        return None;
    }
    let le = &tiff[0..4] == b"II*\0";
    if !le && &tiff[0..4] != b"MM\0*" {
        return None;
    }
    let r16 = |o: usize| -> Option<u16> {
        if o + 2 > tiff.len() {
            None
        } else if le {
            Some(u16::from_le_bytes([tiff[o], tiff[o + 1]]))
        } else {
            Some(u16::from_be_bytes([tiff[o], tiff[o + 1]]))
        }
    };
    let r32 = |o: usize| -> Option<u32> {
        if o + 4 > tiff.len() {
            None
        } else if le {
            Some(u32::from_le_bytes([
                tiff[o],
                tiff[o + 1],
                tiff[o + 2],
                tiff[o + 3],
            ]))
        } else {
            Some(u32::from_be_bytes([
                tiff[o],
                tiff[o + 1],
                tiff[o + 2],
                tiff[o + 3],
            ]))
        }
    };
    let ifd = r32(4)? as usize;
    let cnt = r16(ifd)? as usize;
    for i in 0..cnt {
        let e = ifd + 2 + i * 12;
        if r16(e)? == 0x0112 {
            let v = r16(e + 8)? as u8;
            if (1..=8).contains(&v) {
                return Some(v);
            }
        }
    }
    None
}

pub fn apply_exif_orientation(img: &DecodedImage, orientation: u8) -> DecodedImage {
    let w = img.width as usize;
    let h = img.height as usize;
    match orientation {
        2 => {
            let mut out = vec![0u8; w * h * 4];
            for y in 0..h {
                for x in 0..w {
                    let s = (y * w + x) * 4;
                    let d = (y * w + (w - 1 - x)) * 4;
                    out[d..d + 4].copy_from_slice(&img.rgba[s..s + 4]);
                }
            }
            DecodedImage {
                width: img.width,
                height: img.height,
                rgba: out,
            }
        }
        3 => {
            let mut out = vec![0u8; w * h * 4];
            for y in 0..h {
                for x in 0..w {
                    let s = (y * w + x) * 4;
                    let d = ((h - 1 - y) * w + (w - 1 - x)) * 4;
                    out[d..d + 4].copy_from_slice(&img.rgba[s..s + 4]);
                }
            }
            DecodedImage {
                width: img.width,
                height: img.height,
                rgba: out,
            }
        }
        4 => {
            let mut out = vec![0u8; w * h * 4];
            for y in 0..h {
                let s = y * w * 4;
                let d = (h - 1 - y) * w * 4;
                out[d..d + w * 4].copy_from_slice(&img.rgba[s..s + w * 4]);
            }
            DecodedImage {
                width: img.width,
                height: img.height,
                rgba: out,
            }
        }
        6 => {
            let mut out = vec![0u8; w * h * 4];
            for y in 0..h {
                for x in 0..w {
                    let s = (y * w + x) * 4;
                    let d = (x * h + (h - 1 - y)) * 4;
                    out[d..d + 4].copy_from_slice(&img.rgba[s..s + 4]);
                }
            }
            DecodedImage {
                width: img.height,
                height: img.width,
                rgba: out,
            }
        }
        8 => {
            let mut out = vec![0u8; w * h * 4];
            for y in 0..h {
                for x in 0..w {
                    let s = (y * w + x) * 4;
                    let d = ((w - 1 - x) * h + y) * 4;
                    out[d..d + 4].copy_from_slice(&img.rgba[s..s + 4]);
                }
            }
            DecodedImage {
                width: img.height,
                height: img.width,
                rgba: out,
            }
        }
        _ => img.clone(),
    }
}

pub fn quantize_rgba_to_web216_dithered(img: &DecodedImage) -> (Vec<[u8; 3]>, Vec<u8>) {
    let mut palette = Vec::with_capacity(216);
    let levels = [0u8, 51, 102, 153, 204, 255];
    for &r in &levels {
        for &g in &levels {
            for &b in &levels {
                palette.push([r, g, b]);
            }
        }
    }

    let w = img.width as usize;
    let h = img.height as usize;
    let mut buf = vec![[0.0f32; 3]; w * h];
    for (dst, px) in buf.iter_mut().zip(img.rgba.as_chunks::<4>().0) {
        *dst = [px[0] as f32, px[1] as f32, px[2] as f32];
    }

    let mut indices = vec![0u8; w * h];
    for y in 0..h {
        for x in 0..w {
            let p = y * w + x;
            let r = buf[p][0].clamp(0.0, 255.0);
            let g = buf[p][1].clamp(0.0, 255.0);
            let b = buf[p][2].clamp(0.0, 255.0);
            let ri = ((r / 51.0).round() as usize).min(5);
            let gi = ((g / 51.0).round() as usize).min(5);
            let bi = ((b / 51.0).round() as usize).min(5);
            let idx = (ri * 36 + gi * 6 + bi) as u8;
            indices[p] = idx;
            let qc = palette[idx as usize];
            let er = r - qc[0] as f32;
            let eg = g - qc[1] as f32;
            let eb = b - qc[2] as f32;

            let mut spread = |nx: isize, ny: isize, weight: f32| {
                if nx >= 0 && (nx as usize) < w && ny >= 0 && (ny as usize) < h {
                    let np = (ny as usize) * w + (nx as usize);
                    buf[np][0] += er * weight;
                    buf[np][1] += eg * weight;
                    buf[np][2] += eb * weight;
                }
            };
            spread(x as isize + 1, y as isize, 7.0 / 16.0);
            spread(x as isize - 1, y as isize + 1, 3.0 / 16.0);
            spread(x as isize, y as isize + 1, 5.0 / 16.0);
            spread(x as isize + 1, y as isize + 1, 1.0 / 16.0);
        }
    }
    (palette, indices)
}
