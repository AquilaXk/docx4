// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::{ValidationReport, WordConformanceTier};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SniffedMediaKind {
    Png,
    Jpeg,
    Gif,
    Bmp,
    Tiff,
    Webp,
    IcoOrCur,
    WmfAldus,
    WmfStandard,
    Emf,
    SvgXml,
    TrueTypeFont,
    OpenTypeCffFont,
    TrueTypeCollection,
    Woff1Font,
    ObfuscatedOdttfFont,
    GlbModel3d,
    Ole2CompoundFile,
    ZipPackage,
    UnknownBinary,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MediaSafetyLimits {
    pub max_dimension_px: u32,
    pub max_total_pixels: u64,
    pub max_decoded_rgba_bytes: u64,
    pub forbid_svg_active_scripts: bool,
}

impl Default for MediaSafetyLimits {
    fn default() -> Self {
        Self {
            max_dimension_px: 32_768,
            max_total_pixels: 100_000_000,
            max_decoded_rgba_bytes: 512 * 1024 * 1024,
            forbid_svg_active_scripts: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaInspection {
    pub kind: SniffedMediaKind,
    pub dimensions: Option<(u32, u32)>,
    pub byte_len: usize,
    pub has_svg_script_risk: bool,
}

pub fn inspect_media_bytes(part_name: &str, bytes: &[u8]) -> MediaInspection {
    let lower = part_name.to_ascii_lowercase();
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        let dims = if bytes.len() >= 24 && &bytes[12..16] == b"IHDR" {
            let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
            let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
            Some((w, h))
        } else {
            None
        };
        return MediaInspection {
            kind: SniffedMediaKind::Png,
            dimensions: dims,
            byte_len: bytes.len(),
            has_svg_script_risk: false,
        };
    }

    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return MediaInspection {
            kind: SniffedMediaKind::Jpeg,
            dimensions: sniff_jpeg_dimensions(bytes),
            byte_len: bytes.len(),
            has_svg_script_risk: false,
        };
    }

    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        let dims = if bytes.len() >= 10 {
            let w = u16::from_le_bytes([bytes[6], bytes[7]]) as u32;
            let h = u16::from_le_bytes([bytes[8], bytes[9]]) as u32;
            Some((w, h))
        } else {
            None
        };
        return MediaInspection {
            kind: SniffedMediaKind::Gif,
            dimensions: dims,
            byte_len: bytes.len(),
            has_svg_script_risk: false,
        };
    }

    if bytes.starts_with(b"BM") && bytes.len() >= 26 {
        let dib_sz = u32::from_le_bytes([bytes[14], bytes[15], bytes[16], bytes[17]]);
        let dims = if dib_sz == 12 && bytes.len() >= 22 {
            let w = u16::from_le_bytes([bytes[18], bytes[19]]) as u32;
            let h = u16::from_le_bytes([bytes[20], bytes[21]]) as u32;
            Some((w, h))
        } else if dib_sz >= 40 && bytes.len() >= 26 {
            let w = i32::from_le_bytes([bytes[18], bytes[19], bytes[20], bytes[21]]).unsigned_abs();
            let h = i32::from_le_bytes([bytes[22], bytes[23], bytes[24], bytes[25]]).unsigned_abs();
            Some((w, h))
        } else {
            None
        };
        return MediaInspection {
            kind: SniffedMediaKind::Bmp,
            dimensions: dims,
            byte_len: bytes.len(),
            has_svg_script_risk: false,
        };
    }

