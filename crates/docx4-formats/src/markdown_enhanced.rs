// SPDX-License-Identifier: MIT OR Apache-2.0
//! Enhanced GitHub Flavored Markdown (GFM) bidirectional parser & serializer with Fail-Closed limits:
//! column-aligned tables (`:---`, `:---:`, `---:`) with escaped pipes `\|`, task lists (`[x]`/`[ ]`),
//! multi-line footnotes, nested lists, nested blockquotes, matching-length fenced code blocks,
//! strikethrough, autolinks (`<https://...>`, `<mailto:...>`, bare URLs), images, and escapes.

use crate::ir::{docx_bytes_to_ir, ir_to_docx_bytes, IntermediateDoc, IrBlock, IrCell, RichSpan};
use docx4_model::Justification;
use docx4_omml::{format_omml_to_latex, parse_latex_math_to_omml};
use std::collections::BTreeMap;

/// Fail-Closed security bounds for GFM Markdown parsing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MarkdownLimits {
    pub max_input_bytes: usize,
    pub max_blocks: usize,
    pub max_nesting_depth: usize,
    pub max_table_cols: usize,
}

impl Default for MarkdownLimits {
    fn default() -> Self {
        Self {
            max_input_bytes: 32 * 1024 * 1024,
            max_blocks: 200_000,
            max_nesting_depth: 32,
            max_table_cols: 256,
        }
    }
}

/// Error returned when Markdown input exceeds Fail-Closed resource bounds.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum MarkdownError {
    InputTooLarge { bytes: usize, limit: usize },
    MaxBlocksExceeded { blocks: usize, limit: usize },
    MaxNestingExceeded { depth: usize, limit: usize },
}

impl std::fmt::Display for MarkdownError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InputTooLarge { bytes, limit } => {
                write!(f, "Markdown input {} exceeds limit {}", bytes, limit)
            }
            Self::MaxBlocksExceeded { blocks, limit } => {
                write!(f, "Markdown block count {} exceeds limit {}", blocks, limit)
            }
            Self::MaxNestingExceeded { depth, limit } => write!(
                f,
                "Markdown nesting depth {} exceeds limit {}",
                depth, limit
            ),
        }
    }
}

impl std::error::Error for MarkdownError {}

/// GFM table column alignment parsed from the delimiter row (`:---`, `:---:`, `---:`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GfmColumnAlign {
    Default,
    Left,
    Center,
    Right,
}

impl GfmColumnAlign {
    /// Converts a GFM column alignment to its canonical delimiter syntax.
    pub(crate) fn delimiter_token(self) -> &'static str {
        match self {
            Self::Default => "---",
            Self::Left => ":---",
            Self::Center => ":---:",
            Self::Right => "---:",
        }
    }

    /// Converts a GFM column alignment into a `docx4_model::Justification`.
    pub fn to_justification(self) -> Justification {
        match self {
            Self::Center => Justification::Center,
            Self::Right => Justification::End,
            _ => Justification::Start,
        }
    }
}

/// Parsed GFM document preserving table column alignments and embedded image metadata.
#[derive(Debug, Clone)]
pub struct ParsedGfmDocument {
    pub ir: IntermediateDoc,
    pub table_alignments: Vec<Vec<GfmColumnAlign>>,
    pub image_refs: Vec<(String, String)>,
}

/// Parses a GFM table delimiter row into per-column alignments if valid.
pub fn parse_gfm_table_alignments(line: &str, max_cols: usize) -> Option<Vec<GfmColumnAlign>> {
    let trimmed = line.trim();
    if !trimmed.contains('-') || !trimmed.contains('|') {
        return None;
    }
    let inner = trimmed.trim_matches('|');
    if inner.is_empty() {
        return None;
    }
    let mut aligns = Vec::new();
    for seg in inner.split('|') {
        if aligns.len() >= max_cols {
            break;
        }
        let s = seg.trim();
        let left = s.starts_with(':');
        let right = s.ends_with(':');
        let core = s.trim_matches(':');
        if core.is_empty() || !core.chars().all(|c| c == '-') {
            return None;
        }
        let al = match (left, right) {
            (true, true) => GfmColumnAlign::Center,
            (true, false) => GfmColumnAlign::Left,
            (false, true) => GfmColumnAlign::Right,
            (false, false) => GfmColumnAlign::Default,
        };
        aligns.push(al);
    }
    if aligns.is_empty() {
        None
    } else {
        Some(aligns)
    }
}

