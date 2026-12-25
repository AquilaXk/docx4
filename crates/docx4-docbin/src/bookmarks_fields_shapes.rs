// SPDX-License-Identifier: MIT OR Apache-2.0
//! `[MS-DOC]` bookmarks (`SttbfBkmk`/`PlcfBkf`/`PlcfBkl`), comment owners & anchors (`PlcfAndRef`/`GrpXstAtnOwners`),
//! structured [MS-DOC] field AST parser (safe `HYPERLINK`/`PAGEREF`/`REF`/`TOC`/`MERGEFIELD`), multi-section `PlcfSed`,
//! 6-slot `PlcfHdd` headers/footers, Escher/OfficeArt shape geometry (`PlcSpaMom`/`OfficeArtFOPT`/`PICF`),
//! and OLE `FILETIME` / `DocumentSummaryInformation` decoders.

use crate::codepage_cjk::decode_codepage_bytes;
use crate::fib::WordFib;
use crate::sprm::DocSepProps;
use crate::sprm_extended::{decode_section_ext, DocSectionExt};

const MAX_BOOKMARKS: usize = 65_536;
const MAX_COMMENTS: usize = 32_768;
const MAX_SECTIONS: usize = 4_096;
const MAX_SHAPES: usize = 32_768;

/// Bookmark span extracted from `SttbfBkmk`, `PlcfBkf`, and `PlcfBkl`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocBookmark {
    pub id: u32,
    pub name: String,
    pub cp_start: u32,
    pub cp_end: u32,
    pub is_column: bool,
    pub col_first: u8,
    pub col_last: u8,
}

/// Comment author and range anchor metadata parsed from `PlcfAndRef` + `GrpXstAtnOwners`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocCommentMeta {
    pub id: i32,
    pub cp_ref: u32,
    pub cp_range_start: Option<u32>,
    pub cp_range_end: Option<u32>,
    pub author: String,
    pub initials: String,
}

/// High-level [MS-DOC] field instruction family.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocFieldKind {
    Hyperlink,
    PageRef,
    Ref,
    Toc,
    Page,
    NumPages,
    Date,
    Time,
    MergeField,
    Eq,
    Symbol,
    IncludePicture,
    Seq,
    StyleRef,
    Embed,
    Link,
    If,
    Other,
}

/// Structured [MS-DOC] field parsed from field instruction code and switches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedWordField {
    pub kind: DocFieldKind,
    pub keyword: String,
    pub primary_arg: Option<String>,
    pub switches: Vec<(char, Option<String>)>,
    pub anchor_bookmark: Option<String>,
    pub external_url: Option<String>,
    pub tooltip: Option<String>,
}

/// Per-section character range and properties parsed from `PlcfSed`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocSectionDescriptor {
    pub cp_start: u32,
    pub cp_end: u32,
    pub sep: DocSepProps,
    pub ext: DocSectionExt,
}

/// Floating shape anchor decoded from `[MS-DOC]` `PlcSpaMom` / `PlcSpaHdr` (`FSPA`, 26 bytes).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocShapeAnchor {
    pub spid: i32,
    pub cp_anchor: u32,
    pub left_twip: i32,
    pub top_twip: i32,
    pub right_twip: i32,
    pub bottom_twip: i32,
    pub wrap_type: u8,
    pub below_text: bool,
}

/// Shape property record decoded from Escher `OfficeArtSpContainer` / `OfficeArtFOPT`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DocShapeMetadata {
    pub spid: u32,
    pub blip_id: Option<u32>,
    pub shape_name: Option<String>,
    pub alt_text: Option<String>,
    pub crop_top: i32,
    pub crop_bottom: i32,
    pub crop_left: i32,
    pub crop_right: i32,
}

/// Inline picture header metrics decoded from `[MS-DOC]` `PICF` in the `Data` stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DocPicfMetrics {
    pub width_twip: i32,
    pub height_twip: i32,
    pub scale_x_milli: u16,
    pub scale_y_milli: u16,
}

impl DocPicfMetrics {
    /// Converts scaled twip dimensions into OOXML EMUs (1 twip = 635 EMU).
    pub fn scaled_emu(&self) -> (i64, i64) {
        let sx = (self.scale_x_milli.max(1) as i64).min(10_000);
        let sy = (self.scale_y_milli.max(1) as i64).min(10_000);
        let cx = ((self.width_twip.max(120) as i64) * 635 * sx) / 1000;
        let cy = ((self.height_twip.max(120) as i64) * 635 * sy) / 1000;
        (cx.clamp(91_440, 12_192_000), cy.clamp(91_440, 12_192_000))
    }
}

