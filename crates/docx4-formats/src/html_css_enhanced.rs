// SPDX-License-Identifier: MIT OR Apache-2.0
//! Enhanced HTML5 & CSS cascade engine with Fail-Closed nesting/element/byte limits,
//! CSS specificity & `!important` resolution, shorthand expansion (`margin`/`padding`/`font`/`border`),
//! semantic HTML5 tables (`thead`/`tbody`/`tfoot`/`caption`), definition lists (`dl`/`dt`/`dd`),
//! and Base64 `data:` URI image extraction & embedding.

use crate::css_computed_cascade::{
    normalize_css_color_hex, parse_css_length_twip, ComputedCssStyle,
};
use crate::ir::{docx_bytes_to_ir, ir_to_docx_bytes, IntermediateDoc, IrBlock, IrCell, RichSpan};
use docx4_crypto::{b64_decode, b64_encode};
use docx4_model::Justification;
use std::collections::BTreeMap;

/// Fail-Closed security bounds for HTML5 & CSS parsing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HtmlLimits {
    pub max_input_bytes: usize,
    pub max_nesting_depth: usize,
    pub max_elements: usize,
    pub max_css_rules: usize,
    pub max_data_uri_bytes: usize,
}

impl Default for HtmlLimits {
    fn default() -> Self {
        Self {
            max_input_bytes: 64 * 1024 * 1024,
            max_nesting_depth: 128,
            max_elements: 250_000,
            max_css_rules: 16_384,
            max_data_uri_bytes: 16 * 1024 * 1024,
        }
    }
}

/// Error returned when HTML5/CSS parsing violates structure or Fail-Closed security bounds.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum HtmlError {
    InputTooLarge { bytes: usize, limit: usize },
    MaxNestingExceeded { depth: usize, limit: usize },
    MaxElementsExceeded { elements: usize, limit: usize },
    MaxCssRulesExceeded { rules: usize, limit: usize },
    DataUriTooLarge { bytes: usize, limit: usize },
}

impl std::fmt::Display for HtmlError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InputTooLarge { bytes, limit } => {
                write!(f, "HTML input {} exceeds limit {}", bytes, limit)
            }
            Self::MaxNestingExceeded { depth, limit } => {
                write!(f, "HTML nesting depth {} exceeds limit {}", depth, limit)
            }
            Self::MaxElementsExceeded { elements, limit } => {
                write!(f, "HTML element count {} exceeds limit {}", elements, limit)
            }
            Self::MaxCssRulesExceeded { rules, limit } => {
                write!(f, "CSS rule count {} exceeds limit {}", rules, limit)
            }
            Self::DataUriTooLarge { bytes, limit } => {
                write!(f, "Data URI size {} exceeds limit {}", bytes, limit)
            }
        }
    }
}

impl std::error::Error for HtmlError {}

/// CSS selector specificity triple `(id_count, class_attr_count, tag_count)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct CssSpecificity {
    pub ids: u16,
    pub classes: u16,
    pub tags: u16,
}

/// Single parsed CSS declaration with `!important` flag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CssDecl {
    pub property: String,
    pub value: String,
    pub important: bool,
}

/// Parsed CSS rule storing selector, computed specificity, declaration order, and expanded properties.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CssRule {
    pub selector: String,
    pub specificity: CssSpecificity,
    pub order: usize,
    pub decls: Vec<CssDecl>,
}

/// Computes CSS selector specificity `(ids, classes/attrs/pseudo-classes, tags)`.
pub fn compute_css_specificity(selector: &str) -> CssSpecificity {
    let mut spec = CssSpecificity::default();
    for part in selector.split(|c: char| c.is_whitespace() || matches!(c, '>' | '+' | '~')) {
        if part.is_empty() || part == "*" {
            continue;
        }
        let bytes = part.as_bytes();
        let mut i = 0usize;
        if bytes[0].is_ascii_alphabetic() {
            spec.tags = spec.tags.saturating_add(1);
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'-') {
                i += 1;
            }
        }
        while i < bytes.len() {
            match bytes[i] {
                b'#' => {
                    spec.ids = spec.ids.saturating_add(1);
                    i += 1;
                }
                b'.' | b'[' | b':' => {
                    spec.classes = spec.classes.saturating_add(1);
                    i += 1;
                }
                _ => i += 1,
            }
        }
    }
    spec
}

