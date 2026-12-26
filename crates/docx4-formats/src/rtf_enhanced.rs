// SPDX-License-Identifier: MIT OR Apache-2.0
//! Enhanced pure-Rust RTF 1.9 bidirectional parser & serializer with Fail-Closed depth/byte/binary limits,
//! font table (`\fonttbl` + `\fcharset` codepages), color table (`\colortbl`), `\uN` surrogates, `\binN`,
//! embedded `\pict` BLIPs, lists (`\ls`/`\ilvl`), tables (`\trowd`/`\cellx`/`\clmgf`/`\clmrg`/`\trhdr`),
//! borders/shading, hyperlinks, footnotes, and `\info` metadata.

use crate::ir::{docx_bytes_to_ir, ir_to_docx_bytes, IntermediateDoc, IrBlock, IrCell, RichSpan};
use docx4_docbin::codepage_cjk::decode_codepage_bytes;
use docx4_docbin::codepage_sbcs::decode_sbcs_bytes;
use docx4_model::{
    serialize_document_xml, Block, FontSlots, InlineNode, Justification, OpcPackageModelExt,
    Paragraph, Run, RunItem, WordDocument,
};
use docx4_opc::{build_zip_from_named_parts, OpcPackage, PackageLimits};
use docx4_xml::{parse_xml_bytes, XmlElement, XmlLimits, XmlNode};
use std::collections::BTreeMap;

const MAX_RTF_ANNOTATIONS: usize = 10_000;

/// Comment/annotation parsed from RTF `{\*\atnid ...}{\*\atnauthor ...}{\*\annotation ...}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RtfAnnotation {
    pub id: String,
    pub author: String,
    pub text: String,
    pub block_index: usize,
}

/// Complete parsed RTF document including IR blocks, annotations, and font table.
#[derive(Debug, Clone)]
pub struct ParsedRtfDocument {
    pub ir: IntermediateDoc,
    pub annotations: Vec<RtfAnnotation>,
    pub font_table: BTreeMap<i32, RtfFontDef>,
    pub span_fonts: BTreeMap<(usize, usize), String>,
    pub image_dims_twip: Vec<(i32, i32)>,
}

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
    Annotation,
    AtnAuthor,
    AtnId,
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
    width_twip: i32,
    height_twip: i32,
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
    cur_override_ls: Option<i32>,
    list_id_ordered: BTreeMap<i32, bool>,
    annotations: Vec<RtfAnnotation>,
    atn_author_buf: String,
    atn_id_buf: String,
    atn_text_buf: String,
    pending_atn_author: String,
    pending_atn_id: String,
    span_fonts: BTreeMap<(usize, usize), String>,
    image_dims_twip: Vec<(i32, i32)>,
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
            cur_override_ls: None,
            list_id_ordered: BTreeMap::new(),
            annotations: Vec::new(),
            atn_author_buf: String::new(),
            atn_id_buf: String::new(),
            atn_text_buf: String::new(),
            pending_atn_author: String::new(),
            pending_atn_id: String::new(),
            span_fonts: BTreeMap::new(),
            image_dims_twip: Vec::new(),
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
        let filtered: String;
        let clean = if s
            .chars()
            .any(|c| (c as u32) < 0x20 && !matches!(c, '\t' | '\n' | '\r'))
        {
            filtered = s
                .chars()
                .filter(|&c| (c as u32) >= 0x20 || matches!(c, '\t' | '\n' | '\r'))
                .collect();
            filtered.as_str()
        } else {
            s
        };
        match self.cur.dest {
            RtfDest::Body | RtfDest::FieldResult => self.cur_text.push_str(clean),
            RtfDest::Footnote => self.fn_buf.push_str(clean),
            RtfDest::Annotation => self.atn_text_buf.push_str(clean),
            RtfDest::AtnAuthor => self.atn_author_buf.push_str(clean),
            RtfDest::AtnId => self.atn_id_buf.push_str(clean),
            RtfDest::FieldInstr => self.field_instr_buf.push_str(clean),
            RtfDest::InfoTitle | RtfDest::InfoAuthor => self.info_buf.push_str(clean),
            RtfDest::FontTable => self.font_name_buf.push_str(clean),
            RtfDest::Picture => self.pict.hex_chars.push_str(clean),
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
        if !self.cur.in_table {
            if let Some(fdef) = self.fonts.get(&self.cur.font_id) {
                if !fdef.name.is_empty() {
                    let blk_idx = self.ir.blocks.len();
                    let span_idx = self.cur_spans.len();
                    self.span_fonts
                        .insert((blk_idx, span_idx), fdef.name.clone());
                }
            }
        }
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
            let w_tw = if self.pict.width_twip > 0 {
                self.pict.width_twip
            } else {
                2880
            };
            let h_tw = if self.pict.height_twip > 0 {
                self.pict.height_twip
            } else {
                2160
            };
            self.ir.media.push((
                format!("word/media/rtf_img_{}.{}", idx, ext),
                mime.to_string(),
                data,
            ));
            self.image_dims_twip.push((w_tw, h_tw));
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
    Ok(parse_rtf_document(rtf_bytes, limits)?.ir)
}

