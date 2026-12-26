// SPDX-License-Identifier: MIT OR Apache-2.0
//! Plain-text encoding sniffer (UTF-8/BOM, UTF-16LE/BE, CP949, Shift-JIS, GBK, Big5, Windows-1252),
//! CJK-aware Unicode line wrapper, multi-style table formatter (Tab, MarkdownPipe, BoxAligned),
//! and Fail-Closed structured plain-text import/export.

use crate::ir::{docx_bytes_to_ir, ir_to_docx_bytes, IntermediateDoc, IrBlock, IrCell, RichSpan};
use docx4_docbin::codepage_cjk::{decode_codepage_bytes, encode_codepage_str};
use docx4_docbin::codepage_sbcs::{decode_sbcs_bytes, encode_sbcs_str};
use docx4_model::Justification;

/// Supported character encodings for plain-text sniffing, decoding, and encoding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextEncoding {
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
    Cp949,
    ShiftJis,
    Gbk,
    Big5,
    Windows1252,
}

/// Detailed result from statistical text encoding sniffing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EncodingSniffResult {
    pub encoding: TextEncoding,
    pub has_bom: bool,
    pub confidence_pct: u8,
}

/// Fail-Closed resource bounds for plain-text import.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlainTextLimits {
    pub max_input_bytes: usize,
    pub max_lines: usize,
}

impl Default for PlainTextLimits {
    fn default() -> Self {
        Self {
            max_input_bytes: 32 * 1024 * 1024,
            max_lines: 500_000,
        }
    }
}

/// Formatting mode for tables rendered into plain text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlainTextTableStyle {
    TabSeparated,
    MarkdownPipe,
    BoxAligned,
}

/// Configuration options for enhanced plain-text export.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlainTextExportOptions {
    pub encoding: TextEncoding,
    pub wrap_width: Option<usize>,
    pub table_style: PlainTextTableStyle,
    pub line_ending_crlf: bool,
}

impl Default for PlainTextExportOptions {
    fn default() -> Self {
        Self {
            encoding: TextEncoding::Utf8,
            wrap_width: None,
            table_style: PlainTextTableStyle::TabSeparated,
            line_ending_crlf: false,
        }
    }
}

/// Detects the most likely character encoding with BOM checks, UTF-16 null heuristics, and CJK scoring.
pub fn sniff_text_encoding_detailed(bytes: &[u8]) -> EncodingSniffResult {
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return EncodingSniffResult {
            encoding: TextEncoding::Utf8Bom,
            has_bom: true,
            confidence_pct: 100,
        };
    }
    if bytes.starts_with(&[0xFF, 0xFE]) {
        return EncodingSniffResult {
            encoding: TextEncoding::Utf16Le,
            has_bom: true,
            confidence_pct: 100,
        };
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        return EncodingSniffResult {
            encoding: TextEncoding::Utf16Be,
            has_bom: true,
            confidence_pct: 100,
        };
    }
    if let Some(u16_enc) = detect_bomless_utf16(bytes) {
        return EncodingSniffResult {
            encoding: u16_enc,
            has_bom: false,
            confidence_pct: 90,
        };
    }
    if std::str::from_utf8(bytes).is_ok() {
        let has_non_ascii = bytes.iter().any(|&b| b >= 0x80);
        return EncodingSniffResult {
            encoding: TextEncoding::Utf8,
            has_bom: false,
            confidence_pct: if has_non_ascii { 98 } else { 95 },
        };
    }
    score_legacy_encodings(bytes)
}

fn detect_bomless_utf16(bytes: &[u8]) -> Option<TextEncoding> {
    if bytes.len() < 4 || !bytes.len().is_multiple_of(2) {
        return None;
    }
    let pairs = bytes.len() / 2;
    let le_ascii = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .filter(|c| c[1] == 0 && (0x09..=0x7E).contains(&c[0]))
        .count();
    let be_ascii = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .filter(|c| c[0] == 0 && (0x09..=0x7E).contains(&c[1]))
        .count();
    if le_ascii * 3 >= pairs * 2 {
        return Some(TextEncoding::Utf16Le);
    }
    if be_ascii * 3 >= pairs * 2 {
        return Some(TextEncoding::Utf16Be);
    }
    None
}