/// Extended properties decoded from `\x05DocumentSummaryInformation`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OleDocumentSummary {
    pub category: Option<String>,
    pub company: Option<String>,
    pub manager: Option<String>,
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

fn r_i32(b: &[u8], off: usize) -> Option<i32> {
    r_u32(b, off).map(|v| v as i32)
}

/// Parses an `[MS-DOC]` extended (`0xFFFF`) or legacy `STTBF` string table.
pub(crate) fn parse_sttbf_strings(buf: &[u8], max_items: usize, codepage: u16) -> Vec<String> {
    let mut out = Vec::new();
    if buf.len() < 4 {
        return out;
    }
    let is_ext = r_u16(buf, 0) == Some(0xFFFF);
    let (count, cb_extra, mut pos) = if is_ext {
        if buf.len() < 6 {
            return out;
        }
        (
            r_u16(buf, 2).unwrap_or(0) as usize,
            r_u16(buf, 4).unwrap_or(0) as usize,
            6usize,
        )
    } else {
        (
            r_u16(buf, 0).unwrap_or(0) as usize,
            r_u16(buf, 2).unwrap_or(0) as usize,
            4usize,
        )
    };
    let capped = count.min(max_items);
    for _ in 0..capped {
        if is_ext {
            if pos + 2 > buf.len() {
                break;
            }
            let cch = r_u16(buf, pos).unwrap_or(0) as usize;
            pos += 2;
            let byte_len = cch.saturating_mul(2);
            if pos + byte_len > buf.len() {
                break;
            }
            let mut u16s = Vec::with_capacity(cch.min(512));
            for k in 0..cch {
                if let Some(u) = r_u16(buf, pos + k * 2) {
                    u16s.push(u);
                }
            }
            pos = pos.saturating_add(byte_len).saturating_add(cb_extra);
            out.push(String::from_utf16_lossy(&u16s));
        } else {
            if pos >= buf.len() {
                break;
            }
            let cch = buf[pos] as usize;
            pos += 1;
            if pos + cch > buf.len() {
                break;
            }
            let s = decode_codepage_bytes(&buf[pos..pos + cch], codepage);
            pos = pos.saturating_add(cch).saturating_add(cb_extra);
            out.push(s);
        }
    }
    out
}

/// Parses bookmarks from `SttbfBkmk`, `PlcfBkf`, and `PlcfBkl` in the table stream.
pub fn parse_bookmarks(table_stream: &[u8], fib: &WordFib, codepage: u16) -> Vec<DocBookmark> {
    let names = match fib.fc_lcb.sttbf_bkmk.slice(table_stream) {
        Some(s) => parse_sttbf_strings(s, MAX_BOOKMARKS, codepage),
        None => return Vec::new(),
    };
    let bkf = match fib.fc_lcb.plcfbkf.slice(table_stream) {
        Some(s) if s.len() >= 12 && (s.len() - 4) % 8 == 0 => s,
        _ => return Vec::new(),
    };
    let bkl = match fib.fc_lcb.plcfbkl.slice(table_stream) {
        Some(s) if s.len() >= 8 && s.len() % 4 == 0 => s,
        _ => return Vec::new(),
    };

    let n_bkf = ((bkf.len() - 4) / 8).min(MAX_BOOKMARKS);
    let n_bkl = (bkl.len() / 4).saturating_sub(1);
    let data_base = (n_bkf + 1) * 4;
    let mut out = Vec::with_capacity(n_bkf.min(names.len()));

    for i in 0..n_bkf {
        let cp_start = r_u32(bkf, i * 4).unwrap_or(0);
        let ibkl = r_u16(bkf, data_base + i * 4).unwrap_or(0) as usize;
        let bkc = r_u16(bkf, data_base + i * 4 + 2).unwrap_or(0);
        let cp_end = if ibkl < n_bkl {
            r_u32(bkl, ibkl * 4).unwrap_or(cp_start)
        } else {
            cp_start
        };
        let is_column = (bkc & 0x4000) != 0;
        let col_first = (bkc & 0x007F) as u8;
        let col_last = ((bkc >> 7) & 0x007F) as u8;
        let raw_name = names
            .get(i)
            .cloned()
            .unwrap_or_else(|| format!("_bm{}", i + 1));
        if raw_name.is_empty() {
            continue;
        }
        out.push(DocBookmark {
            id: i as u32,
            name: raw_name,
            cp_start,
            cp_end: cp_end.max(cp_start),
            is_column,
            col_first,
            col_last,
        });
    }
    out
}

