// SPDX-License-Identifier: MIT OR Apache-2.0
//! Pure-Rust zero-dependency RFC 8259 recursive-descent JSON parser, canonical/pretty serializer,
//! and full-fidelity bidirectional `IntermediateDoc` / `WordDocument` <-> JSON AST codec.

use crate::ir::{docx_bytes_to_ir, ir_to_docx_bytes, IntermediateDoc, IrBlock, IrCell, RichSpan};
use docx4_crypto::{b64_decode, b64_encode};
use docx4_model::OpcPackageModelExt;
use docx4_model::{Justification, WordDocument};
use docx4_omml::{format_omml_to_latex, parse_latex_math_to_omml};
use docx4_opc::{OpcPackage, PackageLimits};
use docx4_xml::XmlLimits;
use std::collections::BTreeMap;

/// Canonical JSON AST schema identifier emitted in serialized documents.
pub const JSON_AST_SCHEMA_VERSION: &str = "docx4-ast/1.0";

/// Fail-Closed security bounds for JSON parsing and JSON AST decoding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JsonLimits {
    pub max_input_bytes: usize,
    pub max_depth: usize,
    pub max_nodes: usize,
    pub max_string_bytes: usize,
    pub max_collection_len: usize,
}

impl Default for JsonLimits {
    fn default() -> Self {
        Self {
            max_input_bytes: 64 * 1024 * 1024,
            max_depth: 64,
            max_nodes: 500_000,
            max_string_bytes: 16 * 1024 * 1024,
            max_collection_len: 100_000,
        }
    }
}

/// Error returned when parsing RFC 8259 JSON or decoding a JSON AST fails.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum JsonError {
    InputTooLarge { bytes: usize, limit: usize },
    InvalidUtf8,
    UnexpectedEof { offset: usize },
    UnexpectedByte { offset: usize, byte: u8 },
    TrailingContent { offset: usize },
    MaxDepthExceeded { depth: usize, limit: usize },
    MaxNodesExceeded { nodes: usize, limit: usize },
    StringTooLong { bytes: usize, limit: usize },
    CollectionTooLarge { len: usize, limit: usize },
    InvalidEscape { offset: usize },
    InvalidNumber { offset: usize },
    SchemaError(String),
}

impl std::fmt::Display for JsonError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InputTooLarge { bytes, limit } => {
                write!(f, "JSON input {} exceeds limit {}", bytes, limit)
            }
            Self::InvalidUtf8 => write!(f, "JSON input is not valid UTF-8"),
            Self::UnexpectedEof { offset } => {
                write!(f, "Unexpected EOF in JSON at byte {}", offset)
            }
            Self::UnexpectedByte { offset, byte } => {
                write!(f, "Unexpected byte 0x{:02X} at offset {}", byte, offset)
            }
            Self::TrailingContent { offset } => {
                write!(f, "Trailing content in JSON at offset {}", offset)
            }
            Self::MaxDepthExceeded { depth, limit } => {
                write!(f, "JSON depth {} exceeds limit {}", depth, limit)
            }
            Self::MaxNodesExceeded { nodes, limit } => {
                write!(f, "JSON node count {} exceeds limit {}", nodes, limit)
            }
            Self::StringTooLong { bytes, limit } => {
                write!(f, "JSON string length {} exceeds limit {}", bytes, limit)
            }
            Self::CollectionTooLarge { len, limit } => {
                write!(f, "JSON collection length {} exceeds limit {}", len, limit)
            }
            Self::InvalidEscape { offset } => {
                write!(f, "Invalid JSON string escape at offset {}", offset)
            }
            Self::InvalidNumber { offset } => write!(f, "Invalid JSON number at offset {}", offset),
            Self::SchemaError(msg) => write!(f, "JSON AST schema error: {}", msg),
        }
    }
}

impl std::error::Error for JsonError {}

/// Pure-Rust RFC 8259 JSON value DOM using deterministic `BTreeMap` object ordering.
#[derive(Debug, Clone, PartialEq)]
pub enum JsonValue {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    String(String),
    Array(Vec<JsonValue>),
    Object(BTreeMap<String, JsonValue>),
}