fn score_legacy_encodings(bytes: &[u8]) -> EncodingSniffResult {
    let candidates = [
        (
            score_decoded_plausibility(&decode_codepage_bytes(bytes, 949)),
            TextEncoding::Cp949,
        ),
        (
            score_decoded_plausibility(&decode_codepage_bytes(bytes, 932)),
            TextEncoding::ShiftJis,
        ),
        (
            score_decoded_plausibility(&decode_codepage_bytes(bytes, 936)),
            TextEncoding::Gbk,
        ),
        (
            score_decoded_plausibility(&decode_codepage_bytes(bytes, 950)),
            TextEncoding::Big5,
        ),
    ];
    let mut best = candidates[0];
    for cand in candidates.iter().skip(1) {
        if cand.0 > best.0 {
            best = *cand;
        }
    }
    if best.0 > 0 {
        EncodingSniffResult {
            encoding: best.1,
            has_bom: false,
            confidence_pct: 80,
        }
    } else {
        EncodingSniffResult {
            encoding: TextEncoding::Windows1252,
            has_bom: false,
            confidence_pct: 60,
        }
    }
}

/// Sniffs the character encoding of raw plain-text bytes.
pub fn sniff_text_encoding(bytes: &[u8]) -> TextEncoding {
    sniff_text_encoding_detailed(bytes).encoding
}

fn score_decoded_plausibility(s: &str) -> i64 {
    let mut score = 0i64;
    for ch in s.chars() {
        let u = ch as u32;
        if ch == '\u{FFFD}' {
            score -= 50;
        } else if (0xAC00..=0xD7A3).contains(&u) {
            score += 6;
        } else if (0x3040..=0x30FF).contains(&u) {
            score += 7;
        } else if (0x4E00..=0x9FFF).contains(&u) {
            score += 4;
        } else if ch.is_ascii_graphic() || ch.is_ascii_whitespace() {
            score += 1;
        }
    }
    score
}

/// Detects encoding and decodes raw bytes into a UTF-8 `String`.
pub fn decode_plain_text_bytes(bytes: &[u8]) -> (TextEncoding, String) {
    let enc = sniff_text_encoding(bytes);
    let text = decode_with_encoding(bytes, enc);
    (enc, text)
}

/// Strictly decodes raw plain-text bytes with Fail-Closed validation:
/// UTF-8 BOM -> UTF-16LE/BE BOM (rejecting odd lengths and lone surrogates) ->
/// valid BOM-less UTF-8 -> strict CP949 (rejecting truncated/unmapped sequences).
pub fn decode_plain_text_strict(
    bytes: &[u8],
) -> Result<(TextEncoding, String), crate::FormatError> {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        let s = std::str::from_utf8(rest)
            .map_err(|e| crate::FormatError::from(format!("Invalid UTF-8(BOM) text: {e}")))?;
        return Ok((TextEncoding::Utf8Bom, s.to_string()));
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        let s = decode_utf16_strict(rest, false)?;
        return Ok((TextEncoding::Utf16Le, s));
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        let s = decode_utf16_strict(rest, true)?;
        return Ok((TextEncoding::Utf16Be, s));
    }
    if let Ok(s) = std::str::from_utf8(bytes) {
        return Ok((TextEncoding::Utf8, s.to_string()));
    }
    let decoded = decode_codepage_bytes(bytes, 949);
    if !decoded.contains('\u{FFFD}') {
        return Ok((TextEncoding::Cp949, decoded));
    }
    Err(crate::FormatError::from(
        "Plain text is not valid UTF-8, UTF-16(BOM), or CP949",
    ))
}

fn decode_utf16_strict(body: &[u8], big_endian: bool) -> Result<String, crate::FormatError> {
    if !body.len().is_multiple_of(2) {
        return Err(crate::FormatError::from(
            "UTF-16 stream has odd byte length",
        ));
    }
    let units = body.as_chunks::<2>().0.iter().map(|c| {
        if big_endian {
            u16::from_be_bytes([c[0], c[1]])
        } else {
            u16::from_le_bytes([c[0], c[1]])
        }
    });
    let mut out = String::with_capacity(body.len() / 2);
    for res in char::decode_utf16(units) {
        let ch =
            res.map_err(|_| crate::FormatError::from("UTF-16 stream contains lone surrogate"))?;
        out.push(ch);
    }
    Ok(out)
}

pub(crate) fn sanitize_xml_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\0' => out.push('\u{FFFD}'),
            '\t' | '\n' | '\r' => out.push(ch),
            c if (c as u32) < 0x20 => {}
            c => out.push(c),
        }
    }
    out
}

