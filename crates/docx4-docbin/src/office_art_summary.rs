// SPDX-License-Identifier: MIT OR Apache-2.0
//! `[MS-ODRAW]` Escher OfficeArt BLIP media extractor (`EMF`, `WMF`, `PICT`, `JPEG`, `PNG`, `DIB`),
//! inline `Data`-stream `PICF` picture extraction, and `[MS-OLEPS]` `\x05SummaryInformation` parser.

use crate::bookmarks_fields_shapes::{filetime_to_iso8601, parse_picf_metrics};
use crate::codepage_cjk::decode_codepage_bytes;
use docx4_opc::zlib_ffi;

const MAX_EXTRACTED_BLIPS: usize = 2_048;

/// Decoded embedded image/vector BLIP extracted from OfficeArt records or inline `PICF`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractedBlipMedia {
    pub index: usize,
    pub extension: &'static str,
    pub content_type: &'static str,
    pub bytes: Vec<u8>,
    pub picf_extents_emu: Option<(u64, u64)>,
}

/// Metadata properties decoded from the `\x05SummaryInformation` OLE property set stream.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OleSummaryMetadata {
    pub codepage: u16,
    pub title: Option<String>,
    pub subject: Option<String>,
    pub author: Option<String>,
    pub keywords: Option<String>,
    pub comments: Option<String>,
    pub template: Option<String>,
    pub last_author: Option<String>,
    pub revision_number: Option<String>,
    pub application_name: Option<String>,
    pub created_iso: Option<String>,
    pub modified_iso: Option<String>,
}

fn r_u16(b: &[u8], off: usize) -> Option<u16> {
    if off + 2 <= b.len() {
        Some(u16::from_le_bytes([b[off], b[off + 1]]))
    } else {
        None
    }
}

fn r_u32(b: &[u8], off: usize) -> Option<u32> {
    if off + 4 <= b.len() {
        Some(u32::from_le_bytes([
            b[off],
            b[off + 1],
            b[off + 2],
            b[off + 3],
        ]))
    } else {
        None
    }
}

/// Extracts all Escher/OfficeArt BLIP media items from `DggInfo` and optional `Data` stream.
pub(crate) fn extract_office_art_blips(
    dgg_slice: &[u8],
    data_stream: Option<&[u8]>,
) -> Vec<ExtractedBlipMedia> {
    let mut out = Vec::new();
    scan_escher_records(dgg_slice, data_stream, &mut out, 0);
    if let Some(ds) = data_stream {
        if out.is_empty() {
            scan_escher_records(ds, None, &mut out, 0);
        }
        if out.is_empty() {
            scan_inline_picf_blips(ds, &mut out);
        } else if out.iter().any(|b| b.picf_extents_emu.is_none()) {
            let picf_extents = collect_inline_picf_extents(ds);
            for (i, blip) in out.iter_mut().enumerate() {
                if blip.picf_extents_emu.is_none() {
                    if let Some(&ext) = picf_extents.get(i) {
                        blip.picf_extents_emu = Some(ext);
                    }
                }
            }
        }
    }
    out
}

fn collect_inline_picf_extents(ds: &[u8]) -> Vec<(u64, u64)> {
    let mut extents = Vec::new();
    let mut pos = 0usize;
    while pos + 68 <= ds.len() && extents.len() < MAX_EXTRACTED_BLIPS {
        let lcb = r_u32(ds, pos).unwrap_or(0) as usize;
        let cb_hdr = r_u16(ds, pos + 4).unwrap_or(0) as usize;
        if cb_hdr == 0x0044 && lcb > cb_hdr && pos + lcb <= ds.len() {
            if let Some(m) = parse_picf_metrics(ds, pos as u32) {
                let (cx, cy) = m.scaled_emu();
                extents.push((cx as u64, cy as u64));
            }
            pos += lcb;
        } else {
            pos += 4;
        }
    }
    extents
}