impl JsonValue {
    /// Returns the inner string slice if this value is `JsonValue::String`.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(s) => Some(s.as_str()),
            _ => None,
        }
    }

    /// Returns the inner boolean if this value is `JsonValue::Bool`.
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(b) => Some(*b),
            _ => None,
        }
    }

    /// Returns the inner integer if this value is `JsonValue::Int` (or integral float).
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Int(n) => Some(*n),
            Self::Float(v) if v.is_finite() && v.fract() == 0.0 => Some(*v as i64),
            _ => None,
        }
    }

    /// Returns the inner slice if this value is `JsonValue::Array`.
    pub(crate) fn as_array(&self) -> Option<&[JsonValue]> {
        match self {
            Self::Array(arr) => Some(arr.as_slice()),
            _ => None,
        }
    }

    /// Returns the inner map if this value is `JsonValue::Object`.
    pub(crate) fn as_object(&self) -> Option<&BTreeMap<String, JsonValue>> {
        match self {
            Self::Object(obj) => Some(obj),
            _ => None,
        }
    }

    /// Looks up a field by key when this value is `JsonValue::Object`.
    pub fn get(&self, key: &str) -> Option<&JsonValue> {
        self.as_object()?.get(key)
    }
}

struct JsonParser<'a> {
    src: &'a str,
    bytes: &'a [u8],
    pos: usize,
    limits: JsonLimits,
    nodes: usize,
}

impl<'a> JsonParser<'a> {
    fn new(src: &'a str, limits: JsonLimits) -> Self {
        Self {
            src,
            bytes: src.as_bytes(),
            pos: 0,
            limits,
            nodes: 0,
        }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() {
            match self.bytes[self.pos] {
                b' ' | b'\t' | b'\r' | b'\n' => self.pos += 1,
                _ => break,
            }
        }
    }

    fn bump_node(&mut self) -> Result<(), JsonError> {
        self.nodes += 1;
        if self.nodes > self.limits.max_nodes {
            return Err(JsonError::MaxNodesExceeded {
                nodes: self.nodes,
                limit: self.limits.max_nodes,
            });
        }
        Ok(())
    }

    fn parse_value(&mut self, depth: usize) -> Result<JsonValue, JsonError> {
        if depth > self.limits.max_depth {
            return Err(JsonError::MaxDepthExceeded {
                depth,
                limit: self.limits.max_depth,
            });
        }
        self.bump_node()?;
        self.skip_ws();
        if self.pos >= self.bytes.len() {
            return Err(JsonError::UnexpectedEof { offset: self.pos });
        }
        match self.bytes[self.pos] {
            b'n' => self.parse_literal(b"null", JsonValue::Null),
            b't' => self.parse_literal(b"true", JsonValue::Bool(true)),
            b'f' => self.parse_literal(b"false", JsonValue::Bool(false)),
            b'"' => self.parse_string().map(JsonValue::String),
            b'[' => self.parse_array(depth + 1),
            b'{' => self.parse_object(depth + 1),
            b'-' | b'0'..=b'9' => self.parse_number(),
            byte => Err(JsonError::UnexpectedByte {
                offset: self.pos,
                byte,
            }),
        }
    }

    fn parse_literal(&mut self, lit: &[u8], val: JsonValue) -> Result<JsonValue, JsonError> {
        if self.pos + lit.len() > self.bytes.len() {
            return Err(JsonError::UnexpectedEof { offset: self.pos });
        }
        if &self.bytes[self.pos..self.pos + lit.len()] == lit {
            self.pos += lit.len();
            Ok(val)
        } else {
            Err(JsonError::UnexpectedByte {
                offset: self.pos,
                byte: self.bytes[self.pos],
            })
        }
    }

