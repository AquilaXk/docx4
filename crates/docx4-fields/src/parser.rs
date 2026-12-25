// SPDX-License-Identifier: MIT OR Apache-2.0
//! Recursive-descent ECMA-376 field instruction parser supporting nested fields, escaped quotes,
//! formula expressions, and all ECMA-376 §17.16 field switches.

use crate::FieldFormatSwitch;

/// Maximum nesting depth permitted for `{ ... }` nested field instructions.
pub const MAX_FIELD_NESTING_DEPTH: usize = 32;

/// Single argument node inside a parsed field instruction AST.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldArgNode {
    Atom(String),
    Quoted(String),
    Operator(String),
    Nested(Box<FieldAst>),
    Composite(Vec<FieldArgNode>),
}

impl FieldArgNode {
    /// Flattens the node into its raw textual representation (for simple non-nested consumers).
    pub fn to_plain_string(&self) -> String {
        match self {
            Self::Atom(s) | Self::Quoted(s) | Self::Operator(s) => s.clone(),
            Self::Nested(ast) => format!("{{ {} }}", ast.raw_instruction.trim()),
            Self::Composite(parts) => parts.iter().map(Self::to_plain_string).collect(),
        }
    }

    /// Returns `true` when this argument contains any nested `{ ... }` field.
    pub fn has_nested_field(&self) -> bool {
        match self {
            Self::Nested(_) => true,
            Self::Composite(parts) => parts.iter().any(Self::has_nested_field),
            _ => false,
        }
    }
}

/// Parsed field switch (`\*`, `\#`, `\@`, `\o`, `\h`, `\c`, `\r`, `\p`, `\f`, `\s`, `\n`, `\y`, `\b`, `\t`, `\m`, `\v`, etc.).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldSwitch {
    pub flag: char,
    pub value: Option<FieldArgNode>,
}

/// Full recursive-descent AST of a WordprocessingML field instruction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldAst {
    pub raw_instruction: String,
    pub keyword: String,
    pub is_formula: bool,
    pub formula_body: Option<String>,
    pub args: Vec<FieldArgNode>,
    pub switches: Vec<FieldSwitch>,
    pub format_switches: Vec<FieldFormatSwitch>,
    pub numeric_picture: Option<String>,
    pub datetime_picture: Option<String>,
}

impl FieldAst {
    /// Parses a field instruction string using recursive descent (handling nested `{ ... }` fields).
    pub fn parse(instr: &str) -> Self {
        parse_field_ast_depth(instr, 0)
    }

    /// Returns the first switch matching `flag` (ASCII case-insensitive for letters).
    pub fn find_switch(&self, flag: char) -> Option<&FieldSwitch> {
        let lower = flag.to_ascii_lowercase();
        self.switches
            .iter()
            .find(|sw| sw.flag.to_ascii_lowercase() == lower)
    }

    /// Returns `true` if a switch flag (e.g. `'h'`, `'c'`, `'m'`, `'n'`) is present.
    pub fn has_switch(&self, flag: char) -> bool {
        self.find_switch(flag).is_some()
    }

    /// Returns the plain-string value of the first switch matching `flag`, if any.
    pub fn switch_value(&self, flag: char) -> Option<String> {
        self.find_switch(flag)
            .and_then(|sw| sw.value.as_ref())
            .map(FieldArgNode::to_plain_string)
    }

    /// Collects all nested `FieldAst` children referenced in arguments or switch values.
    pub fn nested_children(&self) -> Vec<&FieldAst> {
        let mut out = Vec::new();
        for arg in &self.args {
            collect_nested_from_node(arg, &mut out);
        }
        for sw in &self.switches {
            if let Some(val) = &sw.value {
                collect_nested_from_node(val, &mut out);
            }
        }
        out
    }
}

fn collect_nested_from_node<'a>(node: &'a FieldArgNode, out: &mut Vec<&'a FieldAst>) {
    match node {
        FieldArgNode::Nested(ast) => out.push(ast),
        FieldArgNode::Composite(parts) => {
            for p in parts {
                collect_nested_from_node(p, out);
            }
        }
        _ => {}
    }
}

