// SPDX-License-Identifier: MIT OR Apache-2.0
//! Shared OOXML AST helpers and pure text transformations used by command handlers.

use crate::compare_combine::paragraph_plain_text;
use crate::normal_session::{CmdVal, ManagedDocumentTab};
use docx4_layout::CaretAffinity;
use docx4_model::{
    Block, InlineNode, ModelBorderEdge, Paragraph, ParagraphProps, Run, RunItem, RunProps,
    WordDocument,
};
use docx4_session::{CaretPos, Selection};
use docx4_xml::{XmlElement, XmlNode};
use std::collections::BTreeMap;

/// Builds a standard OOXML border edge specification.
pub fn make_border_edge(val: &str, sz_eighth_pt: u16, color_hex: &str) -> ModelBorderEdge {
    ModelBorderEdge {
        val: val.to_string(),
        sz_eighth_pt,
        space_pt: 4,
        color_hex: Some(color_hex.trim_start_matches('#').to_string()),
        theme_color: None,
        theme_tint: None,
        theme_shade: None,
    }
}

/// Builds a paragraph containing a single text run with optional properties.
pub fn make_text_paragraph(
    text: impl Into<String>,
    props: ParagraphProps,
    r_pr: RunProps,
) -> Paragraph {
    let mut p = Paragraph {
        attrs: Vec::new(),
        props,
        inlines: vec![InlineNode::Run(Run {
            attrs: Vec::new(),
            props: r_pr,
            items: vec![RunItem::Text(text.into())],
        })],
        summary_mask: Default::default(),
        content_hash: 0,
    };
    p.recompute_summary_mask();
    p
}

/// Builds an OOXML `<w:fldSimple>` element with instruction and cached text.
pub fn make_simple_field_element(instr: &str, cached: &str) -> XmlElement {
    let mut fld = XmlElement::new("w:fldSimple");
    fld.set_attr("w:instr", format!(" {} ", instr.trim()));
    let mut r = XmlElement::new("w:r");
    let mut t = XmlElement::new("w:t");
    t.set_attr("xml:space", "preserve");
    t.children.push(XmlNode::Text(cached.to_string()));
    r.children.push(XmlNode::Element(t));
    fld.children.push(XmlNode::Element(r));
    fld
}

/// Builds an OOXML `<w:hyperlink>` element with anchor or external URL hint.
pub fn make_hyperlink_element(target: &str, display: &str) -> XmlElement {
    let mut hl = XmlElement::new("w:hyperlink");
    if let Some(anchor) = target.strip_prefix('#') {
        hl.set_attr("w:anchor", anchor);
    } else {
        hl.set_attr("w:tooltip", target);
    }
    let mut r = XmlElement::new("w:r");
    let mut rpr = XmlElement::new("w:rPr");
    let mut col = XmlElement::new("w:color");
    col.set_attr("w:val", "0563C1");
    let mut u = XmlElement::new("w:u");
    u.set_attr("w:val", "single");
    rpr.children.push(XmlNode::Element(col));
    rpr.children.push(XmlNode::Element(u));
    r.children.push(XmlNode::Element(rpr));
    let mut t = XmlElement::new("w:t");
    t.set_attr("xml:space", "preserve");
    t.children.push(XmlNode::Text(display.to_string()));
    r.children.push(XmlNode::Element(t));
    hl.children.push(XmlNode::Element(r));
    hl
}

