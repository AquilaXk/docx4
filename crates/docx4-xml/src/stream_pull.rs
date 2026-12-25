// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::{XmlDocument, XmlElement, XmlError, XmlLimits, XmlNode};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum XmlPullEvent {
    Declaration {
        version: String,
        encoding: Option<String>,
        standalone: Option<bool>,
    },
    StartElement {
        qname: String,
        namespace_uri: Option<String>,
        attrs: Vec<(String, String)>,
        depth: usize,
        byte_offset: usize,
    },
    EmptyElement {
        qname: String,
        namespace_uri: Option<String>,
        attrs: Vec<(String, String)>,
        depth: usize,
        byte_offset: usize,
    },
    EndElement {
        qname: String,
        depth: usize,
        byte_offset: usize,
    },
    Characters {
        text: String,
        byte_offset: usize,
    },
    CData {
        text: String,
        byte_offset: usize,
    },
    Comment {
        text: String,
        byte_offset: usize,
    },
    ProcessingInstruction {
        target: String,
        data: String,
        byte_offset: usize,
    },
    EndOfDocument,
}

#[derive(Debug, Clone, Default)]
pub struct ScopedNamespaceStack {
    frames: Vec<Vec<(String, String)>>,
}

impl ScopedNamespaceStack {
    pub fn new() -> Self {
        Self { frames: Vec::new() }
    }

    pub fn push_scope(&mut self, attrs: &[(String, String)]) {
        let mut bindings = Vec::new();
        for (k, v) in attrs {
            if k == "xmlns" {
                bindings.push((String::new(), v.clone()));
            } else if let Some(pfx) = k.strip_prefix("xmlns:") {
                bindings.push((pfx.to_string(), v.clone()));
            }
        }
        self.frames.push(bindings);
    }

    pub fn pop_scope(&mut self) {
        self.frames.pop();
    }

    pub fn depth(&self) -> usize {
        self.frames.len()
    }

    pub fn resolve_prefix(&self, prefix: &str) -> Option<&str> {
        if prefix == "xml" {
            return Some("http://www.w3.org/XML/1998/namespace");
        }
        if prefix == "xmlns" {
            return Some("http://www.w3.org/2000/xmlns/");
        }
        for frame in self.frames.iter().rev() {
            for (p, uri) in frame.iter().rev() {
                if p == prefix {
                    return if uri.is_empty() {
                        None
                    } else {
                        Some(uri.as_str())
                    };
                }
            }
        }
        None
    }

    pub fn resolve_qname(&self, qname: &str) -> Option<String> {
        let prefix = match qname.find(':') {
            Some(idx) => &qname[..idx],
            None => "",
        };
        self.resolve_prefix(prefix).map(str::to_string)
    }

    pub fn active_bindings(&self) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = Vec::new();
        for frame in &self.frames {
            for (p, u) in frame {
                if let Some(slot) = out.iter_mut().find(|(ep, _)| ep == p) {
                    slot.1 = u.clone();
                } else {
                    out.push((p.clone(), u.clone()));
                }
            }
        }
        out
    }
}

pub struct XmlPullReader<'a> {
    src: &'a str,
    bytes: &'a [u8],
    pos: usize,
    line: usize,
    col: usize,
    limits: XmlLimits,
    open_stack: Vec<String>,
    table_depth: usize,
    node_count: usize,
    ns_stack: ScopedNamespaceStack,
    pending_pop_ns: bool,
}

impl<'a> XmlPullReader<'a> {
    pub fn from_bytes(raw: &'a [u8], limits: XmlLimits) -> Result<Self, XmlError> {
        let body = if raw.starts_with(&[0xEF, 0xBB, 0xBF]) {
            &raw[3..]
        } else {
            raw
        };
        let src =
            crate::swar_scan::validate_utf8_str_swar(body).map_err(|_| XmlError::InvalidUtf8)?;
        Ok(Self::from_str_slice(src, limits))
    }

    pub fn from_str_slice(src: &'a str, limits: XmlLimits) -> Self {
        Self {
            src,
            bytes: src.as_bytes(),
            pos: 0,
            line: 1,
            col: 1,
            limits,
            open_stack: Vec::with_capacity(32),
            table_depth: 0,
            node_count: 0,
            ns_stack: ScopedNamespaceStack::new(),
            pending_pop_ns: false,
        }
    }

