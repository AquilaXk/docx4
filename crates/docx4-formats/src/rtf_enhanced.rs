// SPDX-License-Identifier: MIT OR Apache-2.0
//! Enhanced clean-room RTF 1.9 bidirectional parser & serializer with Fail-Closed depth/byte/binary limits,
//! font table (`\fonttbl` + `\fcharset` codepages), color table (`\colortbl`), `\uN` surrogates, `\binN`,
//! embedded `\pict` BLIPs, lists (`\ls`/`\ilvl`), tables (`\trowd`/`\cellx`/`\clmgf`/`\clmrg`/`\trhdr`),
//! borders/shading, hyperlinks, footnotes, and `\info` metadata.

use crate::ir::{docx_bytes_to_ir, ir_to_docx_bytes, IntermediateDoc, IrBlock, IrCell, RichSpan};
use docx4_docbin::codepage_cjk::decode_codepage_bytes;
use docx4_docbin::codepage_sbcs::decode_sbcs_bytes;
use docx4_model::Justification;
use std::collections::BTreeMap;

/// Fail-Closed security bounds for RTF parsing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RtfLimits {
    pub max_input_bytes: usize,
    pub max_group_depth: usize,
    pub max_blocks: usize,
    pub max_bin_bytes: usize,
    pub max_images: usize,
}

impl Default for RtfLimits {
    fn default() -> Self {
        Self {
            max_input_bytes: 64 * 1024 * 1024,
            max_group_depth: 128,
            max_blocks: 200_000,
            max_bin_bytes: 16 * 1024 * 1024,
            max_images: 1_024,
        }
    }
}

/// Error returned when an RTF document violates syntax or Fail-Closed security bounds.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum RtfError {
    InputTooLarge { bytes: usize, limit: usize },
    InvalidHeader,
    MaxGroupDepthExceeded { depth: usize, limit: usize },
    UnbalancedGroups,
    BinaryPayloadExceedsLimit { requested: usize, limit: usize },
    BinaryPayloadTruncated { offset: usize, requested: usize },
    MaxBlocksExceeded { blocks: usize, limit: usize },
}

impl std::fmt::Display for RtfError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InputTooLarge { bytes, limit } => {
                write!(f, "RTF input {} exceeds limit {}", bytes, limit)
            }
            Self::InvalidHeader => write!(f, "RTF stream does not begin with '{{\\rtf'"),
            Self::MaxGroupDepthExceeded { depth, limit } => {
                write!(f, "RTF group nesting {} exceeds limit {}", depth, limit)
            }
            Self::UnbalancedGroups => write!(f, "RTF document has unbalanced group braces"),
            Self::BinaryPayloadExceedsLimit { requested, limit } => {
                write!(f, "RTF \\bin{} exceeds limit {}", requested, limit)
            }
            Self::BinaryPayloadTruncated { offset, requested } => {
                write!(f, "RTF \\bin{} truncated at offset {}", requested, offset)
            }
            Self::MaxBlocksExceeded { blocks, limit } => {
                write!(f, "RTF block count {} exceeds limit {}", blocks, limit)
            }
        }
    }
}

impl std::error::Error for RtfError {}

/// Font entry parsed from an RTF `\fonttbl` destination.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RtfFontDef {
    pub id: i32,
    pub charset: u8,
    pub codepage: u16,
    pub name: String,
    pub is_monospace: bool,
}

/// Border/shading summary parsed on an RTF paragraph or table cell.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RtfBoxStyle {
    pub border_top: bool,
    pub border_bottom: bool,
    pub border_left: bool,
    pub border_right: bool,
    pub fill_color_hex: Option<String>,
}