/// Parses `GrpXstAtnOwners` (contiguous UTF-16LE `XST` array) into comment author names.
pub fn parse_comment_owners(table_stream: &[u8], fib: &WordFib) -> Vec<String> {
    let buf = match fib.fc_lcb.grp_xst_atn_owners.slice(table_stream) {
        Some(s) => s,
        None => return Vec::new(),
    };
    let mut owners = Vec::new();
    let mut pos = 0usize;
    while pos + 2 <= buf.len() && owners.len() < 4_096 {
        let cch = r_u16(buf, pos).unwrap_or(0) as usize;
        pos += 2;
        let bytes_needed = cch.saturating_mul(2);
        if pos + bytes_needed > buf.len() {
            break;
        }
        let mut u16s = Vec::with_capacity(cch.min(256));
        for k in 0..cch {
            if let Some(u) = r_u16(buf, pos + k * 2) {
                u16s.push(u);
            }
        }
        pos += bytes_needed;
        owners.push(String::from_utf16_lossy(&u16s));
    }
    owners
}

/// Parses comment reference descriptors (`PlcfAndRef`) and anchor ranges (`PlcfAtnBkf`/`PlcfAtnBkl`).
pub fn parse_comment_metadata(table_stream: &[u8], fib: &WordFib) -> Vec<DocCommentMeta> {
    let owners = parse_comment_owners(table_stream, fib);
    let plc = match fib.fc_lcb.plcfand_ref.slice(table_stream) {
        Some(s) if s.len() >= 38 && (s.len() - 4) % 34 == 0 => s,
        _ => return Vec::new(),
    };
    let n = ((plc.len() - 4) / 34).min(MAX_COMMENTS);
    let atrd_base = (n + 1) * 4;
    let bkf_cps = parse_atn_bookmark_starts(table_stream, fib);
    let bkl_cps = parse_atn_bookmark_ends(table_stream, fib);

    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let cp_ref = r_u32(plc, i * 4).unwrap_or(0);
        let atrd = &plc[atrd_base + i * 30..atrd_base + (i + 1) * 30];
        let cch_init = (r_u16(atrd, 0).unwrap_or(0) as usize).min(9);
        let mut init_u16 = Vec::with_capacity(cch_init);
        for k in 0..cch_init {
            if let Some(u) = r_u16(atrd, 2 + k * 2) {
                init_u16.push(u);
            }
        }
        let initials = String::from_utf16_lossy(&init_u16);
        let ibst = r_u16(atrd, 20).unwrap_or(0) as usize;
        let author = owners
            .get(ibst)
            .filter(|s| !s.is_empty())
            .cloned()
            .unwrap_or_else(|| {
                if initials.is_empty() {
                    "Reviewer".to_string()
                } else {
                    initials.clone()
                }
            });
        let range_start = bkf_cps.get(i).copied();
        let range_end = bkl_cps.get(i).copied();
        out.push(DocCommentMeta {
            id: (i + 1) as i32,
            cp_ref,
            cp_range_start: range_start,
            cp_range_end: range_end,
            author,
            initials,
        });
    }
    out
}

fn parse_atn_bookmark_starts(table_stream: &[u8], fib: &WordFib) -> Vec<u32> {
    let s = match fib.fc_lcb.plcfatn_bkf.slice(table_stream) {
        Some(v) if v.len() >= 12 && (v.len() - 4) % 8 == 0 => v,
        _ => return Vec::new(),
    };
    let n = ((s.len() - 4) / 8).min(MAX_COMMENTS);
    (0..n).filter_map(|i| r_u32(s, i * 4)).collect()
}

fn parse_atn_bookmark_ends(table_stream: &[u8], fib: &WordFib) -> Vec<u32> {
    let s = match fib.fc_lcb.plcfatn_bkl.slice(table_stream) {
        Some(v) if v.len() >= 8 && v.len() % 4 == 0 => v,
        _ => return Vec::new(),
    };
    let n = (s.len() / 4).saturating_sub(1).min(MAX_COMMENTS);
    (0..n).filter_map(|i| r_u32(s, i * 4)).collect()
}

