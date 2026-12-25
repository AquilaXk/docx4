// SPDX-License-Identifier: MIT OR Apache-2.0
//! Iterative, security-bounded XML parser and deterministic serializer with a compile-time
//! 256-entry byte-classification LUT and element-specific `<w:tbl>` nesting bounds (B3/B4/B5 gates).
//!
//! # Examples
//!
//! ```
//! use docx4_xml::{parse_xml_str, serialize_element, XmlLimits};
//!
//! let doc = parse_xml_str("<w:p><w:r><w:t>Hello</w:t></w:r></w:p>", &XmlLimits::default())?;
//! assert_eq!(doc.root.local_name(), "p");
//! let mut xml = String::new();
//! serialize_element(&doc.root, &mut xml);
//! assert!(xml.contains("Hello"));
//! # Ok::<(), docx4_xml::XmlError>(())
//! ```

#![forbid(unsafe_code)]

pub mod c14n_digest;
pub mod dom_diff_engine;
#[doc(hidden)]
pub mod dom_patch;
pub mod exc_c14n_validator;
pub mod mc_preprocessor;
pub mod push_parser;
pub mod stream_pull;
pub mod stream_writer;
pub mod swar_scan;
#[doc(hidden)]
pub mod xpath_query;
pub mod xsd_datatypes;

use std::fmt;

const CLS_WS: u8 = 1 << 0;
const CLS_NAME_STOP: u8 = 1 << 1;

/// Compile-time 256-entry ASCII byte classification lookup table for branch-minimal tokenization.
const BYTE_CLASS_LUT: [u8; 256] = {
    let mut lut = [0u8; 256];
    let mut i = 0usize;
    while i < 256 {
        let b = i as u8;
        if b == b' ' || b == b'\t' || b == b'\r' || b == b'\n' {
            lut[i] |= CLS_WS | CLS_NAME_STOP;
        }
        if b == b'>' || b == b'/' || b == b'=' {
            lut[i] |= CLS_NAME_STOP;
        }
        i += 1;
    }
    lut
};

#[inline]
const fn is_xml_ws(b: u8) -> bool {
    (BYTE_CLASS_LUT[b as usize] & CLS_WS) != 0
}