/// Splits a GFM table row respecting backslash-escaped pipes `\|` and inline code spans.
pub fn split_gfm_table_row_escaped(line: &str) -> Vec<String> {
    let mut s = line.trim();
    if let Some(stripped) = s.strip_prefix('|') {
        s = stripped;
    }
    if s.ends_with('|') && !s.ends_with("\\|") {
        s = &s[..s.len() - 1];
    }
    let mut cells = Vec::new();
    let mut cur = String::new();
    let mut in_code = false;
    let mut chars = s.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\\' && !in_code {
            if let Some(&nxt) = chars.peek() {
                if nxt == '|' || nxt == '\\' {
                    cur.push(nxt);
                    chars.next();
                    continue;
                }
            }
            cur.push(ch);
        } else if ch == '`' {
            in_code = !in_code;
            cur.push(ch);
        } else if ch == '|' && !in_code {
            cells.push(cur.trim().to_string());
            cur.clear();
        } else {
            cur.push(ch);
        }
    }
    cells.push(cur.trim().to_string());
    cells
}

/// Parses GFM Markdown with Fail-Closed limits, table alignments, multi-line footnotes, autolinks, and images.
pub fn parse_gfm_enhanced(
    src: &str,
    limits: MarkdownLimits,
) -> Result<ParsedGfmDocument, MarkdownError> {
    if src.len() > limits.max_input_bytes {
        return Err(MarkdownError::InputTooLarge {
            bytes: src.len(),
            limit: limits.max_input_bytes,
        });
    }
    let lines: Vec<&str> = src.lines().collect();
    let mut ir = IntermediateDoc::default();
    let mut i = parse_yaml_frontmatter(&lines, &mut ir);
    let (fn_defs, ref_links) = collect_multiline_defs(&lines[i..]);
    let mut table_alignments = Vec::new();
    let mut image_refs = Vec::new();

    while i < lines.len() {
        if ir.blocks.len() >= limits.max_blocks {
            return Err(MarkdownError::MaxBlocksExceeded {
                blocks: ir.blocks.len() + 1,
                limit: limits.max_blocks,
            });
        }
        let raw_line = lines[i];
        let trimmed = raw_line.trim();
        let line_no = i + 1;

        if trimmed.is_empty() || is_def_start(trimmed) {
            i = skip_def_or_blank(&lines, i);
            continue;
        }
        if is_thematic_break(trimmed) {
            ir.blocks.push(IrBlock::Paragraph {
                heading_level: None,
                list_ordered: None,
                list_level: 0,
                blockquote: false,
                code_block_lang: None,
                align: Justification::Center,
                spans: vec![RichSpan {
                    text: "\u{2500}".repeat(24),
                    ..RichSpan::default()
                }],
                source_lines: Some((line_no, line_no)),
            });
            i += 1;
            continue;
        }
        if let Some((fence_ch, fence_len, lang)) = parse_fence_open(trimmed) {
            i = consume_fenced_code(&lines, i, fence_ch, fence_len, lang, &mut ir);
            continue;
        }
        if trimmed.starts_with("$$") {
            i = consume_display_math(&lines, i, &mut ir);
            continue;
        }
        if let Some((lvl, heading_txt)) = parse_atx_heading_gfm(trimmed) {
            let spans = parse_gfm_inlines(
                heading_txt,
                &fn_defs,
                &ref_links,
                &mut image_refs,
                0,
                limits,
            )?;
            ir.blocks.push(IrBlock::Paragraph {
                heading_level: Some(lvl),
                list_ordered: None,
                list_level: 0,
                blockquote: false,
                code_block_lang: None,
                align: Justification::Start,
                spans,
                source_lines: Some((line_no, line_no)),
            });
            i += 1;
            continue;
        }
        if trimmed.contains('|') && i + 1 < lines.len() {
            if let Some(aligns) = parse_gfm_table_alignments(lines[i + 1], limits.max_table_cols) {
                i = consume_gfm_table(
                    &lines,
                    i,
                    &aligns,
                    &fn_defs,
                    &ref_links,
                    &mut image_refs,
                    limits,
                    &mut ir,
                )?;
                table_alignments.push(aligns);
                continue;
            }
        }
        if let Some((ordered, indent_lvl, item_txt)) = parse_list_item(raw_line) {
            let normalized = normalize_task_prefix(item_txt);
            let spans = parse_gfm_inlines(
                &normalized,
                &fn_defs,
                &ref_links,
                &mut image_refs,
                0,
                limits,
            )?;
            ir.blocks.push(IrBlock::Paragraph {
                heading_level: None,
                list_ordered: Some(ordered),
                list_level: indent_lvl,
                blockquote: false,
                code_block_lang: None,
                align: Justification::Start,
                spans,
                source_lines: Some((line_no, line_no)),
            });
            i += 1;
            continue;
        }
        if trimmed.starts_with('>') {
            i = consume_blockquote(
                &lines,
                i,
                &fn_defs,
                &ref_links,
                &mut image_refs,
                limits,
                &mut ir,
            )?;
            continue;
        }
        i = consume_paragraph(
            &lines,
            i,
            &fn_defs,
            &ref_links,
            &mut image_refs,
            limits,
            &mut ir,
        )?;
    }

    Ok(ParsedGfmDocument {
        ir,
        table_alignments,
        image_refs,
    })
}