/// Builds a valid OOXML `<w:sdt>` content control element.
pub fn make_sdt_element(id: u32, kind: &str, tag: &str, title: &str, value: &str) -> XmlElement {
    let mut sdt = XmlElement::new("w:sdt");
    let mut sdt_pr = XmlElement::new("w:sdtPr");
    let mut id_el = XmlElement::new("w:id");
    id_el.set_attr("w:val", id.to_string());
    sdt_pr.children.push(XmlNode::Element(id_el));
    if !tag.is_empty() {
        let mut tag_el = XmlElement::new("w:tag");
        tag_el.set_attr("w:val", tag);
        sdt_pr.children.push(XmlNode::Element(tag_el));
    }
    if !title.is_empty() {
        let mut alias_el = XmlElement::new("w:alias");
        alias_el.set_attr("w:val", title);
        sdt_pr.children.push(XmlNode::Element(alias_el));
    }
    let kind_el = match kind {
        "plainText" => XmlElement::new("w:text"),
        "picture" => XmlElement::new("w:picture"),
        "buildingBlock" => XmlElement::new("w:docPartObj"),
        "checkbox" => {
            let mut e = XmlElement::new("w14:checkbox");
            e.set_attr(
                "xmlns:w14",
                "http://schemas.microsoft.com/office/word/2010/wordml",
            );
            e
        }
        "comboBox" => XmlElement::new("w:comboBox"),
        "dropDown" => XmlElement::new("w:dropDownList"),
        "datePicker" => XmlElement::new("w:date"),
        "repeatingSection" => {
            let mut e = XmlElement::new("w15:repeatingSection");
            e.set_attr(
                "xmlns:w15",
                "http://schemas.microsoft.com/office/word/2012/wordml",
            );
            e
        }
        _ => XmlElement::new("w:richText"),
    };
    sdt_pr.children.push(XmlNode::Element(kind_el));
    sdt.children.push(XmlNode::Element(sdt_pr));

    let mut content = XmlElement::new("w:sdtContent");
    let mut r = XmlElement::new("w:r");
    let mut t = XmlElement::new("w:t");
    t.set_attr("xml:space", "preserve");
    t.children.push(XmlNode::Text(value.to_string()));
    r.children.push(XmlNode::Element(t));
    content.children.push(XmlNode::Element(r));
    sdt.children.push(XmlNode::Element(content));
    sdt
}

/// Ensures at least one paragraph exists at `blk_idx` and returns a valid paragraph index.
pub fn ensure_paragraph_at(doc: &mut WordDocument, blk_idx: usize) -> usize {
    if doc.body.blocks.is_empty() {
        let mut p = Paragraph::default();
        p.inlines.push(InlineNode::Run(Run {
            attrs: Vec::new(),
            props: RunProps::default(),
            items: vec![RunItem::Text(String::new())],
        }));
        p.recompute_summary_mask();
        doc.body.blocks.push(Block::Paragraph(p));
        return 0;
    }
    let idx = blk_idx.min(doc.body.blocks.len() - 1);
    if matches!(doc.body.blocks.get(idx), Some(Block::Paragraph(_))) {
        return idx;
    }
    if let Some(pos) = doc
        .body
        .blocks
        .iter()
        .position(|b| matches!(b, Block::Paragraph(_)))
    {
        return pos;
    }
    let p = make_text_paragraph("", ParagraphProps::default(), RunProps::default());
    doc.body.blocks.push(Block::Paragraph(p));
    doc.body.blocks.len() - 1
}

/// Replaces all plain text in a paragraph while preserving its first run's properties.
pub fn replace_paragraph_text(p: &mut Paragraph, new_text: String) {
    let base_props = p
        .inlines
        .iter()
        .find_map(|n| match n {
            InlineNode::Run(r) => Some(r.props.clone()),
            _ => None,
        })
        .unwrap_or_default();
    p.inlines = vec![InlineNode::Run(Run {
        attrs: Vec::new(),
        props: base_props,
        items: vec![RunItem::Text(new_text)],
    })];
    p.recompute_summary_mask();
}

/// Applies a character-level string transform to every text item in a paragraph.
pub fn transform_paragraph_runs<F: Fn(&str) -> String>(p: &mut Paragraph, f: F) {
    for node in &mut p.inlines {
        if let InlineNode::Run(r) = node {
            for item in &mut r.items {
                if let RunItem::Text(t) = item {
                    *t = f(t);
                }
            }
        }
    }
    p.recompute_summary_mask();
}

/// Inserts a text fragment into a paragraph at a UTF-8 byte boundary.
pub fn insert_text_into_paragraph(p: &mut Paragraph, utf8_offset: usize, text: &str) {
    let mut plain = paragraph_plain_text(p);
    let pos = snap_char_boundary(&plain, utf8_offset);
    plain.insert_str(pos, text);
    replace_paragraph_text(p, plain);
}

/// Snaps an arbitrary byte index down to the nearest valid UTF-8 character boundary.
pub fn snap_char_boundary(s: &str, idx: usize) -> usize {
    let mut cur = idx.min(s.len());
    while cur > 0 && !s.is_char_boundary(cur) {
        cur -= 1;
    }
    cur
}