fn scan_inline_picf_blips(ds: &[u8], out: &mut Vec<ExtractedBlipMedia>) {
    let mut pos = 0usize;
    while pos + 68 <= ds.len() && out.len() < MAX_EXTRACTED_BLIPS {
        let lcb = r_u32(ds, pos).unwrap_or(0) as usize;
        let cb_hdr = r_u16(ds, pos + 4).unwrap_or(0) as usize;
        if cb_hdr == 0x0044 && lcb > cb_hdr && pos + lcb <= ds.len() {
            let picf_ext = parse_picf_metrics(ds, pos as u32).map(|m| {
                let (cx, cy) = m.scaled_emu();
                (cx as u64, cy as u64)
            });
            let before = out.len();
            let sub = &ds[pos + cb_hdr..pos + lcb];
            scan_escher_records(sub, None, out, 0);
            if let Some(ext) = picf_ext {
                for b in &mut out[before..] {
                    if b.picf_extents_emu.is_none() {
                        b.picf_extents_emu = Some(ext);
                    }
                }
            }
            pos += lcb;
        } else {
            pos += 4;
        }
    }
}

fn scan_escher_records(
    buf: &[u8],
    data_stream: Option<&[u8]>,
    out: &mut Vec<ExtractedBlipMedia>,
    depth: u8,
) {
    if depth > 12 || out.len() >= MAX_EXTRACTED_BLIPS {
        return;
    }
    let mut pos = 0usize;
    while pos + 8 <= buf.len() && out.len() < MAX_EXTRACTED_BLIPS {
        if depth == 0
            && (buf[pos] == 0x00 || buf[pos] == 0x01)
            && pos + 9 <= buf.len()
            && r_u16(buf, pos + 3) == Some(0xF002)
        {
            pos += 1;
        }
        let Some(ver_inst) = r_u16(buf, pos) else {
            break;
        };
        let rec_ver = ver_inst & 0x000F;
        let rec_inst = ver_inst >> 4;
        let Some(rec_type) = r_u16(buf, pos + 2) else {
            break;
        };
        let Some(rec_len_u32) = r_u32(buf, pos + 4) else {
            break;
        };
        let rec_len = rec_len_u32 as usize;
        if pos.saturating_add(8).saturating_add(rec_len) > buf.len() {
            break;
        }
        let body = &buf[pos + 8..pos + 8 + rec_len];
        pos += 8 + rec_len;

        if rec_ver == 0x000F && matches!(rec_type, 0xF000..=0xF005) {
            scan_escher_records(body, data_stream, out, depth + 1);
            continue;
        }
        if rec_type == 0xF007 && body.len() >= 36 {
            scan_bse_record(body, data_stream, out, depth);
            continue;
        }
        if (0xF01A..=0xF01F).contains(&rec_type) {
            if let Some(blip) = decode_blip_record(rec_type, rec_inst, body, out.len() + 1) {
                out.push(blip);
            }
        }
    }
}

fn scan_bse_record(
    body: &[u8],
    data_stream: Option<&[u8]>,
    out: &mut Vec<ExtractedBlipMedia>,
    depth: u8,
) {
    let fo_delay = r_u32(body, 28).unwrap_or(0) as usize;
    let cb_name = body[33] as usize;
    let embedded_off = 36 + cb_name;
    if embedded_off + 8 <= body.len() {
        scan_escher_records(&body[embedded_off..], data_stream, out, depth + 1);
    } else if let Some(ds) = data_stream {
        if fo_delay + 8 <= ds.len() {
            let sub_len = r_u32(ds, fo_delay + 4).unwrap_or(0) as usize;
            let end = fo_delay
                .saturating_add(8)
                .saturating_add(sub_len)
                .min(ds.len());
            scan_escher_records(&ds[fo_delay..end], None, out, depth + 1);
        }
    }
}

fn decode_blip_record(
    rec_type: u16,
    rec_inst: u16,
    body: &[u8],
    index: usize,
) -> Option<ExtractedBlipMedia> {
    match rec_type {
        0xF01D => {
            let off = if matches!(rec_inst, 0x46B | 0x6E3) {
                33
            } else {
                17
            };
            if body.len() > off {
                Some(ExtractedBlipMedia {
                    index,
                    extension: "jpeg",
                    content_type: "image/jpeg",
                    bytes: body[off..].to_vec(),
                    picf_extents_emu: None,
                })
            } else {
                None
            }
        }
        0xF01E => {
            let off = if rec_inst == 0x6E1 { 33 } else { 17 };
            if body.len() > off {
                Some(ExtractedBlipMedia {
                    index,
                    extension: "png",
                    content_type: "image/png",
                    bytes: body[off..].to_vec(),
                    picf_extents_emu: None,
                })
            } else {
                None
            }
        }
        0xF01F => decode_dib_blip(rec_inst, body, index),
        0xF01A..=0xF01C => decode_metafile_blip(rec_type, rec_inst, body, index),
        _ => None,
    }
}