    if bytes.starts_with(b"II*\x00") || bytes.starts_with(b"MM\x00*") {
        return MediaInspection {
            kind: SniffedMediaKind::Tiff,
            dimensions: sniff_tiff_dimensions(bytes),
            byte_len: bytes.len(),
            has_svg_script_risk: false,
        };
    }

    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return MediaInspection {
            kind: SniffedMediaKind::Webp,
            dimensions: None,
            byte_len: bytes.len(),
            has_svg_script_risk: false,
        };
    }

    if bytes.starts_with(&[0xD7, 0xCD, 0xC6, 0x9A]) {
        return MediaInspection {
            kind: SniffedMediaKind::WmfAldus,
            dimensions: None,
            byte_len: bytes.len(),
            has_svg_script_risk: false,
        };
    }

    if bytes.len() >= 44
        && u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) == 1
        && &bytes[40..44] == b" EMF"
    {
        return MediaInspection {
            kind: SniffedMediaKind::Emf,
            dimensions: None,
            byte_len: bytes.len(),
            has_svg_script_risk: false,
        };
    }

    if bytes.len() >= 18 {
        let mt = u16::from_le_bytes([bytes[0], bytes[1]]);
        let hs = u16::from_le_bytes([bytes[2], bytes[3]]);
        if (mt == 1 || mt == 2) && hs == 9 {
            return MediaInspection {
                kind: SniffedMediaKind::WmfStandard,
                dimensions: None,
                byte_len: bytes.len(),
                has_svg_script_risk: false,
            };
        }
    }

    if bytes.starts_with(&[0x00, 0x00, 0x01, 0x00]) || bytes.starts_with(&[0x00, 0x00, 0x02, 0x00])
    {
        let dims = if bytes.len() >= 8 {
            let w = if bytes[6] == 0 { 256 } else { bytes[6] as u32 };
            let h = if bytes[7] == 0 { 256 } else { bytes[7] as u32 };
            Some((w, h))
        } else {
            None
        };
        return MediaInspection {
            kind: SniffedMediaKind::IcoOrCur,
            dimensions: dims,
            byte_len: bytes.len(),
            has_svg_script_risk: false,
        };
    }

    if bytes.starts_with(b"glTF") && bytes.len() >= 12 {
        return MediaInspection {
            kind: SniffedMediaKind::GlbModel3d,
            dimensions: None,
            byte_len: bytes.len(),
            has_svg_script_risk: false,
        };
    }

    if bytes.starts_with(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]) {
        return MediaInspection {
            kind: SniffedMediaKind::Ole2CompoundFile,
            dimensions: None,
            byte_len: bytes.len(),
            has_svg_script_risk: false,
        };
    }

    if bytes.starts_with(b"PK\x03\x04") {
        return MediaInspection {
            kind: SniffedMediaKind::ZipPackage,
            dimensions: None,
            byte_len: bytes.len(),
            has_svg_script_risk: false,
        };
    }

    if bytes.starts_with(&[0x00, 0x01, 0x00, 0x00]) || bytes.starts_with(b"true") {
        return MediaInspection {
            kind: SniffedMediaKind::TrueTypeFont,
            dimensions: None,
            byte_len: bytes.len(),
            has_svg_script_risk: false,
        };
    }
    if bytes.starts_with(b"OTTO") {
        return MediaInspection {
            kind: SniffedMediaKind::OpenTypeCffFont,
            dimensions: None,
            byte_len: bytes.len(),
            has_svg_script_risk: false,
        };
    }
    if bytes.starts_with(b"ttcf") {
        return MediaInspection {
            kind: SniffedMediaKind::TrueTypeCollection,
            dimensions: None,
            byte_len: bytes.len(),
            has_svg_script_risk: false,
        };
    }
    if bytes.starts_with(b"wOFF") {
        return MediaInspection {
            kind: SniffedMediaKind::Woff1Font,
            dimensions: None,
            byte_len: bytes.len(),
            has_svg_script_risk: false,
        };
    }
    if lower.ends_with(".odttf") && bytes.len() >= 32 {
        return MediaInspection {
            kind: SniffedMediaKind::ObfuscatedOdttfFont,
            dimensions: None,
            byte_len: bytes.len(),
            has_svg_script_risk: false,
        };
    }

    if let Ok(txt) = std::str::from_utf8(&bytes[..bytes.len().min(4096)]) {
        let trim = txt.trim_start_matches('\u{feff}').trim_start();
        if trim.starts_with("<svg") || (trim.starts_with("<?xml") && trim.contains("<svg")) {
            let full_txt = std::str::from_utf8(bytes).unwrap_or(txt);
            let low_svg = full_txt.to_ascii_lowercase();
            let script_risk = low_svg.contains("<script")
                || low_svg.contains("javascript:")
                || low_svg.contains("onload=")
                || low_svg.contains("<!entity");
            return MediaInspection {
                kind: SniffedMediaKind::SvgXml,
                dimensions: None,
                byte_len: bytes.len(),
                has_svg_script_risk: script_risk,
            };
        }
    }

    MediaInspection {
        kind: SniffedMediaKind::UnknownBinary,
        dimensions: None,
        byte_len: bytes.len(),
        has_svg_script_risk: false,
    }
}

fn sniff_jpeg_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    let mut i = 2usize;
    while i + 8 < bytes.len() {
        if bytes[i] != 0xFF {
            i += 1;
            continue;
        }
        while i < bytes.len() && bytes[i] == 0xFF {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let marker = bytes[i];
        i += 1;
        if marker == 0xD9 || marker == 0xDA {
            break;
        }
        if marker == 0x00 || (0xD0..=0xD8).contains(&marker) {
            continue;
        }
        if i + 2 > bytes.len() {
            break;
        }
        let seg_len = u16::from_be_bytes([bytes[i], bytes[i + 1]]) as usize;
        if seg_len < 2 || i + seg_len > bytes.len() {
            break;
        }
        if matches!(marker, 0xC0 | 0xC1 | 0xC2 | 0xC3 | 0xC9 | 0xCA) && seg_len >= 7 {
            let h = u16::from_be_bytes([bytes[i + 3], bytes[i + 4]]) as u32;
            let w = u16::from_be_bytes([bytes[i + 5], bytes[i + 6]]) as u32;
            return Some((w, h));
        }
        i += seg_len;
    }
    None
}