fn parse_yaml_frontmatter(lines: &[&str], ir: &mut IntermediateDoc) -> usize {
    if lines.first().map(|l| l.trim()) != Some("---") {
        return 0;
    }
    let Some(end_idx) = lines
        .iter()
        .enumerate()
        .skip(1)
        .find(|(_, l)| l.trim() == "---")
        .map(|(idx, _)| idx)
    else {
        return 0;
    };
    for fl in &lines[1..end_idx] {
        if let Some((k, v)) = fl.split_once(':') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim().trim_matches('"').trim_matches('\'').to_string();
            if key == "title" && !val.is_empty() {
                ir.title = Some(val);
            } else if key == "author" && !val.is_empty() {
                ir.author = Some(val);
            }
        }
    }
    end_idx + 1
}

fn collect_multiline_defs(lines: &[&str]) -> (BTreeMap<String, String>, BTreeMap<String, String>) {
    let mut fn_defs = BTreeMap::new();
    let mut ref_links = BTreeMap::new();
    let mut i = 0usize;
    while i < lines.len() {
        let t = lines[i].trim();
        if let Some(rest) = t.strip_prefix("[^") {
            if let Some(close) = rest.find("]:") {
                let id = rest[..close].to_string();
                let mut val = rest[close + 2..].trim().to_string();
                let mut j = i + 1;
                while j < lines.len() && (lines[j].starts_with("  ") || lines[j].starts_with('\t'))
                {
                    let cont = lines[j].trim();
                    if !cont.is_empty() {
                        if !val.is_empty() {
                            val.push(' ');
                        }
                        val.push_str(cont);
                    }
                    j += 1;
                }
                fn_defs.insert(id, val);
                i = j;
                continue;
            }
        } else if let Some(rest) = t.strip_prefix('[') {
            if let Some(close) = rest.find("]:") {
                let id = rest[..close].to_ascii_lowercase();
                let val = rest[close + 2..]
                    .split_whitespace()
                    .next()
                    .unwrap_or("")
                    .trim_matches(|c| c == '<' || c == '>')
                    .to_string();
                if !id.is_empty() && !val.is_empty() {
                    ref_links.insert(id, val);
                }
            }
        }
        i += 1;
    }
    (fn_defs, ref_links)
}

fn is_def_start(t: &str) -> bool {
    t.strip_prefix('[')
        .and_then(|r| r.find("]:"))
        .map(|p| p > 0)
        .unwrap_or(false)
}

fn skip_def_or_blank(lines: &[&str], mut i: usize) -> usize {
    let was_fn = lines[i].trim().starts_with("[^");
    i += 1;
    if was_fn {
        while i < lines.len() && (lines[i].starts_with("  ") || lines[i].starts_with('\t')) {
            i += 1;
        }
    }
    i
}

fn is_thematic_break(t: &str) -> bool {
    let compact: String = t.chars().filter(|c| !c.is_whitespace()).collect();
    if compact.len() < 3 {
        return false;
    }
    let first = compact.as_bytes()[0];
    matches!(first, b'-' | b'*' | b'_') && compact.bytes().all(|b| b == first)
}

fn parse_fence_open(t: &str) -> Option<(char, usize, String)> {
    let first = t.chars().next()?;
    if first != '`' && first != '~' {
        return None;
    }
    let count = t.chars().take_while(|&c| c == first).count();
    if count < 3 {
        return None;
    }
    let lang = t[count..].trim().to_string();
    if first == '`' && lang.contains('`') {
        return None;
    }
    Some((first, count, lang))
}

fn consume_fenced_code(
    lines: &[&str],
    start_idx: usize,
    fence_ch: char,
    fence_len: usize,
    lang: String,
    ir: &mut IntermediateDoc,
) -> usize {
    let start_line = start_idx + 1;
    let mut i = start_idx + 1;
    let mut code = String::new();
    while i < lines.len() {
        let lt = lines[i].trim();
        let close_cnt = lt.chars().take_while(|&c| c == fence_ch).count();
        if close_cnt >= fence_len && lt[close_cnt..].trim().is_empty() {
            i += 1;
            break;
        }
        if !code.is_empty() {
            code.push('\n');
        }
        code.push_str(lines[i]);
        i += 1;
    }
    ir.blocks.push(IrBlock::Paragraph {
        heading_level: None,
        list_ordered: None,
        list_level: 0,
        blockquote: false,
        code_block_lang: Some(lang),
        align: Justification::Start,
        spans: vec![RichSpan {
            text: code,
            code: true,
            ..RichSpan::default()
        }],
        source_lines: Some((start_line, i.max(start_line))),
    });
    i
}

