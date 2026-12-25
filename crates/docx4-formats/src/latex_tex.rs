// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::ir::{docx_bytes_to_ir, ir_to_docx_bytes, IntermediateDoc, IrBlock, IrCell, RichSpan};
use docx4_model::Justification;
use docx4_omml::{
    format_omml_to_latex, format_omml_to_mathml, parse_latex_math_to_omml, parse_mathml_to_omml,
};

pub fn export_docx_to_latex_bytes(docx_bytes: &[u8]) -> Result<Vec<u8>, crate::FormatError> {
    export_docx_to_latex_bytes_inner(docx_bytes).map_err(crate::FormatError::from)
}

fn export_docx_to_latex_bytes_inner(docx_bytes: &[u8]) -> Result<Vec<u8>, String> {
    let ir = docx_bytes_to_ir(docx_bytes)?;
    Ok(render_ir_to_latex(&ir).into_bytes())
}

pub fn import_latex_bytes_to_docx(tex_bytes: &[u8]) -> Result<Vec<u8>, crate::FormatError> {
    import_latex_bytes_to_docx_inner(tex_bytes).map_err(crate::FormatError::from)
}

fn import_latex_bytes_to_docx_inner(tex_bytes: &[u8]) -> Result<Vec<u8>, String> {
    let src = String::from_utf8_lossy(tex_bytes);
    let ir = parse_latex_doc_to_ir(&src);
    ir_to_docx_bytes(&ir).map_err(String::from)
}

pub fn export_docx_to_mathml_bytes(docx_bytes: &[u8]) -> Result<Vec<u8>, crate::FormatError> {
    export_docx_to_mathml_bytes_inner(docx_bytes).map_err(crate::FormatError::from)
}

fn export_docx_to_mathml_bytes_inner(docx_bytes: &[u8]) -> Result<Vec<u8>, String> {
    let ir = docx_bytes_to_ir(docx_bytes)?;
    let mut out = String::new();
    for blk in &ir.blocks {
        match blk {
            IrBlock::DisplayMath { expr, .. } => {
                out.push_str(&format_omml_to_mathml(expr, true));
                out.push('\n');
            }
            IrBlock::Paragraph { spans, .. } => {
                for sp in spans {
                    if let Some(m) = &sp.inline_math {
                        out.push_str(&format_omml_to_mathml(m, false));
                        out.push('\n');
                    }
                }
            }
            _ => {}
        }
    }
    Ok(out.into_bytes())
}

pub fn import_mathml_bytes_to_docx(mml_bytes: &[u8]) -> Result<Vec<u8>, crate::FormatError> {
    import_mathml_bytes_to_docx_inner(mml_bytes).map_err(crate::FormatError::from)
}

fn import_mathml_bytes_to_docx_inner(mml_bytes: &[u8]) -> Result<Vec<u8>, String> {
    let src = String::from_utf8_lossy(mml_bytes);
    let expr = parse_mathml_to_omml(src.trim()).map_err(|e| e.to_string())?;
    let mut ir = IntermediateDoc::default();
    ir.blocks.push(IrBlock::DisplayMath {
        expr,
        source_lines: Some((1, 1)),
    });
    ir_to_docx_bytes(&ir).map_err(String::from)
}

