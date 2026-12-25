// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::ir::{docx_bytes_to_ir, ir_to_docx_bytes, IntermediateDoc, IrBlock, IrCell, RichSpan};
use crate::ir::{pack_zip_entries, unpack_zip_entries};
use docx4_crypto::{
    b64_decode, b64_encode, odf_aes256_decrypt_entry, odf_aes256_encrypt_entry,
    OdfEncryptedEntryMeta,
};
use docx4_model::Justification;
use docx4_omml::{format_omml_to_mathml, parse_mathml_element};
use docx4_xml::{parse_xml_bytes, serialize_element, XmlElement, XmlLimits, XmlNode};
use std::collections::BTreeMap;

pub fn export_docx_to_odt_bytes(docx_bytes: &[u8]) -> Result<Vec<u8>, crate::FormatError> {
    export_docx_to_odt_bytes_inner(docx_bytes).map_err(crate::FormatError::from)
}

fn export_docx_to_odt_bytes_inner(docx_bytes: &[u8]) -> Result<Vec<u8>, String> {
    let ir = docx_bytes_to_ir(docx_bytes)?;
    ir_to_odt_zip(&ir, None)
}

pub fn export_docx_to_encrypted_odt_bytes(
    docx_bytes: &[u8],
    password: &str,
) -> Result<Vec<u8>, crate::FormatError> {
    export_docx_to_encrypted_odt_bytes_inner(docx_bytes, password).map_err(crate::FormatError::from)
}

fn export_docx_to_encrypted_odt_bytes_inner(
    docx_bytes: &[u8],
    password: &str,
) -> Result<Vec<u8>, String> {
    let ir = docx_bytes_to_ir(docx_bytes)?;
    ir_to_odt_zip(&ir, Some(password))
}

pub fn export_docx_to_fodt_xml(docx_bytes: &[u8]) -> Result<Vec<u8>, crate::FormatError> {
    export_docx_to_fodt_xml_inner(docx_bytes).map_err(crate::FormatError::from)
}

fn export_docx_to_fodt_xml_inner(docx_bytes: &[u8]) -> Result<Vec<u8>, String> {
    let ir = docx_bytes_to_ir(docx_bytes)?;
    let (styles_inner, body_el) = build_odf_styles_and_body(&ir);
    let mut root = XmlElement::new("office:document");
    for (k, v) in odf_common_namespaces() {
        root.attrs.push((k.to_string(), v.to_string()));
    }
    root.attrs.push((
        "office:mimetype".to_string(),
        "application/vnd.oasis.opendocument.text".to_string(),
    ));
    root.attrs
        .push(("office:version".to_string(), "1.3".to_string()));
    root.children.push(XmlNode::Element(styles_inner));
    root.children.push(XmlNode::Element(body_el));
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    serialize_element(&root, &mut out);
    Ok(out.into_bytes())
}

pub fn import_odt_bytes_to_docx(
    odt_bytes: &[u8],
    password: Option<&str>,
) -> Result<Vec<u8>, crate::FormatError> {
    import_odt_bytes_to_docx_inner(odt_bytes, password).map_err(crate::FormatError::from)
}

fn import_odt_bytes_to_docx_inner(
    odt_bytes: &[u8],
    password: Option<&str>,
) -> Result<Vec<u8>, String> {
    let map = unpack_zip_entries(odt_bytes)?;

    let enc_metas = if let Some(man_bytes) = map.get("META-INF/manifest.xml") {
        parse_odf_encryption_manifest(man_bytes)
    } else {
        BTreeMap::new()
    };

    let content_xml = match map.get("content.xml") {
        Some(raw) => {
            if let Some(meta) = enc_metas.get("content.xml") {
                let pw = password.ok_or_else(|| "encrypted ODT requires password".to_string())?;
                odf_aes256_decrypt_entry(raw, pw, meta).map_err(|e| e.to_string())?
            } else {
                raw.clone()
            }
        }
        None => return Err("ODT archive missing content.xml".to_string()),
    };

    let styles_xml = map.get("styles.xml").cloned();
    let doc = parse_xml_bytes(&content_xml, &XmlLimits::default())
        .map_err(|e| format!("ODT content.xml error: {:?}", e))?;
    let style_flags = parse_odf_auto_styles(&doc.root, styles_xml.as_deref());

    let mut ir = IntermediateDoc::default();
    for (k, v) in &map {
        if k.starts_with("Pictures/") {
            let fname = k.rsplit('/').next().unwrap_or("img.png");
            ir.media.push((
                format!("word/media/{}", fname),
                "image/png".to_string(),
                v.clone(),
            ));
        }
    }
    extract_odf_text_blocks(&doc.root, &style_flags, &mut ir);
    ir_to_docx_bytes(&ir).map_err(String::from)
}

