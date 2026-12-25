// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::{XmlDocument, XmlElement, XmlNode};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct XmlWriterConfig {
    pub emit_declaration: bool,
    pub standalone_yes: bool,
    pub sort_attributes: bool,
    pub auto_preserve_space_on_w_t: bool,
    pub pretty_indent_spaces: usize,
}

impl Default for XmlWriterConfig {
    fn default() -> Self {
        Self {
            emit_declaration: true,
            standalone_yes: true,
            sort_attributes: false,
            auto_preserve_space_on_w_t: true,
            pretty_indent_spaces: 0,
        }
    }
}

pub struct XmlStreamWriter {
    buf: String,
    cfg: XmlWriterConfig,
    open_stack: Vec<String>,
    tag_has_children: Vec<bool>,
}

impl XmlStreamWriter {
    pub fn with_config(cfg: XmlWriterConfig) -> Self {
        let mut w = Self {
            buf: String::with_capacity(4096),
            cfg,
            open_stack: Vec::with_capacity(24),
            tag_has_children: Vec::with_capacity(24),
        };
        if cfg.emit_declaration {
            if cfg.standalone_yes {
                w.buf
                    .push_str("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>");
            } else {
                w.buf.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>");
            }
            if cfg.pretty_indent_spaces > 0 {
                w.buf.push('\n');
            }
        }
        w
    }

    pub fn new_ooxml() -> Self {
        Self::with_config(XmlWriterConfig::default())
    }

    pub fn depth(&self) -> usize {
        self.open_stack.len()
    }

    fn mark_parent_opened(&mut self) {
        if let Some(has_ch) = self.tag_has_children.last_mut() {
            if !*has_ch {
                self.buf.push('>');
                *has_ch = true;
            }
        }
    }

    fn write_indent(&mut self, level: usize) {
        if self.cfg.pretty_indent_spaces > 0 {
            for _ in 0..(level * self.cfg.pretty_indent_spaces) {
                self.buf.push(' ');
            }
        }
    }

    pub fn start_element(&mut self, qname: &str, attrs: &[(&str, &str)]) {
        if self.cfg.pretty_indent_spaces > 0 && self.tag_has_children.last() == Some(&false) {
            self.mark_parent_opened();
            self.buf.push('\n');
        } else {
            self.mark_parent_opened();
        }
        self.write_indent(self.open_stack.len());
        self.buf.push('<');
        self.buf.push_str(qname);
        self.write_attr_pairs(attrs);
        self.open_stack.push(qname.to_string());
        self.tag_has_children.push(false);
    }

    pub fn empty_element(&mut self, qname: &str, attrs: &[(&str, &str)]) {
        if self.cfg.pretty_indent_spaces > 0 && self.tag_has_children.last() == Some(&false) {
            self.mark_parent_opened();
            self.buf.push('\n');
        } else {
            self.mark_parent_opened();
        }
        self.write_indent(self.open_stack.len());
        self.buf.push('<');
        self.buf.push_str(qname);
        self.write_attr_pairs(attrs);
        self.buf.push_str("/>");
        if self.cfg.pretty_indent_spaces > 0 && !self.open_stack.is_empty() {
            self.buf.push('\n');
        }
    }

    pub fn write_text_element(&mut self, qname: &str, text: &str) {
        let needs_preserve = self.cfg.auto_preserve_space_on_w_t
            && is_space_sensitive_text_tag(qname)
            && has_edge_or_multi_space(text);
        if needs_preserve {
            self.start_element(qname, &[("xml:space", "preserve")]);
        } else {
            self.start_element(qname, &[]);
        }
        self.write_text(text);
        self.end_element();
    }

    pub fn write_text(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        self.mark_parent_opened();
        push_escaped_xml_text(&mut self.buf, text);
    }

    pub fn write_cdata(&mut self, raw: &str) {
        self.mark_parent_opened();
        let mut cursor = raw;
        while let Some(idx) = cursor.find("]]>") {
            self.buf.push_str("<![CDATA[");
            self.buf.push_str(&cursor[..idx + 2]);
            self.buf.push_str("]]>");
            cursor = &cursor[idx + 2..];
        }
        self.buf.push_str("<![CDATA[");
        self.buf.push_str(cursor);
        self.buf.push_str("]]>");
    }