fn decode_dib_blip(rec_inst: u16, body: &[u8], index: usize) -> Option<ExtractedBlipMedia> {
    let off = if rec_inst == 0x7A9 { 33 } else { 17 };
    if body.len() <= off + 12 {
        return None;
    }
    let dib = &body[off..];
    let file_sz = (14 + dib.len()) as u32;
    let hdr_sz = r_u32(dib, 0).unwrap_or(40);
    let mut bmp = Vec::with_capacity(14 + dib.len());
    bmp.extend_from_slice(b"BM");
    bmp.extend_from_slice(&file_sz.to_le_bytes());
    bmp.extend_from_slice(&0u32.to_le_bytes());
    bmp.extend_from_slice(&(14 + hdr_sz).to_le_bytes());
    bmp.extend_from_slice(dib);
    Some(ExtractedBlipMedia {
        index,
        extension: "bmp",
        content_type: "image/bmp",
        bytes: bmp,
        picf_extents_emu: None,
    })
}

fn decode_metafile_blip(
    rec_type: u16,
    rec_inst: u16,
    body: &[u8],
    index: usize,
) -> Option<ExtractedBlipMedia> {
    let meta_off = if matches!(rec_inst, 0x3D5 | 0x217 | 0x543) {
        32
    } else {
        16
    };
    if body.len() <= meta_off + 34 {
        return None;
    }
    let cb_uncomp = r_u32(body, meta_off)?.min(64 * 1024 * 1024) as usize;
    let comp_flag = body[meta_off + 32];
    let payload = &body[meta_off + 34..];
    let raw = if comp_flag == 0 {
        zlib_ffi::inflate_zlib_bounded(payload, cb_uncomp.saturating_add(4096)).ok()?
    } else {
        payload.to_vec()
    };
    let (ext, mime) = match rec_type {
        0xF01A => ("emf", "image/x-emf"),
        0xF01B => ("wmf", "image/x-wmf"),
        _ => ("pict", "image/pict"),
    };
    Some(ExtractedBlipMedia {
        index,
        extension: ext,
        content_type: mime,
        bytes: raw,
        picf_extents_emu: None,
    })
}

/// Parses an `[MS-OLEPS]` `\x05SummaryInformation` stream including strings and `VT_FILETIME` timestamps.
pub(crate) fn parse_summary_information_stream(stream: &[u8]) -> OleSummaryMetadata {
    let mut meta = OleSummaryMetadata {
        codepage: 1252,
        ..OleSummaryMetadata::default()
    };
    if stream.len() < 48 || r_u16(stream, 0) != Some(0xFFFE) {
        return meta;
    }
    if r_u32(stream, 24).unwrap_or(0) == 0 {
        return meta;
    }
    let sec_off = r_u32(stream, 44).unwrap_or(0) as usize;
    if sec_off + 8 > stream.len() {
        return meta;
    }
    let sec_size = r_u32(stream, sec_off).unwrap_or(0) as usize;
    let num_props = (r_u32(stream, sec_off + 4).unwrap_or(0) as usize).min(256);
    let sec_end = sec_off.saturating_add(sec_size).min(stream.len());
    let sec = &stream[sec_off..sec_end];
    if 8 + num_props * 8 > sec.len() {
        return meta;
    }

    let mut prop_offsets = Vec::with_capacity(num_props);
    for i in 0..num_props {
        let pid = r_u32(sec, 8 + i * 8).unwrap_or(0);
        let poff = r_u32(sec, 12 + i * 8).unwrap_or(0) as usize;
        if pid == 1 && poff + 6 <= sec.len() && r_u32(sec, poff) == Some(2) {
            meta.codepage = r_u16(sec, poff + 4).unwrap_or(1252);
        }
        prop_offsets.push((pid, poff));
    }

    for (pid, poff) in prop_offsets {
        apply_summary_property(sec, pid, poff, &mut meta);
    }
    meta
}