    fn parse_string(&mut self) -> Result<String, JsonError> {
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b == b'"' {
                self.pos += 1;
                return Ok(out);
            }
            if b == b'\\' {
                self.pos += 1;
                let ch = self.parse_escape()?;
                out.push(ch);
            } else if b < 0x20 {
                return Err(JsonError::UnexpectedByte {
                    offset: self.pos,
                    byte: b,
                });
            } else {
                let start = self.pos;
                while self.pos < self.bytes.len() {
                    let c = self.bytes[self.pos];
                    if c == b'"' || c == b'\\' || c < 0x20 {
                        break;
                    }
                    self.pos += 1;
                }
                out.push_str(&self.src[start..self.pos]);
            }
            if out.len() > self.limits.max_string_bytes {
                return Err(JsonError::StringTooLong {
                    bytes: out.len(),
                    limit: self.limits.max_string_bytes,
                });
            }
        }
        Err(JsonError::UnexpectedEof { offset: self.pos })
    }

    fn parse_escape(&mut self) -> Result<char, JsonError> {
        if self.pos >= self.bytes.len() {
            return Err(JsonError::UnexpectedEof { offset: self.pos });
        }
        let esc = self.bytes[self.pos];
        self.pos += 1;
        match esc {
            b'"' => Ok('"'),
            b'\\' => Ok('\\'),
            b'/' => Ok('/'),
            b'b' => Ok('\u{0008}'),
            b'f' => Ok('\u{000C}'),
            b'n' => Ok('\n'),
            b'r' => Ok('\r'),
            b't' => Ok('\t'),
            b'u' => self.parse_unicode_escape(),
            _ => Err(JsonError::InvalidEscape {
                offset: self.pos.saturating_sub(1),
            }),
        }
    }

    fn parse_unicode_escape(&mut self) -> Result<char, JsonError> {
        let code = self.read_hex4()?;
        if (0xD800..=0xDBFF).contains(&code) {
            if self.pos + 2 > self.bytes.len()
                || self.bytes[self.pos] != b'\\'
                || self.bytes[self.pos + 1] != b'u'
            {
                return Err(JsonError::InvalidEscape { offset: self.pos });
            }
            self.pos += 2;
            let lo = self.read_hex4()?;
            if !(0xDC00..=0xDFFF).contains(&lo) {
                return Err(JsonError::InvalidEscape { offset: self.pos });
            }
            let scalar = 0x10000u32 + (((code as u32 - 0xD800) << 10) | (lo as u32 - 0xDC00));
            return char::from_u32(scalar).ok_or(JsonError::InvalidEscape { offset: self.pos });
        }
        if (0xDC00..=0xDFFF).contains(&code) {
            return Err(JsonError::InvalidEscape { offset: self.pos });
        }
        char::from_u32(code as u32).ok_or(JsonError::InvalidEscape { offset: self.pos })
    }

    fn read_hex4(&mut self) -> Result<u16, JsonError> {
        if self.pos + 4 > self.bytes.len() {
            return Err(JsonError::UnexpectedEof { offset: self.pos });
        }
        let slice = &self.src[self.pos..self.pos + 4];
        let val = u16::from_str_radix(slice, 16)
            .map_err(|_| JsonError::InvalidEscape { offset: self.pos })?;
        self.pos += 4;
        Ok(val)
    }

    fn parse_number(&mut self) -> Result<JsonValue, JsonError> {
        let start = self.pos;
        if self.pos < self.bytes.len() && self.bytes[self.pos] == b'-' {
            self.pos += 1;
        }
        if self.pos >= self.bytes.len() {
            return Err(JsonError::InvalidNumber { offset: start });
        }
        if self.bytes[self.pos] == b'0' {
            self.pos += 1;
        } else if self.bytes[self.pos].is_ascii_digit() {
            while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                self.pos += 1;
            }
        } else {
            return Err(JsonError::InvalidNumber { offset: start });
        }

        let mut is_float = false;
        if self.pos < self.bytes.len() && self.bytes[self.pos] == b'.' {
            is_float = true;
            self.pos += 1;
            let frac_start = self.pos;
            while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                self.pos += 1;
            }
            if self.pos == frac_start {
                return Err(JsonError::InvalidNumber { offset: start });
            }
        }
        if self.pos < self.bytes.len() && matches!(self.bytes[self.pos], b'e' | b'E') {
            is_float = true;
            self.pos += 1;
            if self.pos < self.bytes.len() && matches!(self.bytes[self.pos], b'+' | b'-') {
                self.pos += 1;
            }
            let exp_start = self.pos;
            while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                self.pos += 1;
            }
            if self.pos == exp_start {
                return Err(JsonError::InvalidNumber { offset: start });
            }
        }

        let token = &self.src[start..self.pos];
        if !is_float {
            if let Ok(iv) = token.parse::<i64>() {
                return Ok(JsonValue::Int(iv));
            }
        }
        let fv = token
            .parse::<f64>()
            .map_err(|_| JsonError::InvalidNumber { offset: start })?;
        if !fv.is_finite() {
            return Err(JsonError::InvalidNumber { offset: start });
        }
        Ok(JsonValue::Float(fv))
    }

    fn parse_array(&mut self, depth: usize) -> Result<JsonValue, JsonError> {
        self.pos += 1;
        self.skip_ws();
        let mut items = Vec::new();
        if self.pos < self.bytes.len() && self.bytes[self.pos] == b']' {
            self.pos += 1;
            return Ok(JsonValue::Array(items));
        }
        loop {
            if items.len() >= self.limits.max_collection_len {
                return Err(JsonError::CollectionTooLarge {
                    len: items.len() + 1,
                    limit: self.limits.max_collection_len,
                });
            }
            items.push(self.parse_value(depth)?);
            self.skip_ws();
            if self.pos >= self.bytes.len() {
                return Err(JsonError::UnexpectedEof { offset: self.pos });
            }
            match self.bytes[self.pos] {
                b',' => self.pos += 1,
                b']' => {
                    self.pos += 1;
                    return Ok(JsonValue::Array(items));
                }
                byte => {
                    return Err(JsonError::UnexpectedByte {
                        offset: self.pos,
                        byte,
                    });
                }
            }
        }
    }

    fn parse_object(&mut self, depth: usize) -> Result<JsonValue, JsonError> {
        self.pos += 1;
        self.skip_ws();
        let mut map = BTreeMap::new();
        if self.pos < self.bytes.len() && self.bytes[self.pos] == b'}' {
            self.pos += 1;
            return Ok(JsonValue::Object(map));
        }
        loop {
            if map.len() >= self.limits.max_collection_len {
                return Err(JsonError::CollectionTooLarge {
                    len: map.len() + 1,
                    limit: self.limits.max_collection_len,
                });
            }
            self.skip_ws();
            if self.pos >= self.bytes.len() {
                return Err(JsonError::UnexpectedEof { offset: self.pos });
            }
            if self.bytes[self.pos] != b'"' {
                return Err(JsonError::UnexpectedByte {
                    offset: self.pos,
                    byte: self.bytes[self.pos],
                });
            }
            let key = self.parse_string()?;
            self.skip_ws();
            if self.pos >= self.bytes.len() || self.bytes[self.pos] != b':' {
                return Err(JsonError::UnexpectedByte {
                    offset: self.pos,
                    byte: self.bytes.get(self.pos).copied().unwrap_or(0),
                });
            }
            self.pos += 1;
            let val = self.parse_value(depth)?;
            map.insert(key, val);
            self.skip_ws();
            if self.pos >= self.bytes.len() {
                return Err(JsonError::UnexpectedEof { offset: self.pos });
            }
            match self.bytes[self.pos] {
                b',' => self.pos += 1,
                b'}' => {
                    self.pos += 1;
                    return Ok(JsonValue::Object(map));
                }
                byte => {
                    return Err(JsonError::UnexpectedByte {
                        offset: self.pos,
                        byte,
                    });
                }
            }
        }
    }
}

