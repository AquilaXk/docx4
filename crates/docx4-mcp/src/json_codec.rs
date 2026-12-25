// SPDX-License-Identifier: MIT OR Apache-2.0

use docx4_engine::CmdVal;
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq)]
pub enum JsonVal {
    Null,
    Bool(bool),
    Num(f64),
    Int(i64),
    Str(String),
    Arr(Vec<JsonVal>),
    Obj(BTreeMap<String, JsonVal>),
}

impl JsonVal {
    pub fn obj() -> Self {
        Self::Obj(BTreeMap::new())
    }

    pub fn insert(&mut self, k: impl Into<String>, v: JsonVal) {
        if let Self::Obj(m) = self {
            m.insert(k.into(), v);
        }
    }

    pub fn get(&self, k: &str) -> Option<&JsonVal> {
        match self {
            Self::Obj(m) => m.get(k),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Int(i) => Some(*i),
            Self::Num(f) => Some(*f as i64),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub fn as_obj(&self) -> Option<&BTreeMap<String, JsonVal>> {
        match self {
            Self::Obj(m) => Some(m),
            _ => None,
        }
    }

    pub fn as_arr(&self) -> Option<&[JsonVal]> {
        match self {
            Self::Arr(a) => Some(a.as_slice()),
            _ => None,
        }
    }

    pub fn to_cmd_val(&self) -> CmdVal {
        match self {
            Self::Null => CmdVal::Null,
            Self::Bool(b) => CmdVal::Bool(*b),
            Self::Int(i) => CmdVal::Int(*i),
            Self::Num(f) => CmdVal::Float(*f),
            Self::Str(s) => CmdVal::Str(s.clone()),
            Self::Arr(a) => CmdVal::List(a.iter().map(JsonVal::to_cmd_val).collect()),
            Self::Obj(m) => {
                CmdVal::Obj(m.iter().map(|(k, v)| (k.clone(), v.to_cmd_val())).collect())
            }
        }
    }

    pub(crate) fn from_cmd_val(v: &CmdVal) -> Self {
        match v {
            CmdVal::Null => Self::Null,
            CmdVal::Bool(b) => Self::Bool(*b),
            CmdVal::Int(i) => Self::Int(*i),
            CmdVal::Float(f) => Self::Num(*f),
            CmdVal::Str(s) => Self::Str(s.clone()),
            CmdVal::List(a) => Self::Arr(a.iter().map(Self::from_cmd_val).collect()),
            CmdVal::Obj(m) => Self::Obj(
                m.iter()
                    .map(|(k, cv)| (k.clone(), Self::from_cmd_val(cv)))
                    .collect(),
            ),
        }
    }

    pub fn to_json_string(&self) -> String {
        let mut out = String::new();
        self.write_to(&mut out);
        out
    }

    fn write_to(&self, out: &mut String) {
        match self {
            Self::Null => out.push_str("null"),
            Self::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Self::Int(i) => out.push_str(&i.to_string()),
            Self::Num(f) => {
                if f.is_finite() {
                    out.push_str(&format!("{}", f));
                } else {
                    out.push_str("null");
                }
            }
            Self::Str(s) => {
                out.push('"');
                for ch in s.chars() {
                    match ch {
                        '"' => out.push_str("\\\""),
                        '\\' => out.push_str("\\\\"),
                        '\n' => out.push_str("\\n"),
                        '\r' => out.push_str("\\r"),
                        '\t' => out.push_str("\\t"),
                        c if (c as u32) < 0x20 => {
                            out.push_str(&format!("\\u{:04x}", c as u32));
                        }
                        c => out.push(c),
                    }
                }
                out.push('"');
            }
            Self::Arr(items) => {
                out.push('[');
                for (i, it) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    it.write_to(out);
                }
                out.push(']');
            }
            Self::Obj(map) => {
                out.push('{');
                for (i, (k, v)) in map.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    Self::Str(k.clone()).write_to(out);
                    out.push(':');
                    v.write_to(out);
                }
                out.push('}');
            }
        }
    }
}

pub fn parse_json_str(src: &str) -> Result<JsonVal, crate::McpError> {
    parse_json_str_inner(src).map_err(crate::McpError::from)
}

fn parse_json_str_inner(src: &str) -> Result<JsonVal, String> {
    let mut p = JsonParser {
        bytes: src.as_bytes(),
        src,
        pos: 0,
        depth: 0,
    };
    let val = p.parse_value()?;
    p.skip_ws();
    if p.pos != p.bytes.len() {
        return Err("Trailing characters after JSON value".to_string());
    }
    Ok(val)
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    src: &'a str,
    pos: usize,
    depth: usize,
}

