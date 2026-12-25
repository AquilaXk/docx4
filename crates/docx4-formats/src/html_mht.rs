// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::ir::{docx_bytes_to_ir, ir_to_docx_bytes, IntermediateDoc, IrBlock, IrCell, RichSpan};
use docx4_crypto::{b64_decode, b64_encode};
use docx4_model::Justification;
use docx4_omml::{format_omml_to_mathml, parse_mathml_to_omml};
use std::collections::BTreeMap;

pub fn export_docx_to_html_bytes(docx_bytes: &[u8]) -> Result<Vec<u8>, crate::FormatError> {
    export_docx_to_html_bytes_inner(docx_bytes).map_err(crate::FormatError::from)
}

fn export_docx_to_html_bytes_inner(docx_bytes: &[u8]) -> Result<Vec<u8>, String> {
    let ir = docx_bytes_to_ir(docx_bytes)?;
    Ok(render_ir_to_html_string(&ir).into_bytes())
}

pub fn import_html_bytes_to_docx(html_bytes: &[u8]) -> Result<Vec<u8>, crate::FormatError> {
    import_html_bytes_to_docx_inner(html_bytes).map_err(crate::FormatError::from)
}

fn import_html_bytes_to_docx_inner(html_bytes: &[u8]) -> Result<Vec<u8>, String> {
    let src = String::from_utf8_lossy(html_bytes);
    let ir = parse_html_str_to_ir(&src);
    ir_to_docx_bytes(&ir).map_err(String::from)
}

pub fn export_docx_to_mht_bytes(docx_bytes: &[u8]) -> Result<Vec<u8>, crate::FormatError> {
    export_docx_to_mht_bytes_inner(docx_bytes).map_err(crate::FormatError::from)
}

fn export_docx_to_mht_bytes_inner(docx_bytes: &[u8]) -> Result<Vec<u8>, String> {
    let ir = docx_bytes_to_ir(docx_bytes)?;
    let html = render_ir_to_html_string(&ir);
    let boundary = "====_DOCX4_MHT_BOUNDARY_001_====";
    let qp_html = encode_quoted_printable(html.as_bytes());
    let mut mht = String::new();
    mht.push_str("From: <saved-by-docx4@localhost>\r\n");
    mht.push_str("MIME-Version: 1.0\r\n");
    mht.push_str(&format!(
        "Content-Type: multipart/related; type=\"text/html\"; boundary=\"{}\"\r\n\r\n",
        boundary
    ));
    mht.push_str(&format!("--{}\r\n", boundary));
    mht.push_str("Content-Type: text/html; charset=\"utf-8\"\r\n");
    mht.push_str("Content-Transfer-Encoding: quoted-printable\r\n");
    mht.push_str("Content-Location: file:///C:/Docx4/document.html\r\n\r\n");
    mht.push_str(&qp_html);
    mht.push_str("\r\n");
    mht.push_str(&format!("--{}--\r\n", boundary));
    Ok(mht.into_bytes())
}

pub fn import_mht_bytes_to_docx(mht_bytes: &[u8]) -> Result<Vec<u8>, crate::FormatError> {
    import_mht_bytes_to_docx_inner(mht_bytes).map_err(crate::FormatError::from)
}

fn import_mht_bytes_to_docx_inner(mht_bytes: &[u8]) -> Result<Vec<u8>, String> {
    let parts = unpack_mht_parts(mht_bytes)?;
    let mut html_body: Option<String> = None;
    for p in &parts {
        if p.content_type.contains("text/html") || p.content_type.contains("application/xhtml") {
            html_body = Some(String::from_utf8_lossy(&p.body).into_owned());
            break;
        }
    }
    let html = html_body.ok_or_else(|| "MHT archive contains no text/html part".to_string())?;
    let ir = parse_html_str_to_ir(&html);
    ir_to_docx_bytes(&ir).map_err(String::from)
}

#[derive(Debug, Clone)]
pub struct MimePart {
    pub content_type: String,
    pub transfer_encoding: String,
    pub content_location: String,
    pub body: Vec<u8>,
}

pub fn unpack_mht_parts(mht_bytes: &[u8]) -> Result<Vec<MimePart>, crate::FormatError> {
    unpack_mht_parts_inner(mht_bytes).map_err(crate::FormatError::from)
}

fn unpack_mht_parts_inner(mht_bytes: &[u8]) -> Result<Vec<MimePart>, String> {
    let raw = String::from_utf8_lossy(mht_bytes);
    let (top_hdr, rest) = split_headers_and_body(&raw);
    let boundary = extract_boundary_token(&top_hdr)
        .ok_or_else(|| "MHT missing multipart boundary".to_string())?;
    let delim = format!("--{}", boundary);
    let end_delim = format!("--{}--", boundary);
    let mut out = Vec::new();
    for chunk in rest.split(&delim).skip(1) {
        let trimmed = chunk.trim_start_matches("\r\n").trim_start_matches('\n');
        if trimmed.starts_with("--") || chunk.contains(&end_delim) && trimmed.len() < 4 {
            break;
        }
        let clean_chunk = if let Some(pos) = trimmed.find(&end_delim) {
            &trimmed[..pos]
        } else {
            trimmed
        };
        let (hdr_text, body_text) = split_headers_and_body(clean_chunk);
        let hdrs = parse_mime_headers(&hdr_text);
        let ct = hdrs
            .get("content-type")
            .cloned()
            .unwrap_or_else(|| "text/plain".to_string())
            .to_ascii_lowercase();
        let te = hdrs
            .get("content-transfer-encoding")
            .cloned()
            .unwrap_or_default()
            .to_ascii_lowercase();
        let loc = hdrs.get("content-location").cloned().unwrap_or_default();
        let trimmed_body = body_text.trim_end_matches("\r\n").trim_end_matches('\n');
        let decoded = if te.contains("quoted-printable") {
            decode_quoted_printable(trimmed_body.as_bytes())
        } else if te.contains("base64") {
            let compact: String = trimmed_body
                .chars()
                .filter(|c| !c.is_whitespace())
                .collect();
            b64_decode(&compact).unwrap_or_default()
        } else {
            trimmed_body.as_bytes().to_vec()
        };
        if !decoded.is_empty() || !ct.is_empty() {
            out.push(MimePart {
                content_type: ct,
                transfer_encoding: te,
                content_location: loc,
                body: decoded,
            });
        }
    }
    Ok(out)
}