/// Tokenizes a [MS-DOC] field instruction string into quoted/unquoted tokens.
pub fn tokenize_field_instruction(instr: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut chars = instr.chars().peekable();
    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '\\' {
                if let Some(&nxt) = chars.peek() {
                    if nxt == '"' || nxt == '\\' {
                        cur.push(nxt);
                        chars.next();
                        continue;
                    }
                }
                cur.push(ch);
            } else if ch == '"' {
                in_quotes = false;
                tokens.push(std::mem::take(&mut cur));
            } else {
                cur.push(ch);
            }
        } else if ch == '"' {
            if !cur.is_empty() {
                tokens.push(std::mem::take(&mut cur));
            }
            in_quotes = true;
        } else if ch.is_whitespace() {
            if !cur.is_empty() {
                tokens.push(std::mem::take(&mut cur));
            }
        } else {
            cur.push(ch);
        }
    }
    if !cur.is_empty() {
        tokens.push(cur);
    }
    tokens
}

/// Validates whether a target URL is a safe external hyperlink accepted by OOXML OPC relationships.
pub fn is_safe_external_hyperlink_url(url: &str) -> bool {
    let trimmed = url.trim();
    if trimmed.is_empty() || trimmed.len() > 2048 || trimmed.starts_with('\\') {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("mailto:")
        || lower.starts_with("ftp://")
}

/// Parses a raw [MS-DOC] field instruction string into a structured `ParsedWordField`.
pub fn parse_word_field_instruction(instr: &str) -> ParsedWordField {
    let tokens = tokenize_field_instruction(instr);
    let keyword = tokens
        .first()
        .map(|s| s.to_ascii_uppercase())
        .unwrap_or_default();
    let kind = classify_field_keyword(&keyword);

    let mut primary_arg: Option<String> = None;
    let mut switches: Vec<(char, Option<String>)> = Vec::new();
    let mut anchor_bookmark: Option<String> = None;
    let mut tooltip: Option<String> = None;

    let mut idx = 1usize;
    while idx < tokens.len() {
        let tok = &tokens[idx];
        if tok.starts_with('\\') && tok.len() == 2 {
            let sw = tok.chars().nth(1).unwrap_or('?');
            let takes_arg = matches!(
                sw,
                'l' | 'o' | 't' | 'f' | 's' | 'c' | 'd' | 'p' | 'b' | 'h'
            );
            let arg = if takes_arg && idx + 1 < tokens.len() && !tokens[idx + 1].starts_with('\\') {
                idx += 1;
                Some(tokens[idx].clone())
            } else {
                None
            };
            if sw == 'l' {
                anchor_bookmark = arg.clone();
            } else if sw == 'o' {
                tooltip = arg.clone();
            }
            switches.push((sw, arg));
        } else if primary_arg.is_none() {
            primary_arg = Some(tok.clone());
        }
        idx += 1;
    }

    let external_url = if kind == DocFieldKind::Hyperlink {
        primary_arg
            .as_deref()
            .filter(|u| is_safe_external_hyperlink_url(u))
            .map(|u| u.to_string())
    } else {
        None
    };

    ParsedWordField {
        kind,
        keyword,
        primary_arg,
        switches,
        anchor_bookmark,
        external_url,
        tooltip,
    }
}

fn classify_field_keyword(kw: &str) -> DocFieldKind {
    match kw {
        "HYPERLINK" => DocFieldKind::Hyperlink,
        "PAGEREF" => DocFieldKind::PageRef,
        "REF" => DocFieldKind::Ref,
        "TOC" => DocFieldKind::Toc,
        "PAGE" => DocFieldKind::Page,
        "NUMPAGES" => DocFieldKind::NumPages,
        "DATE" => DocFieldKind::Date,
        "TIME" => DocFieldKind::Time,
        "MERGEFIELD" => DocFieldKind::MergeField,
        "EQ" => DocFieldKind::Eq,
        "SYMBOL" => DocFieldKind::Symbol,
        "INCLUDEPICTURE" => DocFieldKind::IncludePicture,
        "SEQ" => DocFieldKind::Seq,
        "STYLEREF" => DocFieldKind::StyleRef,
        "EMBED" => DocFieldKind::Embed,
        "LINK" => DocFieldKind::Link,
        "IF" => DocFieldKind::If,
        _ => DocFieldKind::Other,
    }
}

/// Parses all section descriptors from `PlcfSed` and resolves their SEPX `grpprl` blocks.
pub(crate) fn parse_all_sections(
    word_doc: &[u8],
    table_stream: &[u8],
    fib: &WordFib,
) -> Vec<DocSectionDescriptor> {
    let sed_plc = match fib.fc_lcb.plcfsed.slice(table_stream) {
        Some(s) if s.len() >= 20 && (s.len() - 4) % 16 == 0 => s,
        _ => return Vec::new(),
    };
    let n = ((sed_plc.len() - 4) / 16).min(MAX_SECTIONS);
    let sed_base = (n + 1) * 4;
    let mut out = Vec::with_capacity(n);

    for i in 0..n {
        let cp_start = r_u32(sed_plc, i * 4).unwrap_or(0);
        let cp_end = r_u32(sed_plc, (i + 1) * 4).unwrap_or(cp_start);
        let fc_sepx = r_u32(sed_plc, sed_base + i * 12 + 2).unwrap_or(0xFFFF_FFFF);
        let mut sep = DocSepProps::default();
        let mut ext = DocSectionExt::default();
        if fc_sepx != 0xFFFF_FFFF && (fc_sepx as usize) + 2 <= word_doc.len() {
            let so = fc_sepx as usize;
            let cb = r_u16(word_doc, so).unwrap_or(0) as usize;
            if so + 2 + cb <= word_doc.len() {
                let grp = &word_doc[so + 2..so + 2 + cb];
                sep.apply_grpprl(grp);
                ext = decode_section_ext(grp);
            }
        }
        out.push(DocSectionDescriptor {
            cp_start,
            cp_end,
            sep,
            ext,
        });
    }
    out
}

/// Parses floating shape anchors (`FSPA`, 26 bytes each) from `PlcSpaMom` or `PlcSpaHdr`.
pub(crate) fn parse_shape_anchors(slice: Option<&[u8]>) -> Vec<DocShapeAnchor> {
    let s = match slice {
        Some(v) if v.len() >= 34 && (v.len() - 4) % 30 == 0 => v,
        _ => return Vec::new(),
    };
    let n = ((s.len() - 4) / 30).min(MAX_SHAPES);
    let fspa_base = (n + 1) * 4;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let cp_anchor = r_u32(s, i * 4).unwrap_or(0);
        let rec = &s[fspa_base + i * 26..fspa_base + (i + 1) * 26];
        let spid = r_i32(rec, 0).unwrap_or(0);
        let left_twip = r_i32(rec, 4).unwrap_or(0);
        let top_twip = r_i32(rec, 8).unwrap_or(0);
        let right_twip = r_i32(rec, 12).unwrap_or(0);
        let bottom_twip = r_i32(rec, 16).unwrap_or(0);
        let flags = r_u16(rec, 20).unwrap_or(0);
        let wrap_type = ((flags >> 1) & 0x0F) as u8;
        let below_text = (flags & 0x2000) != 0;
        out.push(DocShapeAnchor {
            spid,
            cp_anchor,
            left_twip,
            top_twip,
            right_twip,
            bottom_twip,
            wrap_type,
            below_text,
        });
    }
    out
}