/// Parses an RFC 8259 JSON string enforcing Fail-Closed depth, size, and node budgets.
pub fn parse_json_str(src: &str, limits: JsonLimits) -> Result<JsonValue, JsonError> {
    if src.len() > limits.max_input_bytes {
        return Err(JsonError::InputTooLarge {
            bytes: src.len(),
            limit: limits.max_input_bytes,
        });
    }
    let trimmed = src.strip_prefix('\u{FEFF}').unwrap_or(src);
    let mut parser = JsonParser::new(trimmed, limits);
    let val = parser.parse_value(0)?;
    parser.skip_ws();
    if parser.pos != parser.bytes.len() {
        return Err(JsonError::TrailingContent { offset: parser.pos });
    }
    Ok(val)
}

/// Parses a UTF-8 JSON byte slice with Fail-Closed limits.
pub fn parse_json_bytes(bytes: &[u8], limits: JsonLimits) -> Result<JsonValue, JsonError> {
    if bytes.len() > limits.max_input_bytes {
        return Err(JsonError::InputTooLarge {
            bytes: bytes.len(),
            limit: limits.max_input_bytes,
        });
    }
    let s = std::str::from_utf8(bytes).map_err(|_| JsonError::InvalidUtf8)?;
    parse_json_str(s, limits)
}

/// Serializes a `JsonValue` into compact canonical RFC 8259 JSON (sorted object keys).
pub fn serialize_json_compact(val: &JsonValue) -> String {
    let mut out = String::new();
    write_json_value(val, &mut out, None, 0);
    out
}

/// Serializes a `JsonValue` into indented canonical RFC 8259 JSON.
pub fn serialize_json_pretty(val: &JsonValue, indent_spaces: usize) -> String {
    let mut out = String::new();
    write_json_value(val, &mut out, Some(indent_spaces), 0);
    out
}

fn write_json_value(val: &JsonValue, out: &mut String, indent: Option<usize>, level: usize) {
    match val {
        JsonValue::Null => out.push_str("null"),
        JsonValue::Bool(true) => out.push_str("true"),
        JsonValue::Bool(false) => out.push_str("false"),
        JsonValue::Int(n) => out.push_str(&n.to_string()),
        JsonValue::Float(f) => {
            if f.is_finite() {
                let s = f.to_string();
                out.push_str(&s);
                if !s.contains('.') && !s.contains('e') && !s.contains('E') {
                    out.push_str(".0");
                }
            } else {
                out.push_str("null");
            }
        }
        JsonValue::String(s) => write_json_escaped_str(s, out),
        JsonValue::Array(items) => write_json_array(items, out, indent, level),
        JsonValue::Object(map) => write_json_object(map, out, indent, level),
    }
}

