// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::ir::{docx_bytes_to_ir, IntermediateDoc, IrBlock, IrCell, RichSpan};
use docx4_model::Justification;
use docx4_omml::{format_omml_to_latex, parse_latex_math_to_omml};
use std::collections::BTreeMap;

pub fn export_docx_to_markdown_bytes(docx_bytes: &[u8]) -> Result<Vec<u8>, crate::FormatError> {
    export_docx_to_markdown_bytes_inner(docx_bytes).map_err(crate::FormatError::from)
}

fn export_docx_to_markdown_bytes_inner(docx_bytes: &[u8]) -> Result<Vec<u8>, String> {
    let ir = docx_bytes_to_ir(docx_bytes)?;
    Ok(render_ir_to_markdown(&ir).into_bytes())
}

pub fn import_markdown_bytes_to_docx(md_bytes: &[u8]) -> Result<Vec<u8>, crate::FormatError> {
    crate::markdown_enhanced::import_markdown_with_limits(
        md_bytes,
        crate::markdown_enhanced::MarkdownLimits::default(),
    )
}

pub fn render_ir_to_markdown(ir: &IntermediateDoc) -> String {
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
    let mut footnotes: Vec<String> = Vec::new();
    let mut ord_counter = 0usize;
    for blk in &ir.blocks {
        match blk {
            IrBlock::Paragraph {
                heading_level,
                list_ordered,
                list_level,
                blockquote,
                code_block_lang,
                spans,
                ..
            } => {
                if list_ordered != &Some(true) {
                    ord_counter = 0;
                }
                if let Some(lang) = code_block_lang {
                    out.push_str("```");
                    out.push_str(lang);
                    out.push('\n');
                    for sp in spans {
                        out.push_str(&sp.text);
                    }
                    if !out.ends_with('\n') {
                        out.push('\n');
                    }
                    out.push_str("```\n\n");
                } else if let Some(hl) = heading_level {
                    for _ in 0..(*hl).clamp(1, 6) {
                        out.push('#');
                    }
                    out.push(' ');
                    let unbolded: Vec<RichSpan> = spans
                        .iter()
                        .map(|sp| {
                            let mut c = sp.clone();
                            c.bold = false;
                            c
                        })
                        .collect();
                    render_spans_md(&mut out, &unbolded, &mut footnotes);
                    out.push_str("\n\n");
                } else if let Some(ordered) = list_ordered {
                    for _ in 0..(*list_level as usize) {
                        out.push_str("  ");
                    }
                    if *ordered {
                        ord_counter += 1;
                        out.push_str(&format!("{}. ", ord_counter));
                    } else {
                        out.push_str("- ");
                    }
                    render_spans_md(&mut out, spans, &mut footnotes);
                    out.push('\n');
                } else if *blockquote {
                    out.push_str("> ");
                    render_spans_md(&mut out, spans, &mut footnotes);
                    out.push_str("\n\n");
                } else {
                    render_spans_md(&mut out, spans, &mut footnotes);
                    out.push_str("\n\n");
                }
            }
            IrBlock::Table { rows, .. } => {
                if let Some(first) = rows.first() {
                    let cols = first.len().max(1);
                    render_md_table_row_hdr(&mut out, first, &mut footnotes, true);
                    out.push('|');
                    for _ in 0..cols {
                        out.push_str(" --- |");
                    }
                    out.push('\n');
                    for row in rows.iter().skip(1) {
                        render_md_table_row_hdr(&mut out, row, &mut footnotes, false);
                    }
                    out.push('\n');
                }
            }
            IrBlock::DisplayMath { expr, .. } => {
                out.push_str("$$\n");
                out.push_str(&format_omml_to_latex(expr));
                out.push_str("\n$$\n\n");
            }
        }
    }
    if !footnotes.is_empty() {
        for (i, fn_txt) in footnotes.iter().enumerate() {
            out.push_str(&format!("[^{}]: {}\n", i + 1, fn_txt));
        }
    }
    out
}