pub(crate) fn render_ir_to_latex(ir: &IntermediateDoc) -> String {
    let bs = '\\';
    let mut out = format!("{bs}documentclass{{article}}\n");
    if let Some(t) = &ir.title {
        out.push_str(&format!("{bs}title{{{}}}\n", escape_tex(t)));
    }
    if let Some(a) = &ir.author {
        out.push_str(&format!("{bs}author{{{}}}\n", escape_tex(a)));
    }
    out.push_str(&format!("{bs}begin{{document}}\n"));
    if ir.title.is_some() {
        out.push_str(&format!("{bs}maketitle\n"));
    }

    let mut idx = 0usize;
    while idx < ir.blocks.len() {
        match &ir.blocks[idx] {
            IrBlock::Paragraph {
                heading_level: None,
                list_ordered: Some(ord),
                ..
            } => {
                let env = if *ord { "enumerate" } else { "itemize" };
                out.push_str(&format!("{bs}begin{{{env}}}\n"));
                while idx < ir.blocks.len() {
                    if let IrBlock::Paragraph {
                        heading_level: None,
                        list_ordered: Some(ord2),
                        spans: sp2,
                        ..
                    } = &ir.blocks[idx]
                    {
                        if ord2 == ord {
                            out.push_str(&format!("  {bs}item "));
                            render_spans_tex(&mut out, sp2);
                            out.push('\n');
                            idx += 1;
                            continue;
                        }
                    }
                    break;
                }
                out.push_str(&format!("{bs}end{{{env}}}\n\n"));
                continue;
            }
            IrBlock::Paragraph {
                heading_level,
                blockquote,
                code_block_lang,
                spans,
                ..
            } => {
                if code_block_lang.is_some() {
                    out.push_str(&format!("{bs}begin{{verbatim}}\n"));
                    for sp in spans {
                        out.push_str(&sp.text);
                    }
                    if !out.ends_with('\n') {
                        out.push('\n');
                    }
                    out.push_str(&format!("{bs}end{{verbatim}}\n\n"));
                } else if *blockquote {
                    out.push_str(&format!("{bs}begin{{quote}}\n"));
                    render_spans_tex(&mut out, spans);
                    out.push_str(&format!("\n{bs}end{{quote}}\n\n"));
                } else if let Some(hl) = heading_level {
                    let cmd = match hl {
                        1 => "section",
                        2 => "subsection",
                        3 => "subsubsection",
                        _ => "paragraph",
                    };
                    out.push(bs);
                    out.push_str(cmd);
                    out.push('{');
                    render_spans_tex(&mut out, spans);
                    out.push_str("}\n\n");
                } else {
                    render_spans_tex(&mut out, spans);
                    out.push_str("\n\n");
                }
            }
            IrBlock::Table { rows, .. } => {
                let cols = rows.first().map(|r| r.len()).unwrap_or(1).max(1);
                let spec: String = std::iter::repeat_n('l', cols).collect();
                out.push_str(&format!("{bs}begin{{tabular}}{{{spec}}}\n"));
                for r in rows {
                    for (ci, cell) in r.iter().enumerate() {
                        if ci > 0 {
                            out.push_str(" & ");
                        }
                        for (pi, ps) in cell.paragraphs.iter().enumerate() {
                            if pi > 0 {
                                out.push(' ');
                            }
                            render_spans_tex(&mut out, ps);
                        }
                    }
                    out.push_str(&format!(" {bs}{bs}\n"));
                }
                out.push_str(&format!("{bs}end{{tabular}}\n\n"));
            }
            IrBlock::DisplayMath { expr, .. } => {
                out.push_str(&format!("{bs}[\n{}\n{bs}]\n\n", format_omml_to_latex(expr)));
            }
        }
        idx += 1;
    }

    out.push_str(&format!("{bs}end{{document}}\n"));
    out
}

fn render_spans_tex(out: &mut String, spans: &[RichSpan]) {
    let bs = '\\';
    for sp in spans {
        if let Some(m) = &sp.inline_math {
            out.push('$');
            out.push_str(&format_omml_to_latex(m));
            out.push('$');
            continue;
        }
        let mut s = escape_tex(&sp.text);
        if sp.code {
            s = format!("{bs}texttt{{{s}}}");
        }
        if sp.underline {
            s = format!("{bs}underline{{{s}}}");
        }
        if sp.italic {
            s = format!("{bs}textit{{{s}}}");
        }
        if sp.bold {
            s = format!("{bs}textbf{{{s}}}");
        }
        if let Some(url) = &sp.link_url {
            s = format!("{bs}href{{{}}}{{{s}}}", escape_tex(url));
        }
        out.push_str(&s);
        if let Some(ft) = &sp.footnote_text {
            out.push_str(&format!("{bs}footnote{{{}}}", escape_tex(ft)));
        }
    }
}