/// Decodes raw bytes using an explicit `TextEncoding`.
pub fn decode_with_encoding(bytes: &[u8], enc: TextEncoding) -> String {
    match enc {
        TextEncoding::Utf8 => String::from_utf8_lossy(bytes).into_owned(),
        TextEncoding::Utf8Bom => {
            let body = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
            String::from_utf8_lossy(body).into_owned()
        }
        TextEncoding::Utf16Le => {
            let body = bytes.strip_prefix(&[0xFF, 0xFE]).unwrap_or(bytes);
            let units: Vec<u16> = body
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            String::from_utf16_lossy(&units)
        }
        TextEncoding::Utf16Be => {
            let body = bytes.strip_prefix(&[0xFE, 0xFF]).unwrap_or(bytes);
            let units: Vec<u16> = body
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_be_bytes([c[0], c[1]]))
                .collect();
            String::from_utf16_lossy(&units)
        }
        TextEncoding::Cp949 => decode_codepage_bytes(bytes, 949),
        TextEncoding::ShiftJis => decode_codepage_bytes(bytes, 932),
        TextEncoding::Gbk => decode_codepage_bytes(bytes, 936),
        TextEncoding::Big5 => decode_codepage_bytes(bytes, 950),
        TextEncoding::Windows1252 => decode_sbcs_bytes(bytes, 1252),
    }
}

/// Encodes a UTF-8 string into bytes using the specified `TextEncoding`.
pub fn encode_with_encoding(text: &str, enc: TextEncoding) -> Vec<u8> {
    match enc {
        TextEncoding::Utf8 => text.as_bytes().to_vec(),
        TextEncoding::Utf8Bom => {
            let mut out = vec![0xEF, 0xBB, 0xBF];
            out.extend_from_slice(text.as_bytes());
            out
        }
        TextEncoding::Utf16Le => {
            let mut out = vec![0xFF, 0xFE];
            for u in text.encode_utf16() {
                out.extend_from_slice(&u.to_le_bytes());
            }
            out
        }
        TextEncoding::Utf16Be => {
            let mut out = vec![0xFE, 0xFF];
            for u in text.encode_utf16() {
                out.extend_from_slice(&u.to_be_bytes());
            }
            out
        }
        TextEncoding::Cp949 => encode_codepage_str(text, 949),
        TextEncoding::ShiftJis => encode_codepage_str(text, 932),
        TextEncoding::Gbk => encode_codepage_str(text, 936),
        TextEncoding::Big5 => encode_codepage_str(text, 950),
        TextEncoding::Windows1252 => encode_sbcs_str(text, 1252),
    }
}

/// Computes terminal display width of a Unicode character (2 for CJK/Fullwidth, 0 for combining, 1 otherwise).
pub(crate) fn char_display_width(ch: char) -> usize {
    let u = ch as u32;
    if (0x0300..=0x036F).contains(&u) || u == 0x200B || u == 0xFEFF {
        return 0;
    }
    if (0x1100..=0x115F).contains(&u)
        || (0x2E80..=0xA4CF).contains(&u)
        || (0xAC00..=0xD7A3).contains(&u)
        || (0xF900..=0xFAFF).contains(&u)
        || (0xFE10..=0xFE6F).contains(&u)
        || (0xFF00..=0xFF60).contains(&u)
        || (0xFFE0..=0xFFE6).contains(&u)
        || (0x20000..=0x3FFFD).contains(&u)
    {
        return 2;
    }
    1
}

/// Computes total display column width of a UTF-8 string.
pub fn str_display_width(s: &str) -> usize {
    s.chars().map(char_display_width).sum()
}

/// Wraps a paragraph to `max_cols` display columns respecting CJK wide characters and word boundaries.
pub fn wrap_plain_text_unicode(text: &str, max_cols: usize) -> Vec<String> {
    let limit = max_cols.max(8);
    let mut lines = Vec::new();
    for raw_line in text.split('\n') {
        if raw_line.is_empty() {
            lines.push(String::new());
            continue;
        }
        let mut cur = String::new();
        let mut cur_w = 0usize;
        for word in raw_line.split_whitespace() {
            let ww = str_display_width(word);
            if cur_w == 0 {
                if ww <= limit {
                    cur.push_str(word);
                    cur_w = ww;
                } else {
                    push_hard_wrapped_word(word, limit, &mut lines, &mut cur, &mut cur_w);
                }
            } else if cur_w + 1 + ww <= limit {
                cur.push(' ');
                cur.push_str(word);
                cur_w += 1 + ww;
            } else {
                lines.push(std::mem::take(&mut cur));
                cur_w = 0;
                if ww <= limit {
                    cur.push_str(word);
                    cur_w = ww;
                } else {
                    push_hard_wrapped_word(word, limit, &mut lines, &mut cur, &mut cur_w);
                }
            }
        }
        if !cur.is_empty() {
            lines.push(cur);
        }
    }
    lines
}