/// Maps an RTF `\fcharsetN` value to its corresponding Windows codepage.
pub fn fcharset_to_codepage(charset: u8) -> u16 {
    match charset {
        128 => 932,
        129 | 130 => 949,
        134 => 936,
        136 => 950,
        161 => 1253,
        162 => 1254,
        163 => 1258,
        177 => 1255,
        178 => 1256,
        186 => 1257,
        204 => 1251,
        222 => 874,
        238 => 1250,
        _ => 1252,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RtfDest {
    Body,
    Skip,
    FontTable,
    ColorTable,
    Info,
    InfoTitle,
    InfoAuthor,
    Footnote,
    Picture,
    FieldInstr,
    FieldResult,
    ListTable,
}

#[derive(Debug, Clone)]
struct RtfGroupState {
    dest: RtfDest,
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
    code: bool,
    font_id: i32,
    color_idx: usize,
    fs_hps: Option<i32>,
    uc_skip: usize,
    in_table: bool,
    align: Justification,
    heading_level: Option<u8>,
    list_id: Option<i32>,
    list_level: u8,
    left_indent_twip: i32,
    box_style: RtfBoxStyle,
}

impl Default for RtfGroupState {
    fn default() -> Self {
        Self {
            dest: RtfDest::Body,
            bold: false,
            italic: false,
            underline: false,
            strike: false,
            code: false,
            font_id: 0,
            color_idx: 0,
            fs_hps: None,
            uc_skip: 1,
            in_table: false,
            align: Justification::Start,
            heading_level: None,
            list_id: None,
            list_level: 0,
            left_indent_twip: 0,
            box_style: RtfBoxStyle::default(),
        }
    }
}

#[derive(Debug, Clone, Default)]
struct RtfRowDef {
    cellx: Vec<i32>,
    merge_flags: Vec<u8>,
    is_header: bool,
}

#[derive(Debug, Clone, Default)]
struct RtfPictAcc {
    mime: &'static str,
    ext: &'static str,
    hex_chars: String,
    bin_data: Vec<u8>,
}

struct RtfParseCtx {
    limits: RtfLimits,
    ansicpg: u16,
    fonts: BTreeMap<i32, RtfFontDef>,
    colors: Vec<Option<String>>,
    ordered_lists: BTreeMap<i32, bool>,
    stack: Vec<RtfGroupState>,
    cur: RtfGroupState,
    ir: IntermediateDoc,
    cur_spans: Vec<RichSpan>,
    cur_text: String,
    fn_buf: String,
    field_instr_buf: String,
    active_link_url: Option<String>,
    pending_hex: Vec<u8>,
    pending_high_surrogate: Option<u16>,
    cur_row_cells: Vec<IrCell>,
    cur_cell_paras: Vec<Vec<RichSpan>>,
    table_rows: Vec<Vec<IrCell>>,
    table_widths: Vec<i32>,
    table_header_rows: usize,
    row_def: RtfRowDef,
    font_cur_id: i32,
    font_cur_charset: u8,
    font_cur_mono: bool,
    font_name_buf: String,
    color_r: Option<u8>,
    color_g: Option<u8>,
    color_b: Option<u8>,
    pict: RtfPictAcc,
    info_buf: String,
    cur_list_nfc: Option<i32>,
    cur_list_id: Option<i32>,
}

impl RtfParseCtx {
    fn new(limits: RtfLimits) -> Self {
        Self {
            limits,
            ansicpg: 1252,
            fonts: BTreeMap::new(),
            colors: vec![None],
            ordered_lists: BTreeMap::new(),
            stack: Vec::new(),
            cur: RtfGroupState::default(),
            ir: IntermediateDoc::default(),
            cur_spans: Vec::new(),
            cur_text: String::new(),
            fn_buf: String::new(),
            field_instr_buf: String::new(),
            active_link_url: None,
            pending_hex: Vec::new(),
            pending_high_surrogate: None,
            cur_row_cells: Vec::new(),
            cur_cell_paras: Vec::new(),
            table_rows: Vec::new(),
            table_widths: Vec::new(),
            table_header_rows: 0,
            row_def: RtfRowDef::default(),
            font_cur_id: 0,
            font_cur_charset: 0,
            font_cur_mono: false,
            font_name_buf: String::new(),
            color_r: None,
            color_g: None,
            color_b: None,
            pict: RtfPictAcc::default(),
            info_buf: String::new(),
            cur_list_nfc: None,
            cur_list_id: None,
        }
    }

    fn effective_codepage(&self) -> u16 {
        self.fonts
            .get(&self.cur.font_id)
            .map(|f| f.codepage)
            .filter(|&cp| cp != 1252)
            .unwrap_or(self.ansicpg)
    }

    fn flush_hex(&mut self) {
        if self.pending_hex.is_empty() {
            return;
        }
        let cp = self.effective_codepage();
        let decoded = if matches!(cp, 932 | 936 | 949 | 950) {
            decode_codepage_bytes(&self.pending_hex, cp)
        } else {
            decode_sbcs_bytes(&self.pending_hex, cp)
        };
        self.pending_hex.clear();
        self.push_decoded_text(&decoded);
    }

    fn push_decoded_text(&mut self, s: &str) {
        match self.cur.dest {
            RtfDest::Body | RtfDest::FieldResult => self.cur_text.push_str(s),
            RtfDest::Footnote => self.fn_buf.push_str(s),
            RtfDest::FieldInstr => self.field_instr_buf.push_str(s),
            RtfDest::InfoTitle | RtfDest::InfoAuthor => self.info_buf.push_str(s),
            RtfDest::FontTable => self.font_name_buf.push_str(s),
            RtfDest::Picture => self.pict.hex_chars.push_str(s),
            _ => {}
        }
    }

    fn flush_span(&mut self) {
        if self.cur_text.is_empty() {
            return;
        }
        let color_hex = self.colors.get(self.cur.color_idx).and_then(|c| c.clone());
        let is_mono = self.cur.code
            || self
                .fonts
                .get(&self.cur.font_id)
                .map(|f| f.is_monospace)
                .unwrap_or(false);
        self.cur_spans.push(RichSpan {
            text: std::mem::take(&mut self.cur_text),
            bold: self.cur.bold,
            italic: self.cur.italic,
            underline: self.cur.underline,
            strike: self.cur.strike,
            code: is_mono,
            color_hex,
            size_hps: self.cur.fs_hps,
            link_url: self.active_link_url.clone(),
            footnote_text: None,
            inline_math: None,
        });
    }

    fn push_block(&mut self, block: IrBlock) -> Result<(), RtfError> {
        if self.ir.blocks.len() >= self.limits.max_blocks {
            return Err(RtfError::MaxBlocksExceeded {
                blocks: self.ir.blocks.len() + 1,
                limit: self.limits.max_blocks,
            });
        }
        self.ir.blocks.push(block);
        Ok(())
    }

    fn flush_table(&mut self) -> Result<(), RtfError> {
        if self.table_rows.is_empty() {
            return Ok(());
        }
        let widths = std::mem::take(&mut self.table_widths);
        let rows = std::mem::take(&mut self.table_rows);
        let hdr = self.table_header_rows;
        self.table_header_rows = 0;
        self.push_block(IrBlock::Table {
            col_widths_twip: widths,
            rows,
            header_rows: hdr,
            source_lines: None,
        })
    }

    fn finalize_font_entry(&mut self) {
        let cleaned = self
            .font_name_buf
            .trim()
            .trim_end_matches(';')
            .trim()
            .to_string();
        if !cleaned.is_empty() {
            let lower = cleaned.to_ascii_lowercase();
            let mono = self.font_cur_mono
                || lower.contains("courier")
                || lower.contains("mono")
                || lower.contains("consolas");
            let cp = fcharset_to_codepage(self.font_cur_charset);
            self.fonts.insert(
                self.font_cur_id,
                RtfFontDef {
                    id: self.font_cur_id,
                    charset: self.font_cur_charset,
                    codepage: cp,
                    name: cleaned,
                    is_monospace: mono,
                },
            );
        }
        self.font_name_buf.clear();
        self.font_cur_charset = 0;
        self.font_cur_mono = false;
    }

    fn finalize_color_entry(&mut self) {
        let hex = match (self.color_r, self.color_g, self.color_b) {
            (Some(r), Some(g), Some(b)) => Some(format!("{:02X}{:02X}{:02X}", r, g, b)),
            _ => None,
        };
        self.colors.push(hex);
        self.color_r = None;
        self.color_g = None;
        self.color_b = None;
    }

    fn finalize_picture(&mut self) {
        if self.ir.media.len() >= self.limits.max_images {
            self.pict = RtfPictAcc::default();
            return;
        }
        let data = if !self.pict.bin_data.is_empty() {
            std::mem::take(&mut self.pict.bin_data)
        } else {
            decode_hex_bytes(&self.pict.hex_chars)
        };
        if !data.is_empty() {
            let ext = if self.pict.ext.is_empty() {
                "png"
            } else {
                self.pict.ext
            };
            let mime = if self.pict.mime.is_empty() {
                "image/png"
            } else {
                self.pict.mime
            };
            let idx = self.ir.media.len() + 1;
            self.ir.media.push((
                format!("word/media/rtf_img_{}.{}", idx, ext),
                mime.to_string(),
                data,
            ));
        }
        self.pict = RtfPictAcc::default();
    }
}

fn decode_hex_bytes(hex: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(hex.len() / 2);
    let mut hi: Option<u8> = None;
    for b in hex.bytes() {
        let nib = match b {
            b'0'..=b'9' => b - b'0',
            b'a'..=b'f' => b - b'a' + 10,
            b'A'..=b'F' => b - b'A' + 10,
            _ => continue,
        };
        if let Some(h) = hi.take() {
            out.push((h << 4) | nib);
        } else {
            hi = Some(nib);
        }
    }
    out
}

/// Parses an RTF byte stream into an `IntermediateDoc` enforcing Fail-Closed `RtfLimits`.
pub fn parse_rtf_to_ir(rtf_bytes: &[u8], limits: RtfLimits) -> Result<IntermediateDoc, RtfError> {
    if rtf_bytes.len() > limits.max_input_bytes {
        return Err(RtfError::InputTooLarge {
            bytes: rtf_bytes.len(),
            limit: limits.max_input_bytes,
        });
    }
    let trimmed_start = rtf_bytes
        .iter()
        .position(|b| !b.is_ascii_whitespace())
        .unwrap_or(0);
    if !rtf_bytes[trimmed_start..].starts_with(b"{\\rtf") {
        return Err(RtfError::InvalidHeader);
    }

    let mut ctx = RtfParseCtx::new(limits);
    let mut i = trimmed_start;
    while i < rtf_bytes.len() {
        let b = rtf_bytes[i];
        match b {
            b'{' => {
                i = handle_open_group(&mut ctx, rtf_bytes, i)?;
            }
            b'}' => {
                handle_close_group(&mut ctx)?;
                i += 1;
            }
            b'\r' | b'\n' => i += 1,
            b'\\' => {
                i = handle_control_sequence(&mut ctx, rtf_bytes, i)?;
            }
            other => {
                handle_plain_byte(&mut ctx, other);
                i += 1;
            }
        }
    }
    if !ctx.stack.is_empty() {
        return Err(RtfError::UnbalancedGroups);
    }
    ctx.flush_table()?;
    if !ctx.cur_text.is_empty() || !ctx.cur_spans.is_empty() {
        ctx.flush_span();
        let spans = std::mem::take(&mut ctx.cur_spans);
        let align = ctx.cur.align;
        let hl = ctx.cur.heading_level;
        ctx.push_block(IrBlock::Paragraph {
            heading_level: hl,
            list_ordered: None,
            list_level: 0,
            blockquote: false,
            code_block_lang: None,
            align,
            spans,
            source_lines: None,
        })?;
    }
    Ok(ctx.ir)
}

fn handle_open_group(ctx: &mut RtfParseCtx, bytes: &[u8], pos: usize) -> Result<usize, RtfError> {
    if ctx.stack.len() >= ctx.limits.max_group_depth {
        return Err(RtfError::MaxGroupDepthExceeded {
            depth: ctx.stack.len() + 1,
            limit: ctx.limits.max_group_depth,
        });
    }
    if matches!(ctx.cur.dest, RtfDest::Body | RtfDest::FieldResult) {
        ctx.flush_hex();
        ctx.flush_span();
    } else if ctx.cur.dest == RtfDest::Footnote {
        ctx.flush_hex();
    }
    ctx.stack.push(ctx.cur.clone());
    let mut next = pos + 1;
    if next + 1 < bytes.len() && bytes[next] == b'\\' && bytes[next + 1] == b'*' {
        if !matches!(ctx.cur.dest, RtfDest::Body | RtfDest::FieldResult) {
            ctx.cur.dest = RtfDest::Skip;
        } else if bytes[next + 2..].starts_with(b"\\fldinst") {
            ctx.cur.dest = RtfDest::FieldInstr;
        } else if bytes[next + 2..].starts_with(b"\\listtable") {
            ctx.cur.dest = RtfDest::ListTable;
        } else {
            ctx.cur.dest = RtfDest::Skip;
        }
        next += 2;
    }
    Ok(next)
}

fn handle_close_group(ctx: &mut RtfParseCtx) -> Result<(), RtfError> {
    let leaving = ctx.cur.dest;
    if matches!(leaving, RtfDest::Body | RtfDest::FieldResult) {
        ctx.flush_hex();
        ctx.flush_span();
    } else if leaving == RtfDest::Footnote {
        ctx.flush_hex();
    }
    let prev = ctx.stack.pop().ok_or(RtfError::UnbalancedGroups)?;
    match leaving {
        RtfDest::FontTable if prev.dest == RtfDest::FontTable => ctx.finalize_font_entry(),
        RtfDest::InfoTitle => {
            let t = std::mem::take(&mut ctx.info_buf).trim().to_string();
            if !t.is_empty() {
                ctx.ir.title = Some(t);
            }
        }
        RtfDest::InfoAuthor => {
            let a = std::mem::take(&mut ctx.info_buf).trim().to_string();
            if !a.is_empty() {
                ctx.ir.author = Some(a);
            }
        }
        RtfDest::Picture => ctx.finalize_picture(),
        RtfDest::FieldInstr => {
            let instr = std::mem::take(&mut ctx.field_instr_buf);
            ctx.active_link_url = parse_rtf_hyperlink_field(&instr);
        }
        RtfDest::FieldResult => {
            ctx.active_link_url = None;
        }
        RtfDest::Footnote if prev.dest != RtfDest::Footnote => {
            let fnt = std::mem::take(&mut ctx.fn_buf).trim().to_string();
            if !fnt.is_empty() {
                ctx.cur_spans.push(RichSpan {
                    footnote_text: Some(fnt),
                    ..RichSpan::default()
                });
            }
        }
        RtfDest::ListTable => {
            if let Some(lid) = ctx.cur_list_id.take() {
                let is_ord = ctx.cur_list_nfc.take().map(|n| n != 23).unwrap_or(true);
                ctx.ordered_lists.insert(lid, is_ord);
            }
        }
        _ => {}
    }
    ctx.cur = prev;
    Ok(())
}

fn parse_rtf_hyperlink_field(instr: &str) -> Option<String> {
    let trimmed = instr.trim();
    if !trimmed.to_ascii_uppercase().contains("HYPERLINK") {
        return None;
    }
    let idx = trimmed.to_ascii_uppercase().find("HYPERLINK")?;
    let rest = trimmed[idx + 9..].trim();
    if let Some(quoted) = rest.strip_prefix('"') {
        let end = quoted.find('"')?;
        let url = quoted[..end].trim();
        if !url.is_empty() {
            return Some(url.to_string());
        }
    }
    rest.split_whitespace()
        .find(|tok| !tok.starts_with('\\'))
        .map(|s| s.trim_matches('"').to_string())
}

fn handle_plain_byte(ctx: &mut RtfParseCtx, b: u8) {
    match ctx.cur.dest {
        RtfDest::Skip => {}
        RtfDest::ColorTable => {
            if b == b';' {
                ctx.finalize_color_entry();
            }
        }
        RtfDest::FontTable => {
            if b == b';' {
                ctx.finalize_font_entry();
            } else {
                ctx.font_name_buf.push(b as char);
            }
        }
        RtfDest::Picture => {
            if b.is_ascii_hexdigit() {
                ctx.pict.hex_chars.push(b as char);
            }
        }
        RtfDest::Body
        | RtfDest::FieldResult
        | RtfDest::Footnote
        | RtfDest::FieldInstr
        | RtfDest::InfoTitle
        | RtfDest::InfoAuthor => {
            ctx.flush_hex();
            ctx.push_decoded_text(&(b as char).to_string());
        }
        RtfDest::Info | RtfDest::ListTable => {}
    }
}

fn handle_control_sequence(
    ctx: &mut RtfParseCtx,
    bytes: &[u8],
    pos: usize,
) -> Result<usize, RtfError> {
    let mut i = pos + 1;
    if i >= bytes.len() {
        return Ok(i);
    }
    let next = bytes[i];
    if next == b'\'' && i + 2 < bytes.len() {
        if let Ok(h_str) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
            if let Ok(hv) = u8::from_str_radix(h_str, 16) {
                if !matches!(
                    ctx.cur.dest,
                    RtfDest::Skip | RtfDest::ColorTable | RtfDest::Picture
                ) {
                    ctx.pending_hex.push(hv);
                }
            }
        }
        return Ok(i + 3);
    }
    if matches!(next, b'\\' | b'{' | b'}') {
        if !matches!(ctx.cur.dest, RtfDest::Skip | RtfDest::Picture) {
            ctx.flush_hex();
            ctx.push_decoded_text(&(next as char).to_string());
        }
        return Ok(i + 1);
    }
    if next == b'~' {
        ctx.flush_hex();
        ctx.push_decoded_text("\u{00A0}");
        return Ok(i + 1);
    }
    if !next.is_ascii_alphabetic() {
        return Ok(i + 1);
    }

    let kw_start = i;
    while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
        i += 1;
    }
    let kw = std::str::from_utf8(&bytes[kw_start..i]).unwrap_or("");
    let (param, next_i) = parse_control_param(bytes, i);
    i = next_i;

    if kw == "bin" {
        return consume_bin_payload(ctx, bytes, i, param.unwrap_or(0));
    }
    dispatch_control_word(ctx, kw, param, bytes, &mut i)?;
    Ok(i)
}