fn write_json_array(items: &[JsonValue], out: &mut String, indent: Option<usize>, level: usize) {
    if items.is_empty() {
        out.push_str("[]");
        return;
    }
    out.push('[');
    for (idx, item) in items.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        if let Some(sp) = indent {
            out.push('\n');
            push_spaces(out, (level + 1) * sp);
        }
        write_json_value(item, out, indent, level + 1);
    }
    if let Some(sp) = indent {
        out.push('\n');
        push_spaces(out, level * sp);
    }
    out.push(']');
}

fn write_json_object(
    map: &BTreeMap<String, JsonValue>,
    out: &mut String,
    indent: Option<usize>,
    level: usize,
) {
    if map.is_empty() {
        out.push_str("{}");
        return;
    }
    out.push('{');
    for (idx, (k, v)) in map.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        if let Some(sp) = indent {
            out.push('\n');
            push_spaces(out, (level + 1) * sp);
        }
        write_json_escaped_str(k, out);
        out.push(':');
        if indent.is_some() {
            out.push(' ');
        }
        write_json_value(v, out, indent, level + 1);
    }
    if let Some(sp) = indent {
        out.push('\n');
        push_spaces(out, level * sp);
    }
    out.push('}');
}

fn push_spaces(out: &mut String, n: usize) {
    for _ in 0..n {
        out.push(' ');
    }
}

fn write_json_escaped_str(s: &str, out: &mut String) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{0008}' => out.push_str("\\b"),
            '\u{000C}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Converts an `IntermediateDoc` into a canonical versioned `JsonValue` AST.
pub fn ir_to_json_value(ir: &IntermediateDoc) -> JsonValue {
    let mut root = BTreeMap::new();
    root.insert(
        "schema_version".to_string(),
        JsonValue::String(JSON_AST_SCHEMA_VERSION.to_string()),
    );
    if let Some(t) = &ir.title {
        root.insert("title".to_string(), JsonValue::String(t.clone()));
    }
    if let Some(a) = &ir.author {
        root.insert("author".to_string(), JsonValue::String(a.clone()));
    }
    let blocks: Vec<JsonValue> = ir.blocks.iter().map(ir_block_to_json).collect();
    root.insert("blocks".to_string(), JsonValue::Array(blocks));

    let media: Vec<JsonValue> = ir
        .media
        .iter()
        .map(|(path, mime, data)| {
            let mut m = BTreeMap::new();
            m.insert("path".to_string(), JsonValue::String(path.clone()));
            m.insert("mime".to_string(), JsonValue::String(mime.clone()));
            m.insert(
                "data_base64".to_string(),
                JsonValue::String(b64_encode(data)),
            );
            JsonValue::Object(m)
        })
        .collect();
    root.insert("media".to_string(), JsonValue::Array(media));
    JsonValue::Object(root)
}

fn ir_block_to_json(blk: &IrBlock) -> JsonValue {
    let mut obj = BTreeMap::new();
    match blk {
        IrBlock::Paragraph {
            heading_level,
            list_ordered,
            list_level,
            blockquote,
            code_block_lang,
            align,
            spans,
            source_lines,
        } => {
            obj.insert(
                "type".to_string(),
                JsonValue::String("paragraph".to_string()),
            );
            if let Some(h) = heading_level {
                obj.insert("heading_level".to_string(), JsonValue::Int(*h as i64));
            }
            if let Some(ord) = list_ordered {
                obj.insert("list_ordered".to_string(), JsonValue::Bool(*ord));
                obj.insert("list_level".to_string(), JsonValue::Int(*list_level as i64));
            }
            if *blockquote {
                obj.insert("blockquote".to_string(), JsonValue::Bool(true));
            }
            if let Some(lang) = code_block_lang {
                obj.insert(
                    "code_block_lang".to_string(),
                    JsonValue::String(lang.clone()),
                );
            }
            obj.insert(
                "align".to_string(),
                JsonValue::String(justification_to_str(*align).to_string()),
            );
            obj.insert(
                "spans".to_string(),
                JsonValue::Array(spans.iter().map(rich_span_to_json).collect()),
            );
            insert_source_lines(&mut obj, *source_lines);
        }
        IrBlock::Table {
            col_widths_twip,
            rows,
            header_rows,
            source_lines,
        } => {
            obj.insert("type".to_string(), JsonValue::String("table".to_string()));
            obj.insert(
                "header_rows".to_string(),
                JsonValue::Int(*header_rows as i64),
            );
            obj.insert(
                "col_widths_twip".to_string(),
                JsonValue::Array(
                    col_widths_twip
                        .iter()
                        .map(|&w| JsonValue::Int(w as i64))
                        .collect(),
                ),
            );
            let j_rows = rows
                .iter()
                .map(|r| JsonValue::Array(r.iter().map(ir_cell_to_json).collect()))
                .collect();
            obj.insert("rows".to_string(), JsonValue::Array(j_rows));
            insert_source_lines(&mut obj, *source_lines);
        }
        IrBlock::DisplayMath { expr, source_lines } => {
            obj.insert(
                "type".to_string(),
                JsonValue::String("display_math".to_string()),
            );
            obj.insert(
                "latex".to_string(),
                JsonValue::String(format_omml_to_latex(expr)),
            );
            insert_source_lines(&mut obj, *source_lines);
        }
    }
    JsonValue::Object(obj)
}