pub fn import_fodt_xml_to_docx(fodt_bytes: &[u8]) -> Result<Vec<u8>, crate::FormatError> {
    import_fodt_xml_to_docx_inner(fodt_bytes).map_err(crate::FormatError::from)
}

fn import_fodt_xml_to_docx_inner(fodt_bytes: &[u8]) -> Result<Vec<u8>, String> {
    let doc = parse_xml_bytes(fodt_bytes, &XmlLimits::default())
        .map_err(|e| format!("FODT XML error: {:?}", e))?;
    let style_flags = parse_odf_auto_styles(&doc.root, None);
    let mut ir = IntermediateDoc::default();
    extract_odf_text_blocks(&doc.root, &style_flags, &mut ir);
    ir_to_docx_bytes(&ir).map_err(String::from)
}

fn odf_common_namespaces() -> [(&'static str, &'static str); 9] {
    [
        (
            "xmlns:office",
            "urn:oasis:names:tc:opendocument:xmlns:office:1.0",
        ),
        (
            "xmlns:style",
            "urn:oasis:names:tc:opendocument:xmlns:style:1.0",
        ),
        (
            "xmlns:text",
            "urn:oasis:names:tc:opendocument:xmlns:text:1.0",
        ),
        (
            "xmlns:table",
            "urn:oasis:names:tc:opendocument:xmlns:table:1.0",
        ),
        (
            "xmlns:draw",
            "urn:oasis:names:tc:opendocument:xmlns:drawing:1.0",
        ),
        (
            "xmlns:fo",
            "urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0",
        ),
        ("xmlns:xlink", "http://www.w3.org/1999/xlink"),
        ("xmlns:math", "http://www.w3.org/1998/Math/MathML"),
        ("xmlns:dc", "http://purl.org/dc/elements/1.1/"),
    ]
}

#[derive(Debug, Clone, Copy, Default)]
struct OdfStyleFlags {
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
    align: Option<Justification>,
}

fn parse_odf_auto_styles(
    root: &XmlElement,
    extra_styles: Option<&[u8]>,
) -> BTreeMap<String, OdfStyleFlags> {
    let mut map = BTreeMap::new();
    collect_styles_rec(root, &mut map);
    if let Some(sb) = extra_styles {
        if let Ok(sdoc) = parse_xml_bytes(sb, &XmlLimits::default()) {
            collect_styles_rec(&sdoc.root, &mut map);
        }
    }
    map
}

fn collect_styles_rec(el: &XmlElement, map: &mut BTreeMap<String, OdfStyleFlags>) {
    if el.local_name() == "style" {
        if let Some(nm) = el.attr("style:name").or_else(|| el.attr("name")) {
            let mut fl = OdfStyleFlags::default();
            for ch in el.child_elements() {
                if ch.local_name() == "text-properties" {
                    if matches!(ch.attr("fo:font-weight"), Some("bold" | "700")) {
                        fl.bold = true;
                    }
                    if matches!(ch.attr("fo:font-style"), Some("italic" | "oblique")) {
                        fl.italic = true;
                    }
                    if ch
                        .attr("style:text-underline-style")
                        .map(|v| v != "none")
                        .unwrap_or(false)
                    {
                        fl.underline = true;
                    }
                    if ch
                        .attr("style:text-line-through-style")
                        .map(|v| v != "none")
                        .unwrap_or(false)
                    {
                        fl.strike = true;
                    }
                } else if ch.local_name() == "paragraph-properties" {
                    fl.align = match ch.attr("fo:text-align") {
                        Some("center") => Some(Justification::Center),
                        Some("end" | "right") => Some(Justification::End),
                        Some("justify") => Some(Justification::Both),
                        Some("start" | "left") => Some(Justification::Start),
                        _ => None,
                    };
                }
            }
            map.insert(nm.to_string(), fl);
        }
    }
    for ch in el.child_elements() {
        collect_styles_rec(ch, map);
    }
}