fn parse_control_param(bytes: &[u8], mut i: usize) -> (Option<i32>, usize) {
    let mut sign = 1i32;
    if i < bytes.len() && (bytes[i] == b'-' || bytes[i] == b'+') {
        if bytes[i] == b'-' {
            sign = -1;
        }
        i += 1;
    }
    let num_start = i;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    let param = if i > num_start {
        std::str::from_utf8(&bytes[num_start..i])
            .ok()
            .and_then(|s| s.parse::<i32>().ok())
            .map(|v| v.saturating_mul(sign))
    } else {
        None
    };
    if i < bytes.len() && bytes[i] == b' ' {
        i += 1;
    }
    (param, i)
}

fn consume_bin_payload(
    ctx: &mut RtfParseCtx,
    bytes: &[u8],
    pos: usize,
    raw_len: i32,
) -> Result<usize, RtfError> {
    let count = raw_len.max(0) as usize;
    if count > ctx.limits.max_bin_bytes {
        return Err(RtfError::BinaryPayloadExceedsLimit {
            requested: count,
            limit: ctx.limits.max_bin_bytes,
        });
    }
    if pos.saturating_add(count) > bytes.len() {
        return Err(RtfError::BinaryPayloadTruncated {
            offset: pos,
            requested: count,
        });
    }
    if ctx.cur.dest == RtfDest::Picture {
        ctx.pict
            .bin_data
            .extend_from_slice(&bytes[pos..pos + count]);
    }
    Ok(pos + count)
}