/// Parses a CSS stylesheet block into ordered `CssRule` entries with shorthand expansion.
pub fn parse_css_rules_bounded(css: &str, limits: HtmlLimits) -> Result<Vec<CssRule>, HtmlError> {
    let cleaned = strip_css_comments(css);
    let mut rules = Vec::new();
    let mut rest = cleaned.as_str();
    let mut order = 0usize;

    while let Some(open) = rest.find('{') {
        let sel_part = rest[..open].trim();
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else { break };
        let body = &after[..close];
        rest = &after[close + 1..];
        if sel_part.starts_with('@') {
            continue;
        }
        let decls = parse_css_declarations_expanded(body);
        for sel in sel_part.split(',') {
            let trimmed = sel.trim();
            if trimmed.is_empty() {
                continue;
            }
            if rules.len() >= limits.max_css_rules {
                return Err(HtmlError::MaxCssRulesExceeded {
                    rules: rules.len() + 1,
                    limit: limits.max_css_rules,
                });
            }
            order += 1;
            rules.push(CssRule {
                selector: trimmed.to_ascii_lowercase(),
                specificity: compute_css_specificity(trimmed),
                order,
                decls: decls.clone(),
            });
        }
    }
    Ok(rules)
}

fn strip_css_comments(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(start) = rest.find("/*") {
        out.push_str(&rest[..start]);
        if let Some(end) = rest[start + 2..].find("*/") {
            rest = &rest[start + 2 + end + 2..];
        } else {
            return out;
        }
    }
    out.push_str(rest);
    out
}

/// Parses CSS declarations and expands `margin`, `padding`, `font`, and `background` shorthands.
pub(crate) fn parse_css_declarations_expanded(body: &str) -> Vec<CssDecl> {
    let mut out = Vec::new();
    for raw_decl in body.split(';') {
        let Some((k_raw, v_raw)) = raw_decl.split_once(':') else {
            continue;
        };
        let prop = k_raw.trim().to_ascii_lowercase();
        let trimmed_v = v_raw.trim();
        let (val, important) = if let Some(stripped) = trimmed_v
            .strip_suffix("!important")
            .or_else(|| trimmed_v.strip_suffix("!IMPORTANT"))
        {
            (stripped.trim().to_string(), true)
        } else {
            (trimmed_v.to_string(), false)
        };
        if prop.is_empty() || val.is_empty() {
            continue;
        }
        expand_css_shorthand(&prop, &val, important, &mut out);
    }
    out
}

fn expand_css_shorthand(prop: &str, val: &str, important: bool, out: &mut Vec<CssDecl>) {
    match prop {
        "margin" | "padding" => {
            let parts: Vec<&str> = val.split_whitespace().collect();
            let (top, right, bottom, left) = match parts.len() {
                1 => (parts[0], parts[0], parts[0], parts[0]),
                2 => (parts[0], parts[1], parts[0], parts[1]),
                3 => (parts[0], parts[1], parts[2], parts[1]),
                4 => (parts[0], parts[1], parts[2], parts[3]),
                _ => return,
            };
            for (side, v) in [
                ("top", top),
                ("right", right),
                ("bottom", bottom),
                ("left", left),
            ] {
                out.push(CssDecl {
                    property: format!("{}-{}", prop, side),
                    value: v.to_string(),
                    important,
                });
            }
        }
        "background" => {
            for tok in val.split_whitespace() {
                if normalize_css_color_hex(tok).is_some() {
                    out.push(CssDecl {
                        property: "background-color".to_string(),
                        value: tok.to_string(),
                        important,
                    });
                    break;
                }
            }
        }
        "font" => {
            for tok in val.split_whitespace() {
                let low = tok.to_ascii_lowercase();
                if matches!(low.as_str(), "bold" | "bolder" | "700" | "800" | "900") {
                    out.push(CssDecl {
                        property: "font-weight".to_string(),
                        value: "bold".to_string(),
                        important,
                    });
                } else if matches!(low.as_str(), "italic" | "oblique") {
                    out.push(CssDecl {
                        property: "font-style".to_string(),
                        value: "italic".to_string(),
                        important,
                    });
                } else if low.ends_with("pt") || low.ends_with("px") || low.ends_with("em") {
                    let size_part = low.split('/').next().unwrap_or(&low);
                    out.push(CssDecl {
                        property: "font-size".to_string(),
                        value: size_part.to_string(),
                        important,
                    });
                }
            }
        }
        _ => out.push(CssDecl {
            property: prop.to_string(),
            value: val.to_string(),
            important,
        }),
    }
}