fn consume_display_math(lines: &[&str], start_idx: usize, ir: &mut IntermediateDoc) -> usize {
    let start_line = start_idx + 1;
    let trimmed = lines[start_idx].trim();
    let mut math_src = String::new();
    let mut i = start_idx + 1;
    if trimmed.len() > 4 && trimmed.ends_with("$$") {
        math_src.push_str(trimmed[2..trimmed.len() - 2].trim());
    } else {
        math_src.push_str(trimmed.trim_start_matches("$$").trim());
        while i < lines.len() && !lines[i].trim().ends_with("$$") {
            if !math_src.is_empty() {
                math_src.push(' ');
            }
            math_src.push_str(lines[i].trim());
            i += 1;
        }
        if i < lines.len() {
            let tail = lines[i].trim().trim_end_matches("$$").trim();
            if !tail.is_empty() {
                if !math_src.is_empty() {
                    math_src.push(' ');
                }
                math_src.push_str(tail);
            }
            i += 1;
        }
    }
    ir.blocks.push(IrBlock::DisplayMath {
        expr: parse_latex_math_to_omml(&math_src),
        source_lines: Some((start_line, i.max(start_line))),
    });
    i
}

fn parse_atx_heading_gfm(t: &str) -> Option<(u8, &str)> {
    let hashes = t.bytes().take_while(|&b| b == b'#').count();
    if (1..=6).contains(&hashes) {
        let rest = &t[hashes..];
        if rest.is_empty() || rest.starts_with(' ') || rest.starts_with('\t') {
            return Some((hashes as u8, rest.trim().trim_end_matches('#').trim()));
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn consume_gfm_table(
    lines: &[&str],
    start_idx: usize,
    aligns: &[GfmColumnAlign],
    fn_defs: &BTreeMap<String, String>,
    ref_links: &BTreeMap<String, String>,
    image_refs: &mut Vec<(String, String)>,
    limits: MarkdownLimits,
    ir: &mut IntermediateDoc,
) -> Result<usize, MarkdownError> {
    let start_line = start_idx + 1;
    let cols = aligns.len().max(1);
    let mut rows = Vec::new();
    rows.push(build_gfm_cells(
        lines[start_idx],
        cols,
        true,
        fn_defs,
        ref_links,
        image_refs,
        limits,
    )?);
    let mut i = start_idx + 2;
    while i < lines.len() {
        let rt = lines[i].trim();
        if rt.is_empty() || !rt.contains('|') {
            break;
        }
        rows.push(build_gfm_cells(
            rt, cols, false, fn_defs, ref_links, image_refs, limits,
        )?);
        i += 1;
    }
    let col_w = (9000 / (cols as i32)).max(720);
    ir.blocks.push(IrBlock::Table {
        col_widths_twip: vec![col_w; cols],
        rows,
        header_rows: 1,
        source_lines: Some((start_line, i)),
    });
    Ok(i)
}

fn build_gfm_cells(
    line: &str,
    cols: usize,
    is_header: bool,
    fn_defs: &BTreeMap<String, String>,
    ref_links: &BTreeMap<String, String>,
    image_refs: &mut Vec<(String, String)>,
    limits: MarkdownLimits,
) -> Result<Vec<IrCell>, MarkdownError> {
    let raw_cells = split_gfm_table_row_escaped(line);
    let mut cells = Vec::with_capacity(cols);
    for c_idx in 0..cols {
        let txt = raw_cells.get(c_idx).map(|s| s.as_str()).unwrap_or("");
        let spans = parse_gfm_inlines(txt, fn_defs, ref_links, image_refs, 0, limits)?;
        cells.push(IrCell {
            col_span: 1,
            is_header,
            paragraphs: vec![spans],
        });
    }
    Ok(cells)
}

fn parse_list_item(raw: &str) -> Option<(bool, u8, &str)> {
    let mut indent_cols = 0usize;
    let mut byte_pos = 0usize;
    for ch in raw.chars() {
        match ch {
            ' ' => {
                indent_cols += 1;
                byte_pos += 1;
            }
            '\t' => {
                indent_cols += 4;
                byte_pos += 1;
            }
            _ => break,
        }
    }
    let lvl = (indent_cols / 2).min(8) as u8;
    let t = &raw[byte_pos..];
    if let Some(rest) = t
        .strip_prefix("- ")
        .or_else(|| t.strip_prefix("* "))
        .or_else(|| t.strip_prefix("+ "))
    {
        return Some((false, lvl, rest));
    }
    let digits = t.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digits > 0 && digits <= 6 {
        let after = &t[digits..];
        if let Some(rest) = after
            .strip_prefix(". ")
            .or_else(|| after.strip_prefix(") "))
        {
            return Some((true, lvl, rest));
        }
    }
    None
}

fn normalize_task_prefix(item_txt: &str) -> String {
    if let Some(rest) = item_txt
        .strip_prefix("[x] ")
        .or_else(|| item_txt.strip_prefix("[X] "))
    {
        format!("\u{2611} {}", rest)
    } else if let Some(rest) = item_txt.strip_prefix("[ ] ") {
        format!("\u{2610} {}", rest)
    } else {
        item_txt.to_string()
    }
}

#[allow(clippy::too_many_arguments)]
fn consume_blockquote(
    lines: &[&str],
    start_idx: usize,
    fn_defs: &BTreeMap<String, String>,
    ref_links: &BTreeMap<String, String>,
    image_refs: &mut Vec<(String, String)>,
    limits: MarkdownLimits,
    ir: &mut IntermediateDoc,
) -> Result<usize, MarkdownError> {
    let start_line = start_idx + 1;
    let mut buf = String::new();
    let mut i = start_idx;
    while i < lines.len() {
        let t = lines[i].trim();
        if !t.starts_with('>') {
            break;
        }
        let mut depth = 0usize;
        let mut rest = t;
        while let Some(r) = rest.strip_prefix('>') {
            depth += 1;
            if depth > limits.max_nesting_depth {
                return Err(MarkdownError::MaxNestingExceeded {
                    depth,
                    limit: limits.max_nesting_depth,
                });
            }
            rest = r.trim_start();
        }
        if !buf.is_empty() && !rest.is_empty() {
            buf.push(' ');
        }
        buf.push_str(rest);
        i += 1;
    }
    let spans = parse_gfm_inlines(&buf, fn_defs, ref_links, image_refs, 0, limits)?;
    ir.blocks.push(IrBlock::Paragraph {
        heading_level: None,
        list_ordered: None,
        list_level: 0,
        blockquote: true,
        code_block_lang: None,
        align: Justification::Start,
        spans,
        source_lines: Some((start_line, i.max(start_line))),
    });
    Ok(i)
}

fn parse_setext_underline(t: &str) -> Option<u8> {
    let trimmed = t.trim();
    if trimmed.len() < 2 {
        return None;
    }
    if trimmed.bytes().all(|b| b == b'=') {
        Some(1)
    } else if trimmed.bytes().all(|b| b == b'-') {
        Some(2)
    } else {
        None
    }
}

#[allow(clippy::too_many_arguments)]
fn consume_paragraph(
    lines: &[&str],
    start_idx: usize,
    fn_defs: &BTreeMap<String, String>,
    ref_links: &BTreeMap<String, String>,
    image_refs: &mut Vec<(String, String)>,
    limits: MarkdownLimits,
    ir: &mut IntermediateDoc,
) -> Result<usize, MarkdownError> {
    let start_line = start_idx + 1;
    let mut buf = lines[start_idx].trim().to_string();
    let mut i = start_idx + 1;
    let mut heading_level: Option<u8> = None;
    while i < lines.len() {
        let nt = lines[i].trim();
        if let Some(hl) = parse_setext_underline(nt) {
            heading_level = Some(hl);
            i += 1;
            break;
        }
        if nt.is_empty()
            || nt.starts_with('#')
            || parse_fence_open(nt).is_some()
            || nt.starts_with("$$")
            || nt.starts_with('>')
            || is_def_start(nt)
            || is_thematic_break(nt)
            || parse_list_item(lines[i]).is_some()
        {
            break;
        }
        if lines[i - 1].ends_with("  ") || lines[i - 1].trim_end().ends_with('\\') {
            if buf.ends_with('\\') {
                buf.pop();
            }
            buf.push('\n');
        } else {
            buf.push(' ');
        }
        buf.push_str(nt);
        i += 1;
    }
    let spans = parse_gfm_inlines(&buf, fn_defs, ref_links, image_refs, 0, limits)?;
    ir.blocks.push(IrBlock::Paragraph {
        heading_level,
        list_ordered: None,
        list_level: 0,
        blockquote: false,
        code_block_lang: None,
        align: Justification::Start,
        spans,
        source_lines: Some((start_line, i)),
    });
    Ok(i)
}

/// Parses GFM inline constructs including autolinks (`<https://...>`, bare `https://...`), images, and escapes.
pub(crate) fn parse_gfm_inlines(
    s: &str,
    fn_defs: &BTreeMap<String, String>,
    ref_links: &BTreeMap<String, String>,
    image_refs: &mut Vec<(String, String)>,
    depth: usize,
    limits: MarkdownLimits,
) -> Result<Vec<RichSpan>, MarkdownError> {
    if depth > limits.max_nesting_depth {
        return Err(MarkdownError::MaxNestingExceeded {
            depth,
            limit: limits.max_nesting_depth,
        });
    }
    let mut out = Vec::new();
    let mut plain = String::new();
    let bytes = s.as_bytes();
    let mut i = 0usize;

    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() && bytes[i + 1].is_ascii_punctuation() {
            plain.push(bytes[i + 1] as char);
            i += 2;
            continue;
        }
        if bytes[i] == b'<' {
            if let Some((url, consumed)) = parse_angle_autolink(&s[i..]) {
                flush_plain_span(&mut out, &mut plain);
                let label = url.strip_prefix("mailto:").unwrap_or(&url).to_string();
                out.push(RichSpan {
                    text: label,
                    link_url: Some(url),
                    ..RichSpan::default()
                });
                i += consumed;
                continue;
            }
        }
        if (s[i..].starts_with("https://") || s[i..].starts_with("http://"))
            && (i == 0 || bytes[i - 1].is_ascii_whitespace() || bytes[i - 1] == b'(')
        {
            let end = scan_bare_url_end(&s[i..]);
            if end > 8 {
                let url = s[i..i + end].to_string();
                flush_plain_span(&mut out, &mut plain);
                out.push(RichSpan {
                    text: url.clone(),
                    link_url: Some(url),
                    ..RichSpan::default()
                });
                i += end;
                continue;
            }
        }
        if bytes[i] == b'!' && i + 1 < bytes.len() && bytes[i + 1] == b'[' {
            if let Some((alt, src, consumed)) = parse_inline_image(&s[i..]) {
                flush_plain_span(&mut out, &mut plain);
                image_refs.push((alt.clone(), src));
                if !alt.is_empty() {
                    out.push(RichSpan {
                        text: alt,
                        italic: true,
                        ..RichSpan::default()
                    });
                }
                i += consumed;
                continue;
            }
        }
        let rest_spans = try_consume_formatted_span(
            s, i, fn_defs, ref_links, image_refs, depth, limits, &mut out, &mut plain,
        )?;
        if let Some(next_i) = rest_spans {
            i = next_i;
            continue;
        }
        let ch = s[i..].chars().next().unwrap_or(' ');
        plain.push(ch);
        i += ch.len_utf8();
    }
    flush_plain_span(&mut out, &mut plain);
    Ok(out)
}

fn flush_plain_span(out: &mut Vec<RichSpan>, plain: &mut String) {
    if !plain.is_empty() {
        out.push(RichSpan {
            text: std::mem::take(plain),
            ..RichSpan::default()
        });
    }
}

fn parse_angle_autolink(s: &str) -> Option<(String, usize)> {
    let close = s[1..].find('>')?;
    let inner = &s[1..1 + close];
    if inner.contains(char::is_whitespace) {
        return None;
    }
    if inner.starts_with("https://") || inner.starts_with("http://") || inner.starts_with("mailto:")
    {
        Some((inner.to_string(), close + 2))
    } else if inner.contains('@') && inner.contains('.') {
        Some((format!("mailto:{}", inner), close + 2))
    } else {
        None
    }
}

fn scan_bare_url_end(s: &str) -> usize {
    let mut end = s
        .find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '\''))
        .unwrap_or(s.len());
    while end > 0
        && matches!(
            s.as_bytes()[end - 1],
            b'.' | b',' | b';' | b':' | b'!' | b'?' | b')'
        )
    {
        end -= 1;
    }
    end
}