fn dispatch_control_word(
    ctx: &mut RtfParseCtx,
    kw: &str,
    param: Option<i32>,
    bytes: &[u8],
    i: &mut usize,
) -> Result<(), RtfError> {
    if handle_destination_switch(ctx, kw, param) {
        return Ok(());
    }
    if ctx.cur.dest == RtfDest::Skip {
        return Ok(());
    }
    if ctx.cur.dest == RtfDest::ColorTable {
        match kw {
            "red" => ctx.color_r = Some(param.unwrap_or(0).clamp(0, 255) as u8),
            "green" => ctx.color_g = Some(param.unwrap_or(0).clamp(0, 255) as u8),
            "blue" => ctx.color_b = Some(param.unwrap_or(0).clamp(0, 255) as u8),
            _ => {}
        }
        return Ok(());
    }
    if ctx.cur.dest == RtfDest::FontTable {
        match kw {
            "f" => ctx.font_cur_id = param.unwrap_or(0),
            "fcharset" => ctx.font_cur_charset = param.unwrap_or(0).clamp(0, 255) as u8,
            "fmodern" => ctx.font_cur_mono = true,
            _ => {}
        }
        return Ok(());
    }
    if ctx.cur.dest == RtfDest::Picture {
        match kw {
            "pngblip" => {
                ctx.pict.mime = "image/png";
                ctx.pict.ext = "png";
            }
            "jpegblip" => {
                ctx.pict.mime = "image/jpeg";
                ctx.pict.ext = "jpeg";
            }
            "emfblip" => {
                ctx.pict.mime = "image/x-emf";
                ctx.pict.ext = "emf";
            }
            "wmetafile" => {
                ctx.pict.mime = "image/x-wmf";
                ctx.pict.ext = "wmf";
            }
            _ => {}
        }
        return Ok(());
    }
    if ctx.cur.dest == RtfDest::ListTable {
        if kw == "listid" {
            ctx.cur_list_id = param;
        } else if kw == "levelnfc" || kw == "levelnfcn" {
            ctx.cur_list_nfc = param;
        }
        return Ok(());
    }

    if kw != "u" {
        ctx.flush_hex();
    }
    apply_body_control(ctx, kw, param, bytes, i)
}