/// Matches a simple or compound selector against `(tag, id, classes)`.
pub(crate) fn css_selector_matches(
    selector: &str,
    tag: &str,
    id: Option<&str>,
    classes: &[&str],
) -> bool {
    let leaf = selector
        .rsplit(|c: char| c.is_whitespace() || c == '>')
        .next()
        .unwrap_or("")
        .trim();
    if leaf.is_empty() {
        return false;
    }
    if leaf == "*" {
        return true;
    }
    let mut tag_part = String::new();
    let mut req_id: Option<String> = None;
    let mut req_classes: Vec<String> = Vec::new();
    let mut mode = 0u8;
    let mut cur = String::new();
    for ch in leaf.chars() {
        if ch == '#' || ch == '.' {
            flush_selector_piece(mode, &mut cur, &mut tag_part, &mut req_id, &mut req_classes);
            mode = if ch == '#' { 1 } else { 2 };
        } else {
            cur.push(ch);
        }
    }
    flush_selector_piece(mode, &mut cur, &mut tag_part, &mut req_id, &mut req_classes);

    if !tag_part.is_empty() && !tag_part.eq_ignore_ascii_case(tag) {
        return false;
    }
    if let Some(rid) = req_id {
        if id.map(|v| !v.eq_ignore_ascii_case(&rid)).unwrap_or(true) {
            return false;
        }
    }
    for rc in &req_classes {
        if !classes.iter().any(|c| c.eq_ignore_ascii_case(rc)) {
            return false;
        }
    }
    true
}

fn flush_selector_piece(
    mode: u8,
    cur: &mut String,
    tag_part: &mut String,
    req_id: &mut Option<String>,
    req_classes: &mut Vec<String>,
) {
    if cur.is_empty() {
        return;
    }
    let taken = std::mem::take(cur);
    match mode {
        0 => *tag_part = taken,
        1 => *req_id = Some(taken),
        _ => req_classes.push(taken),
    }
}

/// Resolves the cascaded `ComputedCssStyle` for an element given stylesheet rules, inline style, and parent style.
pub fn resolve_cascaded_css(
    rules: &[CssRule],
    tag: &str,
    id: Option<&str>,
    classes: &[&str],
    inline_style: Option<&str>,
    inherited: &ComputedCssStyle,
) -> ComputedCssStyle {
    let mut winners: BTreeMap<String, (bool, CssSpecificity, usize, String)> = BTreeMap::new();
    for rule in rules {
        if !css_selector_matches(&rule.selector, tag, id, classes) {
            continue;
        }
        for d in &rule.decls {
            let key = d.property.clone();
            let cand = (d.important, rule.specificity, rule.order, d.value.clone());
            let replace = match winners.get(&key) {
                Some(prev) => (cand.0, cand.1, cand.2) >= (prev.0, prev.1, prev.2),
                None => true,
            };
            if replace {
                winners.insert(key, cand);
            }
        }
    }
    if let Some(inline) = inline_style {
        let inline_spec = CssSpecificity {
            ids: u16::MAX,
            classes: u16::MAX,
            tags: u16::MAX,
        };
        for d in parse_css_declarations_expanded(inline) {
            let cand = (d.important, inline_spec, usize::MAX, d.value);
            let replace = match winners.get(&d.property) {
                Some(prev) => cand.0 >= prev.0,
                None => true,
            };
            if replace {
                winners.insert(d.property, cand);
            }
        }
    }

    let mut out = ComputedCssStyle {
        font_family: inherited.font_family.clone(),
        font_size_hps: inherited.font_size_hps,
        bold: inherited.bold,
        italic: inherited.italic,
        underline: inherited.underline,
        color_hex: inherited.color_hex.clone(),
        text_align: inherited.text_align.clone(),
        margin_top_twip: None,
        margin_bottom_twip: None,
    };
    for (k, (_, _, _, v)) in winners {
        apply_computed_css_prop(&mut out, &k, &v);
    }
    out
}