fn parse_field_ast_depth(instr: &str, depth: usize) -> FieldAst {
    let trimmed = instr.trim();
    if trimmed.is_empty() {
        return empty_ast(instr);
    }
    if let Some(after_eq) = trimmed.strip_prefix('=') {
        return parse_formula_ast(instr, after_eq, depth);
    }

    let mut lexer = FieldLexer::new(trimmed, depth);
    let Some(first_item) = lexer.next_item() else {
        return empty_ast(instr);
    };
    let keyword = match first_item {
        RawLexItem::Arg(node) => node.to_plain_string().to_ascii_uppercase(),
        RawLexItem::Switch(ch, _) => format!("\\{}", ch).to_ascii_uppercase(),
    };
    let mut ast = empty_ast(instr);
    ast.keyword = keyword;
    collect_ast_body(&mut lexer, &mut ast);
    ast
}

fn collect_ast_body(lexer: &mut FieldLexer<'_>, ast: &mut FieldAst) {
    while let Some(item) = lexer.next_item() {
        match item {
            RawLexItem::Arg(node) => ast.args.push(node),
            RawLexItem::Switch(flag, attached) => {
                let val = if let Some(inline_val) = attached {
                    Some(FieldArgNode::Atom(inline_val))
                } else if switch_takes_value(&ast.keyword, flag) {
                    lexer.next_arg_only()
                } else {
                    None
                };
                record_switch_metadata(
                    flag,
                    val.as_ref(),
                    &mut ast.format_switches,
                    &mut ast.numeric_picture,
                    &mut ast.datetime_picture,
                );
                ast.switches.push(FieldSwitch { flag, value: val });
            }
        }
    }
}

fn empty_ast(instr: &str) -> FieldAst {
    FieldAst {
        raw_instruction: instr.to_string(),
        keyword: String::new(),
        is_formula: false,
        formula_body: None,
        args: Vec::new(),
        switches: Vec::new(),
        format_switches: Vec::new(),
        numeric_picture: None,
        datetime_picture: None,
    }
}

fn parse_formula_ast(instr: &str, after_eq: &str, depth: usize) -> FieldAst {
    let (body, switch_tail) = split_formula_and_switches(after_eq);
    let mut switches = Vec::new();
    let mut format_switches = Vec::new();
    let mut numeric_picture = None;
    let mut datetime_picture = None;

    let mut lexer = FieldLexer::new(switch_tail, depth);
    while let Some(item) = lexer.next_item() {
        if let RawLexItem::Switch(flag, attached) = item {
            let val = if let Some(s) = attached {
                Some(FieldArgNode::Atom(s))
            } else if matches!(flag, '*' | '#' | '@') {
                lexer.next_arg_only()
            } else {
                None
            };
            record_switch_metadata(
                flag,
                val.as_ref(),
                &mut format_switches,
                &mut numeric_picture,
                &mut datetime_picture,
            );
            switches.push(FieldSwitch { flag, value: val });
        }
    }

    FieldAst {
        raw_instruction: instr.to_string(),
        keyword: "=".to_string(),
        is_formula: true,
        formula_body: Some(body.trim().to_string()),
        args: vec![FieldArgNode::Atom(body.trim().to_string())],
        switches,
        format_switches,
        numeric_picture,
        datetime_picture,
    }
}

fn split_formula_and_switches(src: &str) -> (&str, &str) {
    let mut in_quote = false;
    let mut brace_depth = 0usize;
    let bytes = src.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'"' {
            in_quote = !in_quote;
        } else if !in_quote && b == b'{' {
            brace_depth += 1;
        } else if !in_quote && b == b'}' && brace_depth > 0 {
            brace_depth -= 1;
        } else if !in_quote && brace_depth == 0 && b == b'\\' {
            if let Some(&nxt) = bytes.get(i + 1) {
                if matches!(nxt, b'#' | b'*' | b'@') {
                    return (&src[..i], &src[i..]);
                }
            }
        }
        i += 1;
    }
    (src, "")
}

fn record_switch_metadata(
    flag: char,
    val: Option<&FieldArgNode>,
    format_switches: &mut Vec<FieldFormatSwitch>,
    numeric_picture: &mut Option<String>,
    datetime_picture: &mut Option<String>,
) {
    let Some(node) = val else {
        return;
    };
    let text = node.to_plain_string();
    match flag {
        '*' => {
            let sw = parse_format_switch_token(&text);
            if sw != FieldFormatSwitch::None {
                format_switches.push(sw);
            }
        }
        '#' => *numeric_picture = Some(text),
        '@' => *datetime_picture = Some(text),
        _ => {}
    }
}