fn push_hard_wrapped_word(
    word: &str,
    limit: usize,
    lines: &mut Vec<String>,
    cur: &mut String,
    cur_w: &mut usize,
) {
    for ch in word.chars() {
        let cw = char_display_width(ch);
        if *cur_w + cw > limit && !cur.is_empty() {
            lines.push(std::mem::take(cur));
            *cur_w = 0;
        }
        cur.push(ch);
        *cur_w += cw;
    }
}

/// Formats an IR table into plain text using `TabSeparated`, `MarkdownPipe`, or `BoxAligned` layout.
pub fn format_table_plain_text(rows: &[Vec<IrCell>], style: PlainTextTableStyle) -> String {
    let matrix: Vec<Vec<String>> = rows
        .iter()
        .map(|r| r.iter().map(flatten_cell_text).collect())
        .collect();
    if matrix.is_empty() {
        return String::new();
    }
    match style {
        PlainTextTableStyle::TabSeparated => {
            let mut out = String::new();
            for r in &matrix {
                out.push_str(&r.join("\t"));
                out.push('\n');
            }
            out
        }
        PlainTextTableStyle::MarkdownPipe => format_table_markdown_pipe(&matrix),
        PlainTextTableStyle::BoxAligned => format_table_box_aligned(&matrix),
    }
}

fn flatten_cell_text(cell: &IrCell) -> String {
    let mut txt = String::new();
    for (pi, ps) in cell.paragraphs.iter().enumerate() {
        if pi > 0 {
            txt.push(' ');
        }
        for sp in ps {
            txt.push_str(&sp.text);
        }
    }
    txt.trim().to_string()
}

fn compute_col_widths(matrix: &[Vec<String>]) -> Vec<usize> {
    let cols = matrix.iter().map(|r| r.len()).max().unwrap_or(0);
    let mut widths = vec![3usize; cols];
    for r in matrix {
        for (ci, val) in r.iter().enumerate() {
            widths[ci] = widths[ci].max(str_display_width(val));
        }
    }
    widths
}

fn pad_cell_to_width(s: &str, target_w: usize) -> String {
    let w = str_display_width(s);
    let mut out = String::from(s);
    for _ in w..target_w {
        out.push(' ');
    }
    out
}

fn format_table_markdown_pipe(matrix: &[Vec<String>]) -> String {
    let widths = compute_col_widths(matrix);
    let mut out = String::new();
    for (ri, r) in matrix.iter().enumerate() {
        out.push('|');
        for (ci, &w) in widths.iter().enumerate() {
            let val = r.get(ci).map(|s| s.as_str()).unwrap_or("");
            out.push(' ');
            out.push_str(&pad_cell_to_width(val, w));
            out.push_str(" |");
        }
        out.push('\n');
        if ri == 0 {
            out.push('|');
            for &w in &widths {
                out.push(' ');
                for _ in 0..w {
                    out.push('-');
                }
                out.push_str(" |");
            }
            out.push('\n');
        }
    }
    out
}

fn format_table_box_aligned(matrix: &[Vec<String>]) -> String {
    let widths = compute_col_widths(matrix);
    let mut sep = String::from("+");
    for &w in &widths {
        for _ in 0..(w + 2) {
            sep.push('-');
        }
        sep.push('+');
    }
    sep.push('\n');

    let mut out = sep.clone();
    for (ri, r) in matrix.iter().enumerate() {
        out.push('|');
        for (ci, &w) in widths.iter().enumerate() {
            let val = r.get(ci).map(|s| s.as_str()).unwrap_or("");
            out.push(' ');
            out.push_str(&pad_cell_to_width(val, w));
            out.push_str(" |");
        }
        out.push('\n');
        if ri == 0 || ri + 1 == matrix.len() {
            out.push_str(&sep);
        }
    }
    out
}

/// Imports plain-text bytes into `.docx` with default line-per-paragraph preservation.
pub fn import_txt_bytes_to_docx(txt_bytes: &[u8]) -> Result<Vec<u8>, crate::FormatError> {
    import_txt_bytes_to_docx_inner(txt_bytes).map_err(crate::FormatError::from)
}

fn import_txt_bytes_to_docx_inner(txt_bytes: &[u8]) -> Result<Vec<u8>, String> {
    import_txt_bytes_with_limits(txt_bytes, PlainTextLimits::default(), false).map_err(String::from)
}

/// Imports plain-text bytes with Fail-Closed limits and optional structured TSV/list auto-detection.
pub fn import_txt_bytes_with_limits(
    txt_bytes: &[u8],
    limits: PlainTextLimits,
    detect_tsv_tables: bool,
) -> Result<Vec<u8>, crate::FormatError> {
    import_txt_bytes_with_limits_inner(txt_bytes, limits, detect_tsv_tables)
        .map_err(crate::FormatError::from)
}