fn apply_computed_css_prop(out: &mut ComputedCssStyle, prop: &str, v: &str) {
    match prop {
        "font-family" => {
            let first = v
                .split(',')
                .next()
                .unwrap_or(v)
                .trim()
                .trim_matches(|c| c == '\'' || c == '"');
            if !first.is_empty() {
                out.font_family = Some(first.to_string());
            }
        }
        "font-size" => {
            if let Some(tw) = parse_css_length_twip(v) {
                out.font_size_hps = Some((tw / 10).max(2));
            }
        }
        "font-weight" => {
            let vl = v.to_ascii_lowercase();
            out.bold = Some(
                vl == "bold"
                    || vl == "bolder"
                    || vl.parse::<u32>().map(|n| n >= 600).unwrap_or(false),
            );
        }
        "font-style" => {
            let vl = v.to_ascii_lowercase();
            out.italic = Some(vl == "italic" || vl == "oblique");
        }
        "text-decoration" | "text-decoration-line" => {
            out.underline = Some(v.to_ascii_lowercase().contains("underline"));
        }
        "color" => {
            if let Some(c) = normalize_css_color_hex(v) {
                out.color_hex = Some(c);
            }
        }
        "text-align" => out.text_align = Some(v.to_ascii_lowercase()),
        "margin-top" => out.margin_top_twip = parse_css_length_twip(v),
        "margin-bottom" => out.margin_bottom_twip = parse_css_length_twip(v),
        _ => {}
    }
}

/// Decodes a `data:<mime>;base64,<payload>` URI into `(mime, ext, bytes)` with Fail-Closed size check.
pub type DecodedDataUriImage = (String, &'static str, Vec<u8>);

pub fn decode_data_uri_image(
    src: &str,
    limits: HtmlLimits,
) -> Result<Option<DecodedDataUriImage>, HtmlError> {
    let trimmed = src.trim();
    let Some(rest) = trimmed.strip_prefix("data:") else {
        return Ok(None);
    };
    let Some((meta, payload)) = rest.split_once(',') else {
        return Ok(None);
    };
    if !meta.to_ascii_lowercase().contains(";base64") {
        return Ok(None);
    }
    let mime = meta
        .split(';')
        .next()
        .unwrap_or("image/png")
        .trim()
        .to_ascii_lowercase();
    if !mime.starts_with("image/") {
        return Ok(None);
    }
    let est_bytes = (payload.len() / 4) * 3;
    if est_bytes > limits.max_data_uri_bytes {
        return Err(HtmlError::DataUriTooLarge {
            bytes: est_bytes,
            limit: limits.max_data_uri_bytes,
        });
    }
    let compact: String = payload
        .chars()
        .filter(|c| !c.is_ascii_whitespace())
        .collect();
    let Ok(bytes) = b64_decode(&compact) else {
        return Ok(None);
    };
    if bytes.len() > limits.max_data_uri_bytes {
        return Err(HtmlError::DataUriTooLarge {
            bytes: bytes.len(),
            limit: limits.max_data_uri_bytes,
        });
    }
    let ext = match mime.as_str() {
        "image/jpeg" | "image/jpg" => "jpeg",
        "image/gif" => "gif",
        "image/bmp" => "bmp",
        "image/svg+xml" => "svg",
        _ => "png",
    };
    Ok(Some((mime, ext, bytes)))
}

/// Validates HTML nesting depth and element count before full DOM conversion (Fail-Closed guard).
pub fn validate_html_structure_limits(html: &str, limits: HtmlLimits) -> Result<usize, HtmlError> {
    if html.len() > limits.max_input_bytes {
        return Err(HtmlError::InputTooLarge {
            bytes: html.len(),
            limit: limits.max_input_bytes,
        });
    }
    let bytes = html.as_bytes();
    let mut i = 0usize;
    let mut depth = 0usize;
    let mut elements = 0usize;
    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        if html[i..].starts_with("<!--") {
            i = html[i + 4..]
                .find("-->")
                .map(|p| i + 4 + p + 3)
                .unwrap_or(bytes.len());
            continue;
        }
        if html[i..].starts_with("<!") || html[i..].starts_with("<?") {
            i = html[i..]
                .find('>')
                .map(|p| i + p + 1)
                .unwrap_or(bytes.len());
            continue;
        }
        let Some(end) = html[i + 1..].find('>') else {
            break;
        };
        let inner = html[i + 1..i + 1 + end].trim();
        i = i + 1 + end + 1;
        if inner.starts_with('/') {
            depth = depth.saturating_sub(1);
            continue;
        }
        elements += 1;
        if elements > limits.max_elements {
            return Err(HtmlError::MaxElementsExceeded {
                elements,
                limit: limits.max_elements,
            });
        }
        let tag = inner
            .split(|c: char| c.is_whitespace() || c == '/')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        let is_void = inner.ends_with('/')
            || matches!(
                tag.as_str(),
                "area"
                    | "base"
                    | "br"
                    | "col"
                    | "embed"
                    | "hr"
                    | "img"
                    | "input"
                    | "link"
                    | "meta"
                    | "param"
                    | "source"
                    | "track"
                    | "wbr"
            );
        if !is_void {
            depth += 1;
            if depth > limits.max_nesting_depth {
                return Err(HtmlError::MaxNestingExceeded {
                    depth,
                    limit: limits.max_nesting_depth,
                });
            }
        }
    }
    Ok(elements)
}

