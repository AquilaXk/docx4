// SPDX-License-Identifier: MIT OR Apache-2.0
//! Full EXIF IFD metadata parser, complete dihedral D4 (`1..=8`) orientation transforms,
//! and multi-entry Windows `ICO`/`CUR` hot-spot inspector, selector, and encoder.

use crate::bmp::decode_dib_headerless;
use crate::budget::PixelBudget;
use crate::ico_tga_pnm::encode_png_rgba8;
use crate::{DecodedImage, ImageDecodeError};

const MAX_IFD_ENTRIES: usize = 512;
const MAX_ICO_ENTRIES: usize = 256;

/// Rich EXIF metadata extracted from a TIFF or JPEG APP1 `Exif\0\0` payload.
#[derive(Debug, Clone, PartialEq)]
pub struct ExifMetadata {
    pub orientation: u8,
    pub make: Option<String>,
    pub model: Option<String>,
    pub software: Option<String>,
    pub date_time: Option<String>,
    pub x_resolution_dpi: Option<f32>,
    pub y_resolution_dpi: Option<f32>,
    pub focal_length_mm: Option<f32>,
    pub iso_speed: Option<u32>,
}

impl Default for ExifMetadata {
    fn default() -> Self {
        Self {
            orientation: 1,
            make: None,
            model: None,
            software: None,
            date_time: None,
            x_resolution_dpi: None,
            y_resolution_dpi: None,
            focal_length_mm: None,
            iso_speed: None,
        }
    }
}

/// Parses an EXIF TIFF block (little-endian `II*\0` or big-endian `MM\0*`) with Fail-Closed bounds.
pub fn parse_exif_tiff_block(tiff: &[u8]) -> Result<ExifMetadata, ImageDecodeError> {
    if tiff.len() < 8 {
        return Err(ImageDecodeError::TruncatedData);
    }
    let le = match &tiff[0..4] {
        b"II*\0" => true,
        b"MM\0*" => false,
        _ => {
            return Err(ImageDecodeError::InvalidHeader(
                "bad EXIF TIFF endianness magic",
            ))
        }
    };
    let ifd0_off = read_u32(tiff, 4, le)? as usize;
    let mut meta = ExifMetadata::default();
    let mut res_unit = 2u16;
    let mut exif_sub_ifd: Option<usize> = None;
    parse_ifd_table(tiff, ifd0_off, le, |tag, typ, cnt, val_off| {
        apply_ifd0_tag(
            tiff,
            le,
            ifd0_off,
            tag,
            typ,
            cnt,
            val_off,
            &mut meta,
            &mut res_unit,
            &mut exif_sub_ifd,
        );
    })?;
    if res_unit == 3 {
        meta.x_resolution_dpi = meta.x_resolution_dpi.map(|v| v * 2.54);
        meta.y_resolution_dpi = meta.y_resolution_dpi.map(|v| v * 2.54);
    }
    if let Some(sub_off) = exif_sub_ifd {
        parse_exif_sub_ifd(tiff, sub_off, le, &mut meta);
    }
    Ok(meta)
}

#[allow(clippy::too_many_arguments)]
fn apply_ifd0_tag(
    tiff: &[u8],
    le: bool,
    ifd0_off: usize,
    tag: u16,
    typ: u16,
    cnt: u32,
    val_off: usize,
    meta: &mut ExifMetadata,
    res_unit: &mut u16,
    exif_sub_ifd: &mut Option<usize>,
) {
    match tag {
        0x0112 => {
            if let Some(v) = read_inline_u16(tiff, typ, val_off, le) {
                if (1..=8).contains(&v) {
                    meta.orientation = v as u8;
                }
            }
        }
        0x010F => meta.make = read_ascii_tag(tiff, typ, cnt, val_off, le),
        0x0110 => meta.model = read_ascii_tag(tiff, typ, cnt, val_off, le),
        0x0131 => meta.software = read_ascii_tag(tiff, typ, cnt, val_off, le),
        0x0132 => meta.date_time = read_ascii_tag(tiff, typ, cnt, val_off, le),
        0x011A => meta.x_resolution_dpi = read_rational_f32(tiff, typ, val_off, le),
        0x011B => meta.y_resolution_dpi = read_rational_f32(tiff, typ, val_off, le),
        0x0128 => {
            if let Some(u) = read_inline_u16(tiff, typ, val_off, le) {
                *res_unit = u;
            }
        }
        0x8769 if typ == 4 => {
            if let Ok(sub) = read_u32(tiff, val_off, le) {
                if (sub as usize) != ifd0_off {
                    *exif_sub_ifd = Some(sub as usize);
                }
            }
        }
        _ => {}
    }
}