    pub fn end_element(&mut self) -> Option<String> {
        let qname = self.open_stack.pop()?;
        let had_children = self.tag_has_children.pop().unwrap_or(false);
        if !had_children {
            self.buf.push_str("/>");
        } else {
            self.buf.push_str("</");
            self.buf.push_str(&qname);
            self.buf.push('>');
        }
        if self.cfg.pretty_indent_spaces > 0 {
            self.buf.push('\n');
        }
        Some(qname)
    }

    pub(crate) fn write_dom_element(&mut self, el: &XmlElement) {
        let mut pairs: Vec<(&str, &str)> = el
            .attrs
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        let single_text = if el.children.len() == 1 {
            match &el.children[0] {
                XmlNode::Text(t) => Some(t.as_str()),
                XmlNode::Element(_) => None,
            }
        } else {
            None
        };
        if let Some(txt) = single_text {
            if self.cfg.auto_preserve_space_on_w_t
                && is_space_sensitive_text_tag(&el.qname)
                && has_edge_or_multi_space(txt)
                && !pairs.iter().any(|(k, _)| *k == "xml:space")
            {
                pairs.push(("xml:space", "preserve"));
            }
        }
        if el.children.is_empty() {
            self.empty_element(&el.qname, &pairs);
            return;
        }
        self.start_element(&el.qname, &pairs);
        for child in &el.children {
            match child {
                XmlNode::Element(ce) => self.write_dom_element(ce),
                XmlNode::Text(t) => self.write_text(t),
            }
        }
        self.end_element();
    }

    pub fn finish_string(mut self) -> String {
        while self.end_element().is_some() {}
        self.buf
    }

    pub fn finish_bytes(self) -> Vec<u8> {
        self.finish_string().into_bytes()
    }

    fn write_attr_pairs(&mut self, attrs: &[(&str, &str)]) {
        if attrs.is_empty() {
            return;
        }
        if self.cfg.sort_attributes && attrs.len() > 1 {
            let mut sorted: Vec<(&str, &str)> = attrs.to_vec();
            sorted.sort_by(|(ka, _), (kb, _)| {
                attr_sort_rank(ka)
                    .cmp(&attr_sort_rank(kb))
                    .then_with(|| ka.cmp(kb))
            });
            for (k, v) in sorted {
                self.buf.push(' ');
                self.buf.push_str(k);
                self.buf.push_str("=\"");
                push_escaped_xml_attr(&mut self.buf, v);
                self.buf.push('"');
            }
        } else {
            for &(k, v) in attrs {
                self.buf.push(' ');
                self.buf.push_str(k);
                self.buf.push_str("=\"");
                push_escaped_xml_attr(&mut self.buf, v);
                self.buf.push('"');
            }
        }
    }
}

fn attr_sort_rank(name: &str) -> u8 {
    if name == "xmlns" {
        0
    } else if name.starts_with("xmlns:") {
        1
    } else {
        2
    }
}

fn is_space_sensitive_text_tag(qname: &str) -> bool {
    matches!(
        qname,
        "w:t" | "w:delText" | "w:instrText" | "w:delInstrText" | "m:t" | "a:t" | "t"
    )
}

fn has_edge_or_multi_space(text: &str) -> bool {
    if text.is_empty() {
        return false;
    }
    let bytes = text.as_bytes();
    if bytes[0] == b' ' || bytes[bytes.len() - 1] == b' ' {
        return true;
    }
    text.contains("  ") || text.contains('\t') || text.contains('\n')
}

pub fn push_escaped_xml_text(out: &mut String, text: &str) {
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            c => out.push(c),
        }
    }
}

pub fn push_escaped_xml_attr(out: &mut String, val: &str) {
    for ch in val.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\t' => out.push_str("&#x9;"),
            '\n' => out.push_str("&#xA;"),
            '\r' => out.push_str("&#xD;"),
            c => out.push(c),
        }
    }
}

pub(crate) fn canonicalize_xml_document(doc: &XmlDocument) -> Vec<u8> {
    let mut writer = XmlStreamWriter::with_config(XmlWriterConfig {
        emit_declaration: doc.declaration.is_some(),
        standalone_yes: true,
        sort_attributes: true,
        auto_preserve_space_on_w_t: true,
        pretty_indent_spaces: 0,
    });
    writer.write_dom_element(&doc.root);
    writer.finish_bytes()
}