/// Scans Escher `OfficeArtDggContainer` / `OfficeArtDgContainer` for shape FOPT properties (alt-text, name, blip ID).
pub(crate) fn parse_escher_shape_metadata(dgg_slice: &[u8]) -> Vec<DocShapeMetadata> {
    let mut out = Vec::new();
    scan_shape_containers(dgg_slice, &mut out, 0);
    out
}

fn scan_shape_containers(buf: &[u8], out: &mut Vec<DocShapeMetadata>, depth: u8) {
    if depth > 12 || out.len() >= MAX_SHAPES {
        return;
    }
    let mut pos = 0usize;
    while pos + 8 <= buf.len() {
        if depth == 0 && (buf[pos] == 0x00 || buf[pos] == 0x01) && pos + 9 <= buf.len() {
            let next_type = r_u16(buf, pos + 3).unwrap_or(0);
            if next_type == 0xF002 {
                pos += 1;
            }
        }
        let ver_inst = match r_u16(buf, pos) {
            Some(v) => v,
            None => break,
        };
        let rec_ver = ver_inst & 0x000F;
        let rec_type = match r_u16(buf, pos + 2) {
            Some(v) => v,
            None => break,
        };
        let rec_len = match r_u32(buf, pos + 4) {
            Some(v) => v as usize,
            None => break,
        };
        if pos + 8 + rec_len > buf.len() {
            break;
        }
        let body = &buf[pos + 8..pos + 8 + rec_len];
        pos += 8 + rec_len;

        if rec_type == 0xF004 {
            if let Some(meta) = parse_sp_container(body) {
                out.push(meta);
            }
        } else if rec_ver == 0x000F && matches!(rec_type, 0xF000..=0xF005) {
            scan_shape_containers(body, out, depth + 1);
        }
    }
}