fn parse_exif_sub_ifd(tiff: &[u8], sub_off: usize, le: bool, meta: &mut ExifMetadata) {
    if parse_ifd_table(tiff, sub_off, le, |tag, typ, _cnt, val_off| match tag {
        0x920A => meta.focal_length_mm = read_rational_f32(tiff, typ, val_off, le),
        0x8827 => {
            if let Some(v) = read_inline_u16(tiff, typ, val_off, le) {
                meta.iso_speed = Some(v as u32);
            }
        }
        _ => {}
    })
    .is_err()
    {}
}

fn parse_ifd_table<F>(
    tiff: &[u8],
    ifd_off: usize,
    le: bool,
    mut visitor: F,
) -> Result<(), ImageDecodeError>
where
    F: FnMut(u16, u16, u32, usize),
{
    if ifd_off + 2 > tiff.len() {
        return Err(ImageDecodeError::TruncatedData);
    }
    let count = read_u16(tiff, ifd_off, le)? as usize;
    if count > MAX_IFD_ENTRIES {
        return Err(ImageDecodeError::InvalidHeader(
            "EXIF IFD entry count exceeds limit",
        ));
    }
    let table_end = ifd_off
        .checked_add(2)
        .and_then(|v| v.checked_add(count * 12))
        .ok_or(ImageDecodeError::TruncatedData)?;
    if table_end > tiff.len() {
        return Err(ImageDecodeError::TruncatedData);
    }
    for i in 0..count {
        let e = ifd_off + 2 + i * 12;
        let tag = read_u16(tiff, e, le)?;
        let typ = read_u16(tiff, e + 2, le)?;
        let cnt = read_u32(tiff, e + 4, le)?;
        visitor(tag, typ, cnt, e + 8);
    }
    Ok(())
}

fn read_inline_u16(tiff: &[u8], typ: u16, val_off: usize, le: bool) -> Option<u16> {
    if typ == 3 {
        read_u16(tiff, val_off, le).ok()
    } else if typ == 4 {
        read_u32(tiff, val_off, le).ok().map(|v| v as u16)
    } else {
        None
    }
}

fn read_ascii_tag(tiff: &[u8], typ: u16, cnt: u32, val_off: usize, le: bool) -> Option<String> {
    if typ != 2 || cnt == 0 || cnt > 4096 {
        return None;
    }
    let len = cnt as usize;
    let slice = if len <= 4 {
        tiff.get(val_off..val_off + len)?
    } else {
        let off = read_u32(tiff, val_off, le).ok()? as usize;
        tiff.get(off..off.checked_add(len)?)?
    };
    let trimmed = slice
        .iter()
        .position(|&b| b == 0)
        .map_or(slice, |z| &slice[..z]);
    std::str::from_utf8(trimmed)
        .ok()
        .map(|s| s.trim().to_string())
}

fn read_rational_f32(tiff: &[u8], typ: u16, val_off: usize, le: bool) -> Option<f32> {
    if typ != 5 {
        return None;
    }
    let off = read_u32(tiff, val_off, le).ok()? as usize;
    let num = read_u32(tiff, off, le).ok()? as f32;
    let den = read_u32(tiff, off + 4, le).ok()? as f32;
    if den.abs() < 1e-6 {
        None
    } else {
        Some(num / den)
    }
}

/// Applies all 8 EXIF orientation transforms (`1..=8`, full dihedral group D4 including 5 & 7).
pub fn apply_exif_orientation_complete(img: &DecodedImage, orientation: u8) -> DecodedImage {
    let w = img.width as usize;
    let h = img.height as usize;
    if w == 0 || h == 0 || !matches!(orientation, 2..=8) {
        return img.clone();
    }
    let swaps_axes = matches!(orientation, 5..=8);
    let (dw, dh) = if swaps_axes { (h, w) } else { (w, h) };
    let mut out = vec![0u8; dw * dh * 4];
    for y in 0..h {
        for x in 0..w {
            let (dx, dy) = map_exif_coord(orientation, x, y, w, h);
            let s = (y * w + x) * 4;
            let d = (dy * dw + dx) * 4;
            out[d..d + 4].copy_from_slice(&img.rgba[s..s + 4]);
        }
    }
    DecodedImage {
        width: dw as u32,
        height: dh as u32,
        rgba: out,
    }
}