fn split_headers_and_body(s: &str) -> (String, String) {
    if let Some(p) = s.find("\r\n\r\n") {
        (s[..p].to_string(), s[p + 4..].to_string())
    } else if let Some(p) = s.find("\n\n") {
        (s[..p].to_string(), s[p + 2..].to_string())
    } else {
        (String::new(), s.to_string())
    }
}

fn parse_mime_headers(hdr_block: &str) -> BTreeMap<String, String> {
    let mut unfolded: Vec<String> = Vec::new();
    for line in hdr_block.lines() {
        let l = line.trim_end_matches('\r');
        if (l.starts_with(' ') || l.starts_with('\t')) && !unfolded.is_empty() {
            if let Some(last) = unfolded.last_mut() {
                last.push(' ');
                last.push_str(l.trim());
            }
        } else {
            unfolded.push(l.to_string());
        }
    }
    let mut map = BTreeMap::new();
    for u in unfolded {
        if let Some(colon) = u.find(':') {
            let k = u[..colon].trim().to_ascii_lowercase();
            let v = u[colon + 1..].trim().to_string();
            map.insert(k, v);
        }
    }
    map
}

fn extract_boundary_token(hdr_block: &str) -> Option<String> {
    let hdrs = parse_mime_headers(hdr_block);
    let ct = hdrs.get("content-type")?;
    for seg in ct.split(';') {
        let t = seg.trim();
        if t.len() >= 9 && t[..9].eq_ignore_ascii_case("boundary=") {
            let val = t[9..].trim().trim_matches('"').trim_matches('\'');
            if !val.is_empty() {
                return Some(val.to_string());
            }
        }
    }
    None
}

pub fn encode_quoted_printable(input: &[u8]) -> String {
    let mut out = String::with_capacity(input.len() + input.len() / 8);
    let mut col = 0usize;
    for &b in input {
        if b == b'\n' {
            out.push_str("\r\n");
            col = 0;
            continue;
        }
        if b == b'\r' {
            continue;
        }
        let safe = (33..=126).contains(&b) && b != b'=' || b == b' ' || b == b'\t';
        if safe && col < 73 {
            out.push(b as char);
            col += 1;
        } else {
            if col >= 72 {
                out.push_str("=\r\n");
                col = 0;
            }
            out.push('=');
            out.push(hex_upper(b >> 4));
            out.push(hex_upper(b & 0x0F));
            col += 3;
        }
    }
    let _ = b64_encode;
    out
}