fn handle_destination_switch(ctx: &mut RtfParseCtx, kw: &str, _param: Option<i32>) -> bool {
    match kw {
        "fonttbl" => ctx.cur.dest = RtfDest::FontTable,
        "colortbl" => {
            ctx.cur.dest = RtfDest::ColorTable;
            ctx.colors.clear();
        }
        "info" => ctx.cur.dest = RtfDest::Info,
        "title" if ctx.cur.dest == RtfDest::Info => {
            ctx.cur.dest = RtfDest::InfoTitle;
            ctx.info_buf.clear();
        }
        "author" if ctx.cur.dest == RtfDest::Info => {
            ctx.cur.dest = RtfDest::InfoAuthor;
            ctx.info_buf.clear();
        }
        "pict" => {
            ctx.cur.dest = RtfDest::Picture;
            ctx.pict = RtfPictAcc::default();
        }
        "fldinst" => {
            ctx.cur.dest = RtfDest::FieldInstr;
            ctx.field_instr_buf.clear();
        }
        "fldrslt" => ctx.cur.dest = RtfDest::FieldResult,
        "footnote" => {
            ctx.flush_span();
            ctx.cur.dest = RtfDest::Footnote;
        }
        "listtable" | "listoverridetable" => ctx.cur.dest = RtfDest::ListTable,
        "stylesheet" | "header" | "footer" | "headerl" | "headerr" | "footerl" | "footerr" => {
            ctx.cur.dest = RtfDest::Skip;
        }
        _ => return false,
    }
    true
}