#[inline]
fn map_exif_coord(ori: u8, x: usize, y: usize, w: usize, h: usize) -> (usize, usize) {
    match ori {
        2 => (w - 1 - x, y),
        3 => (w - 1 - x, h - 1 - y),
        4 => (x, h - 1 - y),
        5 => (y, x),
        6 => (h - 1 - y, x),
        7 => (h - 1 - y, w - 1 - x),
        8 => (y, w - 1 - x),
        _ => (x, y),
    }
}

/// Resource kind for a Windows ICO/CUR container.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IcoResourceKind {
    Icon,
    Cursor,
}

/// Parsed directory entry metadata from an ICO or CUR container.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IcoEntryInfo {
    pub index: usize,
    pub width: u32,
    pub height: u32,
    pub color_count: u8,
    pub planes_or_hotspot_x: u16,
    pub bpp_or_hotspot_y: u16,
    pub data_offset: usize,
    pub data_size: usize,
    pub is_png_payload: bool,
}

/// Parsed multi-entry ICO/CUR directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IcoDirectory {
    pub kind: IcoResourceKind,
    pub entries: Vec<IcoEntryInfo>,
}

/// Parses an ICO or CUR directory table with Fail-Closed bounds checks on all offsets/sizes.
pub fn parse_ico_directory(bytes: &[u8]) -> Result<IcoDirectory, ImageDecodeError> {
    if bytes.len() < 6 {
        return Err(ImageDecodeError::TruncatedData);
    }
    let reserved = u16::from_le_bytes([bytes[0], bytes[1]]);
    let kind = match u16::from_le_bytes([bytes[2], bytes[3]]) {
        1 => IcoResourceKind::Icon,
        2 => IcoResourceKind::Cursor,
        _ => {
            return Err(ImageDecodeError::InvalidHeader(
                "invalid ICO/CUR resource type",
            ))
        }
    };
    let count = u16::from_le_bytes([bytes[4], bytes[5]]) as usize;
    if reserved != 0 || count == 0 || count > MAX_ICO_ENTRIES {
        return Err(ImageDecodeError::InvalidHeader(
            "invalid ICO/CUR entry count",
        ));
    }
    if bytes.len() < 6 + count * 16 {
        return Err(ImageDecodeError::TruncatedData);
    }
    let mut entries = Vec::with_capacity(count);
    for i in 0..count {
        entries.push(parse_single_ico_entry(bytes, i)?);
    }
    Ok(IcoDirectory { kind, entries })
}

fn parse_single_ico_entry(bytes: &[u8], i: usize) -> Result<IcoEntryInfo, ImageDecodeError> {
    let e = 6 + i * 16;
    let width = if bytes[e] == 0 { 256 } else { bytes[e] as u32 };
    let height = if bytes[e + 1] == 0 {
        256
    } else {
        bytes[e + 1] as u32
    };
    let data_size =
        u32::from_le_bytes([bytes[e + 8], bytes[e + 9], bytes[e + 10], bytes[e + 11]]) as usize;
    let data_offset =
        u32::from_le_bytes([bytes[e + 12], bytes[e + 13], bytes[e + 14], bytes[e + 15]]) as usize;
    let end = data_offset
        .checked_add(data_size)
        .ok_or(ImageDecodeError::TruncatedData)?;
    if end > bytes.len() || data_size < 12 {
        return Err(ImageDecodeError::TruncatedData);
    }
    Ok(IcoEntryInfo {
        index: i,
        width,
        height,
        color_count: bytes[e + 2],
        planes_or_hotspot_x: u16::from_le_bytes([bytes[e + 4], bytes[e + 5]]),
        bpp_or_hotspot_y: u16::from_le_bytes([bytes[e + 6], bytes[e + 7]]),
        data_offset,
        data_size,
        is_png_payload: bytes[data_offset..end].starts_with(b"\x89PNG\r\n\x1a\n"),
    })
}

/// Selects the closest ICO/CUR entry matching `target_size` (preferring >= target, higher bpp).
pub fn select_ico_entry_for_size(dir: &IcoDirectory, target_size: u32) -> Option<IcoEntryInfo> {
    dir.entries.iter().copied().min_by_key(|e| {
        let max_dim = e.width.max(e.height);
        let undersize_penalty = if max_dim < target_size { 10_000u32 } else { 0 };
        let diff = max_dim.abs_diff(target_size);
        let bpp_rank = u16::MAX - e.bpp_or_hotspot_y;
        (undersize_penalty + diff, bpp_rank)
    })
}