pub fn decode_quoted_printable(input: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len());
    let mut i = 0usize;
    while i < input.len() {
        let b = input[i];
        if b == b'=' {
            if i + 2 < input.len() && input[i + 1] == b'\r' && input[i + 2] == b'\n' {
                i += 3;
                continue;
            }
            if i + 1 < input.len() && input[i + 1] == b'\n' {
                i += 2;
                continue;
            }
            if i + 2 < input.len() {
                if let (Some(hi), Some(lo)) = (from_hex(input[i + 1]), from_hex(input[i + 2])) {
                    out.push((hi << 4) | lo);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(b);
        i += 1;
    }
    out
}

fn hex_upper(n: u8) -> char {
    match n & 0x0F {
        0..=9 => (b'0' + (n & 0x0F)) as char,
        v => (b'A' + (v - 10)) as char,
    }
}

fn from_hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

pub fn render_ir_to_html_string(ir: &IntermediateDoc) -> String {
    let mut s =
        String::from("<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\"/>\n");
    if let Some(t) = &ir.title {
        s.push_str("<title>");
        push_html_escaped(&mut s, t);
        s.push_str("</title>\n");
    }
    s.push_str("</head>\n<body>\n");
    let mut footnotes: Vec<String> = Vec::new();
    let mut i = 0usize;
    while i < ir.blocks.len() {
        match &ir.blocks[i] {
            IrBlock::Paragraph {
                heading_level,
                list_ordered: Some(ordered),
                spans,
                align,
                ..
            } if heading_level.is_none() => {
                let tag = if *ordered { "ol" } else { "ul" };
                s.push('<');
                s.push_str(tag);
                s.push_str(">\n");
                while i < ir.blocks.len() {
                    if let IrBlock::Paragraph {
                        heading_level: None,
                        list_ordered: Some(ord2),
                        spans: sp2,
                        align: al2,
                        ..
                    } = &ir.blocks[i]
                    {
                        if ord2 == ordered {
                            s.push_str("<li");
                            push_align_style(&mut s, *al2);
                            s.push('>');
                            render_spans_html(&mut s, sp2, &mut footnotes);
                            s.push_str("</li>\n");
                            i += 1;
                            continue;
                        }
                    }
                    break;
                }
                s.push_str("</");
                s.push_str(tag);
                s.push_str(">\n");
                let _ = (spans, align);
                continue;
            }
            IrBlock::Paragraph {
                heading_level,
                blockquote,
                code_block_lang,
                align,
                spans,
                ..
            } => {
                if let Some(lang) = code_block_lang {
                    s.push_str("<pre><code");
                    if !lang.is_empty() {
                        s.push_str(" class=\"language-");
                        push_html_escaped(&mut s, lang);
                        s.push('"');
                    }
                    s.push('>');
                    for sp in spans {
                        push_html_escaped(&mut s, &sp.text);
                    }
                    s.push_str("</code></pre>\n");
                } else if *blockquote {
                    s.push_str("<blockquote");
                    push_align_style(&mut s, *align);
                    s.push('>');
                    render_spans_html(&mut s, spans, &mut footnotes);
                    s.push_str("</blockquote>\n");
                } else if let Some(hl) = heading_level {
                    let lvl = (*hl).clamp(1, 6);
                    s.push_str(&format!("<h{}", lvl));
                    push_align_style(&mut s, *align);
                    s.push('>');
                    render_spans_html(&mut s, spans, &mut footnotes);
                    s.push_str(&format!("</h{}>\n", lvl));
                } else {
                    s.push_str("<p");
                    push_align_style(&mut s, *align);
                    s.push('>');
                    render_spans_html(&mut s, spans, &mut footnotes);
                    s.push_str("</p>\n");
                }
            }
            IrBlock::Table {
                rows, header_rows, ..
            } => {
                s.push_str("<table>\n");
                for (r_idx, row) in rows.iter().enumerate() {
                    s.push_str("<tr>");
                    for cell in row {
                        let is_th = cell.is_header || r_idx < *header_rows;
                        let ctag = if is_th { "th" } else { "td" };
                        s.push('<');
                        s.push_str(ctag);
                        if cell.col_span > 1 {
                            s.push_str(&format!(" colspan=\"{}\"", cell.col_span));
                        }
                        s.push('>');
                        for (p_idx, p_spans) in cell.paragraphs.iter().enumerate() {
                            if p_idx > 0 {
                                s.push_str("<br/>");
                            }
                            render_spans_html(&mut s, p_spans, &mut footnotes);
                        }
                        s.push_str("</");
                        s.push_str(ctag);
                        s.push('>');
                    }
                    s.push_str("</tr>\n");
                }
                s.push_str("</table>\n");
            }
            IrBlock::DisplayMath { expr, .. } => {
                s.push_str("<div class=\"math-display\">");
                s.push_str(&format_omml_to_mathml(expr, true));
                s.push_str("</div>\n");
            }
        }
        i += 1;
    }
    if !footnotes.is_empty() {
        s.push_str("<section class=\"footnotes\"><ol>\n");
        for (idx, ftxt) in footnotes.iter().enumerate() {
            s.push_str(&format!("<li id=\"fn-{}\">", idx + 1));
            push_html_escaped(&mut s, ftxt);
            s.push_str("</li>\n");
        }
        s.push_str("</ol></section>\n");
    }
    s.push_str("</body>\n</html>\n");
    s
}

fn push_align_style(s: &mut String, align: Justification) {
    match align {
        Justification::Center => s.push_str(" style=\"text-align:center\""),
        Justification::End => s.push_str(" style=\"text-align:right\""),
        Justification::Both => s.push_str(" style=\"text-align:justify\""),
        _ => {}
    }
}

fn render_spans_html(s: &mut String, spans: &[RichSpan], footnotes: &mut Vec<String>) {
    for sp in spans {
        if let Some(m) = &sp.inline_math {
            s.push_str(&format_omml_to_mathml(m, false));
            continue;
        }
        let mut close_stack: Vec<&'static str> = Vec::new();
        if let Some(url) = &sp.link_url {
            s.push_str("<a href=\"");
            push_html_escaped(s, url);
            s.push_str("\">");
            close_stack.push("</a>");
        }
        let mut inline_css = String::new();
        if let Some(hex) = &sp.color_hex {
            inline_css.push_str("color:#");
            inline_css.push_str(hex.trim_start_matches('#'));
            inline_css.push(';');
        }
        if let Some(hps) = sp.size_hps {
            let pt = (hps as f64) / 2.0;
            inline_css.push_str(&format!("font-size:{:.1}pt;", pt));
        }
        if !inline_css.is_empty() {
            s.push_str("<span style=\"");
            s.push_str(&inline_css);
            s.push_str("\">");
            close_stack.push("</span>");
        }
        if sp.bold {
            s.push_str("<strong>");
            close_stack.push("</strong>");
        }
        if sp.italic {
            s.push_str("<em>");
            close_stack.push("</em>");
        }
        if sp.underline {
            s.push_str("<u>");
            close_stack.push("</u>");
        }
        if sp.strike {
            s.push_str("<del>");
            close_stack.push("</del>");
        }
        if sp.code {
            s.push_str("<code>");
            close_stack.push("</code>");
        }
        push_html_escaped(s, &sp.text);
        while let Some(c) = close_stack.pop() {
            s.push_str(c);
        }
        if let Some(ft) = &sp.footnote_text {
            footnotes.push(ft.clone());
            let idx = footnotes.len();
            s.push_str(&format!(
                "<sup class=\"footnote-ref\" data-note=\"fn-{idx}\"><a href=\"#fn-{idx}\">{idx}</a></sup>"
            ));
        }
    }
}

fn push_html_escaped(out: &mut String, text: &str) {
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
}

#[derive(Debug, Clone)]
enum HtmlTok {
    OpenTag {
        name: String,
        attrs: Vec<(String, String)>,
        self_closing: bool,
    },
    CloseTag(String),
    Text(String),
}

fn tokenize_html(src: &str) -> Vec<HtmlTok> {
    let mut toks = Vec::new();
    let bytes = src.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            if src[i..].starts_with("<!--") {
                if let Some(end) = src[i + 4..].find("-->") {
                    i += 4 + end + 3;
                } else {
                    break;
                }
                continue;
            }
            if src[i..].starts_with("<!") || src[i..].starts_with("<?") {
                if let Some(end) = src[i..].find('>') {
                    i += end + 1;
                } else {
                    break;
                }
                continue;
            }
            if i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                if let Some(end) = src[i + 2..].find('>') {
                    let name = src[i + 2..i + 2 + end].trim().to_ascii_lowercase();
                    toks.push(HtmlTok::CloseTag(name));
                    i += 2 + end + 1;
                    continue;
                }
            }
            if let Some(tag_end) = find_html_tag_close(&src[i + 1..]) {
                let inner = &src[i + 1..i + 1 + tag_end];
                let self_closing = inner.trim_end().ends_with('/');
                let trimmed = inner.trim_end().trim_end_matches('/').trim();
                let (name, attrs) = parse_html_open_attrs(trimmed);
                let next_i = i + 1 + tag_end + 1;
                if (name == "math" || name.ends_with(":math")) && !self_closing {
                    let close_pat = "</math>";
                    if let Some(m_end) = src[i..].to_ascii_lowercase().find(close_pat) {
                        let full_math = &src[i..i + m_end + close_pat.len()];
                        toks.push(HtmlTok::OpenTag {
                            name: "__raw_mathml__".to_string(),
                            attrs: vec![("xml".to_string(), full_math.to_string())],
                            self_closing: true,
                        });
                        i = i + m_end + close_pat.len();
                        continue;
                    }
                }
                if (name == "script" || name == "style") && !self_closing {
                    let close_pat = format!("</{}>", name);
                    if let Some(s_end) = src[next_i..].to_ascii_lowercase().find(&close_pat) {
                        let inner_txt = &src[next_i..next_i + s_end];
                        toks.push(HtmlTok::OpenTag {
                            name: name.clone(),
                            attrs,
                            self_closing: false,
                        });
                        toks.push(HtmlTok::Text(inner_txt.to_string()));
                        toks.push(HtmlTok::CloseTag(name));
                        i = next_i + s_end + close_pat.len();
                        continue;
                    }
                }
                toks.push(HtmlTok::OpenTag {
                    name,
                    attrs,
                    self_closing,
                });
                i = next_i;
                continue;
            }
        }
        let start = i;
        while i < bytes.len() && bytes[i] != b'<' {
            i += 1;
        }
        let decoded = decode_html_entities(&src[start..i]);
        if !decoded.is_empty() {
            toks.push(HtmlTok::Text(decoded));
        }
    }
    toks
}

