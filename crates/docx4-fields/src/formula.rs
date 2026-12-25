// SPDX-License-Identifier: MIT OR Apache-2.0
//! Recursive-descent ECMA-376 `=` formula expression parser and evaluator with table A1 & directional ranges.

use std::collections::BTreeMap;

/// Maximum recursion depth for formula expression evaluation (Fail-Closed stack guard).
pub const MAX_FORMULA_DEPTH: usize = 64;

/// Typed formula evaluation errors rendered as standard ECMA-376 field diagnostics.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum FormulaError {
    SyntaxError(String),
    DivisionByZero,
    UnknownFunction(String),
    InvalidArgCount {
        func: String,
        expected: &'static str,
    },
    UndefinedBookmark(String),
    DepthLimitExceeded,
}

impl std::fmt::Display for FormulaError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.to_word_error_text())
    }
}

impl std::error::Error for FormulaError {}

impl FormulaError {
    /// Formats the error as an ECMA-376 compatible field error banner.
    pub fn to_word_error_text(&self) -> String {
        match self {
            Self::SyntaxError(_) => "!Syntax Error".to_string(),
            Self::DivisionByZero => "!Zero Divide".to_string(),
            Self::UnknownFunction(f) => format!("!Undefined Function, {}", f),
            Self::InvalidArgCount { .. } => "!Syntax Error".to_string(),
            Self::UndefinedBookmark(b) => format!("!Undefined Bookmark, {}", b),
            Self::DepthLimitExceeded => "!Formula Depth Exceeded".to_string(),
        }
    }
}

/// Zero-based A1 table cell coordinate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CellRef {
    pub col: usize,
    pub row: usize,
}

impl CellRef {
    /// Parses an A1 cell identifier such as `"A1"`, `"C12"`, or `"AA3"`.
    pub(crate) fn parse_a1(s: &str) -> Option<Self> {
        let bytes = s.as_bytes();
        let mut idx = 0usize;
        let mut col = 0usize;
        while idx < bytes.len() && bytes[idx].is_ascii_alphabetic() {
            let digit = (bytes[idx].to_ascii_uppercase() - b'A') as usize + 1;
            col = col.checked_mul(26)?.checked_add(digit)?;
            idx += 1;
        }
        if idx == 0 || idx == bytes.len() || col == 0 {
            return None;
        }
        let row_1based = s[idx..].parse::<usize>().ok()?;
        if row_1based == 0 {
            return None;
        }
        Some(Self {
            col: col - 1,
            row: row_1based - 1,
        })
    }
}

/// Numeric table grid context for evaluating A1 ranges (`A1:C4`) and directional keywords (`ABOVE`, `BELOW`, `LEFT`, `RIGHT`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TableFormulaGrid {
    pub rows: Vec<Vec<Option<f64>>>,
    pub current_row: usize,
    pub current_col: usize,
}

impl TableFormulaGrid {
    /// Creates a table grid positioned at `(current_row, current_col)`.
    pub fn new(rows: Vec<Vec<Option<f64>>>, current_row: usize, current_col: usize) -> Self {
        Self {
            rows,
            current_row,
            current_col,
        }
    }

    /// Reads the numeric cell value at `(row, col)` if present.
    pub fn get(&self, row: usize, col: usize) -> Option<f64> {
        self.rows.get(row)?.get(col).copied().flatten()
    }

    /// Collects all numeric values within an inclusive rectangular A1 range.
    pub(crate) fn collect_range(&self, start: CellRef, end: CellRef) -> Vec<f64> {
        let r0 = start.row.min(end.row);
        let r1 = start.row.max(end.row);
        let c0 = start.col.min(end.col);
        let c1 = start.col.max(end.col);
        let mut vals = Vec::new();
        for r in r0..=r1 {
            for c in c0..=c1 {
                if let Some(v) = self.get(r, c) {
                    vals.push(v);
                }
            }
        }
        vals
    }