/// Parses an RTF byte stream into a [`ParsedRtfDocument`] preserving IR blocks,
/// annotations (`\annotation`/`\atnauthor`/`\atnid`), and `\fonttbl`.
pub fn parse_rtf_document(
    rtf_bytes: &[u8],
    limits: RtfLimits,
) -> Result<ParsedRtfDocument, RtfError> {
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
    Ok(ParsedRtfDocument {
        ir: ctx.ir,
        annotations: ctx.annotations,
        font_table: ctx.fonts,
        span_fonts: ctx.span_fonts,
        image_dims_twip: ctx.image_dims_twip,
    })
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
    } else if matches!(
        ctx.cur.dest,
        RtfDest::Footnote | RtfDest::Annotation | RtfDest::AtnAuthor | RtfDest::AtnId
    ) {
        ctx.flush_hex();
    }
    ctx.stack.push(ctx.cur.clone());
    let mut next = pos + 1;
    if next + 1 < bytes.len() && bytes[next] == b'\\' && bytes[next + 1] == b'*' {
        let rest = &bytes[next + 2..];
        if !matches!(
            ctx.cur.dest,
            RtfDest::Body | RtfDest::FieldResult | RtfDest::Annotation
        ) {
            ctx.cur.dest = RtfDest::Skip;
        } else if rest.starts_with(b"\\fldinst") {
            ctx.cur.dest = RtfDest::FieldInstr;
        } else if rest.starts_with(b"\\listtable") || rest.starts_with(b"\\listoverridetable") {
            ctx.cur.dest = RtfDest::ListTable;
        } else if rest.starts_with(b"\\annotation") {
            ctx.atn_text_buf.clear();
            ctx.cur.dest = RtfDest::Annotation;
        } else if rest.starts_with(b"\\atnauthor") {
            ctx.atn_author_buf.clear();
            ctx.cur.dest = RtfDest::AtnAuthor;
        } else if rest.starts_with(b"\\atnid") {
            ctx.atn_id_buf.clear();
            ctx.cur.dest = RtfDest::AtnId;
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
    } else if matches!(
        leaving,
        RtfDest::Footnote | RtfDest::Annotation | RtfDest::AtnAuthor | RtfDest::AtnId
    ) {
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
        RtfDest::AtnAuthor => {
            let a = std::mem::take(&mut ctx.atn_author_buf).trim().to_string();
            if !a.is_empty() {
                ctx.pending_atn_author = a;
            }
        }
        RtfDest::AtnId => {
            let id = std::mem::take(&mut ctx.atn_id_buf).trim().to_string();
            if !id.is_empty() {
                ctx.pending_atn_id = id;
            }
        }
        RtfDest::Annotation if prev.dest != RtfDest::Annotation => {
            let txt = std::mem::take(&mut ctx.atn_text_buf).trim().to_string();
            if !txt.is_empty() && ctx.annotations.len() < MAX_RTF_ANNOTATIONS {
                let author = if ctx.pending_atn_author.is_empty() {
                    "Author".to_string()
                } else {
                    std::mem::take(&mut ctx.pending_atn_author)
                };
                let id = if ctx.pending_atn_id.is_empty() {
                    (ctx.annotations.len() + 1).to_string()
                } else {
                    std::mem::take(&mut ctx.pending_atn_id)
                };
                ctx.annotations.push(RtfAnnotation {
                    id,
                    author,
                    text: txt,
                    block_index: ctx.ir.blocks.len(),
                });
            }
        }
        RtfDest::ListTable => {
            if let Some(ls) = ctx.cur_override_ls.take() {
                if let Some(lid) = ctx.cur_list_id.take() {
                    let is_ord = ctx.list_id_ordered.get(&lid).copied().unwrap_or(true);
                    ctx.ordered_lists.insert(ls, is_ord);
                }
            } else if let Some(lid) = ctx.cur_list_id.take() {
                let is_ord = ctx.cur_list_nfc.take().map(|n| n != 23).unwrap_or(true);
                ctx.list_id_ordered.insert(lid, is_ord);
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
        | RtfDest::Annotation
        | RtfDest::AtnAuthor
        | RtfDest::AtnId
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
                    RtfDest::Skip
                        | RtfDest::ColorTable
                        | RtfDest::Picture
                        | RtfDest::ListTable
                        | RtfDest::Info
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
            "picwgoal" => {
                if let Some(w) = param.filter(|&v| v > 0) {
                    ctx.pict.width_twip = w.clamp(120, 20_000);
                }
            }
            "pichgoal" => {
                if let Some(h) = param.filter(|&v| v > 0) {
                    ctx.pict.height_twip = h.clamp(120, 20_000);
                }
            }
            _ => {}
        }
        return Ok(());
    }
    if ctx.cur.dest == RtfDest::ListTable {
        if kw == "listid" {
            ctx.cur_list_id = param;
        } else if kw == "ls" {
            ctx.cur_override_ls = param.filter(|&v| v > 0);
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
        "annotation" => {
            ctx.flush_span();
            ctx.atn_text_buf.clear();
            ctx.cur.dest = RtfDest::Annotation;
        }
        "atnauthor" => {
            ctx.atn_author_buf.clear();
            ctx.cur.dest = RtfDest::AtnAuthor;
        }
        "atnid" => {
            ctx.atn_id_buf.clear();
            ctx.cur.dest = RtfDest::AtnId;
        }
        "chatn" => {}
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
    if ctx.cur.dest == RtfDest::Annotation {
        ctx.atn_text_buf.push('\n');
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
    let parsed = parse_rtf_document(rtf_bytes, limits).map_err(|e| e.to_string())?;
    let base_docx = ir_to_docx_bytes(&parsed.ir).map_err(String::from)?;
    if parsed.annotations.is_empty() && parsed.ir.media.is_empty() && parsed.span_fonts.is_empty() {
        return Ok(base_docx);
    }
    patch_docx_with_rtf_extras(&base_docx, &parsed)
}

fn patch_docx_with_rtf_extras(
    base_docx: &[u8],
    parsed: &ParsedRtfDocument,
) -> Result<Vec<u8>, String> {
    let lim = PackageLimits::word_reader_compatible();
    let pkg = OpcPackage::open(base_docx, &lim).map_err(|e| e.to_string())?;
    let mut wdoc = pkg
        .load_main_document(&lim.xml_limits)
        .map_err(|e| e.to_string())?;

    // Apply parsed `\fonttbl` font families onto paragraph runs.
    for (&(blk_idx, span_idx), font_name) in &parsed.span_fonts {
        if let Some(Block::Paragraph(p)) = wdoc.body.blocks.get_mut(blk_idx) {
            let mut run_idx = 0usize;
            for inl in &mut p.inlines {
                if let InlineNode::Run(r) = inl {
                    if run_idx == span_idx {
                        r.props.present = true;
                        r.props.fonts = Some(FontSlots {
                            ascii: Some(font_name.clone()),
                            h_ansi: Some(font_name.clone()),
                            east_asia: Some(font_name.clone()),
                            cs: Some(font_name.clone()),
                            ..FontSlots::default()
                        });
                        break;
                    }
                    run_idx += 1;
                }
            }
            p.recompute_summary_mask();
        }
    }

    // Wire decoded `\pict` media blobs into inline `<w:drawing>` paragraphs referencing `rIdImgN`.
    for (idx, _) in parsed.ir.media.iter().enumerate() {
        let (w_tw, h_tw) = parsed
            .image_dims_twip
            .get(idx)
            .copied()
            .unwrap_or((2880, 2160));
        let cx = (w_tw.max(120) as u64).saturating_mul(635);
        let cy = (h_tw.max(120) as u64).saturating_mul(635);
        let docpr_id = idx + 1;
        let rid = format!("rIdImg{}", idx + 1);
        let drawing_xml = format!(
            "<w:drawing xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\">\
             <wp:inline xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\">\
             <wp:extent cx=\"{cx}\" cy=\"{cy}\"/>\
             <wp:docPr id=\"{docpr_id}\" name=\"Picture {docpr_id}\"/>\
             <a:graphic xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\">\
             <a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\">\
             <pic:pic xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\">\
             <pic:nvPicPr><pic:cNvPr id=\"{docpr_id}\" name=\"Picture {docpr_id}\"/><pic:cNvPicPr/></pic:nvPicPr>\
             <pic:blipFill><a:blip r:embed=\"{rid}\"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill>\
             <pic:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm>\
             <a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr>\
             </pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing>"
        );
        if let Ok(xml_doc) = parse_xml_bytes(drawing_xml.as_bytes(), &XmlLimits::default()) {
            let mut p = Paragraph::default();
            p.inlines.push(InlineNode::Run(Run {
                attrs: Vec::new(),
                props: Default::default(),
                items: vec![RunItem::Opaque(xml_doc.root)],
            }));
            p.recompute_summary_mask();
            wdoc.body.blocks.push(Block::Paragraph(p));
        }
    }

    // Wire parsed RTF annotations into `word/comments.xml` + comment range anchors.
    let mut comments_xml_bytes: Option<Vec<u8>> = None;
    if !parsed.annotations.is_empty() {
        let mut cm_root = XmlElement::new("w:comments");
        cm_root.attrs.push((
            "xmlns:w".to_string(),
            "http://schemas.openxmlformats.org/wordprocessingml/2006/main".to_string(),
        ));
        for (ann_idx, ann) in parsed.annotations.iter().enumerate() {
            let cid = ann_idx.to_string();
            let mut cm = XmlElement::new("w:comment");
            cm.attrs.push(("w:id".to_string(), cid.clone()));
            cm.attrs.push(("w:author".to_string(), ann.author.clone()));
            let mut cp = XmlElement::new("w:p");
            let mut cr = XmlElement::new("w:r");
            let mut ct = XmlElement::new("w:t");
            ct.attrs
                .push(("xml:space".to_string(), "preserve".to_string()));
            ct.children.push(XmlNode::Text(ann.text.clone()));
            cr.children.push(XmlNode::Element(ct));
            cp.children.push(XmlNode::Element(cr));
            cm.children.push(XmlNode::Element(cp));
            cm_root.children.push(XmlNode::Element(cm));

            let target_idx = ann
                .block_index
                .min(wdoc.body.blocks.len().saturating_sub(1));
            let target_para = match wdoc.body.blocks.get_mut(target_idx) {
                Some(Block::Paragraph(p)) => Some(p),
                _ => wdoc.body.blocks.iter_mut().rev().find_map(|b| match b {
                    Block::Paragraph(p) => Some(p),
                    _ => None,
                }),
            };
            if let Some(p) = target_para {
                p.inlines.insert(
                    0,
                    InlineNode::CommentRangeStart {
                        id: cid.clone(),
                        extra_attrs: Vec::new(),
                    },
                );
                p.inlines.push(InlineNode::CommentRangeEnd {
                    id: cid.clone(),
                    extra_attrs: Vec::new(),
                });
                p.inlines.push(InlineNode::Run(Run {
                    attrs: Vec::new(),
                    props: Default::default(),
                    items: vec![RunItem::CommentReference {
                        id: cid,
                        extra_attrs: Vec::new(),
                    }],
                }));
                p.recompute_summary_mask();
            }
        }
        let mut s = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n");
        docx4_xml::serialize_element(&cm_root, &mut s);
        comments_xml_bytes = Some(s.into_bytes());
    }

    let new_doc_xml = serialize_document_xml(&wdoc);
    let mut parts: Vec<(String, Vec<u8>, bool)> = Vec::with_capacity(pkg.entries.len() + 1);
    for (name, payload) in &pkg.entries {
        if name == "word/document.xml" {
            parts.push((name.clone(), new_doc_xml.clone(), true));
        } else if name == "word/_rels/document.xml.rels" && comments_xml_bytes.is_some() {
            let mut rels_str = String::from_utf8_lossy(payload.bytes()).into_owned();
            if !rels_str.contains("comments.xml") {
                if let Some(pos) = rels_str.rfind("</Relationships>") {
                    rels_str.insert_str(
                        pos,
                        "<Relationship Id=\"rIdComments\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments\" Target=\"comments.xml\"/>",
                    );
                }
            }
            parts.push((name.clone(), rels_str.into_bytes(), true));
        } else if name == "[Content_Types].xml" && comments_xml_bytes.is_some() {
            let mut ct_str = String::from_utf8_lossy(payload.bytes()).into_owned();
            if !ct_str.contains("/word/comments.xml") {
                if let Some(pos) = ct_str.rfind("</Types>") {
                    ct_str.insert_str(
                        pos,
                        "<Override PartName=\"/word/comments.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.comments+xml\"/>",
                    );
                }
            }
            parts.push((name.clone(), ct_str.into_bytes(), true));
        } else {
            let compress = !name.starts_with("word/media/");
            parts.push((name.clone(), payload.bytes().to_vec(), compress));
        }
    }
    if let Some(cbytes) = comments_xml_bytes {
        parts.push(("word/comments.xml".to_string(), cbytes, true));
    }
    Ok(build_zip_from_named_parts(&parts))
}

#[derive(Default)]
struct RtfExportExtras {
    fonts: Vec<(String, u8, bool)>,
    span_font_ids: BTreeMap<(usize, usize), usize>,
    annotations_by_block: BTreeMap<usize, Vec<RtfAnnotation>>,
    trailing_annotations: Vec<RtfAnnotation>,
}

/// Exports an `IntermediateDoc` into rich RTF 1.9 bytes (colors, hyperlinks, lists, tables, images, metadata).
pub fn export_ir_to_rtf_enhanced(ir: &IntermediateDoc) -> Vec<u8> {
    export_ir_to_rtf_with_extras(ir, &RtfExportExtras::default())
}

/// Exports `.docx` bytes directly into enhanced RTF 1.9 bytes (preserving fonts, colors,
/// CP949/Unicode, lists, tables, footnotes, images, and comments/annotations).
pub fn export_docx_to_rtf_enhanced(docx_bytes: &[u8]) -> Result<Vec<u8>, crate::FormatError> {
    export_docx_to_rtf_enhanced_inner(docx_bytes).map_err(crate::FormatError::from)
}

fn export_docx_to_rtf_enhanced_inner(docx_bytes: &[u8]) -> Result<Vec<u8>, String> {
    let ir = docx_bytes_to_ir(docx_bytes)?;
    let lim = PackageLimits::word_reader_compatible();
    let extras = if let Ok(pkg) = OpcPackage::open(docx_bytes, &lim) {
        if let Ok(wdoc) = pkg.load_main_document(&lim.xml_limits) {
            extract_rtf_export_extras(&pkg, &wdoc, &lim.xml_limits)
        } else {
            RtfExportExtras::default()
        }
    } else {
        RtfExportExtras::default()
    };
    Ok(export_ir_to_rtf_with_extras(&ir, &extras))
}

fn extract_rtf_export_extras(
    pkg: &OpcPackage,
    wdoc: &WordDocument,
    xml_lim: &XmlLimits,
) -> RtfExportExtras {
    let mut extras = RtfExportExtras::default();
    let mut font_index: BTreeMap<String, usize> = BTreeMap::new();
    let mut intern_font = |name: &str| -> usize {
        if let Some(&idx) = font_index.get(name) {
            return idx;
        }
        let low = name.to_ascii_lowercase();
        let is_mono = low.contains("courier") || low.contains("mono") || low.contains("consolas");
        let charset = infer_font_charset(name);
        let idx = extras.fonts.len() + 2; // f0 = Carlito, f1 = Courier New
        extras.fonts.push((name.to_string(), charset, is_mono));
        font_index.insert(name.to_string(), idx);
        idx
    };

    let comments = pkg.load_comments(xml_lim).ok().flatten();
    let mut emitted_comment_ids: std::collections::BTreeSet<String> =
        std::collections::BTreeSet::new();

    for (blk_idx, blk) in wdoc.body.blocks.iter().enumerate() {
        if let Block::Paragraph(p) = blk {
            let mut span_idx = 0usize;
            for inl in &p.inlines {
                if let InlineNode::Run(r) = inl {
                    let has_text = r.items.iter().any(|it| {
                        matches!(it, RunItem::Text(t) if !t.is_empty())
                            || matches!(it, RunItem::Tab | RunItem::Break(_))
                    });
                    if has_text {
                        if let Some(fs) = &r.props.fonts {
                            let fname = fs
                                .east_asia
                                .as_deref()
                                .or(fs.ascii.as_deref())
                                .or(fs.h_ansi.as_deref())
                                .filter(|s| !s.is_empty());
                            if let Some(name) = fname {
                                let low = name.to_ascii_lowercase();
                                if low != "carlito" && low != "courier new" {
                                    let fid = intern_font(name);
                                    extras.span_font_ids.insert((blk_idx, span_idx), fid);
                                }
                            }
                        }
                        span_idx += 1;
                    }
                    for it in &r.items {
                        if let RunItem::CommentReference { id, .. } = it {
                            if let Some(cm) = comments.as_ref().and_then(|c| c.comments.get(id)) {
                                if emitted_comment_ids.insert(id.clone()) {
                                    let text = extract_comment_plain_text(&cm.blocks);
                                    if !text.is_empty() {
                                        extras
                                            .annotations_by_block
                                            .entry(blk_idx)
                                            .or_default()
                                            .push(RtfAnnotation {
                                                id: id.clone(),
                                                author: cm.author.clone(),
                                                text,
                                                block_index: blk_idx,
                                            });
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    if let Some(story) = &comments {
        for (id, cm) in &story.comments {
            if emitted_comment_ids.insert(id.clone()) {
                let text = extract_comment_plain_text(&cm.blocks);
                if !text.is_empty() {
                    extras.trailing_annotations.push(RtfAnnotation {
                        id: id.clone(),
                        author: cm.author.clone(),
                        text,
                        block_index: wdoc.body.blocks.len(),
                    });
                }
            }
        }
    }
    extras
}

fn extract_comment_plain_text(blocks: &[Block]) -> String {
    let mut out = String::new();
    for blk in blocks {
        if let Block::Paragraph(p) = blk {
            if !out.is_empty() {
                out.push('\n');
            }
            for inl in &p.inlines {
                if let InlineNode::Run(r) = inl {
                    for it in &r.items {
                        if let RunItem::Text(t) = it {
                            out.push_str(t);
                        }
                    }
                }
            }
        }
    }
    out.trim().to_string()
}

fn infer_font_charset(name: &str) -> u8 {
    let low = name.to_ascii_lowercase();
    if low.contains("gothic")
        || low.contains("gulim")
        || low.contains("batang")
        || low.contains("dotum")
        || low.contains("nanum")
        || low.contains("malgun")
        || low.contains("pretendard")
        || low.contains("korean")
        || name.chars().any(is_hangul_char)
    {
        129
    } else if low.contains("mincho") || low.contains("meiryo") || low.contains("yu ") {
        128
    } else if low.contains("simsun") || low.contains("simhei") || low.contains("yahei") {
        134
    } else {
        0
    }
}

fn is_hangul_char(ch: char) -> bool {
    matches!(ch as u32, 0x1100..=0x11FF | 0x3130..=0x318F | 0xAC00..=0xD7A3)
}

fn ir_contains_hangul(ir: &IntermediateDoc, extras: &RtfExportExtras) -> bool {
    let span_has = |spans: &[RichSpan]| {
        spans.iter().any(|sp| {
            sp.text.chars().any(is_hangul_char)
                || sp
                    .footnote_text
                    .as_deref()
                    .is_some_and(|f| f.chars().any(is_hangul_char))
        })
    };
    if ir.blocks.iter().any(|b| match b {
        IrBlock::Paragraph { spans, .. } => span_has(spans),
        IrBlock::Table { rows, .. } => rows
            .iter()
            .any(|r| r.iter().any(|c| c.paragraphs.iter().any(|p| span_has(p)))),
        IrBlock::DisplayMath { .. } => false,
    }) {
        return true;
    }
    extras
        .annotations_by_block
        .values()
        .flatten()
        .chain(extras.trailing_annotations.iter())
        .any(|a| a.text.chars().any(is_hangul_char) || a.author.chars().any(is_hangul_char))
}

fn export_ir_to_rtf_with_extras(ir: &IntermediateDoc, extras: &RtfExportExtras) -> Vec<u8> {
    let palette = collect_ir_color_palette(ir);
    let cpg = if ir_contains_hangul(ir, extras) {
        949
    } else {
        1252
    };
    let mut rtf = format!(
        "{{\\rtf1\\ansi\\ansicpg{cpg}\\uc1\\deff0{{\\fonttbl{{\\f0\\fswiss Carlito;}}{{\\f1\\fmodern Courier New;}}"
    );
    for (idx, (fname, charset, is_mono)) in extras.fonts.iter().enumerate() {
        let fam = if *is_mono { "\\fmodern" } else { "\\fnil" };
        let cs = if *charset > 0 {
            format!("\\fcharset{charset}")
        } else {
            String::new()
        };
        rtf.push_str(&format!("{{\\f{}{fam}{cs} ", idx + 2));
        rtf_escape_text(&mut rtf, fname);
        rtf.push_str(";}");
    }
    rtf.push_str("}{\\colortbl ;");
    for hex in &palette {
        let (r, g, b) = hex_to_rgb(hex);
        rtf.push_str(&format!("\\red{}\\green{}\\blue{};", r, g, b));
    }
    rtf.push_str("}\n");

    let has_lists = ir.blocks.iter().any(|b| {
        matches!(
            b,
            IrBlock::Paragraph {
                list_ordered: Some(_),
                ..
            }
        )
    });
    if has_lists {
        rtf.push_str(
            "{\\*\\listtable{\\list\\listtemplateid1{\\listlevel\\levelnfc0\\levelnfcn0\\leveljc0\\levelstartat1{\\leveltext\\'02\\'00.;}{\\levelnumbers\\'01;}}\\listid1}{\\list\\listtemplateid2{\\listlevel\\levelnfc23\\levelnfcn23\\leveljc0\\levelstartat1{\\leveltext\\'01\\u-3913 ?;}{\\levelnumbers;}}\\listid2}}{\\*\\listoverridetable{\\listoverride\\listid1\\listoverridecount0\\ls1}{\\listoverride\\listid2\\listoverridecount0\\ls2}}\n",
        );
    }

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

    for (blk_idx, blk) in ir.blocks.iter().enumerate() {
        let anns = extras
            .annotations_by_block
            .get(&blk_idx)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        emit_ir_block_rtf(&mut rtf, blk_idx, blk, &palette, extras, anns);
    }
    if !extras.trailing_annotations.is_empty() {
        rtf.push_str("\\pard ");
        emit_annotations_rtf(&mut rtf, &extras.trailing_annotations);
        rtf.push_str("\\par\n");
    }
    for (_, mime, bytes) in &ir.media {
        emit_media_pict_rtf(&mut rtf, mime, bytes);
    }
    rtf.push('}');
    rtf.into_bytes()
}

fn emit_annotations_rtf(rtf: &mut String, anns: &[RtfAnnotation]) {
    for ann in anns {
        rtf.push_str("{\\*\\atnid ");
        rtf_escape_text(rtf, &ann.id);
        rtf.push_str("}{\\*\\atnauthor ");
        rtf_escape_text(rtf, &ann.author);
        rtf.push_str("}\\chatn{\\*\\annotation\\pard\\plain\\fs18 ");
        rtf_escape_text(rtf, &ann.text);
        rtf.push('}');
    }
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

fn emit_ir_block_rtf(
    rtf: &mut String,
    blk_idx: usize,
    blk: &IrBlock,
    palette: &[String],
    extras: &RtfExportExtras,
    anns: &[RtfAnnotation],
) {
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
            emit_spans_rtf(
                rtf,
                Some(blk_idx),
                spans,
                heading_level.is_some(),
                palette,
                extras,
            );
            if heading_level.is_some() {
                rtf.push_str("\\b0");
            }
            emit_annotations_rtf(rtf, anns);
            rtf.push_str("\\par\n");
        }
        IrBlock::Table {
            col_widths_twip,
            rows,
            header_rows,
            ..
        } => emit_table_rtf(rtf, col_widths_twip, rows, *header_rows, palette, extras),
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
    extras: &RtfExportExtras,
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
                emit_spans_rtf(rtf, None, cp, c.is_header, palette, extras);
            }
            rtf.push_str("\\cell\n");
        }
        rtf.push_str("\\row\n");
    }
}

fn emit_spans_rtf(
    rtf: &mut String,
    blk_idx: Option<usize>,
    spans: &[RichSpan],
    force_bold: bool,
    palette: &[String],
    extras: &RtfExportExtras,
) {
    for (span_idx, sp) in spans.iter().enumerate() {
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
        if let Some(fid) = blk_idx.and_then(|bi| extras.span_font_ids.get(&(bi, span_idx))) {
            rtf.push_str(&format!("\\f{}", fid));
        } else if sp.code {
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