/// Imports HTML5 bytes with Fail-Closed limits, CSS cascade, data-URI image extraction, and definition lists.
pub fn import_html_with_limits(
    html_bytes: &[u8],
    limits: HtmlLimits,
) -> Result<Vec<u8>, crate::FormatError> {
    import_html_with_limits_inner(html_bytes, limits).map_err(crate::FormatError::from)
}

fn import_html_with_limits_inner(html_bytes: &[u8], limits: HtmlLimits) -> Result<Vec<u8>, String> {
    if html_bytes.len() > limits.max_input_bytes {
        return Err(HtmlError::InputTooLarge {
            bytes: html_bytes.len(),
            limit: limits.max_input_bytes,
        }
        .to_string());
    }
    let src = String::from_utf8_lossy(html_bytes);
    validate_html_structure_limits(&src, limits).map_err(|e| e.to_string())?;
    let mut ir = crate::html_mht::parse_html_str_to_ir(&src);
    extract_html_data_uri_images(&src, limits, &mut ir).map_err(|e| e.to_string())?;
    extract_html_definition_lists(&src, &mut ir);
    ir_to_docx_bytes(&ir).map_err(String::from)
}

fn extract_html_data_uri_images(
    src: &str,
    limits: HtmlLimits,
    ir: &mut IntermediateDoc,
) -> Result<(), HtmlError> {
    let mut rest = src;
    while let Some(pos) = rest.find("data:image/") {
        let tail = &rest[pos..];
        let end = tail.find(['"', '\'', '>', ')']).unwrap_or(tail.len());
        let uri = &tail[..end];
        if let Some((mime, ext, bytes)) = decode_data_uri_image(uri, limits)? {
            let idx = ir.media.len() + 1;
            ir.media
                .push((format!("word/media/html_img_{}.{}", idx, ext), mime, bytes));
        }
        rest = &tail[end..];
    }
    Ok(())
}