fn parse_inline_image(s: &str) -> Option<(String, String, usize)> {
    let close_br = s[2..].find(']')?;
    let alt = s[2..2 + close_br].to_string();
    let after = &s[2 + close_br + 1..];
    let url_rest = after.strip_prefix('(')?;
    let close_p = url_rest.find(')')?;
    let src = url_rest[..close_p].trim().to_string();
    Some((alt, src, 2 + close_br + 1 + 1 + close_p + 1))
}

#[allow(clippy::too_many_arguments)]
fn try_consume_formatted_span(
    s: &str,
    i: usize,
    fn_defs: &BTreeMap<String, String>,
    ref_links: &BTreeMap<String, String>,
    image_refs: &mut Vec<(String, String)>,
    depth: usize,
    limits: MarkdownLimits,
    out: &mut Vec<RichSpan>,
    plain: &mut String,
) -> Result<Option<usize>, MarkdownError> {
    let bytes = s.as_bytes();
    if bytes[i] == b'`' {
        if let Some(end) = s[i + 1..].find('`') {
            flush_plain_span(out, plain);
            out.push(RichSpan {
                text: s[i + 1..i + 1 + end].to_string(),
                code: true,
                ..RichSpan::default()
            });
            return Ok(Some(i + 1 + end + 1));
        }
    }
    if bytes[i] == b'$' && i + 1 < bytes.len() && bytes[i + 1] != b' ' {
        if let Some(end) = s[i + 1..].find('$') {
            let msrc = &s[i + 1..i + 1 + end];
            if !msrc.trim().is_empty() {
                flush_plain_span(out, plain);
                out.push(RichSpan {
                    inline_math: Some(parse_latex_math_to_omml(msrc)),
                    ..RichSpan::default()
                });
                return Ok(Some(i + 1 + end + 1));
            }
        }
    }
    if s[i..].starts_with("[^") {
        if let Some(end) = s[i + 2..].find(']') {
            let id = &s[i + 2..i + 2 + end];
            if let Some(ftxt) = fn_defs.get(id) {
                flush_plain_span(out, plain);
                if let Some(last) = out.last_mut().filter(|sp| sp.footnote_text.is_none()) {
                    last.footnote_text = Some(ftxt.clone());
                } else {
                    out.push(RichSpan {
                        footnote_text: Some(ftxt.clone()),
                        ..RichSpan::default()
                    });
                }
                return Ok(Some(i + 2 + end + 1));
            }
        }
    }
    if bytes[i] == b'[' {
        if let Some(next_i) = try_consume_md_link(
            s, i, fn_defs, ref_links, image_refs, depth, limits, out, plain,
        )? {
            return Ok(Some(next_i));
        }
    }
    if s[i..].starts_with("<u>") {
        if let Some(end) = s[i + 3..].find("</u>") {
            flush_plain_span(out, plain);
            let mut subs = parse_gfm_inlines(
                &s[i + 3..i + 3 + end],
                fn_defs,
                ref_links,
                image_refs,
                depth + 1,
                limits,
            )?;
            for sp in &mut subs {
                sp.underline = true;
            }
            out.extend(subs);
            return Ok(Some(i + 3 + end + 4));
        }
    }
    for (delim, set_b, set_i, set_s) in [
        ("***", true, true, false),
        ("**", true, false, false),
        ("__", true, false, false),
        ("~~", false, false, true),
    ] {
        if s[i..].starts_with(delim) {
            let dlen = delim.len();
            if let Some(end) = s[i + dlen..].find(delim) {
                flush_plain_span(out, plain);
                let mut subs = parse_gfm_inlines(
                    &s[i + dlen..i + dlen + end],
                    fn_defs,
                    ref_links,
                    image_refs,
                    depth + 1,
                    limits,
                )?;
                for sp in &mut subs {
                    sp.bold |= set_b;
                    sp.italic |= set_i;
                    sp.strike |= set_s;
                }
                out.extend(subs);
                return Ok(Some(i + dlen + end + dlen));
            }
        }
    }
    if bytes[i] == b'*' || bytes[i] == b'_' {
        let ch = bytes[i] as char;
        if let Some(end) = s[i + 1..].find(ch) {
            if end > 0 {
                flush_plain_span(out, plain);
                let mut subs = parse_gfm_inlines(
                    &s[i + 1..i + 1 + end],
                    fn_defs,
                    ref_links,
                    image_refs,
                    depth + 1,
                    limits,
                )?;
                for sp in &mut subs {
                    sp.italic = true;
                }
                out.extend(subs);
                return Ok(Some(i + 1 + end + 1));
            }
        }
    }
    Ok(None)
}