fn find_html_tag_close(s: &str) -> Option<usize> {
    let mut quote: Option<char> = None;
    for (idx, ch) in s.char_indices() {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
        } else if ch == '"' || ch == '\'' {
            quote = Some(ch);
        } else if ch == '>' {
            return Some(idx);
        }
    }
    None
}

fn parse_html_open_attrs(inner: &str) -> (String, Vec<(String, String)>) {
    let mut chars = inner.char_indices().peekable();
    let mut name_end = inner.len();
    for (idx, ch) in chars.by_ref() {
        if ch.is_whitespace() {
            name_end = idx;
            break;
        }
    }
    let name = inner[..name_end].to_ascii_lowercase();
    let rest = inner[name_end..].trim();
    let mut attrs = Vec::new();
    let bytes = rest.as_bytes();
    let mut p = 0usize;
    while p < bytes.len() {
        while p < bytes.len() && bytes[p].is_ascii_whitespace() {
            p += 1;
        }
        if p >= bytes.len() {
            break;
        }
        let k_start = p;
        while p < bytes.len() && !bytes[p].is_ascii_whitespace() && bytes[p] != b'=' {
            p += 1;
        }
        let key = rest[k_start..p].to_ascii_lowercase();
        while p < bytes.len() && bytes[p].is_ascii_whitespace() {
            p += 1;
        }
        let mut val = String::new();
        if p < bytes.len() && bytes[p] == b'=' {
            p += 1;
            while p < bytes.len() && bytes[p].is_ascii_whitespace() {
                p += 1;
            }
            if p < bytes.len() && (bytes[p] == b'"' || bytes[p] == b'\'') {
                let q = bytes[p];
                p += 1;
                let v_start = p;
                while p < bytes.len() && bytes[p] != q {
                    p += 1;
                }
                val = decode_html_entities(&rest[v_start..p]);
                if p < bytes.len() {
                    p += 1;
                }
            } else {
                let v_start = p;
                while p < bytes.len() && !bytes[p].is_ascii_whitespace() {
                    p += 1;
                }
                val = decode_html_entities(&rest[v_start..p]);
            }
        }
        if !key.is_empty() {
            attrs.push((key, val));
        }
    }
    (name, attrs)
}

pub fn decode_html_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        if let Some(semi) = after.find(';') {
            if semi <= 16 {
                let ent = &after[..semi];
                if let Some(ch_str) = resolve_html_entity(ent) {
                    out.push_str(&ch_str);
                    rest = &after[semi + 1..];
                    continue;
                }
            }
        }
        out.push('&');
        rest = after;
    }
    out.push_str(rest);
    out
}