fn escape_tex(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' | '%' | '$' | '#' | '_' | '{' | '}' => {
                out.push('\\');
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    out
}

pub(crate) fn parse_latex_doc_to_ir(src: &str) -> IntermediateDoc {
    let mut ir = IntermediateDoc::default();
    for line in src.lines() {
        let t = line.trim();
        if let Some(arg) = extract_cmd_brace(t, "\\title") {
            ir.title = Some(unescape_tex(&arg));
        } else if let Some(arg) = extract_cmd_brace(t, "\\author") {
            ir.author = Some(unescape_tex(&arg));
        }
    }

    let body_src = if let Some(bpos) = src.find("\\begin{document}") {
        let after = &src[bpos + "\\begin{document}".len()..];
        if let Some(epos) = after.find("\\end{document}") {
            &after[..epos]
        } else {
            after
        }
    } else {
        src
    };

    let lines: Vec<&str> = body_src.lines().collect();
    let mut i = 0usize;
    let mut list_stack: Vec<bool> = Vec::new();
    let mut in_quote = false;

    while i < lines.len() {
        let t = lines[i].trim();
        if t.is_empty() || t.starts_with('%') || t == "\\maketitle" {
            i += 1;
            continue;
        }
        if t.starts_with("\\begin{itemize}") {
            list_stack.push(false);
            i += 1;
            continue;
        }
        if t.starts_with("\\begin{enumerate}") {
            list_stack.push(true);
            i += 1;
            continue;
        }
        if t.starts_with("\\end{itemize}") || t.starts_with("\\end{enumerate}") {
            list_stack.pop();
            i += 1;
            continue;
        }
        if t.starts_with("\\begin{quote}") {
            in_quote = true;
            i += 1;
            continue;
        }
        if t.starts_with("\\end{quote}") {
            in_quote = false;
            i += 1;
            continue;
        }
        if t.starts_with("\\begin{verbatim}") {
            i += 1;
            let mut vbuf = String::new();
            while i < lines.len() && !lines[i].trim().starts_with("\\end{verbatim}") {
                if !vbuf.is_empty() {
                    vbuf.push('\n');
                }
                vbuf.push_str(lines[i]);
                i += 1;
            }
            if i < lines.len() {
                i += 1;
            }
            ir.blocks.push(IrBlock::Paragraph {
                heading_level: None,
                list_ordered: None,
                list_level: 0,
                blockquote: false,
                code_block_lang: Some(String::new()),
                align: Justification::Start,
                spans: vec![RichSpan {
                    text: vbuf,
                    code: true,
                    ..RichSpan::default()
                }],
                source_lines: None,
            });
            continue;
        }
        if t.starts_with("\\[") {
            let mut m_buf = t.trim_start_matches("\\[").to_string();
            if let Some(ep) = m_buf.find("\\]") {
                m_buf.truncate(ep);
                i += 1;
            } else {
                i += 1;
                while i < lines.len() {
                    let lt = lines[i].trim();
                    if let Some(ep) = lt.find("\\]") {
                        m_buf.push(' ');
                        m_buf.push_str(&lt[..ep]);
                        i += 1;
                        break;
                    }
                    m_buf.push(' ');
                    m_buf.push_str(lt);
                    i += 1;
                }
            }
            {
                let expr = parse_latex_math_to_omml(m_buf.trim());
                ir.blocks.push(IrBlock::DisplayMath {
                    expr,
                    source_lines: None,
                });
            }
            continue;
        }
        if t.starts_with("\\begin{tabular}") {
            i += 1;
            let mut rows: Vec<Vec<IrCell>> = Vec::new();
            while i < lines.len() && !lines[i].trim().starts_with("\\end{tabular}") {
                let row_line = lines[i].trim();
                i += 1;
                if row_line.is_empty() || row_line == "\\hline" {
                    continue;
                }
                let cleaned = row_line
                    .trim_end_matches("\\\\")
                    .trim_end_matches("\\hline")
                    .trim();
                if cleaned.is_empty() {
                    continue;
                }
                let cells: Vec<IrCell> = cleaned
                    .split('&')
                    .map(|c| IrCell {
                        col_span: 1,
                        is_header: rows.is_empty(),
                        paragraphs: vec![parse_tex_inline(c.trim())],
                    })
                    .collect();
                rows.push(cells);
            }
            if i < lines.len() {
                i += 1;
            }
            let cols = rows.first().map(|r| r.len()).unwrap_or(1).max(1);
            let col_w = (9000 / (cols as i32)).max(720);
            ir.blocks.push(IrBlock::Table {
                col_widths_twip: vec![col_w; cols],
                rows,
                header_rows: 1,
                source_lines: None,
            });
            continue;
        }

        let mut matched_heading: Option<(u8, String)> = None;
        for (cmd, lvl) in [
            ("\\section", 1u8),
            ("\\subsection", 2u8),
            ("\\subsubsection", 3u8),
            ("\\paragraph", 4u8),
        ] {
            if let Some(arg) = extract_cmd_brace(t, cmd) {
                matched_heading = Some((lvl, arg));
                break;
            }
        }
        if let Some((lvl, arg)) = matched_heading {
            ir.blocks.push(IrBlock::Paragraph {
                heading_level: Some(lvl),
                list_ordered: None,
                list_level: 0,
                blockquote: false,
                code_block_lang: None,
                align: Justification::Start,
                spans: parse_tex_inline(&arg),
                source_lines: None,
            });
            i += 1;
            continue;
        }

        if let Some(item_rest) = t.strip_prefix("\\item") {
            let txt = item_rest.trim();
            ir.blocks.push(IrBlock::Paragraph {
                heading_level: None,
                list_ordered: Some(list_stack.last().copied().unwrap_or(false)),
                list_level: list_stack.len().saturating_sub(1) as u8,
                blockquote: false,
                code_block_lang: None,
                align: Justification::Start,
                spans: parse_tex_inline(txt),
                source_lines: None,
            });
            i += 1;
            continue;
        }

        let mut para = t.to_string();
        i += 1;
        while i < lines.len() {
            let nt = lines[i].trim();
            if nt.is_empty()
                || nt.starts_with("\\section")
                || nt.starts_with("\\subsection")
                || nt.starts_with("\\subsubsection")
                || nt.starts_with("\\begin{")
                || nt.starts_with("\\end{")
                || nt.starts_with("\\[")
                || nt.starts_with("\\item")
            {
                break;
            }
            para.push(' ');
            para.push_str(nt);
            i += 1;
        }
        ir.blocks.push(IrBlock::Paragraph {
            heading_level: None,
            list_ordered: None,
            list_level: 0,
            blockquote: in_quote,
            code_block_lang: None,
            align: Justification::Start,
            spans: parse_tex_inline(&para),
            source_lines: None,
        });
    }

    ir
}