    pub fn cursor_position(&self) -> (usize, usize, usize) {
        (self.pos, self.line, self.col)
    }

    pub fn current_depth(&self) -> usize {
        self.open_stack.len()
    }

    pub fn namespaces(&self) -> &ScopedNamespaceStack {
        &self.ns_stack
    }

    fn bump(&mut self, n: usize) {
        let end = (self.pos + n).min(self.bytes.len());
        for &b in &self.bytes[self.pos..end] {
            if b == b'\n' {
                self.line += 1;
                self.col = 1;
            } else {
                self.col += 1;
            }
        }
        self.pos = end;
    }

    fn skip_ascii_ws(&mut self) {
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b == b' ' || b == b'\t' || b == b'\r' || b == b'\n' {
                self.bump(1);
            } else {
                break;
            }
        }
    }

    fn increment_nodes(&mut self) -> Result<(), XmlError> {
        self.node_count += 1;
        if self.node_count > self.limits.max_nodes {
            return Err(XmlError::NodeLimitExceeded {
                limit: self.limits.max_nodes,
            });
        }
        Ok(())
    }

    pub fn next_event(&mut self) -> Result<XmlPullEvent, XmlError> {
        if self.pending_pop_ns {
            self.ns_stack.pop_scope();
            self.pending_pop_ns = false;
        }
        if self.pos >= self.bytes.len() {
            if let Some(unclosed) = self.open_stack.last() {
                return Err(XmlError::MismatchedClosingTag {
                    expected: unclosed.clone(),
                    found: String::from("<eof>"),
                });
            }
            return Ok(XmlPullEvent::EndOfDocument);
        }

        if self.bytes[self.pos] != b'<' {
            return self.read_text_event();
        }

        let start_off = self.pos;
        if self.src[self.pos..].starts_with("<!--") {
            return self.read_comment_event(start_off);
        }
        if self.src[self.pos..].starts_with("<![CDATA[") {
            return self.read_cdata_event(start_off);
        }
        if self.src[self.pos..].starts_with("<!DOCTYPE")
            || self.src[self.pos..].starts_with("<!ENTITY")
        {
            return Err(XmlError::DtdForbidden);
        }
        if self.src[self.pos..].starts_with("<?") {
            return self.read_pi_or_decl_event(start_off);
        }
        if self.src[self.pos..].starts_with("</") {
            return self.read_end_tag_event(start_off);
        }
        self.read_start_or_empty_tag_event(start_off)
    }

    fn read_text_event(&mut self) -> Result<XmlPullEvent, XmlError> {
        let start_off = self.pos;
        let scan = crate::swar_scan::scan_text_delimiters_swar(&self.bytes[self.pos..]);
        let rel_lt = scan.stop_offset;
        let raw_slice = &self.src[self.pos..self.pos + rel_lt];
        self.bump(rel_lt);
        self.increment_nodes()?;
        let decoded = if scan.has_entity || scan.has_cr {
            decode_xml_entities_strict(raw_slice)?
        } else {
            raw_slice.to_string()
        };
        Ok(XmlPullEvent::Characters {
            text: decoded,
            byte_offset: start_off,
        })
    }

    fn read_comment_event(&mut self, start_off: usize) -> Result<XmlPullEvent, XmlError> {
        self.bump(4);
        let close_rel = self.src[self.pos..]
            .find("-->")
            .ok_or(XmlError::MalformedSyntax("unterminated XML comment"))?;
        let body = self.src[self.pos..self.pos + close_rel].to_string();
        self.bump(close_rel + 3);
        Ok(XmlPullEvent::Comment {
            text: body,
            byte_offset: start_off,
        })
    }

    fn read_cdata_event(&mut self, start_off: usize) -> Result<XmlPullEvent, XmlError> {
        self.bump(9);
        let close_rel = self.src[self.pos..]
            .find("]]>")
            .ok_or(XmlError::MalformedSyntax("unterminated CDATA section"))?;
        let body = self.src[self.pos..self.pos + close_rel].to_string();
        self.bump(close_rel + 3);
        self.increment_nodes()?;
        Ok(XmlPullEvent::CData {
            text: body,
            byte_offset: start_off,
        })
    }

    fn read_pi_or_decl_event(&mut self, start_off: usize) -> Result<XmlPullEvent, XmlError> {
        self.bump(2);
        let close_rel = self.src[self.pos..]
            .find("?>")
            .ok_or(XmlError::MalformedSyntax(
                "unterminated processing instruction",
            ))?;
        let content = self.src[self.pos..self.pos + close_rel].trim();
        let owned = content.to_string();
        self.bump(close_rel + 2);

        let split_pos = owned
            .find(|c: char| c.is_ascii_whitespace())
            .unwrap_or(owned.len());
        let target = &owned[..split_pos];
        let rest = owned[split_pos..].trim();
        if target.eq_ignore_ascii_case("xml") {
            let attrs = parse_pseudo_attributes(rest)?;
            let version = attrs
                .iter()
                .find(|(k, _)| k == "version")
                .map(|(_, v)| v.clone())
                .unwrap_or_else(|| String::from("1.0"));
            let encoding = attrs
                .iter()
                .find(|(k, _)| k == "encoding")
                .map(|(_, v)| v.clone());
            let standalone = attrs
                .iter()
                .find(|(k, _)| k == "standalone")
                .map(|(_, v)| v.eq_ignore_ascii_case("yes"));
            Ok(XmlPullEvent::Declaration {
                version,
                encoding,
                standalone,
            })
        } else {
            Ok(XmlPullEvent::ProcessingInstruction {
                target: target.to_string(),
                data: rest.to_string(),
                byte_offset: start_off,
            })
        }
    }

    fn read_end_tag_event(&mut self, start_off: usize) -> Result<XmlPullEvent, XmlError> {
        self.bump(2);
        let qname = self.read_xml_name()?;
        self.skip_ascii_ws();
        if self.pos >= self.bytes.len() || self.bytes[self.pos] != b'>' {
            return Err(XmlError::MalformedSyntax("expected '>' closing end tag"));
        }
        self.bump(1);
        let expected = match self.open_stack.pop() {
            Some(tag) => tag,
            None => {
                return Err(XmlError::MismatchedClosingTag {
                    expected: String::from("<none>"),
                    found: qname,
                });
            }
        };
        if expected != qname {
            return Err(XmlError::MismatchedClosingTag {
                expected,
                found: qname,
            });
        }
        if is_table_local(&qname) {
            self.table_depth = self.table_depth.saturating_sub(1);
        }
        self.pending_pop_ns = true;
        let depth = self.open_stack.len();
        Ok(XmlPullEvent::EndElement {
            qname,
            depth,
            byte_offset: start_off,
        })
    }

    fn read_start_or_empty_tag_event(
        &mut self,
        start_off: usize,
    ) -> Result<XmlPullEvent, XmlError> {
        self.bump(1);
        let qname = self.read_xml_name()?;
        self.increment_nodes()?;
        let next_depth = self.open_stack.len() + 1;
        if next_depth > self.limits.max_depth {
            return Err(XmlError::DepthLimitExceeded {
                limit: self.limits.max_depth,
            });
        }
        let is_tbl = is_table_local(&qname);
        if is_tbl && self.table_depth + 1 > self.limits.max_table_depth {
            return Err(XmlError::TableDepthLimitExceeded {
                limit: self.limits.max_table_depth,
            });
        }

        let mut attrs = Vec::new();
        loop {
            self.skip_ascii_ws();
            if self.pos >= self.bytes.len() {
                return Err(XmlError::MalformedSyntax("unexpected EOF in start tag"));
            }
            if self.bytes[self.pos] == b'>' {
                self.bump(1);
                let depth = self.open_stack.len();
                self.ns_stack.push_scope(&attrs);
                let ns_uri = self.ns_stack.resolve_qname(&qname);
                if is_tbl {
                    self.table_depth += 1;
                }
                self.open_stack.push(qname.clone());
                return Ok(XmlPullEvent::StartElement {
                    qname,
                    namespace_uri: ns_uri,
                    attrs,
                    depth,
                    byte_offset: start_off,
                });
            }
            if self.src[self.pos..].starts_with("/>") {
                self.bump(2);
                let depth = self.open_stack.len();
                self.ns_stack.push_scope(&attrs);
                let ns_uri = self.ns_stack.resolve_qname(&qname);
                self.pending_pop_ns = true;
                return Ok(XmlPullEvent::EmptyElement {
                    qname,
                    namespace_uri: ns_uri,
                    attrs,
                    depth,
                    byte_offset: start_off,
                });
            }
            let attr_name = self.read_xml_name()?;
            self.skip_ascii_ws();
            if self.pos >= self.bytes.len() || self.bytes[self.pos] != b'=' {
                return Err(XmlError::MalformedSyntax(
                    "expected '=' after attribute name",
                ));
            }
            self.bump(1);
            self.skip_ascii_ws();
            let attr_val = self.read_quoted_attr_value()?;
            if attrs.iter().any(|(ek, _)| ek == &attr_name) {
                return Err(XmlError::MalformedSyntax(
                    "duplicate XML attribute on element",
                ));
            }
            attrs.push((attr_name, attr_val));
            if attrs.len() > self.limits.max_attributes_per_element {
                return Err(XmlError::AttributeLimitExceeded {
                    limit: self.limits.max_attributes_per_element,
                });
            }
        }
    }

    fn read_xml_name(&mut self) -> Result<String, XmlError> {
        let start = self.pos;
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b == b' '
                || b == b'\t'
                || b == b'\r'
                || b == b'\n'
                || b == b'>'
                || b == b'/'
                || b == b'='
                || b == b'<'
            {
                break;
            }
            self.bump(1);
        }
        if self.pos == start {
            return Err(XmlError::MalformedSyntax("empty XML name"));
        }
        Ok(self.src[start..self.pos].to_string())
    }

    fn read_quoted_attr_value(&mut self) -> Result<String, XmlError> {
        if self.pos >= self.bytes.len() {
            return Err(XmlError::MalformedSyntax("missing attribute quote"));
        }
        let quote = self.bytes[self.pos];
        if quote != b'"' && quote != b'\'' {
            return Err(XmlError::MalformedSyntax("attribute value must be quoted"));
        }
        self.bump(1);
        let scan = crate::swar_scan::scan_attr_value_swar(&self.bytes[self.pos..], quote)?;
        let raw = &self.src[self.pos..self.pos + scan.value_len];
        self.bump(scan.value_len + 1);
        let decoded = if scan.has_entity {
            decode_xml_entities_strict(raw)?
        } else {
            raw.to_string()
        };
        Ok(if scan.has_norm_ws {
            normalize_attr_whitespace(&decoded)
        } else {
            decoded
        })
    }

    pub(crate) fn collect_into_document(&mut self) -> Result<XmlDocument, XmlError> {
        let mut decl: Option<String> = None;
        let mut stack: Vec<XmlElement> = Vec::new();
        let mut root_opt: Option<XmlElement> = None;

        loop {
            match self.next_event()? {
                XmlPullEvent::Declaration {
                    version,
                    encoding,
                    standalone,
                } => {
                    let mut d = format!("<?xml version=\"{}\"", version);
                    if let Some(enc) = encoding {
                        d.push_str(&format!(" encoding=\"{}\"", enc));
                    }
                    if let Some(sa) = standalone {
                        d.push_str(if sa {
                            " standalone=\"yes\""
                        } else {
                            " standalone=\"no\""
                        });
                    }
                    d.push_str("?>");
                    decl = Some(d);
                }
                XmlPullEvent::StartElement { qname, attrs, .. } => {
                    let mut el = XmlElement::new(qname);
                    el.attrs = attrs;
                    stack.push(el);
                }
                XmlPullEvent::EmptyElement { qname, attrs, .. } => {
                    let mut el = XmlElement::new(qname);
                    el.attrs = attrs;
                    if let Some(parent) = stack.last_mut() {
                        parent.children.push(XmlNode::Element(el));
                    } else if root_opt.is_none() {
                        root_opt = Some(el);
                    } else {
                        return Err(XmlError::MalformedSyntax("multiple XML root elements"));
                    }
                }
                XmlPullEvent::EndElement { .. } => {
                    let el = stack
                        .pop()
                        .ok_or(XmlError::MalformedSyntax("closing tag underflow"))?;
                    if let Some(parent) = stack.last_mut() {
                        parent.children.push(XmlNode::Element(el));
                    } else if root_opt.is_none() {
                        root_opt = Some(el);
                    } else {
                        return Err(XmlError::MalformedSyntax("multiple XML root elements"));
                    }
                }
                XmlPullEvent::Characters { text, .. } | XmlPullEvent::CData { text, .. } => {
                    if let Some(parent) = stack.last_mut() {
                        if !text.is_empty() {
                            parent.children.push(XmlNode::Text(text));
                        }
                    } else if !text.trim().is_empty() {
                        return Err(XmlError::MalformedSyntax("stray text outside root element"));
                    }
                }
                XmlPullEvent::Comment { .. } | XmlPullEvent::ProcessingInstruction { .. } => {}
                XmlPullEvent::EndOfDocument => break,
            }
        }

        let root = root_opt.ok_or(XmlError::MalformedSyntax("missing XML root element"))?;
        let mut root_namespaces = crate::NamespaceRegistry::default();
        for (k, v) in &root.attrs {
            if k == "xmlns" || k.starts_with("xmlns:") {
                root_namespaces.insert_or_keep(k.clone(), v.clone());
            }
        }
        Ok(XmlDocument {
            declaration: decl,
            root_namespaces,
            root,
        })
    }
}