fn resolve_html_entity(ent: &str) -> Option<String> {
    if let Some(hex) = ent.strip_prefix("#x").or_else(|| ent.strip_prefix("#X")) {
        let cp = u32::from_str_radix(hex, 16).ok()?;
        return char::from_u32(cp).map(|c| c.to_string());
    }
    if let Some(dec) = ent.strip_prefix('#') {
        let cp = dec.parse::<u32>().ok()?;
        return char::from_u32(cp).map(|c| c.to_string());
    }
    let resolved = match ent {
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "apos" => "'",
        "nbsp" => "\u{00A0}",
        "copy" => "\u{00A9}",
        "reg" => "\u{00AE}",
        "trade" => "\u{2122}",
        "ndash" => "\u{2013}",
        "mdash" => "\u{2014}",
        "lsquo" => "\u{2018}",
        "rsquo" => "\u{2019}",
        "ldquo" => "\u{201C}",
        "rdquo" => "\u{201D}",
        "bull" => "\u{2022}",
        "hellip" => "\u{2026}",
        "times" => "\u{00D7}",
        "divide" => "\u{00F7}",
        "plusmn" => "\u{00B1}",
        "le" => "\u{2264}",
        "ge" => "\u{2265}",
        "ne" => "\u{2260}",
        "asymp" => "\u{2248}",
        "infin" => "\u{221E}",
        "alpha" => "\u{03B1}",
        "beta" => "\u{03B2}",
        "gamma" => "\u{03B3}",
        "delta" => "\u{03B4}",
        "pi" => "\u{03C0}",
        "sigma" => "\u{03C3}",
        "omega" => "\u{03C9}",
        _ => return None,
    };
    Some(resolved.to_string())
}

#[derive(Debug, Clone, Default)]
struct CssStyleProps {
    bold: Option<bool>,
    italic: Option<bool>,
    underline: Option<bool>,
    strike: Option<bool>,
    color_hex: Option<String>,
    size_hps: Option<i32>,
    align: Option<Justification>,
}

fn parse_inline_css(css: &str) -> CssStyleProps {
    let mut props = CssStyleProps::default();
    for decl in css.split(';') {
        if let Some(colon) = decl.find(':') {
            let k = decl[..colon].trim().to_ascii_lowercase();
            let v = decl[colon + 1..].trim().to_ascii_lowercase();
            match k.as_str() {
                "font-weight" => {
                    if v == "bold" || v == "bolder" || v.parse::<u32>().unwrap_or(400) >= 600 {
                        props.bold = Some(true);
                    } else if v == "normal" {
                        props.bold = Some(false);
                    }
                }
                "font-style" => {
                    if v == "italic" || v == "oblique" {
                        props.italic = Some(true);
                    }
                }
                "text-decoration" | "text-decoration-line" => {
                    if v.contains("underline") {
                        props.underline = Some(true);
                    }
                    if v.contains("line-through") {
                        props.strike = Some(true);
                    }
                }
                "color" => {
                    if let Some(h) = parse_css_color_hex(&v) {
                        props.color_hex = Some(h);
                    }
                }
                "font-size" => {
                    if let Some(hps) = parse_css_font_size_hps(&v) {
                        props.size_hps = Some(hps);
                    }
                }
                "text-align" => {
                    props.align = match v.as_str() {
                        "center" => Some(Justification::Center),
                        "right" | "end" => Some(Justification::End),
                        "justify" => Some(Justification::Both),
                        "left" | "start" => Some(Justification::Start),
                        _ => None,
                    };
                }
                _ => {}
            }
        }
    }
    props
}

pub fn parse_css_color_hex(v: &str) -> Option<String> {
    let t = v.trim();
    if let Some(hex) = t.strip_prefix('#') {
        if hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
            return Some(hex.to_ascii_uppercase());
        }
        if hex.len() == 3 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
            let mut out = String::with_capacity(6);
            for c in hex.chars() {
                out.push(c.to_ascii_uppercase());
                out.push(c.to_ascii_uppercase());
            }
            return Some(out);
        }
    }
    if let Some(inner) = t.strip_prefix("rgb(").and_then(|s| s.strip_suffix(')')) {
        let parts: Vec<&str> = inner.split(',').collect();
        if parts.len() == 3 {
            let r = parts[0].trim().parse::<u8>().ok()?;
            let g = parts[1].trim().parse::<u8>().ok()?;
            let b = parts[2].trim().parse::<u8>().ok()?;
            return Some(format!("{:02X}{:02X}{:02X}", r, g, b));
        }
    }
    let named = match t {
        "black" => "000000",
        "white" => "FFFFFF",
        "red" => "FF0000",
        "green" => "008000",
        "blue" => "0000FF",
        "navy" => "000080",
        "gray" | "grey" => "808080",
        "teal" => "008080",
        "maroon" => "800000",
        "purple" => "800080",
        "orange" => "FFA500",
        _ => return None,
    };
    Some(named.to_string())
}

fn parse_css_font_size_hps(v: &str) -> Option<i32> {
    let t = v.trim();
    if let Some(pt) = t.strip_suffix("pt") {
        let val = pt.trim().parse::<f64>().ok()?;
        return Some((val * 2.0).round() as i32);
    }
    if let Some(px) = t.strip_suffix("px") {
        let val = px.trim().parse::<f64>().ok()?;
        return Some((val * 1.5).round() as i32);
    }
    if let Some(em) = t.strip_suffix("rem").or_else(|| t.strip_suffix("em")) {
        let val = em.trim().parse::<f64>().ok()?;
        return Some((val * 22.0).round() as i32);
    }
    None
}