#[inline]
const fn is_name_stop(b: u8) -> bool {
    (BYTE_CLASS_LUT[b as usize] & CLS_NAME_STOP) != 0
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XmlLimits {
    pub max_depth: usize,
    pub max_table_depth: usize,
    pub max_attributes_per_element: usize,
    pub max_nodes: usize,
    pub max_cdata_bytes: usize,
}

impl Default for XmlLimits {
    fn default() -> Self {
        Self {
            max_depth: 640,
            max_table_depth: 24,
            max_attributes_per_element: 1024,
            max_nodes: 500_000,
            max_cdata_bytes: 16 * 1024 * 1024,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum XmlError {
    DtdForbidden,
    DepthLimitExceeded { limit: usize },
    TableDepthLimitExceeded { limit: usize },
    AttributeLimitExceeded { limit: usize },
    NodeLimitExceeded { limit: usize },
    CdataLimitExceeded { limit: usize },
    UndeclaredNamespacePrefix(String),
    InvalidUtf8,
    MalformedSyntax(&'static str),
    MismatchedClosingTag { expected: String, found: String },
    UnclosedTags,
}

impl fmt::Display for XmlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DtdForbidden => write!(f, "XML DOCTYPE/DTD declarations are forbidden"),
            Self::DepthLimitExceeded { limit } => {
                write!(f, "XML element nesting depth exceeded limit ({})", limit)
            }
            Self::TableDepthLimitExceeded { limit } => {
                write!(f, "nested <w:tbl> depth exceeded limit ({})", limit)
            }
            Self::AttributeLimitExceeded { limit } => {
                write!(f, "XML attribute count exceeded limit ({})", limit)
            }
            Self::NodeLimitExceeded { limit } => {
                write!(f, "XML node count exceeded limit ({})", limit)
            }
            Self::CdataLimitExceeded { limit } => {
                write!(f, "XML CDATA byte length exceeded limit ({})", limit)
            }
            Self::UndeclaredNamespacePrefix(pfx) => {
                write!(f, "undeclared XML namespace prefix '{}'", pfx)
            }
            Self::InvalidUtf8 => write!(f, "invalid UTF-8 sequence in XML input"),
            Self::MalformedSyntax(msg) => write!(f, "malformed XML syntax: {}", msg),
            Self::MismatchedClosingTag { expected, found } => write!(
                f,
                "mismatched XML closing tag: expected </{}>, found </{}>",
                expected, found
            ),
            Self::UnclosedTags => write!(f, "unclosed XML elements at end of document"),
        }
    }
}

impl std::error::Error for XmlError {}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NamespaceRegistry {
    pub bindings: Vec<(String, String)>,
}

impl NamespaceRegistry {
    pub fn insert_or_keep(&mut self, attr_name: String, uri: String) {
        if !self.bindings.iter().any(|(k, _)| k == &attr_name) {
            self.bindings.push((attr_name, uri));
        }
    }

    pub fn uri_for_prefix(&self, prefix: &str) -> Option<&str> {
        let key = if prefix.is_empty() {
            "xmlns".to_string()
        } else {
            format!("xmlns:{}", prefix)
        };
        self.bindings
            .iter()
            .find(|(k, _)| k == &key)
            .map(|(_, v)| v.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XmlElement {
    pub qname: String,
    pub attrs: Vec<(String, String)>,
    pub children: Vec<XmlNode>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum XmlNode {
    Element(XmlElement),
    Text(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XmlDocument {
    pub declaration: Option<String>,
    pub root_namespaces: NamespaceRegistry,
    pub root: XmlElement,
}

impl XmlElement {
    pub fn new(qname: impl Into<String>) -> Self {
        Self {
            qname: qname.into(),
            attrs: Vec::new(),
            children: Vec::new(),
        }
    }

    pub fn local_name(&self) -> &str {
        match self.qname.find(':') {
            Some(idx) => &self.qname[idx + 1..],
            None => &self.qname,
        }
    }

    pub fn prefix(&self) -> &str {
        match self.qname.find(':') {
            Some(idx) => &self.qname[..idx],
            None => "",
        }
    }

    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }

    pub fn attr_by_local(&self, local: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| match k.find(':') {
                Some(idx) => &k[idx + 1..] == local,
                None => k == local,
            })
            .map(|(_, v)| v.as_str())
    }

    pub fn set_attr(&mut self, name: impl Into<String>, value: impl Into<String>) {
        let name = name.into();
        let value = value.into();
        if let Some(slot) = self.attrs.iter_mut().find(|(k, _)| k == &name) {
            slot.1 = value;
        } else {
            self.attrs.push((name, value));
        }
    }

    pub fn child_elements(&self) -> impl Iterator<Item = &XmlElement> {
        self.children.iter().filter_map(|n| match n {
            XmlNode::Element(el) => Some(el),
            XmlNode::Text(_) => None,
        })
    }

    pub fn find_child(&self, qname: &str) -> Option<&XmlElement> {
        self.child_elements().find(|el| el.qname == qname)
    }

    pub fn deep_text_concat(&self) -> String {
        let mut out = String::new();
        for c in &self.children {
            match c {
                XmlNode::Text(t) => out.push_str(t),
                XmlNode::Element(e) => out.push_str(&e.deep_text_concat()),
            }
        }
        out
    }

    pub fn text_concat(&self) -> String {
        let mut out = String::new();
        for c in &self.children {
            if let XmlNode::Text(t) = c {
                out.push_str(t);
            }
        }
        out
    }
}

#[inline]
pub fn is_valid_xml10_char(ch: char) -> bool {
    matches!(
        ch as u32,
        0x09 | 0x0A | 0x0D | 0x20..=0xD7FF | 0xE000..=0xFFFD | 0x10000..=0x10FFFF
    )
}

fn decode_utf16_bytes(raw: &[u8], little_endian: bool) -> Result<String, XmlError> {
    if !raw.len().is_multiple_of(2) {
        return Err(XmlError::InvalidUtf8);
    }
    let iter = raw.as_chunks::<2>().0.iter().map(|pair| {
        if little_endian {
            u16::from_le_bytes([pair[0], pair[1]])
        } else {
            u16::from_be_bytes([pair[0], pair[1]])
        }
    });
    let mut out = String::with_capacity(raw.len() / 2);
    for res in std::char::decode_utf16(iter) {
        let ch = res.map_err(|_| XmlError::InvalidUtf8)?;
        out.push(ch);
    }
    Ok(out)
}

pub fn parse_xml_bytes(bytes: &[u8], limits: &XmlLimits) -> Result<XmlDocument, XmlError> {
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        let src = crate::swar_scan::validate_utf8_str_swar(&bytes[3..])
            .map_err(|_| XmlError::InvalidUtf8)?;
        return parse_xml_str(src, limits);
    }
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let decoded = decode_utf16_bytes(&bytes[2..], true)?;
        return parse_xml_str(&decoded, limits);
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        let decoded = decode_utf16_bytes(&bytes[2..], false)?;
        return parse_xml_str(&decoded, limits);
    }
    if bytes.len() >= 4 && bytes[0] == b'<' && bytes[1] == 0 {
        let decoded = decode_utf16_bytes(bytes, true)?;
        return parse_xml_str(&decoded, limits);
    }
    if bytes.len() >= 4 && bytes[0] == 0 && bytes[1] == b'<' {
        let decoded = decode_utf16_bytes(bytes, false)?;
        return parse_xml_str(&decoded, limits);
    }
    let src = crate::swar_scan::validate_utf8_str_swar(bytes).map_err(|_| XmlError::InvalidUtf8)?;
    parse_xml_str(src, limits)
}

fn check_xml10_text(s: &str) -> Result<(), XmlError> {
    crate::swar_scan::validate_xml10_str_swar(s)
        .map_err(|_| XmlError::MalformedSyntax("forbidden XML 1.0 character"))
}

fn validate_scoped_prefixes(
    el: &XmlElement,
    ns_scopes: &[Vec<(String, String)>],
    enforce_root_ns: bool,
) -> Result<(), XmlError> {
    let is_declared = |pfx: &str| -> bool {
        if pfx.is_empty() || pfx == "xml" || pfx == "xmlns" {
            return true;
        }
        for frame in ns_scopes.iter().rev() {
            for (declared_pfx, uri) in frame {
                if declared_pfx == pfx {
                    return !uri.is_empty();
                }
            }
        }
        false
    };

    if enforce_root_ns {
        let epfx = el.prefix();
        if !epfx.is_empty() && !is_declared(epfx) {
            return Err(XmlError::UndeclaredNamespacePrefix(epfx.to_string()));
        }
        for (k, _) in &el.attrs {
            if k == "xmlns" || k.starts_with("xmlns:") {
                continue;
            }
            if let Some((apfx, _)) = k.split_once(':') {
                if !is_declared(apfx) {
                    return Err(XmlError::UndeclaredNamespacePrefix(apfx.to_string()));
                }
            }
        }
    }
    Ok(())
}

fn extract_ns_frame(attrs: &[(String, String)]) -> Result<Vec<(String, String)>, XmlError> {
    let mut frame = Vec::new();
    for (k, v) in attrs {
        if let Some(pfx) = k.strip_prefix("xmlns:") {
            if pfx.is_empty() || v.is_empty() {
                return Err(XmlError::MalformedSyntax(
                    "empty prefix or empty URI in xmlns:prefix declaration",
                ));
            }
            frame.push((pfx.to_string(), v.clone()));
        }
    }
    Ok(frame)
}

pub fn parse_xml_str(src: &str, limits: &XmlLimits) -> Result<XmlDocument, XmlError> {
    check_xml10_text(src)?;
    let bytes = src.as_bytes();
    let len = bytes.len();
    let mut pos = 0usize;
    let mut declaration: Option<String> = None;
    let mut stack: Vec<XmlElement> = Vec::with_capacity(32);
    let mut ns_scopes: Vec<Vec<(String, String)>> = Vec::with_capacity(32);
    let mut enforce_root_ns = false;
    let mut root: Option<XmlElement> = None;
    let mut node_count = 0usize;
    let mut active_table_depth = 0usize;
    let mut total_cdata_bytes = 0usize;

    while pos < len {
        if bytes[pos] == b'<' {
            if pos + 1 >= len {
                return Err(XmlError::MalformedSyntax("dangling '<'"));
            }
            if bytes[pos..].starts_with(b"<!--") {
                let end = find_subslice(&bytes[pos + 4..], b"-->")
                    .ok_or(XmlError::MalformedSyntax("unclosed comment"))?;
                let body = &bytes[pos + 4..pos + 4 + end];
                if find_subslice(body, b"--").is_some() || body.last() == Some(&b'-') {
                    return Err(XmlError::MalformedSyntax("illegal '--' inside XML comment"));
                }
                pos += 4 + end + 3;
                continue;
            }
            if bytes[pos..].starts_with(b"<![CDATA[") {
                if stack.is_empty() {
                    return Err(XmlError::MalformedSyntax("CDATA outside root element"));
                }
                let end = find_subslice(&bytes[pos + 9..], b"]]>")
                    .ok_or(XmlError::MalformedSyntax("unclosed CDATA"))?;
                total_cdata_bytes = total_cdata_bytes.saturating_add(end);
                if total_cdata_bytes > limits.max_cdata_bytes {
                    return Err(XmlError::CdataLimitExceeded {
                        limit: limits.max_cdata_bytes,
                    });
                }
                let raw = &src[pos + 9..pos + 9 + end];
                if let Some(parent) = stack.last_mut() {
                    parent.children.push(XmlNode::Text(raw.to_string()));
                }
                pos += 9 + end + 3;
                continue;
            }
            if bytes[pos + 1] == b'!' {
                return Err(XmlError::DtdForbidden);
            }
            if bytes[pos..].starts_with(b"<?") {
                let end = find_subslice(&bytes[pos + 2..], b"?>")
                    .ok_or(XmlError::MalformedSyntax("unclosed PI"))?;
                let pi_text = &src[pos..pos + 2 + end + 2];
                if declaration.is_none() && pi_text.starts_with("<?xml") {
                    if root.is_some() || !stack.is_empty() {
                        return Err(XmlError::MalformedSyntax(
                            "XML declaration must appear before root element",
                        ));
                    }
                    declaration = Some(pi_text.to_string());
                }
                pos += 2 + end + 2;
                continue;
            }
            if bytes[pos + 1] == b'/' {
                let gt = find_byte(&bytes[pos + 2..], b'>')
                    .ok_or(XmlError::MalformedSyntax("unclosed end tag"))?;
                let close_name = src[pos + 2..pos + 2 + gt].trim();
                let finished = stack
                    .pop()
                    .ok_or(XmlError::MalformedSyntax("unexpected closing tag"))?;
                let _ = ns_scopes.pop();
                if finished.qname != close_name {
                    return Err(XmlError::MismatchedClosingTag {
                        expected: finished.qname,
                        found: close_name.to_string(),
                    });
                }
                if is_table_tag(&finished.qname) {
                    active_table_depth = active_table_depth.saturating_sub(1);
                }
                if let Some(parent) = stack.last_mut() {
                    parent.children.push(XmlNode::Element(finished));
                } else {
                    if root.is_some() {
                        return Err(XmlError::MalformedSyntax("multiple root elements"));
                    }
                    root = Some(finished);
                }
                pos += 2 + gt + 1;
                continue;
            }

            if stack.is_empty() && root.is_some() {
                return Err(XmlError::MalformedSyntax("multiple root elements"));
            }

            node_count += 1;
            if node_count > limits.max_nodes {
                return Err(XmlError::NodeLimitExceeded {
                    limit: limits.max_nodes,
                });
            }
            if stack.len() + 1 > limits.max_depth {
                return Err(XmlError::DepthLimitExceeded {
                    limit: limits.max_depth,
                });
            }

            let (elem, self_closing, next_pos) = parse_start_tag(src, pos, limits)?;
            pos = next_pos;

            if stack.is_empty() {
                enforce_root_ns = elem
                    .attrs
                    .iter()
                    .any(|(k, _)| k == "xmlns" || k.starts_with("xmlns:"));
            }
            let frame = extract_ns_frame(&elem.attrs)?;
            ns_scopes.push(frame);
            validate_scoped_prefixes(&elem, &ns_scopes, enforce_root_ns)?;

            if is_table_tag(&elem.qname) && !self_closing {
                active_table_depth += 1;
                if active_table_depth > limits.max_table_depth {
                    return Err(XmlError::TableDepthLimitExceeded {
                        limit: limits.max_table_depth,
                    });
                }
            }
            if self_closing {
                let _ = ns_scopes.pop();
                if let Some(parent) = stack.last_mut() {
                    parent.children.push(XmlNode::Element(elem));
                } else {
                    root = Some(elem);
                }
            } else {
                stack.push(elem);
            }
        } else {
            let scan = crate::swar_scan::scan_text_delimiters_swar(&bytes[pos..]);
            let next_lt = pos + scan.stop_offset;
            let raw_text = &src[pos..next_lt];
            if let Some(parent) = stack.last_mut() {
                if !raw_text.is_empty() {
                    let decoded = if scan.has_entity {
                        unescape_xml(raw_text)?
                    } else {
                        raw_text.to_string()
                    };
                    parent.children.push(XmlNode::Text(decoded));
                }
            } else if !raw_text.trim().is_empty() {
                return Err(XmlError::MalformedSyntax("text outside root element"));
            }
            pos = next_lt;
        }
    }

    if !stack.is_empty() {
        return Err(XmlError::UnclosedTags);
    }
    let root_el = root.ok_or(XmlError::MalformedSyntax("empty XML document"))?;
    let mut root_namespaces = NamespaceRegistry::default();
    for (k, v) in &root_el.attrs {
        if k == "xmlns" || k.starts_with("xmlns:") {
            root_namespaces.insert_or_keep(k.clone(), v.clone());
        }
    }

    Ok(XmlDocument {
        declaration,
        root_namespaces,
        root: root_el,
    })
}

#[inline]
fn is_table_tag(qname: &str) -> bool {
    qname == "w:tbl" || qname == "tbl"
}

fn parse_start_tag(
    src: &str,
    start_lt: usize,
    limits: &XmlLimits,
) -> Result<(XmlElement, bool, usize), XmlError> {
    let bytes = src.as_bytes();
    let len = bytes.len();
    let mut i = start_lt + 1;

    let name_start = i;
    while i < len && !is_name_stop(bytes[i]) {
        i += 1;
    }
    if i == name_start {
        return Err(XmlError::MalformedSyntax("empty element name"));
    }
    let qname = src[name_start..i].to_string();
    if qname.starts_with(':') || qname.ends_with(':') {
        return Err(XmlError::MalformedSyntax("malformed QName colon"));
    }
    let mut attrs: Vec<(String, String)> = Vec::new();

    loop {
        while i < len && is_xml_ws(bytes[i]) {
            i += 1;
        }
        if i >= len {
            return Err(XmlError::MalformedSyntax("unterminated start tag"));
        }
        if bytes[i] == b'>' {
            return Ok((
                XmlElement {
                    qname,
                    attrs,
                    children: Vec::new(),
                },
                false,
                i + 1,
            ));
        }
        if bytes[i] == b'/' {
            if i + 1 < len && bytes[i + 1] == b'>' {
                return Ok((
                    XmlElement {
                        qname,
                        attrs,
                        children: Vec::new(),
                    },
                    true,
                    i + 2,
                ));
            }
            return Err(XmlError::MalformedSyntax("malformed self-closing tag"));
        }

        let attr_start = i;
        while i < len && !is_name_stop(bytes[i]) {
            i += 1;
        }
        if i == attr_start {
            return Err(XmlError::MalformedSyntax("expected attribute name"));
        }
        let attr_name = src[attr_start..i].to_string();
        if attr_name.starts_with(':') || attr_name.ends_with(':') {
            return Err(XmlError::MalformedSyntax("malformed attribute QName colon"));
        }
        if attrs.iter().any(|(existing, _)| existing == &attr_name) {
            return Err(XmlError::MalformedSyntax("duplicate XML attribute"));
        }
        while i < len && is_xml_ws(bytes[i]) {
            i += 1;
        }
        if i >= len || bytes[i] != b'=' {
            return Err(XmlError::MalformedSyntax(
                "expected '=' after attribute name",
            ));
        }
        i += 1;
        while i < len && is_xml_ws(bytes[i]) {
            i += 1;
        }
        if i >= len || (bytes[i] != b'"' && bytes[i] != b'\'') {
            return Err(XmlError::MalformedSyntax("expected quoted attribute value"));
        }
        let quote = bytes[i];
        i += 1;
        let val_start = i;
        let scan = crate::swar_scan::scan_attr_value_swar(&bytes[val_start..], quote)?;
        i = val_start + scan.value_len;
        let val = if scan.has_entity {
            unescape_xml(&src[val_start..i])?
        } else {
            src[val_start..i].to_string()
        };
        i += 1;

        if attrs.len() + 1 > limits.max_attributes_per_element {
            return Err(XmlError::AttributeLimitExceeded {
                limit: limits.max_attributes_per_element,
            });
        }
        attrs.push((attr_name, val));
    }
}

pub fn serialize_xml_document(doc: &XmlDocument) -> Vec<u8> {
    let mut out = String::with_capacity(1024);
    match &doc.declaration {
        Some(decl) => {
            out.push_str(decl);
            out.push('\n');
        }
        None => out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n"),
    }
    serialize_element_with_root_ns(&doc.root, &doc.root_namespaces.bindings, &mut out);
    out.into_bytes()
}

pub fn serialize_element(root: &XmlElement, out: &mut String) {
    serialize_element_with_root_ns(root, &[], out);
}

fn serialize_element_with_root_ns(
    root: &XmlElement,
    extra_root_ns: &[(String, String)],
    out: &mut String,
) {
    enum Frame<'a> {
        Enter(&'a XmlElement, bool),
        Exit(&'a str),
        Text(&'a str),
    }

    let mut stack = vec![Frame::Enter(root, true)];
    while let Some(frame) = stack.pop() {
        match frame {
            Frame::Enter(el, is_root) => {
                out.push('<');
                out.push_str(&el.qname);
                let needs_space_preserve = is_whitespace_significant_text_tag(&el.qname)
                    && el.children.iter().any(|c| match c {
                        XmlNode::Text(t) => {
                            t.starts_with(' ')
                                || t.ends_with(' ')
                                || t.contains('\t')
                                || t.starts_with('\n')
                        }
                        XmlNode::Element(_) => false,
                    })
                    && !el.attrs.iter().any(|(k, _)| k == "xml:space");

                if is_root && !extra_root_ns.is_empty() {
                    for (ns_k, ns_v) in extra_root_ns.iter().rev() {
                        if !el.attrs.iter().any(|(k, _)| k == ns_k) {
                            out.push(' ');
                            out.push_str(ns_k);
                            out.push_str("=\"");
                            push_escaped_attr(ns_v, out);
                            out.push('"');
                        }
                    }
                }

                for (k, v) in &el.attrs {
                    out.push(' ');
                    out.push_str(k);
                    out.push_str("=\"");
                    push_escaped_attr(v, out);
                    out.push('"');
                }
                if needs_space_preserve {
                    out.push_str(" xml:space=\"preserve\"");
                }
                if el.children.is_empty() {
                    out.push_str("/>");
                } else {
                    out.push('>');
                    stack.push(Frame::Exit(&el.qname));
                    for child in el.children.iter().rev() {
                        match child {
                            XmlNode::Element(cel) => stack.push(Frame::Enter(cel, false)),
                            XmlNode::Text(t) => stack.push(Frame::Text(t)),
                        }
                    }
                }
            }
            Frame::Exit(qname) => {
                out.push_str("</");
                out.push_str(qname);
                out.push('>');
            }
            Frame::Text(t) => push_escaped_text(t, out),
        }
    }
}

fn is_whitespace_significant_text_tag(qname: &str) -> bool {
    matches!(
        qname,
        "w:t" | "w:delText" | "w:instrText" | "w:delInstrText" | "t" | "delText"
    )
}

fn push_escaped_text(s: &str, out: &mut String) {
    crate::swar_scan::fast_escape_text_swar(s, out);
}

fn push_escaped_attr(s: &str, out: &mut String) {
    crate::swar_scan::fast_escape_attr_swar(s, out);
}

fn unescape_xml(raw: &str) -> Result<String, XmlError> {
    crate::swar_scan::fast_unescape_xml_swar(raw, false)
}

fn find_byte(hay: &[u8], needle: u8) -> Option<usize> {
    crate::swar_scan::find_byte_swar(hay, needle)
}

fn find_subslice(hay: &[u8], needle: &[u8]) -> Option<usize> {
    crate::swar_scan::find_subslice_swar(hay, needle)
}

impl XmlDocument {
    pub fn parse_streaming(bytes: &[u8], limits: &XmlLimits) -> Result<Self, XmlError> {
        let mut reader = crate::stream_pull::XmlPullReader::from_bytes(bytes, limits.clone())?;
        reader.collect_into_document()
    }

    pub fn canonical_bytes(&self) -> Vec<u8> {
        crate::stream_writer::canonicalize_xml_document(self)
    }

    pub fn preprocess_mc_word2024(&self) -> Result<Self, XmlError> {
        let prof = crate::mc_preprocessor::McCapabilityProfile::word_2024_desktop();
        crate::mc_preprocessor::preprocess_markup_compatibility(self, &prof)
    }

    pub fn query_xpath(&self, xpath: &str, mappings: &str) -> Result<Option<String>, XmlError> {
        let map = crate::xpath_query::parse_prefix_mappings(mappings);
        crate::xpath_query::evaluate_xpath_text(&self.root, xpath, &map)
    }
}

impl XmlElement {
    pub fn tree_stats(&self) -> crate::dom_patch::XmlTreeStats {
        crate::dom_patch::measure_xml_tree_stats(self)
    }

    pub fn attr_on_off(&self, attr_name: &str) -> Option<bool> {
        crate::xsd_datatypes::parse_st_on_off(self.attr(attr_name))
    }
}

impl XmlDocument {
    pub fn c14n_sha256_base64(&self) -> String {
        crate::c14n_digest::canonical_c14n_sha256_base64(
            self,
            &crate::c14n_digest::C14nOptions::default(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_doctype_and_custom_entities() {
        let xxe = r#"<?xml version="1.0"?><!DOCTYPE foo [<!ENTITY xxe "boom">]><w:document/>"#;
        assert_eq!(
            parse_xml_str(xxe, &XmlLimits::default()),
            Err(XmlError::DtdForbidden)
        );
    }

    #[test]
    fn enforces_depth_table_depth_and_attribute_ceilings() {
        let limits = XmlLimits {
            max_depth: 10,
            max_table_depth: 2,
            max_attributes_per_element: 2,
            max_nodes: 100,
            max_cdata_bytes: 4096,
        };
        let nested_tbl =
            "<w:document><w:tbl><w:tbl><w:tbl><w:tr/></w:tbl></w:tbl></w:tbl></w:document>";
        assert_eq!(
            parse_xml_str(nested_tbl, &limits),
            Err(XmlError::TableDepthLimitExceeded { limit: 2 })
        );
        let flood = r#"<a k1="1" k2="2" k3="3"/>"#;
        assert_eq!(
            parse_xml_str(flood, &limits),
            Err(XmlError::AttributeLimitExceeded { limit: 2 })
        );
    }

    #[test]
    fn preserves_significant_whitespace_and_root_namespaces_idempotently() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:w14="http://schemas.microsoft.com/office/word/2010/wordml"><w:body><w:p w14:paraId="1234ABCD"><w:r><w:t> 앞뒤 공백 </w:t></w:r></w:p></w:body></w:document>"#;
        let doc1 = parse_xml_str(xml, &XmlLimits::default()).unwrap();
        let bytes1 = serialize_xml_document(&doc1);
        let doc2 = parse_xml_bytes(&bytes1, &XmlLimits::default()).unwrap();
        let bytes2 = serialize_xml_document(&doc2);
        assert_eq!(bytes1, bytes2);
        let s = String::from_utf8(bytes1).unwrap();
        assert!(s.contains("xml:space=\"preserve\""));
        assert!(s.contains("xmlns:w14="));
    }
}