#[allow(clippy::too_many_arguments)]
fn try_consume_md_link(
    s: &str,
    i: usize,
    fn_defs: &BTreeMap<String, String>,
    ref_links: &BTreeMap<String, String>,
    image_refs: &mut Vec<(String, String)>,
    depth: usize,
    limits: MarkdownLimits,
    out: &mut Vec<RichSpan>,
    plain: &mut String,
) -> Result<Option<usize>, MarkdownError> {
    let Some(close_br) = s[i + 1..].find(']') else {
        return Ok(None);
    };
    let label = &s[i + 1..i + 1 + close_br];
    let after = &s[i + 1 + close_br + 1..];
    if let Some(url_rest) = after.strip_prefix('(') {
        if let Some(close_p) = url_rest.find(')') {
            let url = url_rest[..close_p].trim();
            flush_plain_span(out, plain);
            let mut subs =
                parse_gfm_inlines(label, fn_defs, ref_links, image_refs, depth + 1, limits)?;
            if subs.is_empty() {
                subs.push(RichSpan {
                    text: label.to_string(),
                    ..RichSpan::default()
                });
            }
            for sp in &mut subs {
                sp.link_url = Some(url.to_string());
            }
            out.extend(subs);
            return Ok(Some(i + 1 + close_br + 1 + 1 + close_p + 1));
        }
    } else if let Some(ref_rest) = after.strip_prefix('[') {
        if let Some(close_r) = ref_rest.find(']') {
            let key = ref_rest[..close_r].to_ascii_lowercase();
            let lookup = if key.is_empty() {
                label.to_ascii_lowercase()
            } else {
                key
            };
            if let Some(url) = ref_links.get(&lookup) {
                flush_plain_span(out, plain);
                out.push(RichSpan {
                    text: label.to_string(),
                    link_url: Some(url.clone()),
                    ..RichSpan::default()
                });
                return Ok(Some(i + 1 + close_br + 1 + 1 + close_r + 1));
            }
        }
    }
    Ok(None)
}