fn extract_odf_text_blocks(
    el: &XmlElement,
    styles: &BTreeMap<String, OdfStyleFlags>,
    ir: &mut IntermediateDoc,
) {
    for ch in el.child_elements() {
        match ch.local_name() {
            "body" | "text" | "section" => extract_odf_text_blocks(ch, styles, ir),
            "h" => {
                let lvl = ch
                    .attr("text:outline-level")
                    .and_then(|s| s.parse::<u8>().ok())
                    .unwrap_or(1)
                    .clamp(1, 6);
                let spans = extract_odf_inline_spans(ch, styles, OdfStyleFlags::default());
                ir.blocks.push(IrBlock::Paragraph {
                    heading_level: Some(lvl),
                    list_ordered: None,
                    list_level: 0,
                    blockquote: false,
                    code_block_lang: None,
                    align: Justification::Start,
                    spans,
                    source_lines: None,
                });
            }
            "p" => {
                let sname = ch.attr("text:style-name").unwrap_or("");
                let fl = styles.get(sname).copied().unwrap_or_default();
                let spans = extract_odf_inline_spans(ch, styles, fl);
                ir.blocks.push(IrBlock::Paragraph {
                    heading_level: None,
                    list_ordered: None,
                    list_level: 0,
                    blockquote: false,
                    code_block_lang: None,
                    align: fl.align.unwrap_or(Justification::Start),
                    spans,
                    source_lines: None,
                });
            }
            "list" => {
                extract_odf_list(ch, styles, 0, ir);
            }
            "table" => {
                let mut rows = Vec::new();
                let mut hdr_cnt = 0usize;
                for tr in ch.child_elements() {
                    if tr.local_name() == "table-header-rows" {
                        for htr in tr.child_elements() {
                            if htr.local_name() == "table-row" {
                                rows.push(extract_odf_row(htr, styles, true));
                                hdr_cnt += 1;
                            }
                        }
                    } else if tr.local_name() == "table-row" {
                        rows.push(extract_odf_row(tr, styles, false));
                    }
                }
                ir.blocks.push(IrBlock::Table {
                    col_widths_twip: Vec::new(),
                    rows,
                    header_rows: hdr_cnt,
                    source_lines: None,
                });
            }
            _ => {}
        }
    }
}

fn extract_odf_list(
    list_el: &XmlElement,
    styles: &BTreeMap<String, OdfStyleFlags>,
    depth: u8,
    ir: &mut IntermediateDoc,
) {
    let is_ord = list_el
        .attr("text:style-name")
        .map(|s| s.to_ascii_lowercase().contains("num") || s.contains('1'))
        .unwrap_or(false);
    for li in list_el.child_elements() {
        if li.local_name() == "list-item" {
            for sub in li.child_elements() {
                if sub.local_name() == "p" {
                    let spans = extract_odf_inline_spans(sub, styles, OdfStyleFlags::default());
                    ir.blocks.push(IrBlock::Paragraph {
                        heading_level: None,
                        list_ordered: Some(is_ord),
                        list_level: depth.min(8),
                        blockquote: false,
                        code_block_lang: None,
                        align: Justification::Start,
                        spans,
                        source_lines: None,
                    });
                } else if sub.local_name() == "list" {
                    extract_odf_list(sub, styles, depth + 1, ir);
                }
            }
        }
    }
}

fn extract_odf_row(
    tr: &XmlElement,
    styles: &BTreeMap<String, OdfStyleFlags>,
    is_hdr: bool,
) -> Vec<IrCell> {
    let mut cells = Vec::new();
    for tc in tr.child_elements() {
        if tc.local_name() == "table-cell" {
            let cspan = tc
                .attr("table:number-columns-spanned")
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(1)
                .max(1);
            let mut paras = Vec::new();
            for p in tc.child_elements() {
                if matches!(p.local_name(), "p" | "h") {
                    paras.push(extract_odf_inline_spans(
                        p,
                        styles,
                        OdfStyleFlags::default(),
                    ));
                }
            }
            if paras.is_empty() {
                paras.push(Vec::new());
            }
            cells.push(IrCell {
                col_span: cspan,
                is_header: is_hdr,
                paragraphs: paras,
            });
        }
    }
    cells
}