fn insert_source_lines(obj: &mut BTreeMap<String, JsonValue>, sl: Option<(usize, usize)>) {
    if let Some((s, e)) = sl {
        obj.insert(
            "source_lines".to_string(),
            JsonValue::Array(vec![JsonValue::Int(s as i64), JsonValue::Int(e as i64)]),
        );
    }
}

fn ir_cell_to_json(cell: &IrCell) -> JsonValue {
    let mut obj = BTreeMap::new();
    obj.insert("col_span".to_string(), JsonValue::Int(cell.col_span as i64));
    if cell.is_header {
        obj.insert("is_header".to_string(), JsonValue::Bool(true));
    }
    let paras = cell
        .paragraphs
        .iter()
        .map(|ps| JsonValue::Array(ps.iter().map(rich_span_to_json).collect()))
        .collect();
    obj.insert("paragraphs".to_string(), JsonValue::Array(paras));
    JsonValue::Object(obj)
}

fn rich_span_to_json(sp: &RichSpan) -> JsonValue {
    let mut obj = BTreeMap::new();
    obj.insert("text".to_string(), JsonValue::String(sp.text.clone()));
    if sp.bold {
        obj.insert("bold".to_string(), JsonValue::Bool(true));
    }
    if sp.italic {
        obj.insert("italic".to_string(), JsonValue::Bool(true));
    }
    if sp.underline {
        obj.insert("underline".to_string(), JsonValue::Bool(true));
    }
    if sp.strike {
        obj.insert("strike".to_string(), JsonValue::Bool(true));
    }
    if sp.code {
        obj.insert("code".to_string(), JsonValue::Bool(true));
    }
    if let Some(c) = &sp.color_hex {
        obj.insert("color_hex".to_string(), JsonValue::String(c.clone()));
    }
    if let Some(sz) = sp.size_hps {
        obj.insert("size_hps".to_string(), JsonValue::Int(sz as i64));
    }
    if let Some(u) = &sp.link_url {
        obj.insert("link_url".to_string(), JsonValue::String(u.clone()));
    }
    if let Some(ft) = &sp.footnote_text {
        obj.insert("footnote_text".to_string(), JsonValue::String(ft.clone()));
    }
    if let Some(m) = &sp.inline_math {
        obj.insert(
            "inline_math_latex".to_string(),
            JsonValue::String(format_omml_to_latex(m)),
        );
    }
    JsonValue::Object(obj)
}

fn justification_to_str(j: Justification) -> &'static str {
    match j {
        Justification::Center => "center",
        Justification::End => "end",
        Justification::Both => "both",
        Justification::Distribute => "distribute",
        _ => "start",
    }
}

fn str_to_justification(s: &str) -> Justification {
    match s.to_ascii_lowercase().as_str() {
        "center" => Justification::Center,
        "end" | "right" => Justification::End,
        "both" | "justify" => Justification::Both,
        "distribute" => Justification::Distribute,
        _ => Justification::Start,
    }
}

/// Decodes a `JsonValue` AST into an `IntermediateDoc`, enforcing schema integrity.
pub fn json_value_to_ir(val: &JsonValue) -> Result<IntermediateDoc, JsonError> {
    let obj = val
        .as_object()
        .ok_or_else(|| JsonError::SchemaError("root must be a JSON object".to_string()))?;
    let mut ir = IntermediateDoc {
        title: obj
            .get("title")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        author: obj
            .get("author")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        blocks: Vec::new(),
        media: Vec::new(),
    };
    let blocks_arr = obj
        .get("blocks")
        .and_then(|v| v.as_array())
        .ok_or_else(|| JsonError::SchemaError("missing required 'blocks' array".to_string()))?;
    for b in blocks_arr {
        ir.blocks.push(json_to_ir_block(b)?);
    }
    if let Some(media_arr) = obj.get("media").and_then(|v| v.as_array()) {
        for m in media_arr {
            let mobj = m
                .as_object()
                .ok_or_else(|| JsonError::SchemaError("media entry must be object".to_string()))?;
            let path = mobj
                .get("path")
                .and_then(|v| v.as_str())
                .unwrap_or("word/media/image.png")
                .to_string();
            let mime = mobj
                .get("mime")
                .and_then(|v| v.as_str())
                .unwrap_or("application/octet-stream")
                .to_string();
            let b64 = mobj
                .get("data_base64")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let bytes = b64_decode(b64)
                .map_err(|_| JsonError::SchemaError(format!("invalid base64 in media {}", path)))?;
            ir.media.push((path, mime, bytes));
        }
    }
    Ok(ir)
}