    /// Collects contiguous numeric cells in the given direction from `(current_row, current_col)`.
    pub(crate) fn collect_directional(&self, dir: DirectionalRange) -> Vec<f64> {
        let (dr, dc) = match dir {
            DirectionalRange::Above => (-1isize, 0isize),
            DirectionalRange::Below => (1, 0),
            DirectionalRange::Left => (0, -1),
            DirectionalRange::Right => (0, 1),
        };
        let mut out = Vec::new();
        let mut r = self.current_row as isize + dr;
        let mut c = self.current_col as isize + dc;
        while r >= 0 && c >= 0 && (r as usize) < self.rows.len() {
            let row_len = self.rows[r as usize].len();
            if (c as usize) >= row_len {
                break;
            }
            match self.get(r as usize, c as usize) {
                Some(v) => out.push(v),
                None if !out.is_empty() => break,
                None => {}
            }
            r += dr;
            c += dc;
        }
        out
    }
}

/// ECMA-376 table directional range specifiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DirectionalRange {
    Above,
    Below,
    Left,
    Right,
}

/// Evaluation environment supplying bookmark values and optional surrounding table grid.
#[derive(Debug, Clone)]
pub struct FormulaEnv<'a> {
    pub bookmarks: &'a BTreeMap<String, String>,
    pub table_grid: Option<&'a TableFormulaGrid>,
}

#[derive(Debug, Clone, PartialEq)]
enum FormulaToken {
    Number(f64),
    Ident(String),
    Plus,
    Minus,
    Star,
    Slash,
    Caret,
    Percent,
    LParen,
    RParen,
    Comma,
    Colon,
    Eq,
    Neq,
    Lt,
    Le,
    Gt,
    Ge,
}