fn extract_odf_inline_spans(
    el: &XmlElement,
    styles: &BTreeMap<String, OdfStyleFlags>,
    inh: OdfStyleFlags,
) -> Vec<RichSpan> {
    let mut out = Vec::new();
    for node in &el.children {
        match node {
            XmlNode::Text(t) => {
                if !t.is_empty() {
                    out.push(RichSpan {
                        text: t.clone(),
                        bold: inh.bold,
                        italic: inh.italic,
                        underline: inh.underline,
                        strike: inh.strike,
                        ..RichSpan::default()
                    });
                }
            }
            XmlNode::Element(sub) => match sub.local_name() {
                "span" => {
                    let sname = sub.attr("text:style-name").unwrap_or("");
                    let mut fl = inh;
                    if let Some(sf) = styles.get(sname) {
                        fl.bold |= sf.bold;
                        fl.italic |= sf.italic;
                        fl.underline |= sf.underline;
                        fl.strike |= sf.strike;
                    }
                    out.extend(extract_odf_inline_spans(sub, styles, fl));
                }
                "a" => {
                    let href = sub.attr("xlink:href").unwrap_or("#").to_string();
                    let mut inner = extract_odf_inline_spans(sub, styles, inh);
                    for s in &mut inner {
                        s.link_url = Some(href.clone());
                    }
                    out.extend(inner);
                }
                "s" => {
                    let cnt = sub
                        .attr("text:c")
                        .and_then(|c| c.parse::<usize>().ok())
                        .unwrap_or(1);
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
                    let mut note_txt = String::new();
                    for nc in sub.child_elements() {
                        if nc.local_name() == "note-body" {
                            note_txt = collect_plain(nc);
                        }
                    }
                    out.push(RichSpan {
                        footnote_text: Some(note_txt),
                        ..RichSpan::default()
                    });
                }
                "math" => {
                    let expr = parse_mathml_element(sub);
                    out.push(RichSpan {
                        inline_math: Some(expr),
                        ..RichSpan::default()
                    });
                }
                "object" | "frame" => {
                    for m in sub.child_elements() {
                        if m.local_name() == "math" {
                            out.push(RichSpan {
                                inline_math: Some(parse_mathml_element(m)),
                                ..RichSpan::default()
                            });
                        }
                    }
                }
                _ => out.extend(extract_odf_inline_spans(sub, styles, inh)),
            },
        }
    }
    out
}

fn collect_plain(el: &XmlElement) -> String {
    let mut s = String::new();
    for ch in &el.children {
        match ch {
            XmlNode::Text(t) => s.push_str(t),
            XmlNode::Element(sub) => s.push_str(&collect_plain(sub)),
        }
    }
    s
}

