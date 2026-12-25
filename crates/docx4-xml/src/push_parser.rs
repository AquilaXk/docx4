// SPDX-License-Identifier: MIT OR Apache-2.0
//! Chunk-fed incremental streaming XML push parser supporting arbitrary byte-boundary splits,
//! partial UTF-8 lead buffering, bounded state machine enforcement, and namespace tracking.

use crate::stream_pull::{ScopedNamespaceStack, XmlPullEvent};
use crate::swar_scan::{
    fast_unescape_xml_swar, find_byte_swar, find_subslice_swar, scan_attr_value_swar,
    scan_text_delimiters_swar, validate_utf8_swar, validate_xml10_str_swar,
};
use crate::{XmlError, XmlLimits};

/// Streaming chunked XML push parser that emits `XmlPullEvent` items as bytes arrive.
#[derive(Debug, Clone)]
pub struct IncrementalXmlPushParser {
    limits: XmlLimits,
    buf: Vec<u8>,
    consumed: usize,
    total_offset: usize,
    line: usize,
    col: usize,
    bom_checked: bool,
    open_stack: Vec<String>,
    table_depth: usize,
    node_count: usize,
    total_cdata_bytes: usize,
    ns_stack: ScopedNamespaceStack,
    pending_pop_ns: bool,
    finished: bool,
    seen_root: bool,
}

impl IncrementalXmlPushParser {
    /// Creates a new incremental XML push parser enforcing `limits`.
    pub fn new(limits: XmlLimits) -> Self {
        Self {
            limits,
            buf: Vec::with_capacity(4096),
            consumed: 0,
            total_offset: 0,
            line: 1,
            col: 1,
            bom_checked: false,
            open_stack: Vec::with_capacity(32),
            table_depth: 0,
            node_count: 0,
            total_cdata_bytes: 0,
            ns_stack: ScopedNamespaceStack::new(),
            pending_pop_ns: false,
            finished: false,
            seen_root: false,
        }
    }

    /// Returns `(total_byte_offset, line, column)` of the current parse cursor.
    pub fn cursor(&self) -> (usize, usize, usize) {
        (self.total_offset, self.line, self.col)
    }

    /// Returns the number of unconsumed bytes currently buffered awaiting completion.
    pub fn buffered_bytes(&self) -> usize {
        self.buf.len().saturating_sub(self.consumed)
    }

    /// Feeds the next chunk of raw XML bytes and returns all complete events parsed so far.
    pub fn feed(&mut self, chunk: &[u8]) -> Result<Vec<XmlPullEvent>, XmlError> {
        if self.finished {
            return Err(XmlError::MalformedSyntax("push parser already finished"));
        }
        self.buf.extend_from_slice(chunk);
        if !self.bom_checked {
            if self.buf.len() < 3 {
                return Ok(Vec::new());
            }
            self.bom_checked = true;
            if self.buf.starts_with(&[0xEF, 0xBB, 0xBF]) {
                self.consumed = 3;
                self.total_offset = 3;
            }
        }
        let mut events = Vec::new();
        self.drain_events(&mut events, false)?;
        self.compact_buffer();
        Ok(events)
    }

    /// Signals end-of-stream, flushes any trailing buffered content, and validates tag closure.
    pub fn finish(&mut self) -> Result<Vec<XmlPullEvent>, XmlError> {
        if self.finished {
            return Ok(Vec::new());
        }
        self.finished = true;
        if !self.bom_checked {
            self.bom_checked = true;
            if self.buf[self.consumed..].starts_with(&[0xEF, 0xBB, 0xBF]) {
                self.consumed += 3;
                self.total_offset += 3;
            }
        }
        let mut events = Vec::new();
        self.drain_events(&mut events, true)?;
        if self.consumed < self.buf.len() {
            return Err(XmlError::MalformedSyntax(
                "truncated trailing XML construct",
            ));
        }
        if let Some(unclosed) = self.open_stack.last() {
            return Err(XmlError::MismatchedClosingTag {
                expected: unclosed.clone(),
                found: String::from("<eof>"),
            });
        }
        if !self.seen_root {
            return Err(XmlError::MalformedSyntax("missing XML root element"));
        }
        events.push(XmlPullEvent::EndOfDocument);
        Ok(events)
    }