fn apply_body_control(
    ctx: &mut RtfParseCtx,
    kw: &str,
    param: Option<i32>,
    bytes: &[u8],
    i: &mut usize,
) -> Result<(), RtfError> {
    match kw {
        "ansicpg" => {
            if let Some(cp) = param.filter(|&v| v > 0) {
                ctx.ansicpg = cp as u16;
            }
        }
        "uc" => ctx.cur.uc_skip = param.unwrap_or(1).max(0) as usize,
        "u" => handle_unicode_escape(ctx, param, bytes, i),
        "pard" => reset_paragraph_state(ctx),
        "plain" => reset_char_state(ctx),
        "intbl" => ctx.cur.in_table = true,
        "ql" => ctx.cur.align = Justification::Start,
        "qc" => ctx.cur.align = Justification::Center,
        "qr" => ctx.cur.align = Justification::End,
        "qj" => ctx.cur.align = Justification::Both,
        "li" => ctx.cur.left_indent_twip = param.unwrap_or(0),
        "ls" => ctx.cur.list_id = param.filter(|&v| v > 0),
        "ilvl" => ctx.cur.list_level = param.unwrap_or(0).clamp(0, 8) as u8,
        "b" => {
            ctx.flush_span();
            ctx.cur.bold = param != Some(0);
        }
        "i" => {
            ctx.flush_span();
            ctx.cur.italic = param != Some(0);
        }
        "ul" => {
            ctx.flush_span();
            ctx.cur.underline = param != Some(0);
        }
        "ulnone" => {
            ctx.flush_span();
            ctx.cur.underline = false;
        }
        "strike" => {
            ctx.flush_span();
            ctx.cur.strike = param != Some(0);
        }
        "f" => {
            ctx.flush_span();
            ctx.cur.font_id = param.unwrap_or(0);
        }
        "cf" => {
            ctx.flush_span();
            ctx.cur.color_idx = param.unwrap_or(0).max(0) as usize;
        }
        "fs" => {
            ctx.flush_span();
            ctx.cur.fs_hps = param;
            if let Some(sz) = param {
                if ctx.cur.bold && sz >= 30 {
                    ctx.cur.heading_level = Some(if sz >= 36 { 1 } else { 2 });
                }
            }
        }
        "brdrt" => ctx.cur.box_style.border_top = true,
        "brdrb" => ctx.cur.box_style.border_bottom = true,
        "brdrl" => ctx.cur.box_style.border_left = true,
        "brdrr" => ctx.cur.box_style.border_right = true,
        "cbpat" | "clcbpat" => {
            let idx = param.unwrap_or(0).max(0) as usize;
            ctx.cur.box_style.fill_color_hex = ctx.colors.get(idx).and_then(|c| c.clone());
        }
        "trowd" => ctx.row_def = RtfRowDef::default(),
        "trhdr" => ctx.row_def.is_header = true,
        "clmgf" => {
            let idx = ctx.row_def.cellx.len();
            if ctx.row_def.merge_flags.len() <= idx {
                ctx.row_def.merge_flags.resize(idx + 1, 0);
            }
            ctx.row_def.merge_flags[idx] = 1;
        }
        "clmrg" => {
            let idx = ctx.row_def.cellx.len();
            if ctx.row_def.merge_flags.len() <= idx {
                ctx.row_def.merge_flags.resize(idx + 1, 0);
            }
            ctx.row_def.merge_flags[idx] = 2;
        }
        "cellx" => {
            let x = param.unwrap_or(1440);
            ctx.row_def.cellx.push(x);
            if ctx.row_def.merge_flags.len() < ctx.row_def.cellx.len() {
                ctx.row_def.merge_flags.push(0);
            }
        }
        "tab" => ctx.push_decoded_text("\t"),
        "line" => ctx.push_decoded_text("\n"),
        "par" => handle_par_break(ctx)?,
        "cell" => handle_cell_break(ctx),
        "row" => handle_row_break(ctx),
        _ => {}
    }
    Ok(())
}

fn reset_paragraph_state(ctx: &mut RtfParseCtx) {
    ctx.flush_span();
    ctx.cur.align = Justification::Start;
    ctx.cur.heading_level = None;
    ctx.cur.in_table = false;
    ctx.cur.list_id = None;
    ctx.cur.list_level = 0;
    ctx.cur.left_indent_twip = 0;
    ctx.cur.box_style = RtfBoxStyle::default();
}

fn reset_char_state(ctx: &mut RtfParseCtx) {
    ctx.flush_span();
    ctx.cur.bold = false;
    ctx.cur.italic = false;
    ctx.cur.underline = false;
    ctx.cur.strike = false;
    ctx.cur.code = false;
    ctx.cur.color_idx = 0;
}

fn handle_unicode_escape(ctx: &mut RtfParseCtx, param: Option<i32>, bytes: &[u8], i: &mut usize) {
    ctx.flush_hex();
    if let Some(p) = param {
        let code16 = (p as i16) as u16;
        if (0xD800..=0xDBFF).contains(&code16) {
            ctx.pending_high_surrogate = Some(code16);
        } else if (0xDC00..=0xDFFF).contains(&code16) {
            if let Some(hi) = ctx.pending_high_surrogate.take() {
                let cp32 = 0x10000 + (((hi - 0xD800) as u32) << 10) + ((code16 - 0xDC00) as u32);
                if let Some(ch) = char::from_u32(cp32) {
                    ctx.push_decoded_text(&ch.to_string());
                }
            }
        } else if let Some(ch) = char::from_u32(code16 as u32) {
            ctx.push_decoded_text(&ch.to_string());
        }
    }
    let mut skipped = 0usize;
    while skipped < ctx.cur.uc_skip && *i < bytes.len() {
        if bytes[*i] == b'\\' && *i + 3 < bytes.len() && bytes[*i + 1] == b'\'' {
            *i += 4;
        } else {
            *i += 1;
        }
        skipped += 1;
    }
}

fn handle_par_break(ctx: &mut RtfParseCtx) -> Result<(), RtfError> {
    if ctx.cur.dest == RtfDest::Footnote {
        ctx.fn_buf.push('\n');
        return Ok(());
    }
    if ctx.cur.in_table {
        ctx.flush_span();
        ctx.cur_cell_paras.push(std::mem::take(&mut ctx.cur_spans));
        return Ok(());
    }
    ctx.flush_table()?;
    ctx.flush_span();
    let list_ordered = ctx
        .cur
        .list_id
        .map(|lid| ctx.ordered_lists.get(&lid).copied().unwrap_or(false));
    let spans = std::mem::take(&mut ctx.cur_spans);
    let blk = IrBlock::Paragraph {
        heading_level: ctx.cur.heading_level,
        list_ordered,
        list_level: ctx.cur.list_level,
        blockquote: ctx.cur.left_indent_twip >= 720 && list_ordered.is_none(),
        code_block_lang: None,
        align: ctx.cur.align,
        spans,
        source_lines: None,
    };
    ctx.push_block(blk)
}