fn is_table_local(qname: &str) -> bool {
    let local = match qname.find(':') {
        Some(idx) => &qname[idx + 1..],
        None => qname,
    };
    local == "tbl"
}

fn normalize_attr_whitespace(s: &str) -> String {
    if !s.bytes().any(|b| b == b'\t' || b == b'\r' || b == b'\n') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\r' {
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
            out.push(' ');
        } else if c == '\n' || c == '\t' {
            out.push(' ');
        } else {
            out.push(c);
        }
    }
    out
}

pub fn decode_xml_entities_strict(raw: &str) -> Result<String, XmlError> {
    if !raw.contains('&') && !raw.contains('\r') {
        return Ok(raw.to_string());
    }
    let mut out = String::with_capacity(raw.len());
    let bytes = raw.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\r' {
            if i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
                i += 1;
            }
            out.push('\n');
            i += 1;
            continue;
        }
        if b != b'&' {
            let ch = raw[i..].chars().next().ok_or(XmlError::InvalidUtf8)?;
            out.push(ch);
            i += ch.len_utf8();
            continue;
        }
        let semi_rel = raw[i + 1..]
            .find(';')
            .ok_or(XmlError::MalformedSyntax("unterminated XML entity"))?;
        let ent = &raw[i + 1..i + 1 + semi_rel];
        let resolved = match ent {
            "lt" => '<',
            "gt" => '>',
            "amp" => '&',
            "apos" => '\'',
            "quot" => '"',
            _ if ent.starts_with("#x") || ent.starts_with("#X") => {
                let code = u32::from_str_radix(&ent[2..], 16)
                    .map_err(|_| XmlError::MalformedSyntax("invalid hex char ref"))?;
                validate_xml10_char(code)?
            }
            _ if ent.starts_with('#') => {
                let code = ent[1..]
                    .parse::<u32>()
                    .map_err(|_| XmlError::MalformedSyntax("invalid decimal char ref"))?;
                validate_xml10_char(code)?
            }
            _ => return Err(XmlError::MalformedSyntax("unknown custom XML entity")),
        };
        out.push(resolved);
        i += semi_rel + 2;
    }
    Ok(out)
}