fn render_md_table_row_hdr(
    out: &mut String,
    row: &[IrCell],
    footnotes: &mut Vec<String>,
    strip_hdr_bold: bool,
) {
    out.push('|');
    for cell in row {
        out.push(' ');
        for (p_i, p_spans) in cell.paragraphs.iter().enumerate() {
            if p_i > 0 {
                out.push(' ');
            }
            if strip_hdr_bold {
                let clean: Vec<RichSpan> = p_spans
                    .iter()
                    .map(|s| {
                        let mut c = s.clone();
                        c.bold = false;
                        c
                    })
                    .collect();
                render_spans_md(out, &clean, footnotes);
            } else {
                render_spans_md(out, p_spans, footnotes);
            }
        }
        out.push_str(" |");
    }
    out.push('\n');
}

fn render_spans_md(out: &mut String, spans: &[RichSpan], footnotes: &mut Vec<String>) {
    for sp in spans {
        if let Some(m) = &sp.inline_math {
            out.push('$');
            out.push_str(&format_omml_to_latex(m));
            out.push('$');
            continue;
        }
        let mut inner = String::new();
        if sp.code {
            inner.push('`');
            inner.push_str(&sp.text);
            inner.push('`');
        } else {
            if sp.underline && sp.link_url.is_none() {
                inner.push_str("<u>");
            }
            if sp.bold {
                inner.push_str("**");
            }
            if sp.italic {
                inner.push('*');
            }
            if sp.strike {
                inner.push_str("~~");
            }
            inner.push_str(&sp.text);
            if sp.strike {
                inner.push_str("~~");
            }
            if sp.italic {
                inner.push('*');
            }
            if sp.bold {
                inner.push_str("**");
            }
            if sp.underline && sp.link_url.is_none() {
                inner.push_str("</u>");
            }
        }
        if let Some(url) = &sp.link_url {
            out.push('[');
            out.push_str(&inner);
            out.push_str("](");
            out.push_str(url);
            out.push(')');
        } else {
            out.push_str(&inner);
        }
        if let Some(ft) = &sp.footnote_text {
            footnotes.push(ft.clone());
            out.push_str(&format!("[^{}]", footnotes.len()));
        }
    }
}

