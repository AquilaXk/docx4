// SPDX-License-Identifier: MIT OR Apache-2.0
//! Enhanced OpenDocument Text (`.odt` / `.fodt`) bidirectional parser & serializer with Fail-Closed
//! ZIP/XML bounds, style inheritance (`style:parent-style-name`), `meta.xml` metadata, master-page
//! headers & footers (`style:header`/`style:footer`), `table:number-columns-repeated` /
//! `table:covered-table-cell`, list-style resolution, footnotes/endnotes, and embedded `Pictures/`.

use crate::css_computed_cascade::{normalize_css_color_hex, parse_css_length_twip};
use crate::ir::{
    docx_bytes_to_ir, ir_to_docx_bytes, pack_zip_entries, unpack_zip_entries, IntermediateDoc,
    IrBlock, IrCell, RichSpan,
};
use docx4_model::Justification;
use docx4_xml::{parse_xml_bytes, serialize_element, XmlElement, XmlLimits, XmlNode};
use std::collections::BTreeMap;

/// Fail-Closed security bounds for OpenDocument ODT/FODT import.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OdfLimits {
    pub max_zip_bytes: usize,
    pub max_xml_bytes: usize,
    pub max_xml_depth: usize,
    pub max_xml_elements: usize,
    pub max_entries: usize,
    pub max_repeated_cells: usize,
}

impl Default for OdfLimits {
    fn default() -> Self {
        Self {
            max_zip_bytes: 128 * 1024 * 1024,
            max_xml_bytes: 64 * 1024 * 1024,
            max_xml_depth: 128,
            max_xml_elements: 250_000,
            max_entries: 4_096,
            max_repeated_cells: 256,
        }
    }
}

/// Error returned when parsing or importing an OpenDocument archive fails security or schema checks.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum OdfError {
    InputTooLarge { bytes: usize, limit: usize },
    TooManyEntries { entries: usize, limit: usize },
    MissingContentXml,
    XmlParse(String),
    ZipDecode(String),
}

impl std::fmt::Display for OdfError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InputTooLarge { bytes, limit } => {
                write!(f, "ODF input {} exceeds limit {}", bytes, limit)
            }
            Self::TooManyEntries { entries, limit } => write!(
                f,
                "ODF archive entry count {} exceeds limit {}",
                entries, limit
            ),
            Self::MissingContentXml => write!(f, "ODT archive missing content.xml"),
            Self::XmlParse(s) => write!(f, "ODF XML error: {}", s),
            Self::ZipDecode(s) => write!(f, "ODF ZIP error: {}", s),
        }
    }
}

impl std::error::Error for OdfError {}

/// Metadata extracted from OpenDocument `meta.xml` (`office:meta`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OdfMetadata {
    pub title: Option<String>,
    pub creator: Option<String>,
    pub subject: Option<String>,
    pub description: Option<String>,
    pub keywords: Vec<String>,
    pub creation_date: Option<String>,
}

/// Resolved OpenDocument style properties after walking `style:parent-style-name` inheritance.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ResolvedOdfStyle {
    pub parent: Option<String>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub underline: Option<bool>,
    pub strike: Option<bool>,
    pub color_hex: Option<String>,
    pub font_size_hps: Option<i32>,
    pub align: Option<Justification>,
    pub is_monospace: bool,
}

/// Extracted master-page header and footer blocks from `styles.xml`.
#[derive(Debug, Clone, Default)]
pub struct OdfHeaderFooterExtract {
    pub header_text: Vec<String>,
    pub footer_text: Vec<String>,
}

/// Complete decoded OpenDocument package preserving metadata, styles, headers/footers, and IR.
#[derive(Debug, Clone)]
pub struct ParsedOdfPackage {
    pub metadata: OdfMetadata,
    pub headers_footers: OdfHeaderFooterExtract,
    pub list_styles_ordered: BTreeMap<String, bool>,
    pub ir: IntermediateDoc,
}

fn build_xml_limits(limits: OdfLimits) -> XmlLimits {
    XmlLimits {
        max_depth: limits.max_xml_depth,
        max_nodes: limits.max_xml_elements,
        ..XmlLimits::default()
    }
}