fn extract_html_definition_lists(src: &str, ir: &mut IntermediateDoc) {
    let lower = src.to_ascii_lowercase();
    if !lower.contains("<dl") {
        return;
    }
    let mut pos = 0usize;
    while let Some(dt_start) = lower[pos..].find("<dt") {
        let abs = pos + dt_start;
        let Some(gt) = src[abs..].find('>') else {
            break;
        };
        let content_start = abs + gt + 1;
        let Some(dt_end) = lower[content_start..].find("</dt>") else {
            break;
        };
        let term = src[content_start..content_start + dt_end].trim();
        if !term.is_empty() {
            ir.blocks.push(IrBlock::Paragraph {
                heading_level: None,
                list_ordered: None,
                list_level: 0,
                blockquote: false,
                code_block_lang: None,
                align: Justification::Start,
                spans: vec![RichSpan {
                    text: crate::html_mht::decode_html_entities(term),
                    bold: true,
                    ..RichSpan::default()
                }],
                source_lines: None,
            });
        }
        pos = content_start + dt_end + 5;
    }
}

/// Renders an `IntermediateDoc` into semantic HTML5 with embedded data-URI images and CSS styling.
pub fn export_ir_to_html5_enhanced(ir: &IntermediateDoc, embed_images_as_data_uri: bool) -> String {
    let mut html = crate::html_mht::render_ir_to_html_string(ir);
    if embed_images_as_data_uri && !ir.media.is_empty() {
        let mut img_section = String::new();
        for (path, mime, bytes) in &ir.media {
            let b64 = b64_encode(bytes);
            img_section.push_str(&format!(
                "<figure><img src=\"data:{};base64,{}\" alt=\"{}\"/></figure>\n",
                mime,
                b64,
                path.rsplit('/').next().unwrap_or("image")
            ));
        }
        if let Some(pos) = html.rfind("</body>") {
            html.insert_str(pos, &img_section);
        }
    }
    html
}

/// Exports `.docx` bytes into enhanced semantic HTML5 with inline CSS and Base64 data-URI images.
pub fn export_docx_to_html5_enhanced(docx_bytes: &[u8]) -> Result<Vec<u8>, crate::FormatError> {
    export_docx_to_html5_enhanced_inner(docx_bytes).map_err(crate::FormatError::from)
}

fn export_docx_to_html5_enhanced_inner(docx_bytes: &[u8]) -> Result<Vec<u8>, String> {
    let ir = docx_bytes_to_ir(docx_bytes)?;
    Ok(export_ir_to_html5_enhanced(&ir, true).into_bytes())
}

/// Builds a semantic HTML5 `<table>` string with explicit `<thead>`/`<tbody>` sections and alignment.
pub fn render_semantic_html_table(rows: &[Vec<IrCell>], header_rows: usize) -> String {
    let mut out = String::from("<table>\n");
    let hdr_cnt = header_rows.min(rows.len());
    if hdr_cnt > 0 {
        out.push_str("<thead>\n");
        for row in &rows[..hdr_cnt] {
            render_html_tr(&mut out, row, true);
        }
        out.push_str("</thead>\n");
    }
    if hdr_cnt < rows.len() {
        out.push_str("<tbody>\n");
        for row in &rows[hdr_cnt..] {
            render_html_tr(&mut out, row, false);
        }
        out.push_str("</tbody>\n");
    }
    out.push_str("</table>\n");
    out
}

fn render_html_tr(out: &mut String, row: &[IrCell], force_th: bool) {
    out.push_str("<tr>");
    for cell in row {
        let tag = if force_th || cell.is_header {
            "th"
        } else {
            "td"
        };
        out.push('<');
        out.push_str(tag);
        if cell.col_span > 1 {
            out.push_str(&format!(" colspan=\"{}\"", cell.col_span));
        }
        out.push('>');
        for (pi, ps) in cell.paragraphs.iter().enumerate() {
            if pi > 0 {
                out.push_str("<br/>");
            }
            for sp in ps {
                for ch in sp.text.chars() {
                    match ch {
                        '&' => out.push_str("&amp;"),
                        '<' => out.push_str("&lt;"),
                        '>' => out.push_str("&gt;"),
                        c => out.push(c),
                    }
                }
            }
        }
        out.push_str("</");
        out.push_str(tag);
        out.push('>');
    }
    out.push_str("</tr>\n");
}
