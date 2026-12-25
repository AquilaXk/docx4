use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::OpcPackage;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageColorDpiMetadata {
    pub part_name: String,
    pub exif_orientation: Option<u16>,
    pub dpi_x: Option<u32>,
    pub dpi_y: Option<u32>,
    pub has_icc_profile: bool,
    pub is_cmyk_jpeg: bool,
}

pub fn audit_package_media_exif_dpi_and_icc(
    pkg: &OpcPackage,
    rep: &mut ValidationReport,
) -> Vec<ImageColorDpiMetadata> {
    let mut out = Vec::new();
    for (part_name, payload) in &pkg.entries {
        if !part_name.starts_with("word/media/") {
            continue;
        }
        let bytes = payload.bytes();
        if bytes.starts_with(&[0xFF, 0xD8]) {
            let meta = extract_jpeg_exif_dpi_icc(part_name, bytes, rep);
            out.push(meta);
        } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            let meta = extract_png_dpi_icc(part_name, bytes, rep);
            out.push(meta);
        }
    }
    out
}

fn extract_jpeg_exif_dpi_icc(
    part_name: &str,
    bytes: &[u8],
    rep: &mut ValidationReport,
) -> ImageColorDpiMetadata {
    let mut orient = None;
    let mut dpi_x = None;
    let mut dpi_y = None;
    let mut has_icc = false;
    let mut is_cmyk = false;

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
        let marker = bytes[pos];
        pos += 1;
        if marker == 0xD9 || marker == 0xDA {
            break;
        }
        if marker == 0x00 || (0xD0..=0xD7).contains(&marker) {
            continue;
        }
        if pos + 2 > bytes.len() {
            break;
        }
        let slen = u16::from_be_bytes([bytes[pos], bytes[pos + 1]]) as usize;
        if slen < 2 || pos + slen > bytes.len() {
            break;
        }
        let seg = &bytes[pos + 2..pos + slen];

        match marker {
            0xE0 => {
                if seg.len() >= 12 && seg.starts_with(b"JFIF\0") {
                    let units = seg[7];
                    let x = u16::from_be_bytes([seg[8], seg[9]]) as u32;
                    let y = u16::from_be_bytes([seg[10], seg[11]]) as u32;
                    if units == 1 && x > 0 && y > 0 {
                        dpi_x = Some(x);
                        dpi_y = Some(y);
                    } else if units == 2 && x > 0 && y > 0 {
                        dpi_x = Some(((x as f64) * 2.54).round() as u32);
                        dpi_y = Some(((y as f64) * 2.54).round() as u32);
                    }
                }
            }
            0xE1 => {
                if seg.len() >= 14 && seg.starts_with(b"Exif\0\0") {
                    orient = parse_exif_orientation_tag(&seg[6..]);
                    if let Some(o) = orient {
                        if !(1..=8).contains(&o) {
                            rep.push(
                                "EXIF_INVALID_ORIENTATION_CODE",
                                WordConformanceTier::Warning,
                                Some(part_name.to_string()),
                                format!("JPEG Exif Orientation tag={} outside [1..8]", o),
                            );
                        }
                    }
                }
            }
            0xE2 => {
                if seg.starts_with(b"ICC_PROFILE\0") {
                    has_icc = true;
                }
            }
            0xC0..=0xC2 if seg.len() >= 6 && seg[5] == 4 => {
                is_cmyk = true;
            }
            _ => {}
        }
        pos += slen;
    }

    ImageColorDpiMetadata {
        part_name: part_name.to_string(),
        exif_orientation: orient,
        dpi_x,
        dpi_y,
        has_icc_profile: has_icc,
        is_cmyk_jpeg: is_cmyk,
    }
}

pub(crate) fn parse_exif_orientation_tag(tiff_buf: &[u8]) -> Option<u16> {
    if tiff_buf.len() < 8 {
        return None;
    }
    let big = match &tiff_buf[0..2] {
        b"II" => false,
        b"MM" => true,
        _ => return None,
    };
    let rd16 = |off: usize| -> Option<u16> {
        let b = tiff_buf.get(off..off + 2)?;
        Some(if big {
            u16::from_be_bytes([b[0], b[1]])
        } else {
            u16::from_le_bytes([b[0], b[1]])
        })
    };
    let rd32 = |off: usize| -> Option<u32> {
        let b = tiff_buf.get(off..off + 4)?;
        Some(if big {
            u32::from_be_bytes([b[0], b[1], b[2], b[3]])
        } else {
            u32::from_le_bytes([b[0], b[1], b[2], b[3]])
        })
    };
    if rd16(2)? != 42 {
        return None;
    }
    let ifd0 = rd32(4)? as usize;
    let count = rd16(ifd0)? as usize;
    for i in 0..count.min(256) {
        let eoff = ifd0 + 2 + i * 12;
        let tag = rd16(eoff)?;
        if tag == 0x0112 {
            return rd16(eoff + 8);
        }
    }
    None
}

fn extract_png_dpi_icc(
    part_name: &str,
    bytes: &[u8],
    rep: &mut ValidationReport,
) -> ImageColorDpiMetadata {
    let mut dpi_x = None;
    let mut dpi_y = None;
    let mut has_icc = false;
    let mut orient = None;

    let mut pos = 8usize;
    while pos + 12 <= bytes.len() {
        let clen = u32::from_be_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]])
            as usize;
        let ctype = &bytes[pos + 4..pos + 8];
        if pos + 12 + clen > bytes.len() {
            break;
        }
        let data = &bytes[pos + 8..pos + 8 + clen];
        match ctype {
            b"pHYs" if clen == 9 && data[8] == 1 => {
                let px = u32::from_be_bytes([data[0], data[1], data[2], data[3]]);
                let py = u32::from_be_bytes([data[4], data[5], data[6], data[7]]);
                let dx = ((px as f64) * 0.0254).round() as u32;
                let dy = ((py as f64) * 0.0254).round() as u32;
                if dx > 100_000 || dy > 100_000 {
                    rep.push(
                        "PNG_PHYS_EXTREME_DPI",
                        WordConformanceTier::Warning,
                        Some(part_name.to_string()),
                        format!("PNG pHYs specifies extreme DPI ({}, {})", dx, dy),
                    );
                }
                dpi_x = Some(dx);
                dpi_y = Some(dy);
            }
            b"iCCP" => has_icc = true,
            b"eXIf" => orient = parse_exif_orientation_tag(data),
            b"IEND" => break,
            _ => {}
        }
        pos += 12 + clen;
    }

    ImageColorDpiMetadata {
        part_name: part_name.to_string(),
        exif_orientation: orient,
        dpi_x,
        dpi_y,
        has_icc_profile: has_icc,
        is_cmyk_jpeg: false,
    }
}