/// Decodes a specific `IcoEntryInfo` from the container bytes respecting `PixelBudget`.
pub fn decode_ico_entry(
    bytes: &[u8],
    entry: &IcoEntryInfo,
    budget: &PixelBudget,
) -> Result<DecodedImage, ImageDecodeError> {
    let end = entry
        .data_offset
        .checked_add(entry.data_size)
        .ok_or(ImageDecodeError::TruncatedData)?;
    if end > bytes.len() {
        return Err(ImageDecodeError::TruncatedData);
    }
    let payload = &bytes[entry.data_offset..end];
    if entry.is_png_payload {
        return DecodedImage::decode_auto_with_budget(payload, budget);
    }
    let mut patched = payload.to_vec();
    if patched.len() >= 16 {
        let hdr_sz = u32::from_le_bytes([patched[0], patched[1], patched[2], patched[3]]);
        if hdr_sz >= 40 {
            let raw_h = i32::from_le_bytes([patched[8], patched[9], patched[10], patched[11]]);
            patched[8..12].copy_from_slice(&(raw_h / 2).to_le_bytes());
        }
    }
    decode_dib_headerless(&patched, budget)
}

/// Encodes one or more images as PNG-in-ICO or PNG-in-CUR (with optional per-entry hotspots).
pub fn encode_ico_or_cur_png(
    kind: IcoResourceKind,
    items: &[(&DecodedImage, u16, u16)],
) -> Result<Vec<u8>, ImageDecodeError> {
    if items.is_empty() || items.len() > MAX_ICO_ENTRIES {
        return Err(ImageDecodeError::InvalidHeader(
            "invalid ICO/CUR encode item count",
        ));
    }
    let payloads = encode_ico_png_payloads(items)?;
    let mut out = Vec::new();
    let type_id: u16 = match kind {
        IcoResourceKind::Icon => 1,
        IcoResourceKind::Cursor => 2,
    };
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&type_id.to_le_bytes());
    out.extend_from_slice(&(items.len() as u16).to_le_bytes());
    let mut cur_offset = (6 + items.len() * 16) as u32;
    for (idx, &(img, hx, hy)) in items.iter().enumerate() {
        write_ico_dir_entry(
            &mut out,
            kind,
            img,
            hx,
            hy,
            payloads[idx].len() as u32,
            cur_offset,
        );
        cur_offset += payloads[idx].len() as u32;
    }
    for p in payloads {
        out.extend_from_slice(&p);
    }
    Ok(out)
}

fn encode_ico_png_payloads(
    items: &[(&DecodedImage, u16, u16)],
) -> Result<Vec<Vec<u8>>, ImageDecodeError> {
    let mut payloads = Vec::with_capacity(items.len());
    for &(img, _, _) in items {
        if img.width == 0 || img.height == 0 || img.width > 256 || img.height > 256 {
            return Err(ImageDecodeError::DimensionsTooLarge {
                width: img.width,
                height: img.height,
            });
        }
        payloads.push(encode_png_rgba8(img)?);
    }
    Ok(payloads)
}

fn write_ico_dir_entry(
    out: &mut Vec<u8>,
    kind: IcoResourceKind,
    img: &DecodedImage,
    hx: u16,
    hy: u16,
    len: u32,
    offset: u32,
) {
    out.push(if img.width >= 256 { 0 } else { img.width as u8 });
    out.push(if img.height >= 256 {
        0
    } else {
        img.height as u8
    });
    out.push(0);
    out.push(0);
    let (f4, f6) = match kind {
        IcoResourceKind::Icon => (1u16, 32u16),
        IcoResourceKind::Cursor => (hx, hy),
    };
    out.extend_from_slice(&f4.to_le_bytes());
    out.extend_from_slice(&f6.to_le_bytes());
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(&offset.to_le_bytes());
}

fn read_u16(b: &[u8], off: usize, le: bool) -> Result<u16, ImageDecodeError> {
    if off + 2 > b.len() {
        return Err(ImageDecodeError::TruncatedData);
    }
    Ok(if le {
        u16::from_le_bytes([b[off], b[off + 1]])
    } else {
        u16::from_be_bytes([b[off], b[off + 1]])
    })
}

fn read_u32(b: &[u8], off: usize, le: bool) -> Result<u32, ImageDecodeError> {
    if off + 4 > b.len() {
        return Err(ImageDecodeError::TruncatedData);
    }
    Ok(if le {
        u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
    } else {
        u32::from_be_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
    })
}