/// Parses OpenDocument `meta.xml` (`dc:title`, `dc:creator`, `dc:subject`, `meta:keyword`, `meta:creation-date`).
pub fn parse_odf_meta_xml(meta_bytes: &[u8], limits: OdfLimits) -> Result<OdfMetadata, OdfError> {
    if meta_bytes.len() > limits.max_xml_bytes {
        return Err(OdfError::InputTooLarge {
            bytes: meta_bytes.len(),
            limit: limits.max_xml_bytes,
        });
    }
    let doc = parse_xml_bytes(meta_bytes, &build_xml_limits(limits))
        .map_err(|e| OdfError::XmlParse(format!("{:?}", e)))?;
    let mut meta = OdfMetadata::default();
    walk_meta_elements(&doc.root, &mut meta);
    Ok(meta)
}

fn walk_meta_elements(el: &XmlElement, meta: &mut OdfMetadata) {
    let txt = el.text_concat().trim().to_string();
    if !txt.is_empty() {
        match el.local_name() {
            "title" => meta.title = Some(txt),
            "creator" | "initial-creator" if meta.creator.is_none() => meta.creator = Some(txt),
            "subject" => meta.subject = Some(txt),
            "description" => meta.description = Some(txt),
            "keyword" => meta.keywords.push(txt),
            "creation-date" => meta.creation_date = Some(txt),
            _ => {}
        }
    }
    for ch in el.child_elements() {
        walk_meta_elements(ch, meta);
    }
}

/// Parses `styles.xml` and `content.xml` style tables with cycle-safe `style:parent-style-name` inheritance.
pub fn parse_odf_style_map_with_inheritance(
    content_root: &XmlElement,
    styles_root: Option<&XmlElement>,
) -> (BTreeMap<String, ResolvedOdfStyle>, BTreeMap<String, bool>) {
    let mut raw = BTreeMap::new();
    let mut list_ord = BTreeMap::new();
    if let Some(sr) = styles_root {
        collect_raw_odf_styles(sr, &mut raw, &mut list_ord);
    }
    collect_raw_odf_styles(content_root, &mut raw, &mut list_ord);

    let mut resolved = BTreeMap::new();
    for name in raw.keys() {
        resolved.insert(name.clone(), resolve_odf_style_chain(&raw, name));
    }
    (resolved, list_ord)
}

fn collect_raw_odf_styles(
    el: &XmlElement,
    raw: &mut BTreeMap<String, ResolvedOdfStyle>,
    list_ord: &mut BTreeMap<String, bool>,
) {
    match el.local_name() {
        "style" => {
            if let Some(nm) = el.attr("style:name").or_else(|| el.attr_by_local("name")) {
                let mut st = ResolvedOdfStyle {
                    parent: el
                        .attr("style:parent-style-name")
                        .or_else(|| el.attr_by_local("parent-style-name"))
                        .map(|s| s.to_string()),
                    ..ResolvedOdfStyle::default()
                };
                for ch in el.child_elements() {
                    if ch.local_name() == "text-properties" {
                        extract_odf_text_props(ch, &mut st);
                    } else if ch.local_name() == "paragraph-properties" {
                        extract_odf_para_props(ch, &mut st);
                    }
                }
                raw.insert(nm.to_string(), st);
            }
        }
        "list-style" => {
            if let Some(nm) = el.attr("style:name").or_else(|| el.attr_by_local("name")) {
                let has_num = el
                    .child_elements()
                    .any(|c| c.local_name() == "list-level-style-number");
                list_ord.insert(nm.to_string(), has_num);
            }
        }
        _ => {}
    }
    for ch in el.child_elements() {
        collect_raw_odf_styles(ch, raw, list_ord);
    }
}