impl<'a> JsonParser<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn parse_value(&mut self) -> Result<JsonVal, String> {
        if self.depth > 128 {
            return Err("JSON nesting depth > 128".to_string());
        }
        self.skip_ws();
        if self.pos >= self.bytes.len() {
            return Err("Unexpected EOF in JSON".to_string());
        }
        match self.bytes[self.pos] {
            b'n' => {
                if self.src[self.pos..].starts_with("null") {
                    self.pos += 4;
                    Ok(JsonVal::Null)
                } else {
                    Err("Invalid null token".to_string())
                }
            }
            b't' => {
                if self.src[self.pos..].starts_with("true") {
                    self.pos += 4;
                    Ok(JsonVal::Bool(true))
                } else {
                    Err("Invalid true token".to_string())
                }
            }
            b'f' => {
                if self.src[self.pos..].starts_with("false") {
                    self.pos += 5;
                    Ok(JsonVal::Bool(false))
                } else {
                    Err("Invalid false token".to_string())
                }
            }
            b'"' => self.parse_string().map(JsonVal::Str),
            b'[' => {
                self.depth += 1;
                self.pos += 1;
                self.skip_ws();
                let mut arr = Vec::new();
                if self.pos < self.bytes.len() && self.bytes[self.pos] == b']' {
                    self.pos += 1;
                    self.depth -= 1;
                    return Ok(JsonVal::Arr(arr));
                }
                loop {
                    arr.push(self.parse_value()?);
                    self.skip_ws();
                    if self.pos >= self.bytes.len() {
                        return Err("Unclosed JSON array".to_string());
                    }
                    if self.bytes[self.pos] == b']' {
                        self.pos += 1;
                        self.depth -= 1;
                        return Ok(JsonVal::Arr(arr));
                    }
                    if self.bytes[self.pos] != b',' {
                        return Err("Expected ',' in JSON array".to_string());
                    }
                    self.pos += 1;
                }
            }
            b'{' => {
                self.depth += 1;
                self.pos += 1;
                self.skip_ws();
                let mut map = BTreeMap::new();
                if self.pos < self.bytes.len() && self.bytes[self.pos] == b'}' {
                    self.pos += 1;
                    self.depth -= 1;
                    return Ok(JsonVal::Obj(map));
                }
                loop {
                    self.skip_ws();
                    let k = self.parse_string()?;
                    self.skip_ws();
                    if self.pos >= self.bytes.len() || self.bytes[self.pos] != b':' {
                        return Err("Expected ':' in JSON object".to_string());
                    }
                    self.pos += 1;
                    let v = self.parse_value()?;
                    map.insert(k, v);
                    self.skip_ws();
                    if self.pos >= self.bytes.len() {
                        return Err("Unclosed JSON object".to_string());
                    }
                    if self.bytes[self.pos] == b'}' {
                        self.pos += 1;
                        self.depth -= 1;
                        return Ok(JsonVal::Obj(map));
                    }
                    if self.bytes[self.pos] != b',' {
                        return Err("Expected ',' in JSON object".to_string());
                    }
                    self.pos += 1;
                }
            }
            b'-' | b'0'..=b'9' => self.parse_number(),
            _ => Err("Unexpected token in JSON".to_string()),
        }
    }

    fn parse_string(&mut self) -> Result<String, String> {
        if self.pos >= self.bytes.len() || self.bytes[self.pos] != b'"' {
            return Err("Expected '\"'".to_string());
        }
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
                if self.pos >= self.bytes.len() {
                    return Err("Trailing escape in JSON string".to_string());
                }
                match self.bytes[self.pos] {
                    b'"' => {
                        out.push('"');
                        self.pos += 1;
                    }
                    b'\\' => {
                        out.push('\\');
                        self.pos += 1;
                    }
                    b'/' => {
                        out.push('/');
                        self.pos += 1;
                    }
                    b'n' => {
                        out.push('\n');
                        self.pos += 1;
                    }
                    b'r' => {
                        out.push('\r');
                        self.pos += 1;
                    }
                    b't' => {
                        out.push('\t');
                        self.pos += 1;
                    }
                    b'b' => {
                        out.push('\u{0008}');
                        self.pos += 1;
                    }
                    b'f' => {
                        out.push('\u{000C}');
                        self.pos += 1;
                    }
                    b'u' => {
                        if self.pos + 5 > self.bytes.len() {
                            return Err("Truncated \\uXXXX escape".to_string());
                        }
                        let hex = &self.src[self.pos + 1..self.pos + 5];
                        let cp = u32::from_str_radix(hex, 16)
                            .map_err(|_| "Invalid \\uXXXX hex".to_string())?;
                        if let Some(ch) = char::from_u32(cp) {
                            out.push(ch);
                        }
                        self.pos += 5;
                    }
                    _ => return Err("Unsupported JSON escape".to_string()),
                }
                continue;
            }
            let ch = self.src[self.pos..]
                .chars()
                .next()
                .ok_or_else(|| "UTF-8 error".to_string())?;
            out.push(ch);
            self.pos += ch.len_utf8();
        }
        Err("Unclosed JSON string".to_string())
    }

    fn parse_number(&mut self) -> Result<JsonVal, String> {
        let start = self.pos;
        let mut is_float = false;
        if self.bytes[self.pos] == b'-' {
            self.pos += 1;
        }
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b.is_ascii_digit() {
                self.pos += 1;
            } else if b == b'.' || b == b'e' || b == b'E' || b == b'+' || b == b'-' {
                is_float = true;
                self.pos += 1;
            } else {
                break;
            }
        }
        let num_s = &self.src[start..self.pos];
        if !is_float {
            if let Ok(i) = num_s.parse::<i64>() {
                return Ok(JsonVal::Int(i));
            }
        }
        let f = num_s
            .parse::<f64>()
            .map_err(|_| format!("Invalid JSON number '{}'", num_s))?;
        Ok(JsonVal::Num(f))
    }
}