fn apply_summary_property(sec: &[u8], pid: u32, poff: usize, meta: &mut OleSummaryMetadata) {
    if poff + 8 > sec.len() {
        return;
    }
    let vt = r_u32(sec, poff).unwrap_or(0);
    if vt == 64 && poff + 12 <= sec.len() {
        let lo = r_u32(sec, poff + 4).unwrap_or(0);
        let hi = r_u32(sec, poff + 8).unwrap_or(0);
        let iso = filetime_to_iso8601(lo, hi);
        if pid == 12 {
            meta.created_iso = iso;
        } else if pid == 13 {
            meta.modified_iso = iso;
        }
        return;
    }
    let val_str = decode_summary_string_prop(sec, poff, vt, meta.codepage);
    if let Some(s) = val_str.filter(|x| !x.is_empty()) {
        match pid {
            2 => meta.title = Some(s),
            3 => meta.subject = Some(s),
            4 => meta.author = Some(s),
            5 => meta.keywords = Some(s),
            6 => meta.comments = Some(s),
            7 => meta.template = Some(s),
            8 => meta.last_author = Some(s),
            9 => meta.revision_number = Some(s),
            18 => meta.application_name = Some(s),
            _ => {}
        }
    }
}

fn decode_summary_string_prop(sec: &[u8], poff: usize, vt: u32, cp: u16) -> Option<String> {
    if vt == 30 {
        let cb = r_u32(sec, poff + 4)? as usize;
        let end = poff.saturating_add(8).saturating_add(cb).min(sec.len());
        let raw = &sec[poff + 8..end];
        let nul = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
        if cp == 65001 {
            Some(String::from_utf8_lossy(&raw[..nul]).trim().to_string())
        } else {
            Some(decode_codepage_bytes(&raw[..nul], cp).trim().to_string())
        }
    } else if vt == 31 {
        let cch = (r_u32(sec, poff + 4)? as usize).min(4096);
        let mut u16s = Vec::with_capacity(cch);
        for k in 0..cch {
            let ch = r_u16(sec, poff + 8 + k * 2)?;
            if ch == 0 {
                break;
            }
            u16s.push(ch);
        }
        Some(String::from_utf16_lossy(&u16s).trim().to_string())
    } else {
        None
    }
}

/// Synthesizes a UTF-8 `\x05SummaryInformation` property set stream for title and author.
pub(crate) fn build_summary_information_stream(title: &str, author: &str) -> Vec<u8> {
    let mut sec = Vec::new();
    sec.extend_from_slice(&0u32.to_le_bytes());
    sec.extend_from_slice(&3u32.to_le_bytes());
    let base_vals = 8 + 3 * 8;

    let cp_off = base_vals as u32;
    let mut vals = Vec::new();
    vals.extend_from_slice(&2u32.to_le_bytes());
    vals.extend_from_slice(&65001u16.to_le_bytes());
    vals.extend_from_slice(&0u16.to_le_bytes());

    let title_off = (base_vals + vals.len()) as u32;
    write_lpstr_prop(&mut vals, title);

    let author_off = (base_vals + vals.len()) as u32;
    write_lpstr_prop(&mut vals, author);

    for (pid, off) in [(1u32, cp_off), (2, title_off), (4, author_off)] {
        sec.extend_from_slice(&pid.to_le_bytes());
        sec.extend_from_slice(&off.to_le_bytes());
    }
    sec.extend_from_slice(&vals);
    let sec_len = sec.len() as u32;
    sec[0..4].copy_from_slice(&sec_len.to_le_bytes());

    let mut out = Vec::with_capacity(48 + sec.len());
    out.extend_from_slice(&0xFFFEu16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0x0002_0105u32.to_le_bytes());
    out.extend_from_slice(&[0u8; 16]);
    out.extend_from_slice(&1u32.to_le_bytes());
    out.extend_from_slice(&[
        0xE0, 0x85, 0x9F, 0xF2, 0xF9, 0x4F, 0x68, 0x10, 0xAB, 0x91, 0x08, 0x00, 0x2B, 0x27, 0xB3,
        0xD9,
    ]);
    out.extend_from_slice(&48u32.to_le_bytes());
    out.extend_from_slice(&sec);
    out
}

fn write_lpstr_prop(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(&30u32.to_le_bytes());
    let bytes = s.as_bytes();
    let cb = bytes.len() + 1;
    out.extend_from_slice(&(cb as u32).to_le_bytes());
    out.extend_from_slice(bytes);
    out.push(0);
    while !out.len().is_multiple_of(4) {
        out.push(0);
    }
}