pub fn parse_markdown_with_source_lines(src: &str) -> IntermediateDoc {
    let lines: Vec<&str> = src.lines().collect();
    let mut ir = IntermediateDoc::default();
    let mut i = 0usize;

    if lines.first().map(|l| l.trim()) == Some("---") {
        let mut fm_end = None;
        for (idx, l) in lines.iter().enumerate().skip(1) {
            if l.trim() == "---" {
                fm_end = Some(idx);
                break;
            }
        }
        if let Some(end_idx) = fm_end {
            for fl in &lines[1..end_idx] {
                if let Some(colon) = fl.find(':') {
                    let k = fl[..colon].trim().to_ascii_lowercase();
                    let v = fl[colon + 1..].trim().trim_matches('"').to_string();
                    if k == "title" && !v.is_empty() {
                        ir.title = Some(v);
                    } else if k == "author" && !v.is_empty() {
                        ir.author = Some(v);
                    }
                }
            }
            i = end_idx + 1;
        }
    }

    let mut footnote_defs: BTreeMap<String, String> = BTreeMap::new();
    let mut ref_links: BTreeMap<String, String> = BTreeMap::new();
    for l in &lines[i..] {
        let t = l.trim();
        if let Some(rest) = t.strip_prefix("[^") {
            if let Some(close) = rest.find("]:") {
                let id = rest[..close].to_string();
                let val = rest[close + 2..].trim().to_string();
                footnote_defs.insert(id, val);
            }
        } else if let Some(rest) = t.strip_prefix('[') {
            if let Some(close) = rest.find("]:") {
                let id = rest[..close].to_ascii_lowercase();
                let val = rest[close + 2..]
                    .split_whitespace()
                    .next()
                    .unwrap_or("")
                    .to_string();
                if !id.is_empty() && !val.is_empty() {
                    ref_links.insert(id, val);
                }
            }
        }
    }

    while i < lines.len() {
        let raw_line = lines[i];
        let trimmed = raw_line.trim();
        let line_no = i + 1;

        if trimmed.is_empty() || is_md_def_line(trimmed) {
            i += 1;
            continue;
        }

        if let Some(fence_lang) = trimmed
            .strip_prefix("```")
            .or_else(|| trimmed.strip_prefix("~~~"))
        {
            let fence_marker = if trimmed.starts_with("```") {
                "```"
            } else {
                "~~~"
            };
            let lang = fence_lang.trim().to_string();
            let start_line = line_no;
            i += 1;
            let mut code_buf = String::new();
            while i < lines.len() && !lines[i].trim_start().starts_with(fence_marker) {
                if !code_buf.is_empty() {
                    code_buf.push('\n');
                }
                code_buf.push_str(lines[i]);
                i += 1;
            }
            let end_line = (i + 1).min(lines.len());
            if i < lines.len() {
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
                    text: code_buf,
                    code: true,
                    ..RichSpan::default()
                }],
                source_lines: Some((start_line, end_line)),
            });
            continue;
        }

        if trimmed.starts_with("$$") {
            let start_line = line_no;
            let mut math_src = String::new();
            if trimmed.len() > 4 && trimmed.ends_with("$$") {
                math_src.push_str(trimmed[2..trimmed.len() - 2].trim());
                i += 1;
            } else {
                math_src.push_str(trimmed.trim_start_matches("$$").trim());
                i += 1;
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
            let end_line = i.max(start_line);
            {
                let expr = parse_latex_math_to_omml(&math_src);
                ir.blocks.push(IrBlock::DisplayMath {
                    expr,
                    source_lines: Some((start_line, end_line)),
                });
            }
            continue;
        }

        if let Some((lvl, heading_txt)) = parse_atx_heading(trimmed) {
            let spans = parse_md_inline_spans(heading_txt, &footnote_defs, &ref_links);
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

        if trimmed.contains('|')
            && i + 1 < lines.len()
            && is_md_table_delimiter(lines[i + 1].trim())
        {
            let start_line = line_no;
            let header_cells = split_md_table_cells(trimmed, true, &footnote_defs, &ref_links);
            let cols = header_cells.len().max(1);
            let mut rows = vec![header_cells];
            i += 2;
            while i < lines.len() {
                let rt = lines[i].trim();
                if rt.is_empty() || !rt.contains('|') {
                    break;
                }
                let mut cells = split_md_table_cells(rt, false, &footnote_defs, &ref_links);
                cells.resize(
                    cols,
                    IrCell {
                        col_span: 1,
                        is_header: false,
                        paragraphs: vec![Vec::new()],
                    },
                );
                cells.truncate(cols);
                rows.push(cells);
                i += 1;
            }
            let end_line = i;
            let col_w = (9000 / (cols as i32)).max(720);
            ir.blocks.push(IrBlock::Table {
                col_widths_twip: vec![col_w; cols],
                rows,
                header_rows: 1,
                source_lines: Some((start_line, end_line)),
            });
            continue;
        }

        if let Some((ordered, indent_lvl, item_txt)) = parse_md_list_marker(raw_line) {
            let mut final_txt = item_txt.to_string();
            if let Some(rest) = final_txt
                .strip_prefix("[x] ")
                .or_else(|| final_txt.strip_prefix("[X] "))
            {
                final_txt = format!("\u{2611} {}", rest);
            } else if let Some(rest) = final_txt.strip_prefix("[ ] ") {
                final_txt = format!("\u{2610} {}", rest);
            }
            let spans = parse_md_inline_spans(&final_txt, &footnote_defs, &ref_links);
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

        if let Some(bq_first) = trimmed.strip_prefix('>') {
            let start_line = line_no;
            let mut bq_buf = bq_first.trim().to_string();
            i += 1;
            while i < lines.len() {
                if let Some(more) = lines[i].trim().strip_prefix('>') {
                    if !bq_buf.is_empty() {
                        bq_buf.push(' ');
                    }
                    bq_buf.push_str(more.trim());
                    i += 1;
                } else {
                    break;
                }
            }
            let end_line = i;
            let spans = parse_md_inline_spans(&bq_buf, &footnote_defs, &ref_links);
            ir.blocks.push(IrBlock::Paragraph {
                heading_level: None,
                list_ordered: None,
                list_level: 0,
                blockquote: true,
                code_block_lang: None,
                align: Justification::Start,
                spans,
                source_lines: Some((start_line, end_line)),
            });
            continue;
        }

        let start_line = line_no;
        let mut para_buf = trimmed.to_string();
        let mut setext_heading: Option<u8> = None;
        i += 1;
        while i < lines.len() {
            let nt = lines[i].trim();
            if nt.is_empty()
                || nt.starts_with('#')
                || nt.starts_with("```")
                || nt.starts_with("~~~")
                || nt.starts_with("$$")
                || nt.starts_with('>')
                || is_md_def_line(nt)
                || parse_md_list_marker(lines[i]).is_some()
            {
                break;
            }
            if nt.chars().all(|c| c == '=') && nt.len() >= 2 && para_buf.lines().count() == 1 {
                setext_heading = Some(1);
                i += 1;
                break;
            }
            if nt.chars().all(|c| c == '-') && nt.len() >= 2 && para_buf.lines().count() == 1 {
                setext_heading = Some(2);
                i += 1;
                break;
            }
            para_buf.push(' ');
            para_buf.push_str(nt);
            i += 1;
        }
        let end_line = i;
        let spans = parse_md_inline_spans(&para_buf, &footnote_defs, &ref_links);
        ir.blocks.push(IrBlock::Paragraph {
            heading_level: setext_heading,
            list_ordered: None,
            list_level: 0,
            blockquote: false,
            code_block_lang: None,
            align: Justification::Start,
            spans,
            source_lines: Some((start_line, end_line)),
        });
    }

    ir
}

fn is_md_def_line(t: &str) -> bool {
    if let Some(r) = t.strip_prefix('[') {
        if let Some(pos) = r.find("]:") {
            return pos > 0;
        }
    }
    false
}

fn parse_atx_heading(t: &str) -> Option<(u8, &str)> {
    let hashes = t.bytes().take_while(|&b| b == b'#').count();
    if (1..=6).contains(&hashes) {
        let rest = &t[hashes..];
        if rest.is_empty() || rest.starts_with(' ') {
            return Some((hashes as u8, rest.trim().trim_end_matches('#').trim()));
        }
    }
    None
}

fn is_md_table_delimiter(t: &str) -> bool {
    let inner = t.trim_matches('|');
    if inner.is_empty() {
        return false;
    }
    inner.split('|').all(|seg| {
        let s = seg.trim();
        let core = s.trim_matches(':');
        !core.is_empty() && core.chars().all(|c| c == '-')
    })
}

fn split_md_table_cells(
    line: &str,
    is_header: bool,
    fn_defs: &BTreeMap<String, String>,
    ref_links: &BTreeMap<String, String>,
) -> Vec<IrCell> {
    let inner = line.trim().trim_matches('|');
    inner
        .split('|')
        .map(|cell_txt| IrCell {
            col_span: 1,
            is_header,
            paragraphs: vec![parse_md_inline_spans(cell_txt.trim(), fn_defs, ref_links)],
        })
        .collect()
}

fn parse_md_list_marker(raw: &str) -> Option<(bool, u8, &str)> {
    let leading_spaces = raw.bytes().take_while(|&b| b == b' ' || b == b'\t').count();
    let lvl = (leading_spaces / 2).min(8) as u8;
    let t = &raw[leading_spaces..];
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

pub(crate) fn parse_md_inline_spans(
    s: &str,
    fn_defs: &BTreeMap<String, String>,
    ref_links: &BTreeMap<String, String>,
) -> Vec<RichSpan> {
    let mut out: Vec<RichSpan> = Vec::new();
    let mut plain = String::new();
    let flush_plain = |out: &mut Vec<RichSpan>, plain: &mut String| {
        if !plain.is_empty() {
            out.push(RichSpan {
                text: std::mem::take(plain),
                ..RichSpan::default()
            });
        }
    };

    let bytes = s.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'`' {
            if let Some(end) = s[i + 1..].find('`') {
                flush_plain(&mut out, &mut plain);
                out.push(RichSpan {
                    text: s[i + 1..i + 1 + end].to_string(),
                    code: true,
                    ..RichSpan::default()
                });
                i += 1 + end + 1;
                continue;
            }
        }
        if bytes[i] == b'$' && (i + 1 < bytes.len() && bytes[i + 1] != b' ') {
            if let Some(end) = s[i + 1..].find('$') {
                let msrc = &s[i + 1..i + 1 + end];
                if !msrc.trim().is_empty() {
                    let expr = parse_latex_math_to_omml(msrc);
                    flush_plain(&mut out, &mut plain);
                    out.push(RichSpan {
                        inline_math: Some(expr),
                        ..RichSpan::default()
                    });
                    i += 1 + end + 1;
                    continue;
                }
            }
        }
        if s[i..].starts_with("[^") {
            if let Some(end) = s[i + 2..].find(']') {
                let id = &s[i + 2..i + 2 + end];
                if let Some(ftxt) = fn_defs.get(id) {
                    if let Some(last) = out.last_mut() {
                        if last.footnote_text.is_none() && plain.is_empty() {
                            last.footnote_text = Some(ftxt.clone());
                            i += 2 + end + 1;
                            continue;
                        }
                    }
                    flush_plain(&mut out, &mut plain);
                    if let Some(last) = out.last_mut() {
                        if last.footnote_text.is_none() {
                            last.footnote_text = Some(ftxt.clone());
                            i += 2 + end + 1;
                            continue;
                        }
                    }
                    out.push(RichSpan {
                        footnote_text: Some(ftxt.clone()),
                        ..RichSpan::default()
                    });
                    i += 2 + end + 1;
                    continue;
                }
            }
        }
        if bytes[i] == b'[' {
            if let Some(close_br) = s[i + 1..].find(']') {
                let label = &s[i + 1..i + 1 + close_br];
                let after = &s[i + 1 + close_br + 1..];
                if let Some(url_rest) = after.strip_prefix('(') {
                    if let Some(close_p) = url_rest.find(')') {
                        let url = url_rest[..close_p].trim();
                        flush_plain(&mut out, &mut plain);
                        let mut subs = parse_md_inline_spans(label, fn_defs, ref_links);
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
                        i += 1 + close_br + 1 + 1 + close_p + 1;
                        continue;
                    }
                } else if let Some(ref_rest) = after.strip_prefix('[') {
                    if let Some(close_r) = ref_rest.find(']') {
                        let rkey = ref_rest[..close_r].to_ascii_lowercase();
                        let lookup = if rkey.is_empty() {
                            label.to_ascii_lowercase()
                        } else {
                            rkey
                        };
                        if let Some(url) = ref_links.get(&lookup) {
                            flush_plain(&mut out, &mut plain);
                            out.push(RichSpan {
                                text: label.to_string(),
                                link_url: Some(url.clone()),
                                ..RichSpan::default()
                            });
                            i += 1 + close_br + 1 + 1 + close_r + 1;
                            continue;
                        }
                    }
                }
            }
        }
        if s[i..].starts_with("***") {
            if let Some(end) = s[i + 3..].find("***") {
                flush_plain(&mut out, &mut plain);
                out.push(RichSpan {
                    text: s[i + 3..i + 3 + end].to_string(),
                    bold: true,
                    italic: true,
                    ..RichSpan::default()
                });
                i += 3 + end + 3;
                continue;
            }
        }
        if s[i..].starts_with("**") || s[i..].starts_with("__") {
            let pat = &s[i..i + 2];
            if let Some(end) = s[i + 2..].find(pat) {
                flush_plain(&mut out, &mut plain);
                let mut subs = parse_md_inline_spans(&s[i + 2..i + 2 + end], fn_defs, ref_links);
                for sp in &mut subs {
                    sp.bold = true;
                }
                out.extend(subs);
                i += 2 + end + 2;
                continue;
            }
        }
        if s[i..].starts_with("~~") {
            if let Some(end) = s[i + 2..].find("~~") {
                flush_plain(&mut out, &mut plain);
                let mut subs = parse_md_inline_spans(&s[i + 2..i + 2 + end], fn_defs, ref_links);
                for sp in &mut subs {
                    sp.strike = true;
                }
                out.extend(subs);
                i += 2 + end + 2;
                continue;
            }
        }
        if bytes[i] == b'*' || bytes[i] == b'_' {
            let ch = bytes[i] as char;
            if let Some(end) = s[i + 1..].find(ch) {
                if end > 0 {
                    flush_plain(&mut out, &mut plain);
                    let mut subs =
                        parse_md_inline_spans(&s[i + 1..i + 1 + end], fn_defs, ref_links);
                    for sp in &mut subs {
                        sp.italic = true;
                    }
                    out.extend(subs);
                    i += 1 + end + 1;
                    continue;
                }
            }
        }
        let ch = s[i..].chars().next().unwrap_or(' ');
        plain.push(ch);
        i += ch.len_utf8();
    }
    flush_plain(&mut out, &mut plain);
    out
}