/// Extracts the currently selected text (or current paragraph text if collapsed).
pub fn selected_or_paragraph_text(tab: &ManagedDocumentTab) -> String {
    match &tab.session.selection {
        Selection::Collapsed(c) => tab
            .session
            .doc
            .body
            .blocks
            .get(c.block_index)
            .and_then(|b| match b {
                Block::Paragraph(p) => Some(paragraph_plain_text(p)),
                _ => None,
            })
            .unwrap_or_default(),
        Selection::TextRange { anchor, focus } => {
            let (s, e) = ordered_carets(anchor.clone(), focus.clone());
            let mut out = String::new();
            for bi in s.block_index..=e.block_index {
                if let Some(Block::Paragraph(p)) = tab.session.doc.body.blocks.get(bi) {
                    let txt = paragraph_plain_text(p);
                    let a = if bi == s.block_index {
                        snap_char_boundary(&txt, s.utf8_offset)
                    } else {
                        0
                    };
                    let b = if bi == e.block_index {
                        snap_char_boundary(&txt, e.utf8_offset)
                    } else {
                        txt.len()
                    };
                    if !out.is_empty() {
                        out.push('\n');
                    }
                    if a <= b {
                        out.push_str(&txt[a..b]);
                    }
                }
            }
            out
        }
    }
}

/// Orders two carets into `(start, end)` in document reading order.
pub fn ordered_carets(a: CaretPos, b: CaretPos) -> (CaretPos, CaretPos) {
    if (a.block_index, a.utf8_offset) <= (b.block_index, b.utf8_offset) {
        (a, b)
    } else {
        (b, a)
    }
}

/// Extracts the target block index from command args or the active caret.
pub fn resolve_block_index(tab: &ManagedDocumentTab, args: &BTreeMap<String, CmdVal>) -> usize {
    args.get("block")
        .and_then(CmdVal::as_i64)
        .map(|v| v.max(0) as usize)
        .unwrap_or_else(|| tab.session.selection.caret().block_index)
}

/// Converts text to sentence case (first letter of each sentence uppercase).
pub fn to_sentence_case(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut cap_next = true;
    for ch in input.chars() {
        if cap_next && ch.is_alphabetic() {
            for u in ch.to_uppercase() {
                out.push(u);
            }
            cap_next = false;
        } else {
            for l in ch.to_lowercase() {
                out.push(l);
            }
            if matches!(ch, '.' | '!' | '?' | '\n') {
                cap_next = true;
            }
        }
    }
    out
}

/// Capitalizes the first character of every whitespace-delimited word.
pub fn to_title_words(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut at_word_start = true;
    for ch in input.chars() {
        if ch.is_whitespace() || matches!(ch, '-' | '/' | '(' | '[') {
            out.push(ch);
            at_word_start = true;
        } else if at_word_start {
            for u in ch.to_uppercase() {
                out.push(u);
            }
            at_word_start = false;
        } else {
            for l in ch.to_lowercase() {
                out.push(l);
            }
        }
    }
    out
}

/// Inverts ASCII and Unicode letter casing.
pub fn toggle_case_str(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        if ch.is_uppercase() {
            for l in ch.to_lowercase() {
                out.push(l);
            }
        } else if ch.is_lowercase() {
            for u in ch.to_uppercase() {
                out.push(u);
            }
        } else {
            out.push(ch);
        }
    }
    out
}

/// Toggles fullwidth ASCII/ideographic space to halfwidth (or vice-versa if `to_fullwidth`).
pub fn convert_width_str(input: &str, to_fullwidth: bool) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        let code = ch as u32;
        if to_fullwidth {
            if ch == ' ' {
                out.push('\u{3000}');
            } else if (0x21..=0x7E).contains(&code) {
                if let Some(fw) = char::from_u32(code + 0xFEE0) {
                    out.push(fw);
                }
            } else {
                out.push(ch);
            }
        } else if ch == '\u{3000}' {
            out.push(' ');
        } else if (0xFF01..=0xFF5E).contains(&code) {
            if let Some(hw) = char::from_u32(code - 0xFEE0) {
                out.push(hw);
            }
        } else {
            out.push(ch);
        }
    }
    out
}

/// Toggles Japanese Hiragana (U+3041..=U+3096) and Katakana (U+30A1..=U+30F6).
pub fn toggle_kana_str(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        let code = ch as u32;
        if (0x3041..=0x3096).contains(&code) {
            if let Some(k) = char::from_u32(code + 0x60) {
                out.push(k);
                continue;
            }
        } else if (0x30A1..=0x30F6).contains(&code) {
            if let Some(h) = char::from_u32(code - 0x60) {
                out.push(h);
                continue;
            }
        }
        out.push(ch);
    }
    out
}