fn sniff_tiff_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 8 {
        return None;
    }
    let le = &bytes[0..2] == b"II";
    let rd16 = |off: usize| -> u16 {
        if le {
            u16::from_le_bytes([bytes[off], bytes[off + 1]])
        } else {
            u16::from_be_bytes([bytes[off], bytes[off + 1]])
        }
    };
    let rd32 = |off: usize| -> u32 {
        if le {
            u32::from_le_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]])
        } else {
            u32::from_be_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]])
        }
    };
    let ifd_off = rd32(4) as usize;
    if ifd_off + 2 > bytes.len() {
        return None;
    }
    let count = rd16(ifd_off) as usize;
    let mut w = None;
    let mut h = None;
    for idx in 0..count {
        let eoff = ifd_off + 2 + idx * 12;
        if eoff + 12 > bytes.len() {
            break;
        }
        let tag = rd16(eoff);
        let ftype = rd16(eoff + 2);
        let val = if ftype == 3 {
            rd16(eoff + 8) as u32
        } else {
            rd32(eoff + 8)
        };
        if tag == 256 {
            w = Some(val);
        } else if tag == 257 {
            h = Some(val);
        }
    }
    match (w, h) {
        (Some(wv), Some(hv)) => Some((wv, hv)),
        _ => None,
    }
}

pub fn audit_media_part_admission(
    part_name: &str,
    declared_mime: &str,
    bytes: &[u8],
    limits: &MediaSafetyLimits,
    rep: &mut ValidationReport,
) -> MediaInspection {
    let info = inspect_media_bytes(part_name, bytes);
    let low_part = part_name.to_ascii_lowercase();
    let low_mime = declared_mime.to_ascii_lowercase();

    let expected_png = low_mime == "image/png" || low_part.ends_with(".png");
    let expected_jpeg =
        low_mime == "image/jpeg" || low_part.ends_with(".jpg") || low_part.ends_with(".jpeg");
    let expected_gif = low_mime == "image/gif" || low_part.ends_with(".gif");
    let expected_bmp = low_mime == "image/bmp" || low_part.ends_with(".bmp");
    let expected_tiff =
        low_mime == "image/tiff" || low_part.ends_with(".tif") || low_part.ends_with(".tiff");
    let expected_emf = low_mime == "image/x-emf" || low_part.ends_with(".emf");
    let expected_wmf = low_mime == "image/x-wmf" || low_part.ends_with(".wmf");
    let expected_svg = low_mime == "image/svg+xml" || low_part.ends_with(".svg");

    let mismatch = (expected_png && info.kind != SniffedMediaKind::Png)
        || (expected_jpeg && info.kind != SniffedMediaKind::Jpeg)
        || (expected_gif && info.kind != SniffedMediaKind::Gif)
        || (expected_bmp && info.kind != SniffedMediaKind::Bmp)
        || (expected_tiff && info.kind != SniffedMediaKind::Tiff)
        || (expected_emf && info.kind != SniffedMediaKind::Emf)
        || (expected_wmf
            && !matches!(
                info.kind,
                SniffedMediaKind::WmfAldus | SniffedMediaKind::WmfStandard
            ))
        || (expected_svg && info.kind != SniffedMediaKind::SvgXml);

    if mismatch {
        rep.push(
            "MEDIA_MAGIC_MISMATCH",
            WordConformanceTier::ContentLoss,
            Some(part_name.to_string()),
            format!(
                "media part '{}' (MIME '{}') sniffed as {:?}",
                part_name, declared_mime, info.kind
            ),
        );
    }

    if !mismatch {
        if let Some((w, h)) = info.dimensions {
            if w == 0 || h == 0 {
                rep.push(
                    "MEDIA_ZERO_DIMENSION",
                    WordConformanceTier::ContentLoss,
                    Some(part_name.to_string()),
                    format!("image '{}' has zero pixel dimension {}x{}", part_name, w, h),
                );
            } else {
                let pixels = (w as u64) * (h as u64);
                let rgba_bytes = pixels.saturating_mul(4);
                if w > limits.max_dimension_px
                    || h > limits.max_dimension_px
                    || pixels > limits.max_total_pixels
                    || rgba_bytes > limits.max_decoded_rgba_bytes
                {
                    rep.push(
                        "MEDIA_PIXEL_BUDGET_EXCEEDED",
                        WordConformanceTier::OpenRefusedFatal,
                        Some(part_name.to_string()),
                        format!(
                            "image '{}' dimensions {}x{} ({} MP) exceed safety pixel budget",
                            part_name,
                            w,
                            h,
                            pixels / 1_000_000
                        ),
                    );
                }
            }
        }
    }

    if limits.forbid_svg_active_scripts && info.has_svg_script_risk {
        rep.push(
            "MEDIA_SVG_ACTIVE_SCRIPT_FORBIDDEN",
            WordConformanceTier::EditRefusedCorrupt,
            Some(part_name.to_string()),
            format!(
                "SVG part '{}' contains active script or external entity construct",
                part_name
            ),
        );
    }

    info
}