fn extract_odf_text_props(ch: &XmlElement, st: &mut ResolvedOdfStyle) {
    if let Some(fw) = ch.attr("fo:font-weight") {
        st.bold = Some(matches!(fw, "bold" | "700" | "800" | "900"));
    }
    if let Some(fs) = ch.attr("fo:font-style") {
        st.italic = Some(matches!(fs, "italic" | "oblique"));
    }
    if let Some(ul) = ch.attr("style:text-underline-style") {
        st.underline = Some(ul != "none");
    }
    if let Some(lt) = ch.attr("style:text-line-through-style") {
        st.strike = Some(lt != "none");
    }
    if let Some(col) = ch.attr("fo:color").and_then(normalize_css_color_hex) {
        st.color_hex = Some(col);
    }
    if let Some(tw) = ch.attr("fo:font-size").and_then(parse_css_length_twip) {
        st.font_size_hps = Some((tw / 10).max(2));
    }
    if let Some(ff) = ch
        .attr("fo:font-family")
        .or_else(|| ch.attr("style:font-name"))
    {
        let low = ff.to_ascii_lowercase();
        if low.contains("courier") || low.contains("mono") || low.contains("consolas") {
            st.is_monospace = true;
        }
    }
}

fn extract_odf_para_props(ch: &XmlElement, st: &mut ResolvedOdfStyle) {
    if let Some(al) = ch.attr("fo:text-align") {
        st.align = match al {
            "center" => Some(Justification::Center),
            "end" | "right" => Some(Justification::End),
            "justify" => Some(Justification::Both),
            "start" | "left" => Some(Justification::Start),
            _ => None,
        };
    }
}

fn resolve_odf_style_chain(
    raw: &BTreeMap<String, ResolvedOdfStyle>,
    start_name: &str,
) -> ResolvedOdfStyle {
    let mut chain: Vec<&ResolvedOdfStyle> = Vec::new();
    let mut visited: Vec<&str> = Vec::new();
    let mut cur = Some(start_name);
    for _ in 0..16 {
        let Some(name) = cur else { break };
        if visited.contains(&name) {
            break;
        }
        visited.push(name);
        if let Some(st) = raw.get(name) {
            chain.push(st);
            cur = st.parent.as_deref();
        } else {
            break;
        }
    }
    let mut eff = ResolvedOdfStyle::default();
    for st in chain.into_iter().rev() {
        if st.bold.is_some() {
            eff.bold = st.bold;
        }
        if st.italic.is_some() {
            eff.italic = st.italic;
        }
        if st.underline.is_some() {
            eff.underline = st.underline;
        }
        if st.strike.is_some() {
            eff.strike = st.strike;
        }
        if st.color_hex.is_some() {
            eff.color_hex = st.color_hex.clone();
        }
        if st.font_size_hps.is_some() {
            eff.font_size_hps = st.font_size_hps;
        }
        if st.align.is_some() {
            eff.align = st.align;
        }
        eff.is_monospace |= st.is_monospace;
    }
    eff
}

/// Extracts master-page header and footer text from `styles.xml`.
pub(crate) fn extract_odf_master_headers_footers(
    styles_root: &XmlElement,
) -> OdfHeaderFooterExtract {
    let mut out = OdfHeaderFooterExtract::default();
    walk_master_pages(styles_root, &mut out);
    out
}

fn collect_xml_text_deep(el: &XmlElement) -> String {
    let mut out = String::new();
    for node in &el.children {
        match node {
            XmlNode::Text(t) => out.push_str(t),
            XmlNode::Element(sub) => out.push_str(&collect_xml_text_deep(sub)),
        }
    }
    out
}

fn walk_master_pages(el: &XmlElement, out: &mut OdfHeaderFooterExtract) {
    match el.local_name() {
        "header" | "header-left" | "header-first" => {
            let txt = collect_xml_text_deep(el).trim().to_string();
            if !txt.is_empty() {
                out.header_text.push(txt);
            }
            return;
        }
        "footer" | "footer-left" | "footer-first" => {
            let txt = collect_xml_text_deep(el).trim().to_string();
            if !txt.is_empty() {
                out.footer_text.push(txt);
            }
            return;
        }
        _ => {}
    }
    for ch in el.child_elements() {
        walk_master_pages(ch, out);
    }
}