fn build_odf_styles_and_body(ir: &IntermediateDoc) -> (XmlElement, XmlElement) {
    let mut auto_styles = XmlElement::new("office:automatic-styles");
    for (nm, fw, fs, ul, lt) in [
        ("T_B", Some("bold"), None, false, false),
        ("T_I", None, Some("italic"), false, false),
        ("T_BI", Some("bold"), Some("italic"), false, false),
        ("T_U", None, None, true, false),
        ("T_S", None, None, false, true),
    ] {
        let mut st = XmlElement::new("style:style");
        st.attrs.push(("style:name".to_string(), nm.to_string()));
        st.attrs
            .push(("style:family".to_string(), "text".to_string()));
        let mut tp = XmlElement::new("style:text-properties");
        if let Some(w) = fw {
            tp.attrs.push(("fo:font-weight".to_string(), w.to_string()));
        }
        if let Some(i) = fs {
            tp.attrs.push(("fo:font-style".to_string(), i.to_string()));
        }
        if ul {
            tp.attrs.push((
                "style:text-underline-style".to_string(),
                "solid".to_string(),
            ));
        }
        if lt {
            tp.attrs.push((
                "style:text-line-through-style".to_string(),
                "solid".to_string(),
            ));
        }
        st.children.push(XmlNode::Element(tp));
        auto_styles.children.push(XmlNode::Element(st));
    }

    for (pnm, al) in [("P_C", "center"), ("P_R", "end"), ("P_J", "justify")] {
        let mut st = XmlElement::new("style:style");
        st.attrs.push(("style:name".to_string(), pnm.to_string()));
        st.attrs
            .push(("style:family".to_string(), "paragraph".to_string()));
        let mut pp = XmlElement::new("style:paragraph-properties");
        pp.attrs.push(("fo:text-align".to_string(), al.to_string()));
        st.children.push(XmlNode::Element(pp));
        auto_styles.children.push(XmlNode::Element(st));
    }

    let mut body = XmlElement::new("office:body");
    let mut text_el = XmlElement::new("office:text");

    let mut note_counter = 1usize;
    for blk in &ir.blocks {
        match blk {
            IrBlock::Paragraph {
                heading_level,
                list_ordered,
                align,
                spans,
                ..
            } => {
                if let Some(hl) = heading_level {
                    let mut h = XmlElement::new("text:h");
                    h.attrs
                        .push(("text:outline-level".to_string(), hl.to_string()));
                    append_odf_spans(&mut h, spans, &mut note_counter);
                    text_el.children.push(XmlNode::Element(h));
                } else if let Some(ord) = list_ordered {
                    let mut lst = XmlElement::new("text:list");
                    lst.attrs.push((
                        "text:style-name".to_string(),
                        if *ord { "L_Num1" } else { "L_Bul" }.to_string(),
                    ));
                    let mut li = XmlElement::new("text:list-item");
                    let mut p = XmlElement::new("text:p");
                    append_odf_spans(&mut p, spans, &mut note_counter);
                    li.children.push(XmlNode::Element(p));
                    lst.children.push(XmlNode::Element(li));
                    text_el.children.push(XmlNode::Element(lst));
                } else {
                    let mut p = XmlElement::new("text:p");
                    let pst = match align {
                        Justification::Center => Some("P_C"),
                        Justification::End => Some("P_R"),
                        Justification::Both => Some("P_J"),
                        _ => None,
                    };
                    if let Some(sn) = pst {
                        p.attrs
                            .push(("text:style-name".to_string(), sn.to_string()));
                    }
                    append_odf_spans(&mut p, spans, &mut note_counter);
                    text_el.children.push(XmlNode::Element(p));
                }
            }
            IrBlock::Table {
                rows, header_rows, ..
            } => {
                let mut tbl = XmlElement::new("table:table");
                let mut hdr_wrap = XmlElement::new("table:table-header-rows");
                for (ri, r) in rows.iter().enumerate() {
                    let mut tr = XmlElement::new("table:table-row");
                    for c in r {
                        let mut tc = XmlElement::new("table:table-cell");
                        if c.col_span > 1 {
                            tc.attrs.push((
                                "table:number-columns-spanned".to_string(),
                                c.col_span.to_string(),
                            ));
                        }
                        for cp in &c.paragraphs {
                            let mut p = XmlElement::new("text:p");
                            append_odf_spans(&mut p, cp, &mut note_counter);
                            tc.children.push(XmlNode::Element(p));
                        }
                        tr.children.push(XmlNode::Element(tc));
                    }
                    if ri < *header_rows {
                        hdr_wrap.children.push(XmlNode::Element(tr));
                    } else {
                        if ri == *header_rows && *header_rows > 0 {
                            tbl.children.push(XmlNode::Element(hdr_wrap.clone()));
                        }
                        tbl.children.push(XmlNode::Element(tr));
                    }
                }
                if *header_rows >= rows.len() && *header_rows > 0 {
                    tbl.children.push(XmlNode::Element(hdr_wrap));
                }
                text_el.children.push(XmlNode::Element(tbl));
            }
            IrBlock::DisplayMath { expr, .. } => {
                let mut p = XmlElement::new("text:p");
                let mml_str = format_omml_to_mathml(expr, true);
                if let Ok(mdoc) = parse_xml_bytes(mml_str.as_bytes(), &XmlLimits::default()) {
                    p.children.push(XmlNode::Element(mdoc.root));
                }
                text_el.children.push(XmlNode::Element(p));
            }
        }
    }

    body.children.push(XmlNode::Element(text_el));
    (auto_styles, body)
}