fn parse_sp_container(body: &[u8]) -> Option<DocShapeMetadata> {
    let mut meta = DocShapeMetadata::default();
    let mut found = false;
    let mut pos = 0usize;
    while pos + 8 <= body.len() {
        let ver_inst = r_u16(body, pos)?;
        let rec_inst = ver_inst >> 4;
        let rec_type = r_u16(body, pos + 2)?;
        let rec_len = r_u32(body, pos + 4)? as usize;
        if pos + 8 + rec_len > body.len() {
            break;
        }
        let rec_body = &body[pos + 8..pos + 8 + rec_len];
        pos += 8 + rec_len;
        if rec_type == 0xF00A && rec_body.len() >= 8 {
            meta.spid = r_u32(rec_body, 0).unwrap_or(0);
            found = true;
        } else if matches!(rec_type, 0xF00B | 0xF121 | 0xF122) {
            parse_fopt_properties(rec_body, rec_inst as usize, &mut meta);
            found = true;
        }
    }
    if found {
        Some(meta)
    } else {
        None
    }
}

fn parse_fopt_properties(body: &[u8], prop_count: usize, meta: &mut DocShapeMetadata) {
    let table_bytes = prop_count.saturating_mul(6);
    if table_bytes > body.len() {
        return;
    }
    let mut complex_off = table_bytes;
    for i in 0..prop_count {
        let raw_pid = r_u16(body, i * 6).unwrap_or(0);
        let pid = raw_pid & 0x3FFF;
        let is_complex = (raw_pid & 0x8000) != 0;
        let op_val = r_u32(body, i * 6 + 2).unwrap_or(0);
        if is_complex {
            let sz = op_val as usize;
            let complex_slice = if complex_off.saturating_add(sz) <= body.len() {
                let sl = &body[complex_off..complex_off + sz];
                complex_off += sz;
                Some(sl)
            } else {
                None
            };
            if let Some(sl) = complex_slice {
                match pid {
                    0x0380 => meta.shape_name = decode_utf16_z(sl),
                    0x0381 => meta.alt_text = decode_utf16_z(sl),
                    _ => {}
                }
            }
        } else {
            match pid {
                0x0104 => meta.blip_id = Some(op_val),
                0x0100 => meta.crop_top = op_val as i32,
                0x0101 => meta.crop_bottom = op_val as i32,
                0x0102 => meta.crop_left = op_val as i32,
                0x0103 => meta.crop_right = op_val as i32,
                _ => {}
            }
        }
    }
}