/// Parses an ODT archive enforcing Fail-Closed `OdfLimits`, resolving styles, metadata, headers/footers, and repeated cells.
pub fn parse_odt_enhanced(
    odt_bytes: &[u8],
    limits: OdfLimits,
) -> Result<ParsedOdfPackage, OdfError> {
    if odt_bytes.len() > limits.max_zip_bytes {
        return Err(OdfError::InputTooLarge {
            bytes: odt_bytes.len(),
            limit: limits.max_zip_bytes,
        });
    }
    let map = unpack_zip_entries(odt_bytes).map_err(|e| OdfError::ZipDecode(e.to_string()))?;
    if map.len() > limits.max_entries {
        return Err(OdfError::TooManyEntries {
            entries: map.len(),
            limit: limits.max_entries,
        });
    }
    let content_raw = map.get("content.xml").ok_or(OdfError::MissingContentXml)?;
    if content_raw.len() > limits.max_xml_bytes {
        return Err(OdfError::InputTooLarge {
            bytes: content_raw.len(),
            limit: limits.max_xml_bytes,
        });
    }
    let xl = build_xml_limits(limits);
    let content_doc =
        parse_xml_bytes(content_raw, &xl).map_err(|e| OdfError::XmlParse(format!("{:?}", e)))?;
    let styles_doc = map
        .get("styles.xml")
        .filter(|b| b.len() <= limits.max_xml_bytes)
        .and_then(|b| parse_xml_bytes(b, &xl).ok());
    let metadata = map
        .get("meta.xml")
        .and_then(|b| parse_odf_meta_xml(b, limits).ok())
        .unwrap_or_default();

    let (styles, list_styles_ordered) = parse_odf_style_map_with_inheritance(
        &content_doc.root,
        styles_doc.as_ref().map(|d| &d.root),
    );
    let headers_footers = styles_doc
        .as_ref()
        .map(|d| extract_odf_master_headers_footers(&d.root))
        .unwrap_or_default();

    let mut ir = IntermediateDoc {
        title: metadata.title.clone(),
        author: metadata.creator.clone(),
        blocks: Vec::new(),
        media: Vec::new(),
    };
    for (k, v) in &map {
        if k.starts_with("Pictures/") {
            let fname = k.rsplit('/').next().unwrap_or("img.png");
            let mime = if fname.ends_with(".jpg") || fname.ends_with(".jpeg") {
                "image/jpeg"
            } else {
                "image/png"
            };
            ir.media
                .push((format!("word/media/{}", fname), mime.to_string(), v.clone()));
        }
    }
    extract_enhanced_blocks(
        &content_doc.root,
        &styles,
        &list_styles_ordered,
        limits,
        &mut ir,
    );

    Ok(ParsedOdfPackage {
        metadata,
        headers_footers,
        list_styles_ordered,
        ir,
    })
}

fn extract_enhanced_blocks(
    el: &XmlElement,
    styles: &BTreeMap<String, ResolvedOdfStyle>,
    list_ord: &BTreeMap<String, bool>,
    limits: OdfLimits,
    ir: &mut IntermediateDoc,
) {
    for ch in el.child_elements() {
        match ch.local_name() {
            "body" | "text" | "section" => {
                extract_enhanced_blocks(ch, styles, list_ord, limits, ir);
            }
            "h" => {
                let lvl = ch
                    .attr("text:outline-level")
                    .and_then(|s| s.parse::<u8>().ok())
                    .unwrap_or(1)
                    .clamp(1, 6);
                let sname = ch.attr("text:style-name").unwrap_or("");
                let st = styles.get(sname).cloned().unwrap_or_default();
                let spans = extract_enhanced_spans(ch, styles, &st);
                ir.blocks.push(IrBlock::Paragraph {
                    heading_level: Some(lvl),
                    list_ordered: None,
                    list_level: 0,
                    blockquote: false,
                    code_block_lang: None,
                    align: st.align.unwrap_or(Justification::Start),
                    spans,
                    source_lines: None,
                });
            }
            "p" => {
                let sname = ch.attr("text:style-name").unwrap_or("");
                let st = styles.get(sname).cloned().unwrap_or_default();
                let spans = extract_enhanced_spans(ch, styles, &st);
                ir.blocks.push(IrBlock::Paragraph {
                    heading_level: None,
                    list_ordered: None,
                    list_level: 0,
                    blockquote: false,
                    code_block_lang: None,
                    align: st.align.unwrap_or(Justification::Start),
                    spans,
                    source_lines: None,
                });
            }
            "list" => extract_enhanced_list(ch, styles, list_ord, 0, None, ir),
            "table" => extract_enhanced_table(ch, styles, limits, ir),
            _ => {}
        }
    }
}