pub fn parse_html_str_to_ir(src: &str) -> IntermediateDoc {
    let toks = tokenize_html(src);
    let mut footnote_defs: BTreeMap<String, String> = BTreeMap::new();
    let mut i = 0usize;
    while i < toks.len() {
        if let HtmlTok::OpenTag { name, attrs, .. } = &toks[i] {
            if name == "li" {
                if let Some((_, id_val)) = attrs.iter().find(|(k, _)| k == "id") {
                    if id_val.starts_with("fn-") {
                        let mut txt = String::new();
                        let mut j = i + 1;
                        while j < toks.len() {
                            match &toks[j] {
                                HtmlTok::CloseTag(cn) if cn == "li" => break,
                                HtmlTok::Text(t) => txt.push_str(t),
                                _ => {}
                            }
                            j += 1;
                        }
                        footnote_defs.insert(id_val.clone(), txt.trim().to_string());
                    }
                }
            }
        }
        i += 1;
    }

    let mut ir = IntermediateDoc::default();
    let mut style_rules: BTreeMap<String, CssStyleProps> = BTreeMap::new();
    let mut in_title = false;
    let mut in_style = false;
    let mut in_script = false;
    let mut in_footnotes_sec = false;

    let mut cur_heading: Option<u8> = None;
    let mut list_stack: Vec<bool> = Vec::new();
    let mut in_blockquote = false;
    let mut in_pre = false;
    let mut pre_lang = String::new();
    let mut cur_align = Justification::Start;
    let mut cur_spans: Vec<RichSpan> = Vec::new();
    let mut fmt_stack: Vec<RichSpan> = vec![RichSpan::default()];

    let mut in_table = false;
    let mut table_rows: Vec<Vec<IrCell>> = Vec::new();
    let mut cur_row: Vec<IrCell> = Vec::new();
    let mut in_cell = false;
    let mut cell_is_header = false;
    let mut cell_colspan = 1usize;
    let mut cell_paras: Vec<Vec<RichSpan>> = Vec::new();

    let flush_para = |ir: &mut IntermediateDoc,
                      in_cell: bool,
                      cell_paras: &mut Vec<Vec<RichSpan>>,
                      cur_spans: &mut Vec<RichSpan>,
                      cur_heading: Option<u8>,
                      list_stack: &[bool],
                      in_blockquote: bool,
                      in_pre: bool,
                      pre_lang: &str,
                      cur_align: Justification| {
        if cur_spans.is_empty() {
            return;
        }
        let spans = std::mem::take(cur_spans);
        if in_cell {
            cell_paras.push(spans);
        } else {
            ir.blocks.push(IrBlock::Paragraph {
                heading_level: cur_heading,
                list_ordered: list_stack.last().copied(),
                list_level: list_stack.len().saturating_sub(1) as u8,
                blockquote: in_blockquote,
                code_block_lang: if in_pre {
                    Some(pre_lang.to_string())
                } else {
                    None
                },
                align: cur_align,
                spans,
                source_lines: None,
            });
        }
    };

    let mut idx = 0usize;
    while idx < toks.len() {
        match &toks[idx] {
            HtmlTok::OpenTag {
                name,
                attrs,
                self_closing,
            } => {
                if name == "__raw_mathml__" {
                    if let Some((_, xml_str)) = attrs.first() {
                        if let Ok(expr) = parse_mathml_to_omml(xml_str) {
                            let mut sp = fmt_stack.last().cloned().unwrap_or_default();
                            sp.inline_math = Some(expr);
                            cur_spans.push(sp);
                        }
                    }
                    idx += 1;
                    continue;
                }
                if name == "section"
                    && attrs
                        .iter()
                        .any(|(k, v)| k == "class" && v.contains("footnotes"))
                {
                    in_footnotes_sec = true;
                }
                if in_footnotes_sec {
                    idx += 1;
                    continue;
                }
                if name == "sup" {
                    if let Some((_, note_id)) = attrs.iter().find(|(k, _)| k == "data-note") {
                        if let Some(note_txt) = footnote_defs.get(note_id) {
                            let sp = RichSpan {
                                footnote_text: Some(note_txt.clone()),
                                ..RichSpan::default()
                            };
                            cur_spans.push(sp);
                            while idx < toks.len() {
                                if let HtmlTok::CloseTag(cn) = &toks[idx] {
                                    if cn == "sup" {
                                        break;
                                    }
                                }
                                idx += 1;
                            }
                            idx += 1;
                            continue;
                        }
                    }
                }

                let mut resolved_css = CssStyleProps::default();
                if let Some(r) = style_rules.get(name) {
                    apply_css_merge(&mut resolved_css, r);
                }
                if let Some((_, cls)) = attrs.iter().find(|(k, _)| k == "class") {
                    for c in cls.split_whitespace() {
                        if let Some(r) = style_rules.get(&format!(".{}", c)) {
                            apply_css_merge(&mut resolved_css, r);
                        }
                    }
                }
                if let Some((_, st)) = attrs.iter().find(|(k, _)| k == "style") {
                    let inline = parse_inline_css(st);
                    apply_css_merge(&mut resolved_css, &inline);
                }

                match name.as_str() {
                    "title" => in_title = true,
                    "style" => in_style = true,
                    "script" => in_script = true,
                    "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                        flush_para(
                            &mut ir,
                            in_cell,
                            &mut cell_paras,
                            &mut cur_spans,
                            cur_heading,
                            &list_stack,
                            in_blockquote,
                            in_pre,
                            &pre_lang,
                            cur_align,
                        );
                        cur_heading = Some(name[1..].parse::<u8>().unwrap_or(1));
                        cur_align = resolved_css.align.unwrap_or(Justification::Start);
                    }
                    "p" | "div" => {
                        if attrs
                            .iter()
                            .any(|(k, v)| k == "class" && v.contains("math-display"))
                            && idx + 1 < toks.len()
                        {
                            if let HtmlTok::OpenTag {
                                name: mn,
                                attrs: ma,
                                ..
                            } = &toks[idx + 1]
                            {
                                if mn == "__raw_mathml__" {
                                    if let Some((_, xml_str)) = ma.first() {
                                        if let Ok(expr) = parse_mathml_to_omml(xml_str) {
                                            ir.blocks.push(IrBlock::DisplayMath {
                                                expr,
                                                source_lines: None,
                                            });
                                            idx += 2;
                                            continue;
                                        }
                                    }
                                }
                            }
                        }
                        flush_para(
                            &mut ir,
                            in_cell,
                            &mut cell_paras,
                            &mut cur_spans,
                            cur_heading,
                            &list_stack,
                            in_blockquote,
                            in_pre,
                            &pre_lang,
                            cur_align,
                        );
                        cur_heading = None;
                        cur_align = resolved_css.align.unwrap_or(Justification::Start);
                    }
                    "ul" => list_stack.push(false),
                    "ol" => list_stack.push(true),
                    "li" => {
                        flush_para(
                            &mut ir,
                            in_cell,
                            &mut cell_paras,
                            &mut cur_spans,
                            cur_heading,
                            &list_stack,
                            in_blockquote,
                            in_pre,
                            &pre_lang,
                            cur_align,
                        );
                        cur_align = resolved_css.align.unwrap_or(Justification::Start);
                    }
                    "blockquote" => {
                        flush_para(
                            &mut ir,
                            in_cell,
                            &mut cell_paras,
                            &mut cur_spans,
                            cur_heading,
                            &list_stack,
                            in_blockquote,
                            in_pre,
                            &pre_lang,
                            cur_align,
                        );
                        in_blockquote = true;
                    }
                    "pre" => {
                        flush_para(
                            &mut ir,
                            in_cell,
                            &mut cell_paras,
                            &mut cur_spans,
                            cur_heading,
                            &list_stack,
                            in_blockquote,
                            in_pre,
                            &pre_lang,
                            cur_align,
                        );
                        in_pre = true;
                        pre_lang.clear();
                    }
                    "table" => {
                        flush_para(
                            &mut ir,
                            in_cell,
                            &mut cell_paras,
                            &mut cur_spans,
                            cur_heading,
                            &list_stack,
                            in_blockquote,
                            in_pre,
                            &pre_lang,
                            cur_align,
                        );
                        in_table = true;
                        table_rows.clear();
                    }
                    "tr" if in_table => {
                        cur_row.clear();
                    }
                    "td" | "th" if in_table => {
                        in_cell = true;
                        cell_is_header = name == "th";
                        cell_colspan = attrs
                            .iter()
                            .find(|(k, _)| k == "colspan")
                            .and_then(|(_, v)| v.parse::<usize>().ok())
                            .unwrap_or(1)
                            .max(1);
                        cell_paras.clear();
                    }
                    "br" => {
                        if in_cell {
                            let spans = std::mem::take(&mut cur_spans);
                            cell_paras.push(spans);
                        } else {
                            let mut sp = fmt_stack.last().cloned().unwrap_or_default();
                            sp.text = "\n".to_string();
                            cur_spans.push(sp);
                        }
                    }
                    "b" | "strong" | "i" | "em" | "u" | "s" | "del" | "strike" | "code" | "a"
                    | "span" => {
                        if in_pre && name == "code" {
                            if let Some((_, cls)) = attrs.iter().find(|(k, _)| k == "class") {
                                if let Some(l) = cls.strip_prefix("language-") {
                                    pre_lang = l.to_string();
                                }
                            }
                        } else if !*self_closing {
                            let mut top = fmt_stack.last().cloned().unwrap_or_default();
                            match name.as_str() {
                                "b" | "strong" => top.bold = true,
                                "i" | "em" => top.italic = true,
                                "u" => top.underline = true,
                                "s" | "del" | "strike" => top.strike = true,
                                "code" => top.code = true,
                                "a" => {
                                    if let Some((_, href)) = attrs.iter().find(|(k, _)| k == "href")
                                    {
                                        top.link_url = Some(href.clone());
                                    }
                                }
                                _ => {}
                            }
                            if let Some(b) = resolved_css.bold {
                                top.bold = b;
                            }
                            if let Some(it) = resolved_css.italic {
                                top.italic = it;
                            }
                            if let Some(u) = resolved_css.underline {
                                top.underline = u;
                            }
                            if let Some(st) = resolved_css.strike {
                                top.strike = st;
                            }
                            if let Some(c) = resolved_css.color_hex {
                                top.color_hex = Some(c);
                            }
                            if let Some(sz) = resolved_css.size_hps {
                                top.size_hps = Some(sz);
                            }
                            fmt_stack.push(top);
                        }
                    }
                    _ => {}
                }
            }
            HtmlTok::CloseTag(name) => {
                if name == "section" && in_footnotes_sec {
                    in_footnotes_sec = false;
                    idx += 1;
                    continue;
                }
                if in_footnotes_sec {
                    idx += 1;
                    continue;
                }
                match name.as_str() {
                    "title" => in_title = false,
                    "style" => in_style = false,
                    "script" => in_script = false,
                    "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "p" | "div" | "li" => {
                        flush_para(
                            &mut ir,
                            in_cell,
                            &mut cell_paras,
                            &mut cur_spans,
                            cur_heading,
                            &list_stack,
                            in_blockquote,
                            in_pre,
                            &pre_lang,
                            cur_align,
                        );
                        cur_heading = None;
                        cur_align = Justification::Start;
                    }
                    "ul" | "ol" => {
                        flush_para(
                            &mut ir,
                            in_cell,
                            &mut cell_paras,
                            &mut cur_spans,
                            cur_heading,
                            &list_stack,
                            in_blockquote,
                            in_pre,
                            &pre_lang,
                            cur_align,
                        );
                        list_stack.pop();
                    }
                    "blockquote" => {
                        flush_para(
                            &mut ir,
                            in_cell,
                            &mut cell_paras,
                            &mut cur_spans,
                            cur_heading,
                            &list_stack,
                            in_blockquote,
                            in_pre,
                            &pre_lang,
                            cur_align,
                        );
                        in_blockquote = false;
                    }
                    "pre" => {
                        flush_para(
                            &mut ir,
                            in_cell,
                            &mut cell_paras,
                            &mut cur_spans,
                            cur_heading,
                            &list_stack,
                            in_blockquote,
                            in_pre,
                            &pre_lang,
                            cur_align,
                        );
                        in_pre = false;
                        pre_lang.clear();
                    }
                    "td" | "th" if in_cell => {
                        if !cur_spans.is_empty() || cell_paras.is_empty() {
                            cell_paras.push(std::mem::take(&mut cur_spans));
                        }
                        cur_row.push(IrCell {
                            col_span: cell_colspan,
                            is_header: cell_is_header,
                            paragraphs: std::mem::take(&mut cell_paras),
                        });
                        in_cell = false;
                    }
                    "tr" if in_table => {
                        if !cur_row.is_empty() {
                            table_rows.push(std::mem::take(&mut cur_row));
                        }
                    }
                    "table" if in_table => {
                        let cols = table_rows
                            .first()
                            .map(|r| r.iter().map(|c| c.col_span).sum::<usize>())
                            .unwrap_or(1)
                            .max(1);
                        let header_rows = table_rows
                            .iter()
                            .take_while(|r| r.iter().all(|c| c.is_header))
                            .count();
                        let col_w = (9000 / (cols as i32)).max(720);
                        ir.blocks.push(IrBlock::Table {
                            col_widths_twip: vec![col_w; cols],
                            rows: std::mem::take(&mut table_rows),
                            header_rows,
                            source_lines: None,
                        });
                        in_table = false;
                    }
                    "b" | "strong" | "i" | "em" | "u" | "s" | "del" | "strike" | "code" | "a"
                    | "span"
                        if !(in_pre && name == "code") && fmt_stack.len() > 1 =>
                    {
                        fmt_stack.pop();
                    }
                    _ => {}
                }
            }
            HtmlTok::Text(txt) => {
                if in_script || in_footnotes_sec {
                    idx += 1;
                    continue;
                }
                if in_title {
                    let t = txt.trim();
                    if !t.is_empty() {
                        ir.title = Some(t.to_string());
                    }
                    idx += 1;
                    continue;
                }
                if in_style {
                    parse_stylesheet_rules(txt, &mut style_rules);
                    idx += 1;
                    continue;
                }
                let cleaned = if in_pre {
                    txt.clone()
                } else {
                    collapse_html_ws(txt)
                };
                if !cleaned.is_empty()
                    && (in_pre || !cleaned.trim().is_empty() || !cur_spans.is_empty())
                {
                    let mut sp = fmt_stack.last().cloned().unwrap_or_default();
                    sp.text = cleaned;
                    cur_spans.push(sp);
                }
            }
        }
        idx += 1;
    }

    flush_para(
        &mut ir,
        in_cell,
        &mut cell_paras,
        &mut cur_spans,
        cur_heading,
        &list_stack,
        in_blockquote,
        in_pre,
        &pre_lang,
        cur_align,
    );
    ir
}