/// Composes contiguous Hangul Jamo sequences (L + V + optional T) into precomposed Syllables.
pub fn compose_hangul_jamo(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i] as u32;
        if (0x1100..=0x1112).contains(&c) && i + 1 < chars.len() {
            let v = chars[i + 1] as u32;
            if (0x1161..=0x1175).contains(&v) {
                let l_idx = c - 0x1100;
                let v_idx = v - 0x1161;
                let mut t_idx = 0u32;
                let mut step = 2usize;
                if i + 2 < chars.len() {
                    let t = chars[i + 2] as u32;
                    if (0x11A8..=0x11C2).contains(&t) {
                        t_idx = t - 0x11A7;
                        step = 3;
                    }
                }
                let syl = 0xAC00 + (l_idx * 21 + v_idx) * 28 + t_idx;
                if let Some(sc) = char::from_u32(syl) {
                    out.push(sc);
                    i += step;
                    continue;
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// Composes common Latin base + combining mark sequences and Hangul Jamo into NFC.
pub fn normalize_basic_nfc(input: &str) -> String {
    let stage1 = compose_hangul_jamo(input);
    let chars: Vec<char> = stage1.chars().collect();
    let mut out = String::with_capacity(stage1.len());
    let mut i = 0usize;
    while i < chars.len() {
        if i + 1 < chars.len() {
            if let Some(composed) = compose_latin_pair(chars[i], chars[i + 1]) {
                out.push(composed);
                i += 2;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

fn compose_latin_pair(base: char, comb: char) -> Option<char> {
    match (base, comb) {
        ('a', '\u{0300}') => Some('\u{00E0}'),
        ('a', '\u{0301}') => Some('\u{00E1}'),
        ('a', '\u{0302}') => Some('\u{00E2}'),
        ('a', '\u{0303}') => Some('\u{00E3}'),
        ('a', '\u{0308}') => Some('\u{00E4}'),
        ('e', '\u{0300}') => Some('\u{00E8}'),
        ('e', '\u{0301}') => Some('\u{00E9}'),
        ('e', '\u{0302}') => Some('\u{00EA}'),
        ('e', '\u{0308}') => Some('\u{00EB}'),
        ('i', '\u{0301}') => Some('\u{00ED}'),
        ('n', '\u{0303}') => Some('\u{00F1}'),
        ('o', '\u{0301}') => Some('\u{00F3}'),
        ('o', '\u{0308}') => Some('\u{00F6}'),
        ('u', '\u{0301}') => Some('\u{00FA}'),
        ('u', '\u{0308}') => Some('\u{00FC}'),
        ('A', '\u{0301}') => Some('\u{00C1}'),
        ('E', '\u{0301}') => Some('\u{00C9}'),
        ('O', '\u{0301}') => Some('\u{00D3}'),
        _ => None,
    }
}

/// Maps common Korean words to Hanja candidates for `text.hangulHanjaLookup`.
pub fn lookup_hanja_candidate(word: &str) -> Option<&'static str> {
    match word.trim() {
        "문서" => Some("文書"),
        "한글" => Some("韓글"),
        "대한민국" => Some("大韓民國"),
        "개발" => Some("開發"),
        "검증" => Some("檢證"),
        "성능" => Some("性能"),
        "구조" => Some("構造"),
        "표준" => Some("標準"),
        "엔진" => Some("機關"),
        "목차" => Some("目次"),
        _ => None,
    }
}

/// Sets a collapsed caret on a tab safely clamped to document bounds.
pub fn set_collapsed_caret(tab: &mut ManagedDocumentTab, block_index: usize, utf8_offset: usize) {
    let max_blk = tab.session.doc.body.blocks.len().saturating_sub(1);
    let bi = block_index.min(max_blk);
    let max_off = tab
        .session
        .doc
        .body
        .blocks
        .get(bi)
        .and_then(|b| match b {
            Block::Paragraph(p) => Some(paragraph_plain_text(p).len()),
            _ => None,
        })
        .unwrap_or(0);
    let off = tab
        .session
        .doc
        .body
        .blocks
        .get(bi)
        .and_then(|b| match b {
            Block::Paragraph(p) => Some(snap_char_boundary(&paragraph_plain_text(p), utf8_offset)),
            _ => None,
        })
        .unwrap_or(utf8_offset.min(max_off));
    tab.session.selection = Selection::Collapsed(CaretPos {
        block_index: bi,
        utf8_offset: off,
        affinity: CaretAffinity::Downstream,
    });
}

/// Computes a deterministic FNV-1a 64-bit digest over a serialized WordDocument XML.
pub fn document_ast_digest(doc: &WordDocument) -> u64 {
    let xml = docx4_model::serialize_document_xml(doc);
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in &xml {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}