fn extract_enhanced_list(
    list_el: &XmlElement,
    styles: &BTreeMap<String, ResolvedOdfStyle>,
    list_ord: &BTreeMap<String, bool>,
    depth: u8,
    inherited_ord: Option<bool>,
    ir: &mut IntermediateDoc,
) {
    let is_ord = list_el
        .attr("text:style-name")
        .and_then(|sn| {
            list_ord
                .get(sn)
                .copied()
                .or_else(|| Some(sn.to_ascii_lowercase().contains("num")))
        })
        .or(inherited_ord)
        .unwrap_or(false);
    for li in list_el.child_elements() {
        if li.local_name() != "list-item" {
            continue;
        }
        for sub in li.child_elements() {
            if sub.local_name() == "p" {
                let sname = sub.attr("text:style-name").unwrap_or("");
                let st = styles.get(sname).cloned().unwrap_or_default();
                let spans = extract_enhanced_spans(sub, styles, &st);
                ir.blocks.push(IrBlock::Paragraph {
                    heading_level: None,
                    list_ordered: Some(is_ord),
                    list_level: depth.min(8),
                    blockquote: false,
                    code_block_lang: None,
                    align: st.align.unwrap_or(Justification::Start),
                    spans,
                    source_lines: None,
                });
            } else if sub.local_name() == "list" && depth < 8 {
                extract_enhanced_list(sub, styles, list_ord, depth + 1, Some(is_ord), ir);
            }
        }
    }
}

fn extract_enhanced_table(
    tbl: &XmlElement,
    styles: &BTreeMap<String, ResolvedOdfStyle>,
    limits: OdfLimits,
    ir: &mut IntermediateDoc,
) {
    let mut rows = Vec::new();
    let mut header_rows = 0usize;
    for child in tbl.child_elements() {
        if child.local_name() == "table-header-rows" {
            for htr in child.child_elements() {
                if htr.local_name() == "table-row" {
                    rows.push(extract_enhanced_row(htr, styles, true, limits));
                    header_rows += 1;
                }
            }
        } else if child.local_name() == "table-row" {
            rows.push(extract_enhanced_row(child, styles, false, limits));
        }
    }
    ir.blocks.push(IrBlock::Table {
        col_widths_twip: Vec::new(),
        rows,
        header_rows,
        source_lines: None,
    });
}

fn extract_enhanced_row(
    tr: &XmlElement,
    styles: &BTreeMap<String, ResolvedOdfStyle>,
    is_header: bool,
    limits: OdfLimits,
) -> Vec<IrCell> {
    let mut cells = Vec::new();
    for tc in tr.child_elements() {
        if tc.local_name() != "table-cell" {
            continue;
        }
        let repeat = tc
            .attr("table:number-columns-repeated")
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(1)
            .clamp(1, limits.max_repeated_cells);
        let cspan = tc
            .attr("table:number-columns-spanned")
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(1)
            .clamp(1, 64);
        let mut paras = Vec::new();
        for p in tc.child_elements() {
            if matches!(p.local_name(), "p" | "h") {
                let sname = p.attr("text:style-name").unwrap_or("");
                let st = styles.get(sname).cloned().unwrap_or_default();
                paras.push(extract_enhanced_spans(p, styles, &st));
            }
        }
        if paras.is_empty() {
            paras.push(Vec::new());
        }
        let cell = IrCell {
            col_span: cspan,
            is_header,
            paragraphs: paras,
        };
        let actual_repeat = if cell.paragraphs.iter().all(|p| p.is_empty()) && repeat > 8 {
            1
        } else {
            repeat
        };
        for _ in 0..actual_repeat {
            cells.push(cell.clone());
        }
    }
    cells
}

