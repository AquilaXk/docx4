use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::OpcPackage;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RasterStreamDiagnostic {
    pub format: &'static str,
    pub width: u32,
    pub height: u32,
    pub bit_depth: u8,
    pub channels: u8,
    pub animated_frames: u32,
    pub has_icc_profile: bool,
    pub has_exif_block: bool,
    pub dpi_xy: Option<(u32, u32)>,
    pub structurally_complete: bool,
}

pub fn probe_png_stream_deep(bytes: &[u8]) -> Result<RasterStreamDiagnostic, &'static str> {
    if bytes.len() < 33 || &bytes[0..8] != b"\x89PNG\r\n\x1a\n" {
        return Err("missing 8-byte PNG signature");
    }
    let mut pos = 8usize;
    let mut seen_ihdr = false;
    let mut seen_idat = false;
    let mut seen_iend = false;
    let mut width = 0u32;
    let mut height = 0u32;
    let mut bit_depth = 0u8;
    let mut channels = 0u8;
    let mut animated_frames = 1u32;
    let mut has_icc = false;
    let mut has_exif = false;
    let mut dpi_xy = None;

    while pos + 12 <= bytes.len() {
        let len = u32::from_be_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]])
            as usize;
        let ctype = &bytes[pos + 4..pos + 8];
        if pos + 12 + len > bytes.len() {
            return Err("PNG chunk length exceeds stream end");
        }
        let data = &bytes[pos + 8..pos + 8 + len];
        let stored_crc = u32::from_be_bytes([
            bytes[pos + 8 + len],
            bytes[pos + 9 + len],
            bytes[pos + 10 + len],
            bytes[pos + 11 + len],
        ]);
        let computed_crc = png_crc32(&bytes[pos + 4..pos + 8 + len]);
        if matches!(ctype, b"IHDR" | b"IEND" | b"PLTE" | b"acTL") && stored_crc != computed_crc {
            return Err("PNG critical chunk CRC-32 mismatch");
        }

        match ctype {
            b"IHDR" => {
                if seen_ihdr || len != 13 {
                    return Err("invalid or duplicate PNG IHDR chunk");
                }
                seen_ihdr = true;
                width = u32::from_be_bytes([data[0], data[1], data[2], data[3]]);
                height = u32::from_be_bytes([data[4], data[5], data[6], data[7]]);
                if width == 0 || height == 0 {
                    return Err("zero width or height in PNG IHDR");
                }
                bit_depth = data[8];
                let color_type = data[9];
                channels = match color_type {
                    0 => 1,
                    2 => 3,
                    3 => 1,
                    4 => 2,
                    6 => 4,
                    _ => return Err("unknown PNG color_type"),
                };
                if data[10] != 0 || data[11] != 0 || data[12] > 1 {
                    return Err("invalid PNG compression/filter/interlace method");
                }
            }
            b"IDAT" => {
                if !seen_ihdr {
                    return Err("PNG IDAT precedes IHDR");
                }
                seen_idat = true;
            }
            b"acTL" => {
                if len >= 4 {
                    let nf = u32::from_be_bytes([data[0], data[1], data[2], data[3]]);
                    if nf > 0 {
                        animated_frames = nf;
                    }
                }
            }
            b"iCCP" => has_icc = true,
            b"eXIf" => has_exif = true,
            b"pHYs" => {
                if len == 9 && data[8] == 1 {
                    let ppm_x = u32::from_be_bytes([data[0], data[1], data[2], data[3]]);
                    let ppm_y = u32::from_be_bytes([data[4], data[5], data[6], data[7]]);
                    let dx = ((ppm_x as f64) * 0.0254).round() as u32;
                    let dy = ((ppm_y as f64) * 0.0254).round() as u32;
                    if dx > 0 && dy > 0 {
                        dpi_xy = Some((dx, dy));
                    }
                }
            }
            b"IEND" => {
                seen_iend = true;
                break;
            }
            _ => {}
        }
        pos += 12 + len;
    }

    if !seen_ihdr || !seen_idat || !seen_iend {
        return Err("PNG missing IHDR, IDAT, or IEND terminator");
    }

    Ok(RasterStreamDiagnostic {
        format: "png",
        width,
        height,
        bit_depth,
        channels,
        animated_frames,
        has_icc_profile: has_icc,
        has_exif_block: has_exif,
        dpi_xy,
        structurally_complete: true,
    })
}