fn handle_cell_break(ctx: &mut RtfParseCtx) {
    ctx.flush_span();
    if !ctx.cur_spans.is_empty() || ctx.cur_cell_paras.is_empty() {
        ctx.cur_cell_paras.push(std::mem::take(&mut ctx.cur_spans));
    }
    let ci = ctx.cur_row_cells.len();
    let flag = ctx.row_def.merge_flags.get(ci).copied().unwrap_or(0);
    if flag == 2 {
        if let Some(prev) = ctx.cur_row_cells.last_mut() {
            prev.col_span += 1;
        }
        ctx.cur_cell_paras.clear();
        return;
    }
    ctx.cur_row_cells.push(IrCell {
        col_span: 1,
        is_header: ctx.row_def.is_header,
        paragraphs: std::mem::take(&mut ctx.cur_cell_paras),
    });
}

fn handle_row_break(ctx: &mut RtfParseCtx) {
    if ctx.cur_row_cells.is_empty() {
        return;
    }
    if ctx.table_widths.is_empty() && !ctx.row_def.cellx.is_empty() {
        let mut prev = 0i32;
        for &edge in &ctx.row_def.cellx {
            ctx.table_widths.push((edge - prev).max(240));
            prev = edge;
        }
    }
    if ctx.row_def.is_header && ctx.table_rows.len() == ctx.table_header_rows {
        ctx.table_header_rows += 1;
    }
    ctx.table_rows.push(std::mem::take(&mut ctx.cur_row_cells));
}

/// Imports RTF bytes into validated `.docx` ZIP bytes enforcing `RtfLimits`.
pub fn import_rtf_with_limits(
    rtf_bytes: &[u8],
    limits: RtfLimits,
) -> Result<Vec<u8>, crate::FormatError> {
    import_rtf_with_limits_inner(rtf_bytes, limits).map_err(crate::FormatError::from)
}

fn import_rtf_with_limits_inner(rtf_bytes: &[u8], limits: RtfLimits) -> Result<Vec<u8>, String> {
    let ir = parse_rtf_to_ir(rtf_bytes, limits).map_err(|e| e.to_string())?;
    ir_to_docx_bytes(&ir).map_err(String::from)
}

/// Exports an `IntermediateDoc` into rich RTF 1.9 bytes (colors, hyperlinks, lists, tables, images, metadata).
pub fn export_ir_to_rtf_enhanced(ir: &IntermediateDoc) -> Vec<u8> {
    let palette = collect_ir_color_palette(ir);
    let mut rtf = String::from(
        "{\\rtf1\\ansi\\ansicpg1252\\uc1\\deff0{\\fonttbl{\\f0\\fswiss Carlito;}{\\f1\\fmodern Courier New;}}{\\colortbl ;",
    );
    for hex in &palette {
        let (r, g, b) = hex_to_rgb(hex);
        rtf.push_str(&format!("\\red{}\\green{}\\blue{};", r, g, b));
    }
    rtf.push_str("}\n");
    if ir.title.is_some() || ir.author.is_some() {
        rtf.push_str("{\\info");
        if let Some(t) = &ir.title {
            rtf.push_str("{\\title ");
            rtf_escape_text(&mut rtf, t);
            rtf.push('}');
        }
        if let Some(a) = &ir.author {
            rtf.push_str("{\\author ");
            rtf_escape_text(&mut rtf, a);
            rtf.push('}');
        }
        rtf.push_str("}\n");
    }

    for blk in &ir.blocks {
        emit_ir_block_rtf(&mut rtf, blk, &palette);
    }
    for (_, mime, bytes) in &ir.media {
        emit_media_pict_rtf(&mut rtf, mime, bytes);
    }
    rtf.push('}');
    rtf.into_bytes()
}

/// Exports `.docx` bytes directly into enhanced RTF 1.9 bytes.
pub fn export_docx_to_rtf_enhanced(docx_bytes: &[u8]) -> Result<Vec<u8>, crate::FormatError> {
    export_docx_to_rtf_enhanced_inner(docx_bytes).map_err(crate::FormatError::from)
}

fn export_docx_to_rtf_enhanced_inner(docx_bytes: &[u8]) -> Result<Vec<u8>, String> {
    let ir = docx_bytes_to_ir(docx_bytes)?;
    Ok(export_ir_to_rtf_enhanced(&ir))
}

fn collect_ir_color_palette(ir: &IntermediateDoc) -> Vec<String> {
    let mut colors = vec!["000000".to_string(), "0563C1".to_string()];
    let mut add = |hex: &str| {
        let up = hex.trim_start_matches('#').to_ascii_uppercase();
        if up.len() == 6 && !colors.contains(&up) {
            colors.push(up);
        }
    };
    for blk in &ir.blocks {
        match blk {
            IrBlock::Paragraph { spans, .. } => {
                for sp in spans {
                    if let Some(c) = &sp.color_hex {
                        add(c);
                    }
                }
            }
            IrBlock::Table { rows, .. } => {
                for r in rows {
                    for c in r {
                        for p in &c.paragraphs {
                            for sp in p {
                                if let Some(col) = &sp.color_hex {
                                    add(col);
                                }
                            }
                        }
                    }
                }
            }
            IrBlock::DisplayMath { .. } => {}
        }
    }
    colors
}

fn hex_to_rgb(hex: &str) -> (u8, u8, u8) {
    if hex.len() != 6 {
        return (0, 0, 0);
    }
    let r = u8::from_str_radix(&hex[0..2], 16).unwrap_or(0);
    let g = u8::from_str_radix(&hex[2..4], 16).unwrap_or(0);
    let b = u8::from_str_radix(&hex[4..6], 16).unwrap_or(0);
    (r, g, b)
}