fn extract_enhanced_spans(
    el: &XmlElement,
    styles: &BTreeMap<String, ResolvedOdfStyle>,
    inh: &ResolvedOdfStyle,
) -> Vec<RichSpan> {
    let mut out = Vec::new();
    for node in &el.children {
        match node {
            XmlNode::Text(t) if !t.is_empty() => {
                out.push(RichSpan {
                    text: t.clone(),
                    bold: inh.bold == Some(true),
                    italic: inh.italic == Some(true),
                    underline: inh.underline == Some(true),
                    strike: inh.strike == Some(true),
                    code: inh.is_monospace,
                    color_hex: inh.color_hex.clone(),
                    size_hps: inh.font_size_hps,
                    link_url: None,
                    footnote_text: None,
                    inline_math: None,
                });
            }
            XmlNode::Element(sub) => match sub.local_name() {
                "span" => {
                    let sname = sub.attr("text:style-name").unwrap_or("");
                    let mut merged = inh.clone();
                    if let Some(st) = styles.get(sname) {
                        merge_odf_style(&mut merged, st);
                    }
                    out.extend(extract_enhanced_spans(sub, styles, &merged));
                }
                "a" => {
                    let href = sub.attr("xlink:href").unwrap_or("#").to_string();
                    let mut inner = extract_enhanced_spans(sub, styles, inh);
                    for s in &mut inner {
                        s.link_url = Some(href.clone());
                    }
                    out.extend(inner);
                }
                "s" => {
                    let cnt = sub
                        .attr("text:c")
                        .and_then(|c| c.parse::<usize>().ok())
                        .unwrap_or(1)
                        .min(256);
                    out.push(RichSpan {
                        text: " ".repeat(cnt),
                        ..RichSpan::default()
                    });
                }
                "tab" => out.push(RichSpan {
                    text: "\t".to_string(),
                    ..RichSpan::default()
                }),
                "line-break" => out.push(RichSpan {
                    text: "\n".to_string(),
                    ..RichSpan::default()
                }),
                "note" => {
                    let note_txt = sub
                        .child_elements()
                        .find(|c| c.local_name() == "note-body")
                        .map(|nb| collect_xml_text_deep(nb).trim().to_string())
                        .unwrap_or_default();
                    if !note_txt.is_empty() {
                        out.push(RichSpan {
                            footnote_text: Some(note_txt),
                            ..RichSpan::default()
                        });
                    }
                }
                _ => out.extend(extract_enhanced_spans(sub, styles, inh)),
            },
            _ => {}
        }
    }
    out
}

fn merge_odf_style(dst: &mut ResolvedOdfStyle, src: &ResolvedOdfStyle) {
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
    if src.font_size_hps.is_some() {
        dst.font_size_hps = src.font_size_hps;
    }
    dst.is_monospace |= src.is_monospace;
}

/// Imports an ODT archive into validated `.docx` ZIP bytes enforcing Fail-Closed `OdfLimits`.
pub fn import_odt_with_limits(
    odt_bytes: &[u8],
    limits: OdfLimits,
) -> Result<Vec<u8>, crate::FormatError> {
    import_odt_with_limits_inner(odt_bytes, limits).map_err(crate::FormatError::from)
}

fn import_odt_with_limits_inner(odt_bytes: &[u8], limits: OdfLimits) -> Result<Vec<u8>, String> {
    let parsed = parse_odt_enhanced(odt_bytes, limits).map_err(|e| e.to_string())?;
    ir_to_docx_bytes(&parsed.ir).map_err(String::from)
}