fn json_to_ir_block(val: &JsonValue) -> Result<IrBlock, JsonError> {
    let obj = val
        .as_object()
        .ok_or_else(|| JsonError::SchemaError("block must be object".to_string()))?;
    let ty = obj
        .get("type")
        .and_then(|v| v.as_str())
        .ok_or_else(|| JsonError::SchemaError("block missing 'type'".to_string()))?;
    let source_lines = parse_source_lines(obj.get("source_lines"));
    match ty {
        "paragraph" => {
            let heading_level = obj
                .get("heading_level")
                .and_then(|v| v.as_i64())
                .map(|n| n.clamp(1, 6) as u8);
            let list_ordered = obj.get("list_ordered").and_then(|v| v.as_bool());
            let list_level = obj
                .get("list_level")
                .and_then(|v| v.as_i64())
                .unwrap_or(0)
                .clamp(0, 8) as u8;
            let blockquote = obj
                .get("blockquote")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let code_block_lang = obj
                .get("code_block_lang")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            let align = obj
                .get("align")
                .and_then(|v| v.as_str())
                .map(str_to_justification)
                .unwrap_or(Justification::Start);
            let spans = parse_json_spans(obj.get("spans"))?;
            Ok(IrBlock::Paragraph {
                heading_level,
                list_ordered,
                list_level,
                blockquote,
                code_block_lang,
                align,
                spans,
                source_lines,
            })
        }
        "table" => parse_json_table_block(obj, source_lines),
        "display_math" => {
            let latex = obj.get("latex").and_then(|v| v.as_str()).unwrap_or("");
            Ok(IrBlock::DisplayMath {
                expr: parse_latex_math_to_omml(latex),
                source_lines,
            })
        }
        other => Err(JsonError::SchemaError(format!(
            "unknown block type '{}'",
            other
        ))),
    }
}

fn parse_source_lines(val: Option<&JsonValue>) -> Option<(usize, usize)> {
    let arr = val?.as_array()?;
    if arr.len() != 2 {
        return None;
    }
    let a = arr[0].as_i64()?.max(0) as usize;
    let b = arr[1].as_i64()?.max(0) as usize;
    Some((a, b))
}

fn parse_json_table_block(
    obj: &BTreeMap<String, JsonValue>,
    source_lines: Option<(usize, usize)>,
) -> Result<IrBlock, JsonError> {
    let header_rows = obj
        .get("header_rows")
        .and_then(|v| v.as_i64())
        .unwrap_or(0)
        .max(0) as usize;
    let col_widths_twip = obj
        .get("col_widths_twip")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_i64().map(|n| n.clamp(120, 30_000) as i32))
                .collect()
        })
        .unwrap_or_default();
    let mut rows = Vec::new();
    if let Some(jrows) = obj.get("rows").and_then(|v| v.as_array()) {
        for r in jrows {
            let r_arr = r
                .as_array()
                .ok_or_else(|| JsonError::SchemaError("table row must be array".to_string()))?;
            let mut cells = Vec::with_capacity(r_arr.len());
            for c in r_arr {
                cells.push(parse_json_cell(c)?);
            }
            rows.push(cells);
        }
    }
    Ok(IrBlock::Table {
        col_widths_twip,
        rows,
        header_rows,
        source_lines,
    })
}

fn parse_json_cell(val: &JsonValue) -> Result<IrCell, JsonError> {
    let obj = val
        .as_object()
        .ok_or_else(|| JsonError::SchemaError("table cell must be object".to_string()))?;
    let col_span = obj
        .get("col_span")
        .and_then(|v| v.as_i64())
        .unwrap_or(1)
        .clamp(1, 64) as usize;
    let is_header = obj
        .get("is_header")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let mut paragraphs = Vec::new();
    if let Some(parr) = obj.get("paragraphs").and_then(|v| v.as_array()) {
        for p in parr {
            paragraphs.push(parse_json_spans(Some(p))?);
        }
    }
    if paragraphs.is_empty() {
        paragraphs.push(Vec::new());
    }
    Ok(IrCell {
        col_span,
        is_header,
        paragraphs,
    })
}