fn append_odf_spans(parent: &mut XmlElement, spans: &[RichSpan], note_counter: &mut usize) {
    for sp in spans {
        if let Some(me) = &sp.inline_math {
            let mml_str = format_omml_to_mathml(me, false);
            if let Ok(mdoc) = parse_xml_bytes(mml_str.as_bytes(), &XmlLimits::default()) {
                parent.children.push(XmlNode::Element(mdoc.root));
            }
            continue;
        }
        if !sp.text.is_empty() {
            let style_code = match (sp.bold, sp.italic, sp.underline, sp.strike) {
                (true, true, _, _) => Some("T_BI"),
                (true, false, _, _) => Some("T_B"),
                (false, true, _, _) => Some("T_I"),
                (_, _, true, _) => Some("T_U"),
                (_, _, _, true) => Some("T_S"),
                _ => None,
            };
            let mut leaf = match style_code {
                Some(sc) => {
                    let mut s = XmlElement::new("text:span");
                    s.attrs
                        .push(("text:style-name".to_string(), sc.to_string()));
                    s.children.push(XmlNode::Text(sp.text.clone()));
                    s
                }
                None => {
                    if let Some(url) = &sp.link_url {
                        let mut a = XmlElement::new("text:a");
                        a.attrs
                            .push(("xlink:type".to_string(), "simple".to_string()));
                        a.attrs.push(("xlink:href".to_string(), url.clone()));
                        a.children.push(XmlNode::Text(sp.text.clone()));
                        parent.children.push(XmlNode::Element(a));
                        continue;
                    }
                    parent.children.push(XmlNode::Text(sp.text.clone()));
                    continue;
                }
            };
            if let Some(url) = &sp.link_url {
                let mut a = XmlElement::new("text:a");
                a.attrs
                    .push(("xlink:type".to_string(), "simple".to_string()));
                a.attrs.push(("xlink:href".to_string(), url.clone()));
                a.children.push(XmlNode::Element(leaf));
                leaf = a;
            }
            parent.children.push(XmlNode::Element(leaf));
        }
        if let Some(ftxt) = &sp.footnote_text {
            let nid = *note_counter;
            *note_counter += 1;
            let mut note = XmlElement::new("text:note");
            note.attrs
                .push(("text:id".to_string(), format!("ftn{}", nid)));
            note.attrs
                .push(("text:note-class".to_string(), "footnote".to_string()));
            let mut cit = XmlElement::new("text:note-citation");
            cit.children.push(XmlNode::Text(nid.to_string()));
            let mut nb = XmlElement::new("text:note-body");
            let mut np = XmlElement::new("text:p");
            np.children.push(XmlNode::Text(ftxt.clone()));
            nb.children.push(XmlNode::Element(np));
            note.children.push(XmlNode::Element(cit));
            note.children.push(XmlNode::Element(nb));
            parent.children.push(XmlNode::Element(note));
        }
    }
}