    fn compact_buffer(&mut self) {
        if self.consumed == 0 {
            return;
        }
        if self.consumed >= self.buf.len() {
            self.buf.clear();
            self.consumed = 0;
        } else if self.consumed >= 4096 {
            self.buf.drain(0..self.consumed);
            self.consumed = 0;
        }
    }

    fn advance(&mut self, count: usize) {
        let end = (self.consumed + count).min(self.buf.len());
        for &b in &self.buf[self.consumed..end] {
            if b == b'\n' {
                self.line += 1;
                self.col = 1;
            } else {
                self.col += 1;
            }
        }
        let delta = end - self.consumed;
        self.consumed = end;
        self.total_offset += delta;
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

    fn drain_events(&mut self, out: &mut Vec<XmlPullEvent>, eof: bool) -> Result<(), XmlError> {
        loop {
            if self.pending_pop_ns {
                self.ns_stack.pop_scope();
                self.pending_pop_ns = false;
            }
            let rem = &self.buf[self.consumed..];
            if rem.is_empty() {
                break;
            }
            let step = if rem[0] != b'<' {
                self.try_parse_text(eof)?
            } else {
                self.try_parse_markup(eof)?
            };
            match step {
                Some(ev) => out.push(ev),
                None => break,
            }
        }
        Ok(())
    }

    fn try_parse_text(&mut self, eof: bool) -> Result<Option<XmlPullEvent>, XmlError> {
        let rem = &self.buf[self.consumed..];
        let scan = scan_text_delimiters_swar(rem);
        let mut emit_len = scan.stop_offset;
        if emit_len == rem.len() && !eof {
            emit_len = safe_streaming_text_prefix(rem);
            if emit_len == 0 {
                return Ok(None);
            }
        }
        let raw_slice = &rem[..emit_len];
        validate_utf8_swar(raw_slice).map_err(|_| XmlError::InvalidUtf8)?;
        let text_str = std::str::from_utf8(raw_slice).map_err(|_| XmlError::InvalidUtf8)?;
        validate_xml10_str_swar(text_str)
            .map_err(|_| XmlError::MalformedSyntax("forbidden XML 1.0 character"))?;
        let start_off = self.total_offset;
        let decoded = if scan.has_entity || scan.has_cr {
            fast_unescape_xml_swar(text_str, true)?
        } else {
            text_str.to_string()
        };
        if self.open_stack.is_empty() && !decoded.trim().is_empty() {
            return Err(XmlError::MalformedSyntax("text outside root element"));
        }
        self.advance(emit_len);
        self.increment_nodes()?;
        Ok(Some(XmlPullEvent::Characters {
            text: decoded,
            byte_offset: start_off,
        }))
    }

    fn try_parse_markup(&mut self, eof: bool) -> Result<Option<XmlPullEvent>, XmlError> {
        let rem = &self.buf[self.consumed..];
        if rem.len() < 2 {
            return if eof {
                Err(XmlError::MalformedSyntax("dangling '<'"))
            } else {
                Ok(None)
            };
        }
        match rem[1] {
            b'!' => self.try_parse_bang(eof),
            b'?' => self.try_parse_pi(eof),
            b'/' => self.try_parse_end_tag(eof),
            _ => self.try_parse_start_tag(eof),
        }
    }

    fn try_parse_bang(&mut self, eof: bool) -> Result<Option<XmlPullEvent>, XmlError> {
        let rem = &self.buf[self.consumed..];
        if rem.starts_with(b"<!--") {
            let Some(end) = find_subslice_swar(&rem[4..], b"-->") else {
                return if eof {
                    Err(XmlError::MalformedSyntax("unterminated XML comment"))
                } else {
                    Ok(None)
                };
            };
            let body = &rem[4..4 + end];
            if find_subslice_swar(body, b"--").is_some() || body.last() == Some(&b'-') {
                return Err(XmlError::MalformedSyntax("illegal '--' inside XML comment"));
            }
            validate_utf8_swar(body).map_err(|_| XmlError::InvalidUtf8)?;
            let text = std::str::from_utf8(body)
                .map_err(|_| XmlError::InvalidUtf8)?
                .to_string();
            validate_xml10_str_swar(&text)
                .map_err(|_| XmlError::MalformedSyntax("forbidden XML 1.0 character"))?;
            let start_off = self.total_offset;
            self.advance(4 + end + 3);
            return Ok(Some(XmlPullEvent::Comment {
                text,
                byte_offset: start_off,
            }));
        }
        if rem.starts_with(b"<![CDATA[") {
            return self.try_parse_cdata(eof);
        }
        if rem.len() < 9 && !eof && (b"<!--".starts_with(rem) || b"<![CDATA[".starts_with(rem)) {
            return Ok(None);
        }
        Err(XmlError::DtdForbidden)
    }

    fn try_parse_cdata(&mut self, eof: bool) -> Result<Option<XmlPullEvent>, XmlError> {
        if self.open_stack.is_empty() {
            return Err(XmlError::MalformedSyntax("CDATA outside root element"));
        }
        let rem = &self.buf[self.consumed..];
        let Some(end) = find_subslice_swar(&rem[9..], b"]]>") else {
            return if eof {
                Err(XmlError::MalformedSyntax("unterminated CDATA section"))
            } else {
                Ok(None)
            };
        };
        self.total_cdata_bytes = self.total_cdata_bytes.saturating_add(end);
        if self.total_cdata_bytes > self.limits.max_cdata_bytes {
            return Err(XmlError::CdataLimitExceeded {
                limit: self.limits.max_cdata_bytes,
            });
        }
        let body = &rem[9..9 + end];
        validate_utf8_swar(body).map_err(|_| XmlError::InvalidUtf8)?;
        let text = std::str::from_utf8(body)
            .map_err(|_| XmlError::InvalidUtf8)?
            .to_string();
        validate_xml10_str_swar(&text)
            .map_err(|_| XmlError::MalformedSyntax("forbidden XML 1.0 character"))?;
        let start_off = self.total_offset;
        self.advance(9 + end + 3);
        self.increment_nodes()?;
        Ok(Some(XmlPullEvent::CData {
            text,
            byte_offset: start_off,
        }))
    }

    fn try_parse_pi(&mut self, eof: bool) -> Result<Option<XmlPullEvent>, XmlError> {
        let rem = &self.buf[self.consumed..];
        let Some(end) = find_subslice_swar(&rem[2..], b"?>") else {
            return if eof {
                Err(XmlError::MalformedSyntax(
                    "unterminated processing instruction",
                ))
            } else {
                Ok(None)
            };
        };
        let body = &rem[2..2 + end];
        validate_utf8_swar(body).map_err(|_| XmlError::InvalidUtf8)?;
        let content = std::str::from_utf8(body)
            .map_err(|_| XmlError::InvalidUtf8)?
            .trim()
            .to_string();
        let start_off = self.total_offset;
        self.advance(2 + end + 2);
        let split = content
            .find(|c: char| c.is_ascii_whitespace())
            .unwrap_or(content.len());
        let target = content[..split].to_string();
        let rest = content[split..].trim().to_string();
        if target.eq_ignore_ascii_case("xml") {
            let (version, encoding, standalone) = parse_decl_fields(&rest)?;
            Ok(Some(XmlPullEvent::Declaration {
                version,
                encoding,
                standalone,
            }))
        } else {
            Ok(Some(XmlPullEvent::ProcessingInstruction {
                target,
                data: rest,
                byte_offset: start_off,
            }))
        }
    }

    fn try_parse_end_tag(&mut self, eof: bool) -> Result<Option<XmlPullEvent>, XmlError> {
        let rem = &self.buf[self.consumed..];
        let Some(gt) = find_byte_swar(&rem[2..], b'>') else {
            return if eof {
                Err(XmlError::MalformedSyntax("unclosed end tag"))
            } else {
                Ok(None)
            };
        };
        let name_bytes = &rem[2..2 + gt];
        validate_utf8_swar(name_bytes).map_err(|_| XmlError::InvalidUtf8)?;
        let qname = std::str::from_utf8(name_bytes)
            .map_err(|_| XmlError::InvalidUtf8)?
            .trim()
            .to_string();
        let expected = self
            .open_stack
            .pop()
            .ok_or_else(|| XmlError::MismatchedClosingTag {
                expected: String::from("<none>"),
                found: qname.clone(),
            })?;
        if expected != qname {
            return Err(XmlError::MismatchedClosingTag {
                expected,
                found: qname,
            });
        }
        if is_table_local_name(&qname) {
            self.table_depth = self.table_depth.saturating_sub(1);
        }
        self.pending_pop_ns = true;
        let start_off = self.total_offset;
        let depth = self.open_stack.len();
        self.advance(2 + gt + 1);
        Ok(Some(XmlPullEvent::EndElement {
            qname,
            depth,
            byte_offset: start_off,
        }))
    }

    fn try_parse_start_tag(&mut self, eof: bool) -> Result<Option<XmlPullEvent>, XmlError> {
        let rem = &self.buf[self.consumed..];
        let Some(tag_len) = find_complete_start_tag_len(rem)? else {
            return if eof {
                Err(XmlError::MalformedSyntax("unterminated start tag"))
            } else {
                Ok(None)
            };
        };
        let tag_bytes = &rem[..tag_len];
        validate_utf8_swar(tag_bytes).map_err(|_| XmlError::InvalidUtf8)?;
        let tag_str = std::str::from_utf8(tag_bytes).map_err(|_| XmlError::InvalidUtf8)?;
        validate_xml10_str_swar(tag_str)
            .map_err(|_| XmlError::MalformedSyntax("forbidden XML 1.0 character"))?;
        let (qname, attrs, is_empty) = parse_buffered_start_tag(tag_str, &self.limits)?;
        if self.open_stack.is_empty() {
            if self.seen_root {
                return Err(XmlError::MalformedSyntax("multiple XML root elements"));
            }
            self.seen_root = true;
        }
        self.check_start_tag_limits(&qname, is_empty)?;
        let start_off = self.total_offset;
        let depth = self.open_stack.len();
        self.ns_stack.push_scope(&attrs);
        let ns_uri = self.ns_stack.resolve_qname(&qname);
        self.advance(tag_len);
        if is_empty {
            self.pending_pop_ns = true;
            Ok(Some(XmlPullEvent::EmptyElement {
                qname,
                namespace_uri: ns_uri,
                attrs,
                depth,
                byte_offset: start_off,
            }))
        } else {
            if is_table_local_name(&qname) {
                self.table_depth += 1;
            }
            self.open_stack.push(qname.clone());
            Ok(Some(XmlPullEvent::StartElement {
                qname,
                namespace_uri: ns_uri,
                attrs,
                depth,
                byte_offset: start_off,
            }))
        }
    }

    fn check_start_tag_limits(&mut self, qname: &str, is_empty: bool) -> Result<(), XmlError> {
        self.increment_nodes()?;
        if self.open_stack.len() + 1 > self.limits.max_depth {
            return Err(XmlError::DepthLimitExceeded {
                limit: self.limits.max_depth,
            });
        }
        if !is_empty
            && is_table_local_name(qname)
            && self.table_depth + 1 > self.limits.max_table_depth
        {
            return Err(XmlError::TableDepthLimitExceeded {
                limit: self.limits.max_table_depth,
            });
        }
        Ok(())
    }
}

/// Computes a safe prefix length for streaming text so we never split a UTF-8 sequence, entity, or CRLF.
fn safe_streaming_text_prefix(rem: &[u8]) -> usize {
    let mut end = rem.len();
    if end == 0 {
        return 0;
    }
    if rem[end - 1] == b'\r' {
        end -= 1;
    }
    let utf8_safe = trim_incomplete_utf8_tail(&rem[..end]);
    end = utf8_safe;
    if let Some(last_amp) = rem[..end].iter().rposition(|&b| b == b'&') {
        if find_byte_swar(&rem[last_amp + 1..end], b';').is_none() {
            end = last_amp;
        }
    }
    end
}

fn trim_incomplete_utf8_tail(bytes: &[u8]) -> usize {
    let len = bytes.len();
    if len == 0 {
        return 0;
    }
    let back = len.min(4);
    for k in 1..=back {
        let b = bytes[len - k];
        if b < 0x80 {
            return len;
        }
        if (b & 0xC0) != 0x80 {
            let expected = if b < 0xE0 {
                2
            } else if b < 0xF0 {
                3
            } else {
                4
            };
            return if k < expected { len - k } else { len };
        }
    }
    len.saturating_sub(back)
}

fn find_complete_start_tag_len(rem: &[u8]) -> Result<Option<usize>, XmlError> {
    let mut i = 1usize;
    let mut active_quote: Option<u8> = None;
    while i < rem.len() {
        let b = rem[i];
        match active_quote {
            Some(q) => {
                if b == q {
                    active_quote = None;
                } else if b == b'<' {
                    return Err(XmlError::MalformedSyntax(
                        "unescaped '<' in attribute value",
                    ));
                }
            }
            None => {
                if b == b'"' || b == b'\'' {
                    active_quote = Some(b);
                } else if b == b'>' {
                    return Ok(Some(i + 1));
                } else if b == b'<' {
                    return Err(XmlError::MalformedSyntax("unescaped '<' inside start tag"));
                }
            }
        }
        i += 1;
    }
    Ok(None)
}

type ParsedStartTag = (String, Vec<(String, String)>, bool);

fn parse_buffered_start_tag(tag: &str, limits: &XmlLimits) -> Result<ParsedStartTag, XmlError> {
    let bytes = tag.as_bytes();
    let len = bytes.len();
    let mut i = 1usize;
    let name_start = i;
    while i < len && !is_tag_name_stop(bytes[i]) {
        i += 1;
    }
    if i == name_start {
        return Err(XmlError::MalformedSyntax("empty element name"));
    }
    let qname = tag[name_start..i].to_string();
    let mut attrs: Vec<(String, String)> = Vec::new();
    loop {
        while i < len && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= len {
            return Err(XmlError::MalformedSyntax("unterminated start tag"));
        }
        if bytes[i] == b'>' {
            return Ok((qname, attrs, false));
        }
        if bytes[i] == b'/' && i + 1 < len && bytes[i + 1] == b'>' {
            return Ok((qname, attrs, true));
        }
        let (k, v, next_i) = parse_buffered_attr(tag, i)?;
        if attrs.iter().any(|(ek, _)| ek == &k) {
            return Err(XmlError::MalformedSyntax("duplicate XML attribute"));
        }
        attrs.push((k, v));
        if attrs.len() > limits.max_attributes_per_element {
            return Err(XmlError::AttributeLimitExceeded {
                limit: limits.max_attributes_per_element,
            });
        }
        i = next_i;
    }
}

fn parse_buffered_attr(tag: &str, mut i: usize) -> Result<(String, String, usize), XmlError> {
    let bytes = tag.as_bytes();
    let len = bytes.len();
    let k_start = i;
    while i < len && !is_tag_name_stop(bytes[i]) {
        i += 1;
    }
    if i == k_start {
        return Err(XmlError::MalformedSyntax("expected attribute name"));
    }
    let key = tag[k_start..i].to_string();
    while i < len && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    if i >= len || bytes[i] != b'=' {
        return Err(XmlError::MalformedSyntax(
            "expected '=' after attribute name",
        ));
    }
    i += 1;
    while i < len && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    if i >= len || (bytes[i] != b'"' && bytes[i] != b'\'') {
        return Err(XmlError::MalformedSyntax("expected quoted attribute value"));
    }
    let quote = bytes[i];
    i += 1;
    let scan = scan_attr_value_swar(&bytes[i..], quote)?;
    let raw_val = &tag[i..i + scan.value_len];
    let unescaped = if scan.has_entity {
        fast_unescape_xml_swar(raw_val, false)?
    } else {
        raw_val.to_string()
    };
    let val = if scan.has_norm_ws {
        normalize_attr_ws(&unescaped)
    } else {
        unescaped
    };
    Ok((key, val, i + scan.value_len + 1))
}

fn normalize_attr_ws(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\r' {
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
            out.push(' ');
        } else if ch == '\n' || ch == '\t' {
            out.push(' ');
        } else {
            out.push(ch);
        }
    }
    out
}

fn parse_decl_fields(rest: &str) -> Result<(String, Option<String>, Option<bool>), XmlError> {
    let mut version = String::from("1.0");
    let mut encoding = None;
    let mut standalone = None;
    let bytes = rest.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let k_start = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'=' {
            i += 1;
        }
        let key = &rest[k_start..i];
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
                "expected quote in XML declaration",
            ));
        }
        let q = bytes[i];
        i += 1;
        let close = find_byte_swar(&bytes[i..], q).ok_or(XmlError::MalformedSyntax(
            "unterminated XML declaration value",
        ))?;
        let val = &rest[i..i + close];
        match key {
            "version" => version = val.to_string(),
            "encoding" => encoding = Some(val.to_string()),
            "standalone" => standalone = Some(val.eq_ignore_ascii_case("yes")),
            _ => {}
        }
        i += close + 1;
    }
    Ok((version, encoding, standalone))
}

#[inline]
fn is_tag_name_stop(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\r' | b'\n' | b'>' | b'/' | b'=' | b'<')
}

#[inline]
fn is_table_local_name(qname: &str) -> bool {
    match qname.find(':') {
        Some(idx) => &qname[idx + 1..] == "tbl",
        None => qname == "tbl",
    }
}