fn apply_css_merge(dst: &mut CssStyleProps, src: &CssStyleProps) {
    if src.bold.is_some() {
        dst.bold = src.bold;
    }
    if src.italic.is_some() {
        dst.italic = src.italic;
    }
    if src.underline.is_some() {
        dst.underline = src.underline;
    }
    if src.strike.is_some() {
        dst.strike = src.strike;
    }
    if src.color_hex.is_some() {
        dst.color_hex = src.color_hex.clone();
    }
    if src.size_hps.is_some() {
        dst.size_hps = src.size_hps;
    }
    if src.align.is_some() {
        dst.align = src.align;
    }
}

fn parse_stylesheet_rules(css_sheet: &str, rules: &mut BTreeMap<String, CssStyleProps>) {
    let mut rest = css_sheet;
    while let Some(open) = rest.find('{') {
        let sel_part = rest[..open].trim();
        let after = &rest[open + 1..];
        if let Some(close) = after.find('}') {
            let body = &after[..close];
            let props = parse_inline_css(body);
            for sel in sel_part.split(',') {
                let s = sel.trim().to_ascii_lowercase();
                if !s.is_empty() {
                    let entry = rules.entry(s).or_default();
                    apply_css_merge(entry, &props);
                }
            }
            rest = &after[close + 1..];
        } else {
            break;
        }
    }
}

fn collapse_html_ws(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_ws = false;
    for ch in s.chars() {
        if ch.is_ascii_whitespace() {
            if !prev_ws {
                out.push(' ');
                prev_ws = true;
            }
        } else {
            out.push(ch);
            prev_ws = false;
        }
    }
    out
}