fn ir_to_odt_zip(ir: &IntermediateDoc, password: Option<&str>) -> Result<Vec<u8>, String> {
    let (auto_styles, body) = build_odf_styles_and_body(ir);
    let mut doc_content = XmlElement::new("office:document-content");
    for (k, v) in odf_common_namespaces() {
        doc_content.attrs.push((k.to_string(), v.to_string()));
    }
    doc_content
        .attrs
        .push(("office:version".to_string(), "1.3".to_string()));
    doc_content.children.push(XmlNode::Element(auto_styles));
    doc_content.children.push(XmlNode::Element(body));

    let mut content_str = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    serialize_element(&doc_content, &mut content_str);
    let content_raw = content_str.into_bytes();

    let styles_str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<office:document-styles xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\" office:version=\"1.3\"><office:styles/></office:document-styles>";

    let mut entries: Vec<(String, Vec<u8>, bool)> = vec![(
        "mimetype".to_string(),
        b"application/vnd.oasis.opendocument.text".to_vec(),
        false,
    )];

    let manifest_xml = if let Some(pw) = password {
        let salt = [
            0x4F, 0x44, 0x46, 0x53, 0x61, 0x6C, 0x74, 0x44, 0x6F, 0x63, 0x78, 0x34, 0x31, 0x32,
            0x33, 0x34,
        ];
        let iv = [
            0x4F, 0x44, 0x46, 0x49, 0x76, 0x56, 0x65, 0x63, 0x74, 0x6F, 0x72, 0x30, 0x31, 0x32,
            0x33, 0x34,
        ];
        let (ct, meta) = odf_aes256_encrypt_entry(&content_raw, pw, &salt, &iv, 4096)
            .map_err(|e| e.to_string())?;
        entries.push(("content.xml".to_string(), ct, false));
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<manifest:manifest xmlns:manifest=\"urn:oasis:names:tc:opendocument:xmlns:manifest:1.0\" manifest:version=\"1.3\"><manifest:file-entry manifest:full-path=\"/\" manifest:media-type=\"application/vnd.oasis.opendocument.text\"/><manifest:file-entry manifest:full-path=\"styles.xml\" manifest:media-type=\"text/xml\"/><manifest:file-entry manifest:full-path=\"content.xml\" manifest:media-type=\"text/xml\" manifest:size=\"{sz}\"><manifest:encryption-data manifest:checksum-type=\"urn:oasis:names:tc:opendocument:xmlns:manifest:1.0#sha256-1k\" manifest:checksum=\"{cs}\"><manifest:algorithm manifest:algorithm-name=\"http://www.w3.org/2001/04/xmlenc#aes256-cbc\" manifest:initialisation-vector=\"{iv_s}\"/>\n<manifest:key-derivation manifest:key-derivation-name=\"PBKDF2\" manifest:key-size=\"32\" manifest:iteration-count=\"{it}\" manifest:salt=\"{salt_s}\"/></manifest:encryption-data></manifest:file-entry></manifest:manifest>",
            sz = meta.plain_size,
            cs = b64_encode(&meta.plain_checksum_sha256_1k),
            iv_s = b64_encode(&meta.iv),
            it = meta.iterations,
            salt_s = b64_encode(&meta.salt),
        )
    } else {
        entries.push(("content.xml".to_string(), content_raw, true));
        String::from(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<manifest:manifest xmlns:manifest=\"urn:oasis:names:tc:opendocument:xmlns:manifest:1.0\" manifest:version=\"1.3\"><manifest:file-entry manifest:full-path=\"/\" manifest:media-type=\"application/vnd.oasis.opendocument.text\"/><manifest:file-entry manifest:full-path=\"content.xml\" manifest:media-type=\"text/xml\"/><manifest:file-entry manifest:full-path=\"styles.xml\" manifest:media-type=\"text/xml\"/></manifest:manifest>",
        )
    };

    entries.push((
        "styles.xml".to_string(),
        styles_str.as_bytes().to_vec(),
        true,
    ));
    entries.push((
        "META-INF/manifest.xml".to_string(),
        manifest_xml.into_bytes(),
        true,
    ));

    Ok(pack_zip_entries(&entries))
}

fn parse_odf_encryption_manifest(man_bytes: &[u8]) -> BTreeMap<String, OdfEncryptedEntryMeta> {
    let mut out = BTreeMap::new();
    let doc = match parse_xml_bytes(man_bytes, &XmlLimits::default()) {
        Ok(d) => d,
        Err(_) => return out,
    };
    for fe in doc.root.child_elements() {
        if fe.local_name() != "file-entry" {
            continue;
        }
        let path = match fe.attr("manifest:full-path") {
            Some(p) => p.to_string(),
            None => continue,
        };
        let sz = fe
            .attr("manifest:size")
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(0);
        for ed in fe.child_elements() {
            if ed.local_name() == "encryption-data" {
                let csum_vec = ed
                    .attr("manifest:checksum")
                    .and_then(|s| b64_decode(s).ok())
                    .unwrap_or_default();
                if csum_vec.len() < 32 {
                    continue;
                }
                let mut csum = [0u8; 32];
                csum.copy_from_slice(&csum_vec[..32]);
                let mut iv = [0u8; 16];
                let mut salt = [0u8; 16];
                let mut iters = 1024u32;
                for sub in ed.child_elements() {
                    if sub.local_name() == "algorithm" {
                        if let Some(iv_v) = sub
                            .attr("manifest:initialisation-vector")
                            .and_then(|s| b64_decode(s).ok())
                        {
                            if iv_v.len() >= 16 {
                                iv.copy_from_slice(&iv_v[..16]);
                            }
                        }
                    } else if sub.local_name() == "key-derivation" {
                        if let Some(sv) = sub.attr("manifest:salt").and_then(|s| b64_decode(s).ok())
                        {
                            if sv.len() >= 16 {
                                salt.copy_from_slice(&sv[..16]);
                            }
                        }
                        if let Some(ic) = sub
                            .attr("manifest:iteration-count")
                            .and_then(|s| s.parse::<u32>().ok())
                        {
                            iters = ic;
                        }
                    }
                }
                out.insert(
                    path.clone(),
                    OdfEncryptedEntryMeta {
                        salt,
                        iv,
                        iterations: iters,
                        plain_checksum_sha256_1k: csum,
                        plain_size: sz,
                    },
                );
            }
        }
    }
    out
}