fn decode_utf16_z(bytes: &[u8]) -> Option<String> {
    let mut u16s = Vec::with_capacity(bytes.len() / 2);
    let mut k = 0usize;
    while k + 1 < bytes.len() {
        let u = u16::from_le_bytes([bytes[k], bytes[k + 1]]);
        if u == 0 {
            break;
        }
        u16s.push(u);
        k += 2;
    }
    let s = String::from_utf16_lossy(&u16s).trim().to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

/// Parses inline picture geometry from `[MS-DOC]` `PICF` at `pic_fc` in the `Data` stream.
pub fn parse_picf_metrics(data_stream: &[u8], pic_fc: u32) -> Option<DocPicfMetrics> {
    let off = pic_fc as usize;
    if off + 44 > data_stream.len() {
        return None;
    }
    let lcb = r_u32(data_stream, off)? as usize;
    let cb_header = r_u16(data_stream, off + 4)? as usize;
    if cb_header < 44 || lcb < cb_header {
        return None;
    }
    let dxa_goal = r_u16(data_stream, off + 28)? as i32;
    let dya_goal = r_u16(data_stream, off + 30)? as i32;
    let mx = r_u16(data_stream, off + 32).unwrap_or(1000);
    let my = r_u16(data_stream, off + 34).unwrap_or(1000);
    if dxa_goal == 0 || dya_goal == 0 {
        return None;
    }
    Some(DocPicfMetrics {
        width_twip: dxa_goal,
        height_twip: dya_goal,
        scale_x_milli: if mx == 0 { 1000 } else { mx },
        scale_y_milli: if my == 0 { 1000 } else { my },
    })
}

/// Converts a Windows 64-bit `FILETIME` (100ns ticks since 1601-01-01 UTC) into an ISO-8601 UTC string.
pub fn filetime_to_iso8601(lo: u32, hi: u32) -> Option<String> {
    let ticks = ((hi as u64) << 32) | (lo as u64);
    const EPOCH_DIFF_SECS: u64 = 11_644_473_600;
    let secs_since_1601 = ticks / 10_000_000;
    if secs_since_1601 < EPOCH_DIFF_SECS {
        return None;
    }
    let unix = secs_since_1601 - EPOCH_DIFF_SECS;
    if unix > 4_102_444_800 {
        return None;
    }
    let days = (unix / 86_400) as i64;
    let rem = unix % 86_400;
    let hour = rem / 3600;
    let min = (rem % 3600) / 60;
    let sec = rem % 60;
    let (year, month, day) = civil_from_days(days);
    Some(format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        year, month, day, hour, min, sec
    ))
}

fn civil_from_days(z_in: i64) -> (i64, u32, u32) {
    let z = z_in + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(m <= 2);
    (year, m as u32, d as u32)
}

/// Parses `\x05DocumentSummaryInformation` for company, manager, and category fields.
pub fn parse_document_summary_stream(stream: &[u8]) -> OleDocumentSummary {
    let mut out = OleDocumentSummary::default();
    if stream.len() < 48 || r_u16(stream, 0) != Some(0xFFFE) {
        return out;
    }
    let sec_off = r_u32(stream, 44).unwrap_or(0) as usize;
    if sec_off + 8 > stream.len() {
        return out;
    }
    let sec_size = r_u32(stream, sec_off).unwrap_or(0) as usize;
    let num_props = (r_u32(stream, sec_off + 4).unwrap_or(0) as usize).min(256);
    let sec_end = sec_off.saturating_add(sec_size).min(stream.len());
    let sec = &stream[sec_off..sec_end];
    if 8 + num_props * 8 > sec.len() {
        return out;
    }
    let mut cp = 1252u16;
    let mut pairs = Vec::with_capacity(num_props);
    for i in 0..num_props {
        let pid = r_u32(sec, 8 + i * 8).unwrap_or(0);
        let poff = r_u32(sec, 12 + i * 8).unwrap_or(0) as usize;
        if pid == 1 && poff + 6 <= sec.len() && r_u32(sec, poff) == Some(2) {
            cp = r_u16(sec, poff + 4).unwrap_or(1252);
        }
        pairs.push((pid, poff));
    }
    for (pid, poff) in pairs {
        if let Some(val) = read_ole_string_prop(sec, poff, cp) {
            match pid {
                2 => out.category = Some(val),
                14 => out.manager = Some(val),
                15 => out.company = Some(val),
                _ => {}
            }
        }
    }
    out
}

fn read_ole_string_prop(sec: &[u8], poff: usize, cp: u16) -> Option<String> {
    if poff + 8 > sec.len() {
        return None;
    }
    let vt = r_u32(sec, poff)?;
    if vt == 30 {
        let cb = r_u32(sec, poff + 4)? as usize;
        let end = poff.saturating_add(8).saturating_add(cb).min(sec.len());
        let raw = &sec[poff + 8..end];
        let nul = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
        let s = if cp == 65001 {
            String::from_utf8_lossy(&raw[..nul]).trim().to_string()
        } else {
            decode_codepage_bytes(&raw[..nul], cp).trim().to_string()
        };
        if s.is_empty() {
            None
        } else {
            Some(s)
        }
    } else if vt == 31 {
        let cch = (r_u32(sec, poff + 4)? as usize).min(4096);
        let mut u16s = Vec::with_capacity(cch);
        for k in 0..cch {
            let u = r_u16(sec, poff + 8 + k * 2)?;
            if u == 0 {
                break;
            }
            u16s.push(u);
        }
        let s = String::from_utf16_lossy(&u16s).trim().to_string();
        if s.is_empty() {
            None
        } else {
            Some(s)
        }
    } else {
        None
    }
}