fn png_crc32(buf: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in buf {
        crc ^= b as u32;
        for _ in 0..8 {
            if (crc & 1) != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    !crc
}

pub fn probe_jpeg_stream_deep(bytes: &[u8]) -> Result<RasterStreamDiagnostic, &'static str> {
    if bytes.len() < 4 || bytes[0] != 0xFF || bytes[1] != 0xD8 {
        return Err("missing JPEG SOI 0xFFD8");
    }
    let mut pos = 2usize;
    let mut width = 0u32;
    let mut height = 0u32;
    let mut precision = 8u8;
    let mut channels = 0u8;
    let mut seen_sof = false;
    let mut seen_sos = false;
    let mut has_icc = false;
    let mut has_exif = false;
    let mut dpi_xy = None;

    while pos + 1 < bytes.len() {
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
        if marker == 0x00 || (0xD0..=0xD7).contains(&marker) || marker == 0x01 {
            continue;
        }
        if marker == 0xD9 {
            break;
        }
        if pos + 2 > bytes.len() {
            return Err("truncated JPEG segment length");
        }
        let seg_len = u16::from_be_bytes([bytes[pos], bytes[pos + 1]]) as usize;
        if seg_len < 2 || pos + seg_len > bytes.len() {
            return Err("JPEG segment overflows stream");
        }
        let seg = &bytes[pos + 2..pos + seg_len];

        match marker {
            0xE0 => {
                if seg.len() >= 12 && &seg[0..5] == b"JFIF\0" && seg[7] == 1 {
                    let dx = u16::from_be_bytes([seg[8], seg[9]]) as u32;
                    let dy = u16::from_be_bytes([seg[10], seg[11]]) as u32;
                    if dx > 0 && dy > 0 {
                        dpi_xy = Some((dx, dy));
                    }
                }
            }
            0xE1 => {
                if seg.starts_with(b"Exif\0\0") {
                    has_exif = true;
                }
            }
            0xE2 => {
                if seg.starts_with(b"ICC_PROFILE\0") {
                    has_icc = true;
                }
            }
            0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF => {
                if seg.len() < 6 {
                    return Err("truncated JPEG SOF header");
                }
                precision = seg[0];
                height = u16::from_be_bytes([seg[1], seg[2]]) as u32;
                width = u16::from_be_bytes([seg[3], seg[4]]) as u32;
                channels = seg[5];
                if width == 0 || height == 0 || !matches!(channels, 1 | 3 | 4) {
                    return Err("invalid JPEG SOF dimensions or component count");
                }
                seen_sof = true;
            }
            0xDA => {
                seen_sos = true;
                break;
            }
            _ => {}
        }
        pos += seg_len;
    }

    if !seen_sof || !seen_sos {
        return Err("JPEG missing SOF or SOS scan data");
    }
    let has_eoi = bytes.windows(2).rev().take(64).any(|w| w == [0xFF, 0xD9]);
    Ok(RasterStreamDiagnostic {
        format: "jpeg",
        width,
        height,
        bit_depth: precision,
        channels,
        animated_frames: 1,
        has_icc_profile: has_icc,
        has_exif_block: has_exif,
        dpi_xy,
        structurally_complete: has_eoi,
    })
}

pub fn probe_gif_stream_deep(bytes: &[u8]) -> Result<RasterStreamDiagnostic, &'static str> {
    if bytes.len() < 14 || (!bytes.starts_with(b"GIF87a") && !bytes.starts_with(b"GIF89a")) {
        return Err("missing GIF87a/GIF89a header");
    }
    let width = u16::from_le_bytes([bytes[6], bytes[7]]) as u32;
    let height = u16::from_le_bytes([bytes[8], bytes[9]]) as u32;
    if width == 0 || height == 0 {
        return Err("zero GIF logical screen width or height");
    }
    let packed = bytes[10];
    let mut pos = 13usize;
    if (packed & 0x80) != 0 {
        let gct_entries = 1usize << ((packed & 0x07) + 1);
        pos += gct_entries * 3;
    }
    if pos > bytes.len() {
        return Err("GIF global color table truncated");
    }

    let mut frames = 0u32;
    let mut seen_trailer = false;
    while pos < bytes.len() {
        match bytes[pos] {
            0x3B => {
                seen_trailer = true;
                break;
            }
            0x21 => {
                if pos + 2 >= bytes.len() {
                    return Err("truncated GIF extension introducer");
                }
                pos += 2;
                pos = skip_gif_sub_blocks(bytes, pos)?;
            }
            0x2C => {
                if pos + 10 > bytes.len() {
                    return Err("truncated GIF image descriptor");
                }
                let l_packed = bytes[pos + 9];
                pos += 10;
                if (l_packed & 0x80) != 0 {
                    let lct_entries = 1usize << ((l_packed & 0x07) + 1);
                    pos += lct_entries * 3;
                }
                if pos >= bytes.len() {
                    return Err("truncated GIF LZW minimum code size");
                }
                pos += 1;
                pos = skip_gif_sub_blocks(bytes, pos)?;
                frames += 1;
            }
            _ => break,
        }
    }

    if frames == 0 {
        return Err("GIF contains zero image descriptors");
    }
    Ok(RasterStreamDiagnostic {
        format: "gif",
        width,
        height,
        bit_depth: 8,
        channels: 4,
        animated_frames: frames,
        has_icc_profile: false,
        has_exif_block: false,
        dpi_xy: None,
        structurally_complete: seen_trailer,
    })
}