/// Parses a `\*` format switch token into `FieldFormatSwitch`.
pub fn parse_format_switch_token(sw: &str) -> FieldFormatSwitch {
    match sw.to_ascii_lowercase().as_str() {
        "arabic" => FieldFormatSwitch::Arabic,
        "roman" => {
            if sw.starts_with('R') {
                FieldFormatSwitch::UpperRoman
            } else {
                FieldFormatSwitch::LowerRoman
            }
        }
        "alphabetic" => {
            if sw.starts_with('A') {
                FieldFormatSwitch::UpperAlpha
            } else {
                FieldFormatSwitch::LowerAlpha
            }
        }
        "ordinal" => FieldFormatSwitch::Ordinal,
        "ganada" => FieldFormatSwitch::KoreanGanada,
        "upper" => FieldFormatSwitch::UpperText,
        "lower" => FieldFormatSwitch::LowerText,
        "firstcap" => FieldFormatSwitch::FirstCap,
        "caps" | "title" => FieldFormatSwitch::TitleCase,
        _ => FieldFormatSwitch::None,
    }
}

fn switch_takes_value(keyword: &str, flag: char) -> bool {
    match flag {
        '*' | '#' | '@' => true,
        'o' => matches!(keyword, "TOC" | "HYPERLINK" | "ASK"),
        'c' => matches!(keyword, "TOC" | "INDEX"),
        'r' => matches!(keyword, "SEQ" | "XE"),
        'p' => matches!(keyword, "CITATION"),
        'f' => matches!(keyword, "CITATION" | "MERGEFIELD" | "TOC" | "INDEX" | "XE"),
        's' => matches!(keyword, "CITATION" | "SEQ" | "TOC" | "INDEX"),
        'b' => matches!(keyword, "MERGEFIELD" | "TOC" | "INDEX"),
        't' => matches!(keyword, "TOC" | "HYPERLINK" | "REF" | "XE"),
        'h' => matches!(keyword, "INDEX"),
        'd' => matches!(keyword, "ASK" | "TOC" | "INDEX"),
        'l' => matches!(keyword, "HYPERLINK" | "TOC" | "INDEX"),
        'g' => matches!(keyword, "INDEX"),
        'e' => matches!(keyword, "INDEX"),
        'k' => matches!(keyword, "INDEX"),
        _ => false,
    }
}

enum RawLexItem {
    Arg(FieldArgNode),
    Switch(char, Option<String>),
}

struct FieldLexer<'a> {
    src: &'a str,
    pos: usize,
    depth: usize,
}

impl<'a> FieldLexer<'a> {
    fn new(src: &'a str, depth: usize) -> Self {
        Self { src, pos: 0, depth }
    }

    fn skip_ws(&mut self) {
        while let Some(ch) = self.peek_char() {
            if ch.is_whitespace() {
                self.pos += ch.len_utf8();
            } else {
                break;
            }
        }
    }

    fn peek_char(&self) -> Option<char> {
        self.src[self.pos..].chars().next()
    }

    fn next_arg_only(&mut self) -> Option<FieldArgNode> {
        self.skip_ws();
        if self.peek_char() == Some('\\') {
            return None;
        }
        match self.next_item() {
            Some(RawLexItem::Arg(node)) => Some(node),
            _ => None,
        }
    }

    fn next_item(&mut self) -> Option<RawLexItem> {
        self.skip_ws();
        let ch = self.peek_char()?;
        if ch == '\\' {
            return Some(self.read_switch());
        }
        if matches!(ch, '=' | '<' | '>' | '!') {
            return Some(RawLexItem::Arg(FieldArgNode::Operator(
                self.read_operator(),
            )));
        }
        if ch == '"' {
            return Some(RawLexItem::Arg(self.read_quoted()));
        }
        if ch == '{' {
            return Some(RawLexItem::Arg(self.read_nested_field()));
        }
        Some(RawLexItem::Arg(self.read_atom_or_composite()))
    }