/// Renders an `IntermediateDoc` to GFM Markdown with explicit column alignments and task list roundtrip.
pub fn render_gfm_with_alignments(
    ir: &IntermediateDoc,
    table_alignments: &[Vec<GfmColumnAlign>],
) -> String {
    let mut out = String::new();
    if ir.title.is_some() || ir.author.is_some() {
        out.push_str("---\n");
        if let Some(t) = &ir.title {
            out.push_str("title: ");
            out.push_str(t);
            out.push('\n');
        }
        if let Some(a) = &ir.author {
            out.push_str("author: ");
            out.push_str(a);
            out.push('\n');
        }
        out.push_str("---\n\n");
    }
    let mut footnotes = Vec::new();
    let mut tbl_idx = 0usize;
    for blk in &ir.blocks {
        match blk {
            IrBlock::Table { rows, .. } => {
                let aligns = table_alignments
                    .get(tbl_idx)
                    .map(|v| v.as_slice())
                    .unwrap_or(&[]);
                tbl_idx += 1;
                if let Some(first) = rows.first() {
                    let cols = first.len().max(1);
                    render_gfm_row(&mut out, first, &mut footnotes);
                    out.push('|');
                    for ci in 0..cols {
                        let tok = aligns
                            .get(ci)
                            .copied()
                            .unwrap_or(GfmColumnAlign::Default)
                            .delimiter_token();
                        out.push(' ');
                        out.push_str(tok);
                        out.push_str(" |");
                    }
                    out.push('\n');
                    for row in rows.iter().skip(1) {
                        render_gfm_row(&mut out, row, &mut footnotes);
                    }
                    out.push('\n');
                }
            }
            IrBlock::DisplayMath { expr, .. } => {
                out.push_str("$$\n");
                out.push_str(&format_omml_to_latex(expr));
                out.push_str("\n$$\n\n");
            }
            _ => {
                let single = IntermediateDoc {
                    title: None,
                    author: None,
                    blocks: vec![blk.clone()],
                    media: Vec::new(),
                };
                out.push_str(&crate::markdown_gfm::render_ir_to_markdown(&single));
            }
        }
    }
    for (idx, fnt) in footnotes.iter().enumerate() {
        out.push_str(&format!("[^{}]: {}\n", idx + 1, fnt));
    }
    out
}