fn skip_gif_sub_blocks(bytes: &[u8], mut pos: usize) -> Result<usize, &'static str> {
    while pos < bytes.len() {
        let sz = bytes[pos] as usize;
        pos += 1;
        if sz == 0 {
            return Ok(pos);
        }
        if pos + sz > bytes.len() {
            return Err("GIF data sub-block truncated");
        }
        pos += sz;
    }
    Err("unterminated GIF sub-block chain")
}

pub fn probe_bmp_stream_deep(bytes: &[u8]) -> Result<RasterStreamDiagnostic, &'static str> {
    if bytes.len() < 26 || &bytes[0..2] != b"BM" {
        return Err("missing BMP 'BM' magic");
    }
    let pixel_offset = u32::from_le_bytes([bytes[10], bytes[11], bytes[12], bytes[13]]) as usize;
    let dib_size = u32::from_le_bytes([bytes[14], bytes[15], bytes[16], bytes[17]]);
    if !matches!(dib_size, 12 | 40 | 52 | 56 | 108 | 124) {
        return Err("unsupported BMP DIB header size");
    }

    let (width, height, bpp, compression) = if dib_size == 12 {
        let w = u16::from_le_bytes([bytes[18], bytes[19]]) as u32;
        let h = u16::from_le_bytes([bytes[20], bytes[21]]) as u32;
        let b = u16::from_le_bytes([bytes[24], bytes[25]]) as u8;
        (w, h, b, 0u32)
    } else {
        if bytes.len() < 34 {
            return Err("truncated BITMAPINFOHEADER");
        }
        let w = i32::from_le_bytes([bytes[18], bytes[19], bytes[20], bytes[21]]);
        let h = i32::from_le_bytes([bytes[22], bytes[23], bytes[24], bytes[25]]);
        let b = u16::from_le_bytes([bytes[28], bytes[29]]) as u8;
        let comp = u32::from_le_bytes([bytes[30], bytes[31], bytes[32], bytes[33]]);
        if w <= 0 || h == 0 {
            return Err("non-positive BMP width or zero height");
        }
        (w as u32, h.unsigned_abs(), b, comp)
    };

    if !matches!(bpp, 1 | 4 | 8 | 16 | 24 | 32) {
        return Err("invalid BMP bits-per-pixel");
    }
    if pixel_offset > bytes.len() {
        return Err("BMP pixel offset exceeds file length");
    }
    if compression == 0 {
        let stride = (width as u64 * bpp as u64).div_ceil(32) * 4;
        let required = (pixel_offset as u64).saturating_add(stride.saturating_mul(height as u64));
        if (bytes.len() as u64) < required {
            return Err("uncompressed BMP pixel array shorter than stride * height");
        }
    }

    Ok(RasterStreamDiagnostic {
        format: "bmp",
        width,
        height,
        bit_depth: bpp,
        channels: if bpp == 32 { 4 } else { 3 },
        animated_frames: 1,
        has_icc_profile: dib_size == 124,
        has_exif_block: false,
        dpi_xy: None,
        structurally_complete: true,
    })
}

pub(crate) fn validate_package_raster_streams(
    pkg: &OpcPackage,
    rep: &mut ValidationReport,
) -> Vec<(String, RasterStreamDiagnostic)> {
    let mut results = Vec::new();
    for (part_name, payload) in &pkg.entries {
        let lower = part_name.to_ascii_lowercase();
        let bytes = payload.bytes();
        let res = if lower.ends_with(".png") {
            Some(probe_png_stream_deep(bytes))
        } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
            Some(probe_jpeg_stream_deep(bytes))
        } else if lower.ends_with(".gif") {
            Some(probe_gif_stream_deep(bytes))
        } else if lower.ends_with(".bmp") {
            Some(probe_bmp_stream_deep(bytes))
        } else {
            None
        };

        if let Some(outcome) = res {
            match outcome {
                Ok(diag) => {
                    if !diag.structurally_complete {
                        rep.push(
                            "RASTER_STREAM_MISSING_TRAILER",
                            WordConformanceTier::Warning,
                            Some(part_name.clone()),
                            format!(
                                "{} stream '{}' missing clean EOI/trailer marker",
                                diag.format, part_name
                            ),
                        );
                    }
                    results.push((part_name.clone(), diag));
                }
                Err(reason) => {
                    rep.push(
                        "RASTER_STREAM_CORRUPT",
                        WordConformanceTier::ContentLoss,
                        Some(part_name.clone()),
                        format!("corrupt raster media stream '{}': {}", part_name, reason),
                    );
                }
            }
        }
    }
    results
}