fn parse_json_spans(val: Option<&JsonValue>) -> Result<Vec<RichSpan>, JsonError> {
    let Some(arr) = val.and_then(|v| v.as_array()) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let obj = item
            .as_object()
            .ok_or_else(|| JsonError::SchemaError("span must be object".to_string()))?;
        let inline_math = obj
            .get("inline_math_latex")
            .and_then(|v| v.as_str())
            .map(parse_latex_math_to_omml);
        out.push(RichSpan {
            text: obj
                .get("text")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            bold: obj.get("bold").and_then(|v| v.as_bool()).unwrap_or(false),
            italic: obj.get("italic").and_then(|v| v.as_bool()).unwrap_or(false),
            underline: obj
                .get("underline")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
            strike: obj.get("strike").and_then(|v| v.as_bool()).unwrap_or(false),
            code: obj.get("code").and_then(|v| v.as_bool()).unwrap_or(false),
            color_hex: obj
                .get("color_hex")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            size_hps: obj
                .get("size_hps")
                .and_then(|v| v.as_i64())
                .map(|n| n.clamp(2, 1600) as i32),
            link_url: obj
                .get("link_url")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            footnote_text: obj
                .get("footnote_text")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            inline_math,
        });
    }
    Ok(out)
}

/// Exports `.docx` bytes into canonical pretty-printed JSON AST UTF-8 bytes.
pub fn export_docx_to_json_ast_bytes(docx_bytes: &[u8]) -> Result<Vec<u8>, crate::FormatError> {
    export_docx_to_json_ast_bytes_inner(docx_bytes).map_err(crate::FormatError::from)
}

fn export_docx_to_json_ast_bytes_inner(docx_bytes: &[u8]) -> Result<Vec<u8>, String> {
    let ir = docx_bytes_to_ir(docx_bytes)?;
    let val = ir_to_json_value(&ir);
    Ok(serialize_json_pretty(&val, 2).into_bytes())
}

/// Imports a JSON AST byte buffer into validated `.docx` ZIP bytes enforcing `JsonLimits`.
pub fn import_json_ast_bytes_to_docx(
    json_bytes: &[u8],
    limits: JsonLimits,
) -> Result<Vec<u8>, crate::FormatError> {
    import_json_ast_bytes_to_docx_inner(json_bytes, limits).map_err(crate::FormatError::from)
}

fn import_json_ast_bytes_to_docx_inner(
    json_bytes: &[u8],
    limits: JsonLimits,
) -> Result<Vec<u8>, String> {
    let val = parse_json_bytes(json_bytes, limits).map_err(|e| e.to_string())?;
    let ir = json_value_to_ir(&val).map_err(|e| e.to_string())?;
    ir_to_docx_bytes(&ir).map_err(String::from)
}

/// Serializes a `docx4_model::WordDocument` into a JSON AST `JsonValue` via `.docx` roundtrip fidelity.
pub fn word_document_to_json_value(doc: &WordDocument) -> Result<JsonValue, crate::FormatError> {
    word_document_to_json_value_inner(doc).map_err(crate::FormatError::from)
}

fn word_document_to_json_value_inner(doc: &WordDocument) -> Result<JsonValue, String> {
    let mut parts: Vec<(String, Vec<u8>, bool)> = Vec::new();
    let doc_xml = docx4_model::serialize_document_xml(doc);
    parts.push((
        "[Content_Types].xml".to_string(),
        b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/></Types>".to_vec(),
        true,
    ));
    parts.push((
        "_rels/.rels".to_string(),
        b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/></Relationships>".to_vec(),
        true,
    ));
    parts.push(("word/document.xml".to_string(), doc_xml, true));
    let zip = docx4_opc::build_zip_from_named_parts(&parts);
    let ir = docx_bytes_to_ir(&zip)?;
    Ok(ir_to_json_value(&ir))
}

/// Decodes a JSON AST `JsonValue` directly into a `docx4_model::WordDocument`.
pub fn json_value_to_word_document(val: &JsonValue) -> Result<WordDocument, crate::FormatError> {
    json_value_to_word_document_inner(val).map_err(crate::FormatError::from)
}

fn json_value_to_word_document_inner(val: &JsonValue) -> Result<WordDocument, String> {
    let ir = json_value_to_ir(val).map_err(|e| e.to_string())?;
    let docx = ir_to_docx_bytes(&ir)?;
    let pkg = OpcPackage::open(&docx, &PackageLimits::word_reader_compatible())
        .map_err(|e| format!("{:?}", e))?;
    pkg.load_main_document(&XmlLimits::default())
        .map_err(|e| format!("{:?}", e))
}