fn emit_ir_block_rtf(rtf: &mut String, blk: &IrBlock, palette: &[String]) {
    match blk {
        IrBlock::Paragraph {
            heading_level,
            list_ordered,
            list_level,
            blockquote,
            align,
            spans,
            ..
        } => {
            rtf.push_str("\\pard");
            match align {
                Justification::Center => rtf.push_str("\\qc"),
                Justification::End => rtf.push_str("\\qr"),
                Justification::Both => rtf.push_str("\\qj"),
                _ => rtf.push_str("\\ql"),
            }
            if let Some(ord) = list_ordered {
                let ls = if *ord { 1 } else { 2 };
                rtf.push_str(&format!(
                    "\\ls{}\\ilvl{}\\li{}",
                    ls,
                    list_level,
                    ((*list_level as i32) + 1) * 360
                ));
            } else if *blockquote {
                rtf.push_str("\\li720\\brdrl\\brdrs ");
            }
            if let Some(hl) = heading_level {
                let fs = match hl {
                    1 => 36,
                    2 => 30,
                    3 => 26,
                    _ => 24,
                };
                rtf.push_str(&format!("\\sb240\\sa120\\b\\fs{} ", fs));
            } else {
                rtf.push_str("\\sa160\\fs22 ");
            }
            emit_spans_rtf(rtf, spans, heading_level.is_some(), palette);
            if heading_level.is_some() {
                rtf.push_str("\\b0");
            }
            rtf.push_str("\\par\n");
        }
        IrBlock::Table {
            col_widths_twip,
            rows,
            header_rows,
            ..
        } => emit_table_rtf(rtf, col_widths_twip, rows, *header_rows, palette),
        IrBlock::DisplayMath { expr, .. } => {
            let tex = docx4_omml::format_omml_to_latex(expr);
            rtf.push_str("\\pard\\qc\\i ");
            rtf_escape_text(rtf, &tex);
            rtf.push_str("\\i0\\par\n");
        }
    }
}

fn emit_table_rtf(
    rtf: &mut String,
    col_widths_twip: &[i32],
    rows: &[Vec<IrCell>],
    header_rows: usize,
    palette: &[String],
) {
    for (ri, r) in rows.iter().enumerate() {
        rtf.push_str("\\trowd\\trgaph108");
        if ri < header_rows {
            rtf.push_str("\\trhdr");
        }
        let mut x_acc = 0i32;
        let total_cols: usize = r.iter().map(|c| c.col_span.max(1)).sum::<usize>().max(1);
        let fallback_w = 9000 / (total_cols as i32);
        let mut col_idx = 0usize;
        for c in r {
            let span = c.col_span.max(1);
            let w: i32 = (col_idx..col_idx + span)
                .map(|k| col_widths_twip.get(k).copied().unwrap_or(fallback_w))
                .sum();
            col_idx += span;
            x_acc += w;
            rtf.push_str(&format!(
                "\\clbrdrt\\brdrs\\clbrdrb\\brdrs\\clbrdrl\\brdrs\\clbrdrr\\brdrs\\cellx{}",
                x_acc
            ));
        }
        rtf.push('\n');
        for c in r {
            rtf.push_str("\\pard\\intbl ");
            for (pi, cp) in c.paragraphs.iter().enumerate() {
                if pi > 0 {
                    rtf.push_str("\\line ");
                }
                emit_spans_rtf(rtf, cp, c.is_header, palette);
            }
            rtf.push_str("\\cell\n");
        }
        rtf.push_str("\\row\n");
    }
}

fn emit_spans_rtf(rtf: &mut String, spans: &[RichSpan], force_bold: bool, palette: &[String]) {
    for sp in spans {
        if let Some(url) = &sp.link_url {
            rtf.push_str("{\\field{\\*\\fldinst HYPERLINK \"");
            rtf_escape_text(rtf, url);
            rtf.push_str("\"}{\\fldrslt {\\ul\\cf2 ");
            rtf_escape_text(rtf, &sp.text);
            rtf.push_str("}}}");
            continue;
        }
        rtf.push('{');
        if sp.bold || force_bold {
            rtf.push_str("\\b");
        }
        if sp.italic {
            rtf.push_str("\\i");
        }
        if sp.underline {
            rtf.push_str("\\ul");
        }
        if sp.strike {
            rtf.push_str("\\strike");
        }
        if sp.code {
            rtf.push_str("\\f1");
        }
        if let Some(sz) = sp.size_hps {
            rtf.push_str(&format!("\\fs{}", sz));
        }
        if let Some(hex) = &sp.color_hex {
            let up = hex.trim_start_matches('#').to_ascii_uppercase();
            if let Some(idx) = palette.iter().position(|c| c == &up) {
                rtf.push_str(&format!("\\cf{}", idx + 1));
            }
        }
        rtf.push(' ');
        rtf_escape_text(rtf, &sp.text);
        if let Some(fn_txt) = &sp.footnote_text {
            rtf.push_str("{\\footnote\\pard\\plain\\fs18 ");
            rtf_escape_text(rtf, fn_txt);
            rtf.push('}');
        }
        rtf.push('}');
    }
}

fn emit_media_pict_rtf(rtf: &mut String, mime: &str, bytes: &[u8]) {
    let tag = if mime.contains("jpeg") || mime.contains("jpg") {
        "\\jpegblip"
    } else {
        "\\pngblip"
    };
    rtf.push_str(&format!(
        "\\pard{{\\pict{}\\picwgoal2880\\pichgoal2160 ",
        tag
    ));
    for &b in bytes {
        rtf.push_str(&format!("{:02x}", b));
    }
    rtf.push_str("}\\par\n");
}

fn rtf_escape_text(out: &mut String, text: &str) {
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '{' => out.push_str("\\{"),
            '}' => out.push_str("\\}"),
            '\t' => out.push_str("\\tab "),
            '\n' => out.push_str("\\line "),
            c if (c as u32) < 0x80 => out.push(c),
            c => {
                let mut u16_buf = [0u16; 2];
                for u in c.encode_utf16(&mut u16_buf) {
                    out.push_str(&format!("\\u{}?", (*u) as i16));
                }
            }
        }
    }
}