fn render_gfm_row(out: &mut String, row: &[IrCell], footnotes: &mut Vec<String>) {
    out.push('|');
    for cell in row {
        out.push(' ');
        for (pi, ps) in cell.paragraphs.iter().enumerate() {
            if pi > 0 {
                out.push_str("<br>");
            }
            for sp in ps {
                out.push_str(&sp.text.replace('|', "\\|"));
                if let Some(ft) = &sp.footnote_text {
                    footnotes.push(ft.clone());
                    out.push_str(&format!("[^{}]", footnotes.len()));
                }
            }
        }
        out.push_str(" |");
    }
    out.push('\n');
}

/// Imports GFM Markdown bytes into validated `.docx` ZIP bytes enforcing `MarkdownLimits`.
pub fn import_markdown_with_limits(
    md_bytes: &[u8],
    limits: MarkdownLimits,
) -> Result<Vec<u8>, crate::FormatError> {
    import_markdown_with_limits_inner(md_bytes, limits).map_err(crate::FormatError::from)
}

fn import_markdown_with_limits_inner(
    md_bytes: &[u8],
    limits: MarkdownLimits,
) -> Result<Vec<u8>, String> {
    if md_bytes.len() > limits.max_input_bytes {
        return Err(MarkdownError::InputTooLarge {
            bytes: md_bytes.len(),
            limit: limits.max_input_bytes,
        }
        .to_string());
    }
    let (_, decoded) = crate::txt_encoding::decode_plain_text_bytes(md_bytes);
    let src = crate::txt_encoding::sanitize_xml_text(&decoded);
    let parsed = parse_gfm_enhanced(&src, limits).map_err(|e| e.to_string())?;
    ir_to_docx_bytes(&parsed.ir).map_err(String::from)
}

/// Exports `.docx` bytes directly into enhanced GFM Markdown bytes.
pub fn export_docx_to_gfm_enhanced(docx_bytes: &[u8]) -> Result<Vec<u8>, crate::FormatError> {
    export_docx_to_gfm_enhanced_inner(docx_bytes).map_err(crate::FormatError::from)
}

fn export_docx_to_gfm_enhanced_inner(docx_bytes: &[u8]) -> Result<Vec<u8>, String> {
    let ir = docx_bytes_to_ir(docx_bytes)?;
    Ok(render_gfm_with_alignments(&ir, &[]).into_bytes())
}