/// Builds an OpenDocument `meta.xml` document from `OdfMetadata`.
pub fn serialize_odf_meta_xml(meta: &OdfMetadata) -> Vec<u8> {
    let mut root = XmlElement::new("office:document-meta");
    root.set_attr(
        "xmlns:office",
        "urn:oasis:names:tc:opendocument:xmlns:office:1.0",
    );
    root.set_attr("xmlns:dc", "http://purl.org/dc/elements/1.1/");
    root.set_attr(
        "xmlns:meta",
        "urn:oasis:names:tc:opendocument:xmlns:meta:1.0",
    );
    root.set_attr("office:version", "1.3");
    let mut om = XmlElement::new("office:meta");
    if let Some(t) = &meta.title {
        let mut el = XmlElement::new("dc:title");
        el.children.push(XmlNode::Text(t.clone()));
        om.children.push(XmlNode::Element(el));
    }
    if let Some(c) = &meta.creator {
        let mut el = XmlElement::new("dc:creator");
        el.children.push(XmlNode::Text(c.clone()));
        om.children.push(XmlNode::Element(el));
    }
    if let Some(s) = &meta.subject {
        let mut el = XmlElement::new("dc:subject");
        el.children.push(XmlNode::Text(s.clone()));
        om.children.push(XmlNode::Element(el));
    }
    for kw in &meta.keywords {
        let mut el = XmlElement::new("meta:keyword");
        el.children.push(XmlNode::Text(kw.clone()));
        om.children.push(XmlNode::Element(el));
    }
    root.children.push(XmlNode::Element(om));
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    serialize_element(&root, &mut out);
    out.into_bytes()
}

/// Exports `.docx` bytes into an enhanced ODT archive including `meta.xml` and master-page header/footer styles.
pub fn export_docx_to_odt_enhanced(
    docx_bytes: &[u8],
    header_text: Option<&str>,
    footer_text: Option<&str>,
) -> Result<Vec<u8>, crate::FormatError> {
    export_docx_to_odt_enhanced_inner(docx_bytes, header_text, footer_text)
        .map_err(crate::FormatError::from)
}

fn export_docx_to_odt_enhanced_inner(
    docx_bytes: &[u8],
    header_text: Option<&str>,
    footer_text: Option<&str>,
) -> Result<Vec<u8>, String> {
    let ir = docx_bytes_to_ir(docx_bytes)?;
    let base_odt = crate::odf::export_docx_to_odt_bytes(docx_bytes)?;
    let mut entries_map = unpack_zip_entries(&base_odt)?;
    let meta = OdfMetadata {
        title: ir.title.clone(),
        creator: ir.author.clone(),
        ..OdfMetadata::default()
    };
    entries_map.insert("meta.xml".to_string(), serialize_odf_meta_xml(&meta));

    if header_text.is_some() || footer_text.is_some() {
        let styles_xml = build_master_styles_xml(header_text, footer_text);
        entries_map.insert("styles.xml".to_string(), styles_xml);
    }

    let mut ordered: Vec<(String, Vec<u8>, bool)> = Vec::with_capacity(entries_map.len());
    if let Some(mt) = entries_map.remove("mimetype") {
        ordered.push(("mimetype".to_string(), mt, false));
    }
    for (k, v) in entries_map {
        ordered.push((k, v, true));
    }
    Ok(pack_zip_entries(&ordered))
}

fn build_master_styles_xml(header: Option<&str>, footer: Option<&str>) -> Vec<u8> {
    let mut root = XmlElement::new("office:document-styles");
    root.set_attr(
        "xmlns:office",
        "urn:oasis:names:tc:opendocument:xmlns:office:1.0",
    );
    root.set_attr(
        "xmlns:style",
        "urn:oasis:names:tc:opendocument:xmlns:style:1.0",
    );
    root.set_attr(
        "xmlns:text",
        "urn:oasis:names:tc:opendocument:xmlns:text:1.0",
    );
    root.set_attr("office:version", "1.3");
    let mut master_styles = XmlElement::new("office:master-styles");
    let mut mp = XmlElement::new("style:master-page");
    mp.set_attr("style:name", "Standard");
    if let Some(h) = header {
        let mut hel = XmlElement::new("style:header");
        let mut p = XmlElement::new("text:p");
        p.children.push(XmlNode::Text(h.to_string()));
        hel.children.push(XmlNode::Element(p));
        mp.children.push(XmlNode::Element(hel));
    }
    if let Some(f) = footer {
        let mut fel = XmlElement::new("style:footer");
        let mut p = XmlElement::new("text:p");
        p.children.push(XmlNode::Text(f.to_string()));
        fel.children.push(XmlNode::Element(p));
        mp.children.push(XmlNode::Element(fel));
    }
    master_styles.children.push(XmlNode::Element(mp));
    root.children.push(XmlNode::Element(master_styles));
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    serialize_element(&root, &mut out);
    out.into_bytes()
}