fn import_txt_bytes_with_limits_inner(
    txt_bytes: &[u8],
    limits: PlainTextLimits,
    detect_tsv_tables: bool,
) -> Result<Vec<u8>, String> {
    if txt_bytes.len() > limits.max_input_bytes {
        return Err(format!(
            "PlainText input {} exceeds limit {}",
            txt_bytes.len(),
            limits.max_input_bytes
        ));
    }
    let (_, raw_text) = decode_plain_text_bytes(txt_bytes);
    let text = sanitize_xml_text(&raw_text.replace("\r\n", "\n").replace('\r', "\n"));
    let lines: Vec<&str> = text.split('\n').collect();
    if lines.len() > limits.max_lines {
        return Err(format!(
            "PlainText line count {} exceeds limit {}",
            lines.len(),
            limits.max_lines
        ));
    }
    let mut ir = IntermediateDoc::default();
    let mut i = 0usize;
    while i < lines.len() {
        let line = lines[i].trim_end_matches('\r');
        if detect_tsv_tables && line.contains('\t') {
            let start = i;
            let mut rows = Vec::new();
            while i < lines.len() && lines[i].contains('\t') {
                let cells = lines[i]
                    .trim_end_matches('\r')
                    .split('\t')
                    .map(|c| IrCell {
                        col_span: 1,
                        is_header: rows.is_empty(),
                        paragraphs: vec![vec![RichSpan {
                            text: c.trim().to_string(),
                            ..RichSpan::default()
                        }]],
                    })
                    .collect();
                rows.push(cells);
                i += 1;
            }
            ir.blocks.push(IrBlock::Table {
                col_widths_twip: Vec::new(),
                rows,
                header_rows: 1,
                source_lines: Some((start + 1, i)),
            });
            continue;
        }
        ir.blocks.push(IrBlock::Paragraph {
            heading_level: None,
            list_ordered: None,
            list_level: 0,
            blockquote: false,
            code_block_lang: None,
            align: Justification::Start,
            spans: vec![RichSpan {
                text: line.to_string(),
                ..RichSpan::default()
            }],
            source_lines: Some((i + 1, i + 1)),
        });
        i += 1;
    }
    ir_to_docx_bytes(&ir).map_err(String::from)
}

/// Exports `.docx` bytes to plain text using the specified `TextEncoding`.
pub fn export_docx_to_txt_bytes(
    docx_bytes: &[u8],
    enc: TextEncoding,
) -> Result<Vec<u8>, crate::FormatError> {
    export_docx_to_txt_bytes_inner(docx_bytes, enc).map_err(crate::FormatError::from)
}

fn export_docx_to_txt_bytes_inner(docx_bytes: &[u8], enc: TextEncoding) -> Result<Vec<u8>, String> {
    export_docx_to_txt_with_options(
        docx_bytes,
        PlainTextExportOptions {
            encoding: enc,
            ..PlainTextExportOptions::default()
        },
    )
    .map_err(String::from)
}

/// Exports `.docx` bytes to plain text with configurable wrapping, table rendering, and line endings.
pub fn export_docx_to_txt_with_options(
    docx_bytes: &[u8],
    opts: PlainTextExportOptions,
) -> Result<Vec<u8>, crate::FormatError> {
    export_docx_to_txt_with_options_inner(docx_bytes, opts).map_err(crate::FormatError::from)
}

fn export_docx_to_txt_with_options_inner(
    docx_bytes: &[u8],
    opts: PlainTextExportOptions,
) -> Result<Vec<u8>, String> {
    let ir = docx_bytes_to_ir(docx_bytes)?;
    let mut out = String::new();
    for blk in &ir.blocks {
        match blk {
            IrBlock::Paragraph { spans, .. } => {
                let mut line = String::new();
                for sp in spans {
                    line.push_str(&sp.text);
                }
                if let Some(w) = opts.wrap_width {
                    for wrapped in wrap_plain_text_unicode(&line, w) {
                        out.push_str(&wrapped);
                        out.push('\n');
                    }
                } else {
                    out.push_str(&line);
                    out.push('\n');
                }
            }
            IrBlock::Table { rows, .. } => {
                out.push_str(&format_table_plain_text(rows, opts.table_style));
            }
            IrBlock::DisplayMath { expr, .. } => {
                out.push_str(&docx4_omml::format_omml_to_latex(expr));
                out.push('\n');
            }
        }
    }
    let normalized = if opts.line_ending_crlf {
        out.replace('\n', "\r\n")
    } else {
        out
    };
    Ok(encode_with_encoding(&normalized, opts.encoding))
}