    fn read_switch(&mut self) -> RawLexItem {
        self.pos += 1;
        let Some(flag) = self.peek_char() else {
            return RawLexItem::Switch('\\', None);
        };
        self.pos += flag.len_utf8();
        if matches!(flag, '*' | '@' | '#' | '!') {
            return RawLexItem::Switch(flag, None);
        }
        let start = self.pos;
        while let Some(c) = self.peek_char() {
            if c.is_whitespace() || matches!(c, '"' | '\\' | '{' | '}' | '=' | '<' | '>' | '!') {
                break;
            }
            self.pos += c.len_utf8();
        }
        let attached = if self.pos > start {
            Some(self.src[start..self.pos].to_string())
        } else {
            None
        };
        RawLexItem::Switch(flag, attached)
    }

    fn read_operator(&mut self) -> String {
        let mut op = String::new();
        if let Some(c1) = self.peek_char() {
            op.push(c1);
            self.pos += c1.len_utf8();
            if let Some(c2) = self.peek_char() {
                if (c1 == '<' && (c2 == '>' || c2 == '='))
                    || (c1 == '>' && c2 == '=')
                    || (c1 == '!' && c2 == '=')
                    || (c1 == '=' && c2 == '=')
                {
                    op.push(c2);
                    self.pos += c2.len_utf8();
                }
            }
        }
        op
    }

    fn read_quoted(&mut self) -> FieldArgNode {
        self.pos += 1;
        let mut parts: Vec<FieldArgNode> = Vec::new();
        let mut buf = String::new();

        while let Some(ch) = self.peek_char() {
            if ch == '"' {
                self.pos += 1;
                break;
            }
            if ch == '\\' {
                self.pos += 1;
                if let Some(esc) = self.peek_char() {
                    if matches!(esc, '"' | '\\' | '{' | '}') {
                        buf.push(esc);
                        self.pos += esc.len_utf8();
                        continue;
                    }
                }
                buf.push('\\');
                continue;
            }
            if ch == '{' && self.depth < MAX_FIELD_NESTING_DEPTH {
                if !buf.is_empty() {
                    parts.push(FieldArgNode::Quoted(std::mem::take(&mut buf)));
                }
                parts.push(self.read_nested_field());
                continue;
            }
            buf.push(ch);
            self.pos += ch.len_utf8();
        }

        if parts.is_empty() {
            FieldArgNode::Quoted(buf)
        } else {
            if !buf.is_empty() {
                parts.push(FieldArgNode::Quoted(buf));
            }
            FieldArgNode::Composite(parts)
        }
    }

    fn read_nested_field(&mut self) -> FieldArgNode {
        self.pos += 1;
        let start = self.pos;
        let mut nest = 1usize;
        let mut in_q = false;
        while let Some(ch) = self.peek_char() {
            if ch == '\\' && in_q {
                self.pos += 1;
                if let Some(esc) = self.peek_char() {
                    self.pos += esc.len_utf8();
                }
                continue;
            }
            if ch == '"' {
                in_q = !in_q;
            } else if !in_q && ch == '{' {
                nest += 1;
            } else if !in_q && ch == '}' {
                nest -= 1;
                if nest == 0 {
                    let inner = &self.src[start..self.pos];
                    self.pos += 1;
                    if self.depth >= MAX_FIELD_NESTING_DEPTH {
                        return FieldArgNode::Atom(inner.trim().to_string());
                    }
                    return FieldArgNode::Nested(Box::new(parse_field_ast_depth(
                        inner,
                        self.depth + 1,
                    )));
                }
            }
            self.pos += ch.len_utf8();
        }
        let inner = &self.src[start..self.pos];
        FieldArgNode::Nested(Box::new(parse_field_ast_depth(inner, self.depth + 1)))
    }

    fn read_atom_or_composite(&mut self) -> FieldArgNode {
        let mut parts: Vec<FieldArgNode> = Vec::new();
        let mut buf = String::new();
        while let Some(ch) = self.peek_char() {
            if ch.is_whitespace() || matches!(ch, '"' | '\\' | '=' | '<' | '>' | '!') {
                break;
            }
            if ch == '{' && self.depth < MAX_FIELD_NESTING_DEPTH {
                if !buf.is_empty() {
                    parts.push(FieldArgNode::Atom(std::mem::take(&mut buf)));
                }
                parts.push(self.read_nested_field());
                continue;
            }
            buf.push(ch);
            self.pos += ch.len_utf8();
        }
        if parts.is_empty() {
            FieldArgNode::Atom(buf)
        } else {
            if !buf.is_empty() {
                parts.push(FieldArgNode::Atom(buf));
            }
            FieldArgNode::Composite(parts)
        }
    }
}