fn extract_cmd_brace(s: &str, cmd: &str) -> Option<String> {
    let rest = s.strip_prefix(cmd)?;
    let rest = rest.strip_prefix('*').unwrap_or(rest).trim_start();
    let (arg, _) = take_braced(rest)?;
    Some(arg)
}

fn take_braced(s: &str) -> Option<(String, usize)> {
    let bytes = s.as_bytes();
    if bytes.first() != Some(&b'{') {
        return None;
    }
    let mut depth = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            i += 2;
            continue;
        }
        if bytes[i] == b'{' {
            depth += 1;
        } else if bytes[i] == b'}' {
            depth -= 1;
            if depth == 0 {
                return Some((s[1..i].to_string(), i + 1));
            }
        }
        i += 1;
    }
    None
}

fn parse_tex_inline(s: &str) -> Vec<RichSpan> {
    let mut out: Vec<RichSpan> = Vec::new();
    let mut plain = String::new();
    let flush = |out: &mut Vec<RichSpan>, plain: &mut String| {
        if !plain.is_empty() {
            out.push(RichSpan {
                text: unescape_tex(&std::mem::take(plain)),
                ..RichSpan::default()
            });
        }
    };

    let bytes = s.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'$' {
            if let Some(end) = s[i + 1..].find('$') {
                if end > 0 {
                    let expr = parse_latex_math_to_omml(&s[i + 1..i + 1 + end]);
                    flush(&mut out, &mut plain);
                    out.push(RichSpan {
                        inline_math: Some(expr),
                        ..RichSpan::default()
                    });
                    i += 1 + end + 1;
                    continue;
                }
            }
        }
        if bytes[i] == b'\\' {
            let tail = &s[i..];
            for (cmd, mode) in [
                ("\\textbf", 1u8),
                ("\\textit", 2u8),
                ("\\emph", 2u8),
                ("\\underline", 3u8),
                ("\\texttt", 4u8),
                ("\\footnote", 5u8),
            ] {
                if let Some(after) = tail.strip_prefix(cmd) {
                    if let Some((arg, used)) = take_braced(after) {
                        if mode == 5 {
                            flush(&mut out, &mut plain);
                            if let Some(last) = out.last_mut() {
                                if last.footnote_text.is_none() {
                                    last.footnote_text = Some(unescape_tex(&arg));
                                    i += cmd.len() + used;
                                    break;
                                }
                            }
                            out.push(RichSpan {
                                footnote_text: Some(unescape_tex(&arg)),
                                ..RichSpan::default()
                            });
                        } else {
                            flush(&mut out, &mut plain);
                            let mut subs = parse_tex_inline(&arg);
                            for sp in &mut subs {
                                match mode {
                                    1 => sp.bold = true,
                                    2 => sp.italic = true,
                                    3 => sp.underline = true,
                                    4 => sp.code = true,
                                    _ => {}
                                }
                            }
                            out.extend(subs);
                        }
                        i += cmd.len() + used;
                        plain.clear();
                        break;
                    }
                }
            }
            if i < bytes.len() && s[i..].starts_with("\\href") {
                let after = &s[i + 5..];
                if let Some((url, u1)) = take_braced(after) {
                    if let Some((lbl, u2)) = take_braced(&after[u1..]) {
                        flush(&mut out, &mut plain);
                        let mut subs = parse_tex_inline(&lbl);
                        for sp in &mut subs {
                            sp.link_url = Some(unescape_tex(&url));
                        }
                        out.extend(subs);
                        i += 5 + u1 + u2;
                        continue;
                    }
                }
            }
            if i < bytes.len() && bytes[i] == b'\\' {
                if i + 1 < bytes.len() {
                    let nxt = s[i + 1..].chars().next().unwrap_or(' ');
                    if "&%$#_{}".contains(nxt) {
                        plain.push(nxt);
                        i += 1 + nxt.len_utf8();
                        continue;
                    }
                }
            } else {
                continue;
            }
        }
        if i < bytes.len() {
            let ch = s[i..].chars().next().unwrap_or(' ');
            plain.push(ch);
            i += ch.len_utf8();
        }
    }
    flush(&mut out, &mut plain);
    out
}

fn unescape_tex(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' {
            if let Some(&nxt) = chars.peek() {
                if "&%$#_{}".contains(nxt) {
                    out.push(nxt);
                    chars.next();
                    continue;
                }
            }
        }
        out.push(c);
    }
    out
}