fn validate_xml10_char(code: u32) -> Result<char, XmlError> {
    let valid = code == 0x09
        || code == 0x0A
        || code == 0x0D
        || (0x20..=0xD7FF).contains(&code)
        || (0xE000..=0xFFFD).contains(&code)
        || (0x10000..=0x10FFFF).contains(&code);
    if !valid {
        return Err(XmlError::MalformedSyntax(
            "disallowed XML 1.0 character code",
        ));
    }
    char::from_u32(code).ok_or(XmlError::MalformedSyntax("invalid Unicode scalar"))
}

fn parse_pseudo_attributes(src: &str) -> Result<Vec<(String, String)>, XmlError> {
    let mut out = Vec::new();
    let bytes = src.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let name_start = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'=' {
            i += 1;
        }
        let name = src[name_start..i].to_string();
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'=' {
            return Err(XmlError::MalformedSyntax("expected '=' in XML declaration"));
        }
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || (bytes[i] != b'"' && bytes[i] != b'\'') {
            return Err(XmlError::MalformedSyntax(
                "expected quoted value in XML declaration",
            ));
        }
        let q = bytes[i] as char;
        i += 1;
        let close_rel = src[i..].find(q).ok_or(XmlError::MalformedSyntax(
            "unterminated value in XML declaration",
        ))?;
        let val = src[i..i + close_rel].to_string();
        i += close_rel + 1;
        out.push((name, val));
    }
    Ok(out)
}