#[derive(Debug, Clone, PartialEq)]
enum Expr {
    Number(f64),
    Ident(String),
    Range(String, String),
    UnaryMinus(Box<Expr>),
    Percent(Box<Expr>),
    Binary {
        op: BinOp,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    Call {
        name: String,
        args: Vec<Expr>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Pow,
    Eq,
    Neq,
    Lt,
    Le,
    Gt,
    Ge,
}

/// Parses and evaluates an ECMA-376 `=` formula expression (with or without a leading `=`).
pub fn evaluate_formula(expr_str: &str, env: &FormulaEnv<'_>) -> Result<f64, FormulaError> {
    let trimmed = expr_str.trim();
    let body = trimmed.strip_prefix('=').unwrap_or(trimmed).trim();
    if body.is_empty() {
        return Err(FormulaError::SyntaxError("empty formula".to_string()));
    }
    let tokens = lex_formula(body)?;
    let mut parser = FormulaParser { tokens, pos: 0 };
    let ast = parser.parse_comparison(0)?;
    if parser.pos < parser.tokens.len() {
        return Err(FormulaError::SyntaxError(
            "unexpected trailing token".to_string(),
        ));
    }
    eval_expr(&ast, env, 0)
}

/// Formats a numeric formula result cleanly without trailing `.0` noise.
pub fn format_formula_number(val: f64) -> String {
    if !val.is_finite() {
        return "!Number Overflow".to_string();
    }
    let cleaned = if val.abs() < 1e-12 { 0.0 } else { val };
    if (cleaned - cleaned.round()).abs() < 1e-9 && cleaned.abs() < 1e15 {
        format!("{:.0}", cleaned.round())
    } else {
        let s = format!("{:.10}", cleaned);
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

fn lex_formula(src: &str) -> Result<Vec<FormulaToken>, FormulaError> {
    let mut tokens = Vec::new();
    let bytes = src.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if b.is_ascii_digit() || (b == b'.' && bytes.get(i + 1).is_some_and(u8::is_ascii_digit)) {
            let (num, next_i) = lex_number(src, i)?;
            tokens.push(FormulaToken::Number(num));
            i = next_i;
            continue;
        }
        if b.is_ascii_alphabetic() || b == b'_' {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            tokens.push(FormulaToken::Ident(src[start..i].to_string()));
            continue;
        }
        let (tok, step) = lex_operator(bytes, i)?;
        tokens.push(tok);
        i += step;
    }
    Ok(tokens)
}

fn lex_number(src: &str, start: usize) -> Result<(f64, usize), FormulaError> {
    let bytes = src.as_bytes();
    let mut i = start;
    let mut seen_dot = false;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_digit() {
            i += 1;
        } else if b == b'.' && !seen_dot {
            seen_dot = true;
            i += 1;
        } else {
            break;
        }
    }
    let val = src[start..i]
        .parse::<f64>()
        .map_err(|_| FormulaError::SyntaxError("invalid number".to_string()))?;
    Ok((val, i))
}

fn lex_operator(bytes: &[u8], i: usize) -> Result<(FormulaToken, usize), FormulaError> {
    let b = bytes[i];
    let next = bytes.get(i + 1).copied();
    match (b, next) {
        (b'<', Some(b'>')) | (b'!', Some(b'=')) => Ok((FormulaToken::Neq, 2)),
        (b'<', Some(b'=')) => Ok((FormulaToken::Le, 2)),
        (b'>', Some(b'=')) => Ok((FormulaToken::Ge, 2)),
        (b'=', Some(b'=')) => Ok((FormulaToken::Eq, 2)),
        (b'=', _) => Ok((FormulaToken::Eq, 1)),
        (b'<', _) => Ok((FormulaToken::Lt, 1)),
        (b'>', _) => Ok((FormulaToken::Gt, 1)),
        (b'+', _) => Ok((FormulaToken::Plus, 1)),
        (b'-', _) => Ok((FormulaToken::Minus, 1)),
        (b'*', _) => Ok((FormulaToken::Star, 1)),
        (b'/', _) => Ok((FormulaToken::Slash, 1)),
        (b'^', _) => Ok((FormulaToken::Caret, 1)),
        (b'%', _) => Ok((FormulaToken::Percent, 1)),
        (b'(', _) => Ok((FormulaToken::LParen, 1)),
        (b')', _) => Ok((FormulaToken::RParen, 1)),
        (b',', _) | (b';', _) => Ok((FormulaToken::Comma, 1)),
        (b':', _) => Ok((FormulaToken::Colon, 1)),
        _ => Err(FormulaError::SyntaxError(format!(
            "unexpected char '{}'",
            b as char
        ))),
    }
}

struct FormulaParser {
    tokens: Vec<FormulaToken>,
    pos: usize,
}

impl FormulaParser {
    fn peek(&self) -> Option<&FormulaToken> {
        self.tokens.get(self.pos)
    }

    fn bump(&mut self) -> Option<FormulaToken> {
        let tok = self.tokens.get(self.pos).cloned();
        if tok.is_some() {
            self.pos += 1;
        }
        tok
    }

    fn parse_comparison(&mut self, depth: usize) -> Result<Expr, FormulaError> {
        if depth > MAX_FORMULA_DEPTH {
            return Err(FormulaError::DepthLimitExceeded);
        }
        let mut left = self.parse_additive(depth + 1)?;
        while let Some(op) = self.peek_comparison_op() {
            self.pos += 1;
            let right = self.parse_additive(depth + 1)?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn peek_comparison_op(&self) -> Option<BinOp> {
        match self.peek()? {
            FormulaToken::Eq => Some(BinOp::Eq),
            FormulaToken::Neq => Some(BinOp::Neq),
            FormulaToken::Lt => Some(BinOp::Lt),
            FormulaToken::Le => Some(BinOp::Le),
            FormulaToken::Gt => Some(BinOp::Gt),
            FormulaToken::Ge => Some(BinOp::Ge),
            _ => None,
        }
    }

    fn parse_additive(&mut self, depth: usize) -> Result<Expr, FormulaError> {
        let mut left = self.parse_multiplicative(depth + 1)?;
        while let Some(tok) = self.peek() {
            let op = match tok {
                FormulaToken::Plus => BinOp::Add,
                FormulaToken::Minus => BinOp::Sub,
                _ => break,
            };
            self.pos += 1;
            let right = self.parse_multiplicative(depth + 1)?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_multiplicative(&mut self, depth: usize) -> Result<Expr, FormulaError> {
        let mut left = self.parse_power(depth + 1)?;
        while let Some(tok) = self.peek() {
            let op = match tok {
                FormulaToken::Star => BinOp::Mul,
                FormulaToken::Slash => BinOp::Div,
                _ => break,
            };
            self.pos += 1;
            let right = self.parse_power(depth + 1)?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_power(&mut self, depth: usize) -> Result<Expr, FormulaError> {
        let base = self.parse_unary(depth + 1)?;
        if matches!(self.peek(), Some(FormulaToken::Caret)) {
            self.pos += 1;
            let exp = self.parse_power(depth + 1)?;
            return Ok(Expr::Binary {
                op: BinOp::Pow,
                left: Box::new(base),
                right: Box::new(exp),
            });
        }
        Ok(base)
    }

    fn parse_unary(&mut self, depth: usize) -> Result<Expr, FormulaError> {
        if depth > MAX_FORMULA_DEPTH {
            return Err(FormulaError::DepthLimitExceeded);
        }
        match self.peek() {
            Some(FormulaToken::Plus) => {
                self.pos += 1;
                self.parse_unary(depth + 1)
            }
            Some(FormulaToken::Minus) => {
                self.pos += 1;
                Ok(Expr::UnaryMinus(Box::new(self.parse_unary(depth + 1)?)))
            }
            _ => self.parse_postfix(depth + 1),
        }
    }

    fn parse_postfix(&mut self, depth: usize) -> Result<Expr, FormulaError> {
        let mut expr = self.parse_primary(depth + 1)?;
        while matches!(self.peek(), Some(FormulaToken::Percent)) {
            self.pos += 1;
            expr = Expr::Percent(Box::new(expr));
        }
        Ok(expr)
    }

    fn parse_primary(&mut self, depth: usize) -> Result<Expr, FormulaError> {
        if depth > MAX_FORMULA_DEPTH {
            return Err(FormulaError::DepthLimitExceeded);
        }
        match self.bump() {
            Some(FormulaToken::Number(n)) => Ok(Expr::Number(n)),
            Some(FormulaToken::LParen) => {
                let inner = self.parse_comparison(depth + 1)?;
                if !matches!(self.bump(), Some(FormulaToken::RParen)) {
                    return Err(FormulaError::SyntaxError("missing ')'".to_string()));
                }
                Ok(inner)
            }
            Some(FormulaToken::Ident(name)) => self.parse_ident_tail(name, depth),
            _ => Err(FormulaError::SyntaxError("expected expression".to_string())),
        }
    }

    fn parse_ident_tail(&mut self, name: String, depth: usize) -> Result<Expr, FormulaError> {
        if matches!(self.peek(), Some(FormulaToken::LParen)) {
            self.pos += 1;
            let mut args = Vec::new();
            if !matches!(self.peek(), Some(FormulaToken::RParen)) {
                loop {
                    args.push(self.parse_comparison(depth + 1)?);
                    if matches!(self.peek(), Some(FormulaToken::Comma)) {
                        self.pos += 1;
                    } else {
                        break;
                    }
                }
            }
            if !matches!(self.bump(), Some(FormulaToken::RParen)) {
                return Err(FormulaError::SyntaxError("missing ')' in call".to_string()));
            }
            return Ok(Expr::Call { name, args });
        }
        if matches!(self.peek(), Some(FormulaToken::Colon)) {
            self.pos += 1;
            if let Some(FormulaToken::Ident(end)) = self.bump() {
                return Ok(Expr::Range(name, end));
            }
            return Err(FormulaError::SyntaxError("invalid cell range".to_string()));
        }
        Ok(Expr::Ident(name))
    }
}

fn eval_expr(expr: &Expr, env: &FormulaEnv<'_>, depth: usize) -> Result<f64, FormulaError> {
    if depth > MAX_FORMULA_DEPTH {
        return Err(FormulaError::DepthLimitExceeded);
    }
    match expr {
        Expr::Number(n) => Ok(*n),
        Expr::UnaryMinus(inner) => Ok(-eval_expr(inner, env, depth + 1)?),
        Expr::Percent(inner) => Ok(eval_expr(inner, env, depth + 1)? / 100.0),
        Expr::Ident(name) => eval_ident(name, env),
        Expr::Range(a, b) => {
            let vals = collect_range_values(a, b, env)?;
            Ok(vals.into_iter().sum())
        }
        Expr::Binary { op, left, right } => {
            let l = eval_expr(left, env, depth + 1)?;
            let r = eval_expr(right, env, depth + 1)?;
            eval_binary(*op, l, r)
        }
        Expr::Call { name, args } => eval_function(name, args, env, depth + 1),
    }
}

fn eval_ident(name: &str, env: &FormulaEnv<'_>) -> Result<f64, FormulaError> {
    let upper = name.to_ascii_uppercase();
    if upper == "TRUE" {
        return Ok(1.0);
    }
    if upper == "FALSE" {
        return Ok(0.0);
    }
    if let Some(raw) = env.bookmarks.get(name) {
        return parse_numeric_text(raw)
            .ok_or_else(|| FormulaError::UndefinedBookmark(name.to_string()));
    }
    if let (Some(grid), Some(cell)) = (env.table_grid, CellRef::parse_a1(&upper)) {
        return Ok(grid.get(cell.row, cell.col).unwrap_or(0.0));
    }
    Err(FormulaError::UndefinedBookmark(name.to_string()))
}

fn eval_binary(op: BinOp, l: f64, r: f64) -> Result<f64, FormulaError> {
    match op {
        BinOp::Add => Ok(l + r),
        BinOp::Sub => Ok(l - r),
        BinOp::Mul => Ok(l * r),
        BinOp::Div => {
            if r.abs() < 1e-15 {
                Err(FormulaError::DivisionByZero)
            } else {
                Ok(l / r)
            }
        }
        BinOp::Pow => Ok(l.powf(r)),
        BinOp::Eq => Ok(if (l - r).abs() <= 1e-9 { 1.0 } else { 0.0 }),
        BinOp::Neq => Ok(if (l - r).abs() > 1e-9 { 1.0 } else { 0.0 }),
        BinOp::Lt => Ok(if l < r { 1.0 } else { 0.0 }),
        BinOp::Le => Ok(if l <= r { 1.0 } else { 0.0 }),
        BinOp::Gt => Ok(if l > r { 1.0 } else { 0.0 }),
        BinOp::Ge => Ok(if l >= r { 1.0 } else { 0.0 }),
    }
}

fn eval_function(
    name: &str,
    args: &[Expr],
    env: &FormulaEnv<'_>,
    depth: usize,
) -> Result<f64, FormulaError> {
    let upper = name.to_ascii_uppercase();
    match upper.as_str() {
        "SUM" | "AVERAGE" | "COUNT" | "MIN" | "MAX" | "PRODUCT" => {
            let vals = collect_arg_list(args, env, depth)?;
            eval_aggregate(&upper, &vals)
        }
        "ABS" | "INT" | "SIGN" | "NOT" => eval_unary_fn(&upper, args, env, depth),
        "ROUND" | "MOD" | "AND" | "OR" => eval_binary_or_logic_fn(&upper, args, env, depth),
        "DEFINED" => eval_defined_fn(args, env),
        "IF" => eval_if_fn(args, env, depth),
        "TRUE" => Ok(1.0),
        "FALSE" => Ok(0.0),
        _ => Err(FormulaError::UnknownFunction(upper)),
    }
}

fn eval_aggregate(func: &str, vals: &[f64]) -> Result<f64, FormulaError> {
    match func {
        "SUM" => Ok(vals.iter().sum()),
        "AVERAGE" => {
            if vals.is_empty() {
                Err(FormulaError::DivisionByZero)
            } else {
                Ok(vals.iter().sum::<f64>() / (vals.len() as f64))
            }
        }
        "COUNT" => Ok(vals.len() as f64),
        "MIN" => Ok(vals
            .iter()
            .copied()
            .fold(f64::INFINITY, f64::min)
            .min(if vals.is_empty() { 0.0 } else { f64::INFINITY })),
        "MAX" => Ok(if vals.is_empty() {
            0.0
        } else {
            vals.iter().copied().fold(f64::NEG_INFINITY, f64::max)
        }),
        "PRODUCT" => Ok(if vals.is_empty() {
            0.0
        } else {
            vals.iter().product()
        }),
        _ => Err(FormulaError::UnknownFunction(func.to_string())),
    }
}

fn eval_unary_fn(
    func: &str,
    args: &[Expr],
    env: &FormulaEnv<'_>,
    depth: usize,
) -> Result<f64, FormulaError> {
    if args.len() != 1 {
        return Err(FormulaError::InvalidArgCount {
            func: func.to_string(),
            expected: "1",
        });
    }
    let v = eval_expr(&args[0], env, depth)?;
    match func {
        "ABS" => Ok(v.abs()),
        "INT" => Ok(v.trunc()),
        "SIGN" => Ok(if v > 0.0 {
            1.0
        } else if v < 0.0 {
            -1.0
        } else {
            0.0
        }),
        "NOT" => Ok(if v.abs() <= 1e-12 { 1.0 } else { 0.0 }),
        _ => Err(FormulaError::UnknownFunction(func.to_string())),
    }
}

fn eval_binary_or_logic_fn(
    func: &str,
    args: &[Expr],
    env: &FormulaEnv<'_>,
    depth: usize,
) -> Result<f64, FormulaError> {
    if args.len() != 2 {
        return Err(FormulaError::InvalidArgCount {
            func: func.to_string(),
            expected: "2",
        });
    }
    let a = eval_expr(&args[0], env, depth)?;
    let b = eval_expr(&args[1], env, depth)?;
    match func {
        "ROUND" => {
            let digits = b.trunc() as i32;
            let factor = 10f64.powi(digits);
            Ok((a * factor).round() / factor)
        }
        "MOD" => {
            if b.abs() < 1e-15 {
                Err(FormulaError::DivisionByZero)
            } else {
                Ok(a - b * (a / b).floor())
            }
        }
        "AND" => Ok(if a.abs() > 1e-12 && b.abs() > 1e-12 {
            1.0
        } else {
            0.0
        }),
        "OR" => Ok(if a.abs() > 1e-12 || b.abs() > 1e-12 {
            1.0
        } else {
            0.0
        }),
        _ => Err(FormulaError::UnknownFunction(func.to_string())),
    }
}

fn eval_defined_fn(args: &[Expr], env: &FormulaEnv<'_>) -> Result<f64, FormulaError> {
    if args.len() != 1 {
        return Err(FormulaError::InvalidArgCount {
            func: "DEFINED".to_string(),
            expected: "1",
        });
    }
    let ok = match &args[0] {
        Expr::Ident(name) => env.bookmarks.contains_key(name),
        _ => eval_expr(&args[0], env, 0).is_ok(),
    };
    Ok(if ok { 1.0 } else { 0.0 })
}

fn eval_if_fn(args: &[Expr], env: &FormulaEnv<'_>, depth: usize) -> Result<f64, FormulaError> {
    if args.len() != 3 {
        return Err(FormulaError::InvalidArgCount {
            func: "IF".to_string(),
            expected: "3",
        });
    }
    let cond = eval_expr(&args[0], env, depth)?;
    if cond.abs() > 1e-12 {
        eval_expr(&args[1], env, depth)
    } else {
        eval_expr(&args[2], env, depth)
    }
}

fn collect_arg_list(
    args: &[Expr],
    env: &FormulaEnv<'_>,
    depth: usize,
) -> Result<Vec<f64>, FormulaError> {
    let mut vals = Vec::new();
    for arg in args {
        match arg {
            Expr::Range(a, b) => vals.extend(collect_range_values(a, b, env)?),
            Expr::Ident(name) => {
                if let Some(dir) = parse_direction(name) {
                    if let Some(grid) = env.table_grid {
                        vals.extend(grid.collect_directional(dir));
                    }
                } else {
                    vals.push(eval_ident(name, env)?);
                }
            }
            other => vals.push(eval_expr(other, env, depth)?),
        }
    }
    Ok(vals)
}

fn collect_range_values(a: &str, b: &str, env: &FormulaEnv<'_>) -> Result<Vec<f64>, FormulaError> {
    let start = CellRef::parse_a1(a)
        .ok_or_else(|| FormulaError::SyntaxError(format!("invalid cell {}", a)))?;
    let end = CellRef::parse_a1(b)
        .ok_or_else(|| FormulaError::SyntaxError(format!("invalid cell {}", b)))?;
    Ok(env
        .table_grid
        .map(|g| g.collect_range(start, end))
        .unwrap_or_default())
}

fn parse_direction(name: &str) -> Option<DirectionalRange> {
    match name.to_ascii_uppercase().as_str() {
        "ABOVE" => Some(DirectionalRange::Above),
        "BELOW" => Some(DirectionalRange::Below),
        "LEFT" => Some(DirectionalRange::Left),
        "RIGHT" => Some(DirectionalRange::Right),
        _ => None,
    }
}

fn parse_numeric_text(raw: &str) -> Option<f64> {
    let cleaned: String = raw
        .trim()
        .chars()
        .filter(|&c| c != ',' && c != '$' && c != '€' && c != '₩')
        .collect();
    cleaned.parse::<f64>().ok()
}
