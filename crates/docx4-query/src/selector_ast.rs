// SPDX-License-Identifier: MIT OR Apache-2.0
//! XPath-like and CSS-like document selector parser, boolean predicate algebra,
//! CNF predicate pushdown extractor, and projection/aggregation specifications.

use std::fmt;

use crate::range_spatial::BBox2D;

/// Parse error produced by `parse_selector`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct SelectorParseError {
    pub position: usize,
    pub message: String,
}

impl fmt::Display for SelectorParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "selector parse error at byte {}: {}",
            self.position, self.message
        )
    }
}

impl std::error::Error for SelectorParseError {}

/// Target block kind matched by a selector.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeKindFilter {
    Any,
    Paragraph,
    Table,
    TableRow,
    TableCell,
    Math,
    Drawing,
}

/// Comparison operator for numeric/string attribute predicates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompareOp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Contains,
    StartsWith,
}

/// Atomic predicate over document block content, formatting, ranges, or layout geometry.
#[derive(Debug, Clone, PartialEq)]
pub enum AtomicPredicate {
    StyleEquals(String),
    HasText(String),
    HasToken(String),
    AuthorEquals(String),
    Bold(bool),
    Italic(bool),
    FontSizePt { op: CompareOp, value: f32 },
    IndentLeftTwip { op: CompareOp, value: i32 },
    OutlineLevel { op: CompareOp, value: u8 },
    HasMath,
    HasTable,
    HasInsertions,
    HasDeletions,
    HasComments,
    HasBookmark(Option<String>),
    TableRows { op: CompareOp, value: usize },
    TableCols { op: CompareOp, value: usize },
    OffsetRange { start: usize, end: usize },
    SpatialBox(BBox2D),
    SpatialPoint { x: i32, y: i32 },
}

/// Recursive boolean predicate AST supporting AND, OR, and NOT.
#[derive(Debug, Clone, PartialEq)]
pub enum PredicateExpr {
    Atom(AtomicPredicate),
    And(Vec<PredicateExpr>),
    Or(Vec<PredicateExpr>),
    Not(Box<PredicateExpr>),
}

impl PredicateExpr {
    /// Combines `self` and `other` into a flattened `And` conjunction.
    pub fn and(self, other: Self) -> Self {
        let mut items = Vec::new();
        match self {
            Self::And(v) => items.extend(v),
            x => items.push(x),
        }
        match other {
            Self::And(v) => items.extend(v),
            x => items.push(x),
        }
        Self::And(items)
    }

    /// Combines `self` and `other` into a flattened `Or` disjunction.
    pub fn or(self, other: Self) -> Self {
        let mut items = Vec::new();
        match self {
            Self::Or(v) => items.extend(v),
            x => items.push(x),
        }
        match other {
            Self::Or(v) => items.extend(v),
            x => items.push(x),
        }
        Self::Or(items)
    }
}

/// Optional aggregation requested over matched blocks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AggregationSpec {
    Count,
    GroupByStyle,
    GroupByNodeKind,
}

/// Optional result projection fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectionField {
    BlockIndex,
    StyleId,
    TextPreview,
    Bm25Score,
    OffsetSpan,
}

/// Structured query AST accepted by `DocQueryOptimizer`.
#[derive(Debug, Clone, PartialEq)]
pub struct OptQuery {
    pub node_kind: NodeKindFilter,
    pub predicate: Option<PredicateExpr>,
    pub bm25_terms: Vec<String>,
    pub require_all_bm25_terms: bool,
    pub limit: Option<usize>,
    pub aggregation: Option<AggregationSpec>,
    pub projections: Vec<ProjectionField>,
    pub force_plan: Option<crate::optimizer::PhysicalPlanOp>,
}

impl Default for OptQuery {
    fn default() -> Self {
        Self {
            node_kind: NodeKindFilter::Any,
            predicate: None,
            bm25_terms: Vec::new(),
            require_all_bm25_terms: true,
            limit: None,
            aggregation: None,
            projections: vec![
                ProjectionField::BlockIndex,
                ProjectionField::StyleId,
                ProjectionField::TextPreview,
            ],
            force_plan: None,
        }
    }
}

impl OptQuery {
    /// Creates an empty query matching all blocks.
    pub fn new() -> Self {
        Self::default()
    }

    /// Restricts query to a specific block kind.
    pub fn of_kind(mut self, kind: NodeKindFilter) -> Self {
        self.node_kind = kind;
        self
    }

    /// Conjoins an additional predicate expression.
    pub fn filter(mut self, pred: PredicateExpr) -> Self {
        self.predicate = Some(match self.predicate {
            Some(existing) => existing.and(pred),
            None => pred,
        });
        self
    }

    /// Adds BM25 full-text ranking terms.
    pub fn bm25(mut self, terms: &[&str], require_all: bool) -> Self {
        self.bm25_terms = terms.iter().map(|s| s.to_ascii_lowercase()).collect();
        self.require_all_bm25_terms = require_all;
        self
    }

    /// Caps the maximum number of returned hits.
    pub fn limit(mut self, n: usize) -> Self {
        self.limit = Some(n);
        self
    }

    /// Requests an aggregation over matching blocks.
    pub fn aggregate(mut self, agg: AggregationSpec) -> Self {
        self.aggregation = Some(agg);
        self
    }

    /// Forces a specific physical plan operator (for A/B crossover benchmarks and testing).
    pub fn with_forced_plan(mut self, op: crate::optimizer::PhysicalPlanOp) -> Self {
        self.force_plan = Some(op);
        self
    }
}

/// Extracted pushdown predicates split from residual non-indexable predicates.
#[derive(Debug, Clone, Default)]
pub struct ExtractedPushdown {
    pub required_tokens: Vec<String>,
    pub substrings: Vec<String>,
    pub style_id: Option<String>,
    pub author: Option<String>,
    pub offset_ranges: Vec<(usize, usize)>,
    pub spatial_boxes: Vec<BBox2D>,
    pub spatial_points: Vec<(i32, i32)>,
    pub style_predicates_count: usize,
    pub needs_style_cascade: bool,
    pub has_residual_predicates: bool,
    pub total_conjuncts: usize,
}

/// Extracts top-level indexable conjuncts from an `OptQuery` for predicate pushdown.
pub fn extract_pushdown_predicates(query: &OptQuery) -> ExtractedPushdown {
    let mut out = ExtractedPushdown::default();
    for t in &query.bm25_terms {
        if !out.required_tokens.contains(t) {
            out.required_tokens.push(t.clone());
        }
    }
    if let Some(pred) = &query.predicate {
        collect_conjuncts(pred, &mut out);
    }
    out
}

fn collect_conjuncts(expr: &PredicateExpr, out: &mut ExtractedPushdown) {
    match expr {
        PredicateExpr::And(items) => {
            for item in items {
                collect_conjuncts(item, out);
            }
        }
        PredicateExpr::Or(_) | PredicateExpr::Not(_) => {
            out.total_conjuncts += 1;
            out.has_residual_predicates = true;
            if expr_uses_style_cascade(expr) {
                out.needs_style_cascade = true;
            }
        }
        PredicateExpr::Atom(atom) => {
            out.total_conjuncts += 1;
            classify_atomic_pushdown(atom, out);
        }
    }
}

fn classify_atomic_pushdown(atom: &AtomicPredicate, out: &mut ExtractedPushdown) {
    match atom {
        AtomicPredicate::StyleEquals(s) => {
            out.style_id = Some(s.clone());
            out.style_predicates_count += 1;
            out.needs_style_cascade = true;
        }
        AtomicPredicate::HasToken(t) => {
            let low = t.to_ascii_lowercase();
            if !out.required_tokens.contains(&low) {
                out.required_tokens.push(low);
            }
        }
        AtomicPredicate::HasText(s) => {
            out.substrings.push(s.clone());
            out.has_residual_predicates = true;
        }
        AtomicPredicate::AuthorEquals(a) => {
            out.author = Some(a.clone());
            out.has_residual_predicates = true;
        }
        AtomicPredicate::Bold(_)
        | AtomicPredicate::Italic(_)
        | AtomicPredicate::FontSizePt { .. }
        | AtomicPredicate::IndentLeftTwip { .. }
        | AtomicPredicate::OutlineLevel { .. } => {
            out.style_predicates_count += 1;
            out.needs_style_cascade = true;
            out.has_residual_predicates = true;
        }
        AtomicPredicate::OffsetRange { start, end } => {
            out.offset_ranges.push((*start, *end));
        }
        AtomicPredicate::SpatialBox(b) => {
            out.spatial_boxes.push(*b);
        }
        AtomicPredicate::SpatialPoint { x, y } => {
            out.spatial_points.push((*x, *y));
        }
        AtomicPredicate::HasMath
        | AtomicPredicate::HasTable
        | AtomicPredicate::HasInsertions
        | AtomicPredicate::HasDeletions
        | AtomicPredicate::HasComments
        | AtomicPredicate::HasBookmark(_)
        | AtomicPredicate::TableRows { .. }
        | AtomicPredicate::TableCols { .. } => {
            out.has_residual_predicates = true;
        }
    }
}

fn expr_uses_style_cascade(expr: &PredicateExpr) -> bool {
    match expr {
        PredicateExpr::Atom(a) => matches!(
            a,
            AtomicPredicate::StyleEquals(_)
                | AtomicPredicate::Bold(_)
                | AtomicPredicate::Italic(_)
                | AtomicPredicate::FontSizePt { .. }
                | AtomicPredicate::IndentLeftTwip { .. }
                | AtomicPredicate::OutlineLevel { .. }
        ),
        PredicateExpr::And(v) | PredicateExpr::Or(v) => v.iter().any(expr_uses_style_cascade),
        PredicateExpr::Not(inner) => expr_uses_style_cascade(inner),
    }
}

/// Parses either a CSS-like selector (e.g. `p.Heading1[bold=true]:contains("tax")`)
/// or an XPath-like selector (e.g. `//p[@style="Heading2" and contains(., "tax")]`) into `OptQuery`.
pub fn parse_selector(input: &str) -> Result<OptQuery, SelectorParseError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(SelectorParseError {
            position: 0,
            message: "empty selector".to_string(),
        });
    }
    if trimmed.starts_with('/') {
        parse_xpath_selector(trimmed)
    } else {
        parse_css_selector(trimmed)
    }
}

struct Cursor<'a> {
    src: &'a str,
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn new(src: &'a str) -> Self {
        Self {
            src,
            bytes: src.as_bytes(),
            pos: 0,
        }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn starts_with(&self, pat: &str) -> bool {
        self.src[self.pos..].starts_with(pat)
    }

    fn read_ident(&mut self) -> &'a str {
        let start = self.pos;
        while self.pos < self.bytes.len()
            && (self.bytes[self.pos].is_ascii_alphanumeric()
                || matches!(self.bytes[self.pos], b'_' | b'-'))
        {
            self.pos += 1;
        }
        &self.src[start..self.pos]
    }

    fn read_quoted(&mut self) -> Result<String, SelectorParseError> {
        self.skip_ws();
        let Some(q) = self.peek() else {
            return Err(self.err("expected quoted string"));
        };
        if q != b'"' && q != b'\'' {
            return Err(self.err("expected '\"' or '\\''"));
        }
        self.pos += 1;
        let start = self.pos;
        while self.pos < self.bytes.len() && self.bytes[self.pos] != q {
            self.pos += 1;
        }
        if self.pos >= self.bytes.len() {
            return Err(self.err("unterminated string literal"));
        }
        let val = self.src[start..self.pos].to_string();
        self.pos += 1;
        Ok(val)
    }

    fn read_number_str(&mut self) -> Result<&'a str, SelectorParseError> {
        self.skip_ws();
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b.is_ascii_digit()
                || (b == b'.' && self.bytes.get(self.pos + 1).is_some_and(u8::is_ascii_digit))
            {
                self.pos += 1;
            } else {
                break;
            }
        }
        if self.pos == start {
            return Err(self.err("expected numeric literal"));
        }
        Ok(&self.src[start..self.pos])
    }

    fn expect_byte(&mut self, b: u8) -> Result<(), SelectorParseError> {
        self.skip_ws();
        if self.peek() == Some(b) {
            self.pos += 1;
            Ok(())
        } else {
            Err(self.err(&format!("expected '{}'", b as char)))
        }
    }

    fn err(&self, msg: &str) -> SelectorParseError {
        SelectorParseError {
            position: self.pos,
            message: msg.to_string(),
        }
    }
}

fn parse_node_kind(tag: &str) -> Result<NodeKindFilter, SelectorParseError> {
    match tag.to_ascii_lowercase().as_str() {
        "*" | "block" | "" => Ok(NodeKindFilter::Any),
        "p" | "para" | "paragraph" => Ok(NodeKindFilter::Paragraph),
        "tbl" | "table" => Ok(NodeKindFilter::Table),
        "tr" | "row" => Ok(NodeKindFilter::TableRow),
        "tc" | "cell" => Ok(NodeKindFilter::TableCell),
        "math" | "omath" => Ok(NodeKindFilter::Math),
        "drawing" | "img" => Ok(NodeKindFilter::Drawing),
        other => Err(SelectorParseError {
            position: 0,
            message: format!("unknown selector node kind '{other}'"),
        }),
    }
}

fn parse_css_selector(input: &str) -> Result<OptQuery, SelectorParseError> {
    let mut cur = Cursor::new(input);
    let mut query = OptQuery::new();
    cur.skip_ws();
    if cur.peek() == Some(b'*') {
        cur.pos += 1;
        query.node_kind = NodeKindFilter::Any;
    } else if cur.peek().map(|b| b.is_ascii_alphabetic()).unwrap_or(false) {
        let tag = cur.read_ident();
        query.node_kind = parse_node_kind(tag)?;
    }

    while cur.pos < cur.bytes.len() {
        cur.skip_ws();
        let Some(b) = cur.peek() else { break };
        match b {
            b'.' => {
                cur.pos += 1;
                let cls = cur.read_ident();
                if cls.is_empty() {
                    return Err(cur.err("expected class/style name after '.'"));
                }
                query = query.filter(PredicateExpr::Atom(AtomicPredicate::StyleEquals(
                    cls.to_string(),
                )));
            }
            b'[' => {
                cur.pos += 1;
                let expr = parse_bracket_expr(&mut cur)?;
                cur.expect_byte(b']')?;
                query = query.filter(expr);
            }
            b':' => {
                cur.pos += 1;
                let pseudo = parse_css_pseudo(&mut cur, &mut query)?;
                if let Some(p) = pseudo {
                    query = query.filter(p);
                }
            }
            b'>' => {
                cur.pos += 1;
                cur.skip_ws();
                let next_tag = cur.read_ident();
                if !next_tag.is_empty() {
                    query.node_kind = parse_node_kind(next_tag)?;
                }
            }
            _ => return Err(cur.err("unexpected token in CSS selector")),
        }
    }
    Ok(query)
}

fn parse_css_pseudo(
    cur: &mut Cursor<'_>,
    query: &mut OptQuery,
) -> Result<Option<PredicateExpr>, SelectorParseError> {
    let name = cur.read_ident().to_ascii_lowercase();
    cur.expect_byte(b'(')?;
    let pred = match name.as_str() {
        "contains" => {
            let s = cur.read_quoted()?;
            Some(PredicateExpr::Atom(AtomicPredicate::HasText(s)))
        }
        "token" => {
            let s = cur.read_quoted()?;
            query.bm25_terms.push(s.to_ascii_lowercase());
            Some(PredicateExpr::Atom(AtomicPredicate::HasToken(s)))
        }
        "has" => {
            cur.skip_ws();
            let what = cur.read_ident().to_ascii_lowercase();
            let atom = match what.as_str() {
                "math" => AtomicPredicate::HasMath,
                "table" | "tbl" => AtomicPredicate::HasTable,
                "ins" | "insertions" => AtomicPredicate::HasInsertions,
                "del" | "deletions" => AtomicPredicate::HasDeletions,
                "comment" | "comments" => AtomicPredicate::HasComments,
                "bookmark" => AtomicPredicate::HasBookmark(None),
                _ => return Err(cur.err("unknown :has() argument")),
            };
            Some(PredicateExpr::Atom(atom))
        }
        "offset" => {
            let start = cur
                .read_number_str()?
                .parse::<usize>()
                .map_err(|_| cur.err("bad start offset"))?;
            if !cur.starts_with("..") {
                return Err(cur.err("expected '..' in :offset(start..end)"));
            }
            cur.pos += 2;
            let end = cur
                .read_number_str()?
                .parse::<usize>()
                .map_err(|_| cur.err("bad end offset"))?;
            Some(PredicateExpr::Atom(AtomicPredicate::OffsetRange {
                start,
                end,
            }))
        }
        "bbox" => {
            let x0 = cur
                .read_number_str()?
                .parse::<i32>()
                .map_err(|_| cur.err("bad x0"))?;
            cur.expect_byte(b',')?;
            let y0 = cur
                .read_number_str()?
                .parse::<i32>()
                .map_err(|_| cur.err("bad y0"))?;
            cur.expect_byte(b',')?;
            let x1 = cur
                .read_number_str()?
                .parse::<i32>()
                .map_err(|_| cur.err("bad x1"))?;
            cur.expect_byte(b',')?;
            let y1 = cur
                .read_number_str()?
                .parse::<i32>()
                .map_err(|_| cur.err("bad y1"))?;
            Some(PredicateExpr::Atom(AtomicPredicate::SpatialBox(
                BBox2D::new(x0, y0, x1, y1),
            )))
        }
        "limit" => {
            let n = cur
                .read_number_str()?
                .parse::<usize>()
                .map_err(|_| cur.err("bad limit"))?;
            query.limit = Some(n);
            None
        }
        _ => return Err(cur.err("unsupported CSS pseudo-selector")),
    };
    cur.expect_byte(b')')?;
    Ok(pred)
}

fn parse_xpath_selector(input: &str) -> Result<OptQuery, SelectorParseError> {
    let mut cur = Cursor::new(input);
    let mut query = OptQuery::new();
    while cur.pos < cur.bytes.len() {
        cur.skip_ws();
        if cur.starts_with("//") {
            cur.pos += 2;
        } else if cur.peek() == Some(b'/') {
            cur.pos += 1;
        }
        let step = cur.read_ident();
        if !step.is_empty()
            && !step.eq_ignore_ascii_case("body")
            && !step.eq_ignore_ascii_case("document")
        {
            query.node_kind = parse_node_kind(step)?;
        }
        while cur.peek() == Some(b'[') {
            cur.pos += 1;
            let pred = parse_bracket_expr(&mut cur)?;
            cur.expect_byte(b']')?;
            query = query.filter(pred);
        }
        if cur.pos < cur.bytes.len() && cur.peek() != Some(b'/') {
            return Err(cur.err("unexpected trailing token in XPath selector"));
        }
    }
    Ok(query)
}

fn parse_bracket_expr(cur: &mut Cursor<'_>) -> Result<PredicateExpr, SelectorParseError> {
    parse_or_expr(cur)
}

fn parse_or_expr(cur: &mut Cursor<'_>) -> Result<PredicateExpr, SelectorParseError> {
    let mut lhs = parse_and_expr(cur)?;
    loop {
        cur.skip_ws();
        if cur.starts_with("or ") || cur.starts_with("OR ") || cur.starts_with("||") {
            cur.pos += 2;
            let rhs = parse_and_expr(cur)?;
            lhs = lhs.or(rhs);
        } else {
            break;
        }
    }
    Ok(lhs)
}

fn parse_and_expr(cur: &mut Cursor<'_>) -> Result<PredicateExpr, SelectorParseError> {
    let mut lhs = parse_unary_expr(cur)?;
    loop {
        cur.skip_ws();
        if cur.starts_with("and ") || cur.starts_with("AND ") {
            cur.pos += 3;
            let rhs = parse_unary_expr(cur)?;
            lhs = lhs.and(rhs);
        } else if cur.starts_with("&&") {
            cur.pos += 2;
            let rhs = parse_unary_expr(cur)?;
            lhs = lhs.and(rhs);
        } else {
            break;
        }
    }
    Ok(lhs)
}

fn parse_unary_expr(cur: &mut Cursor<'_>) -> Result<PredicateExpr, SelectorParseError> {
    cur.skip_ws();
    if cur.starts_with("not(") || cur.starts_with("NOT(") {
        cur.pos += 4;
        let inner = parse_or_expr(cur)?;
        cur.expect_byte(b')')?;
        return Ok(PredicateExpr::Not(Box::new(inner)));
    }
    if cur.peek() == Some(b'(') {
        cur.pos += 1;
        let inner = parse_or_expr(cur)?;
        cur.expect_byte(b')')?;
        return Ok(inner);
    }
    parse_atomic_predicate(cur)
}

fn parse_atomic_predicate(cur: &mut Cursor<'_>) -> Result<PredicateExpr, SelectorParseError> {
    cur.skip_ws();
    if cur.starts_with("contains(") {
        cur.pos += 9;
        cur.skip_ws();
        if cur.peek() == Some(b'.') {
            cur.pos += 1;
            cur.expect_byte(b',')?;
        }
        let needle = cur.read_quoted()?;
        cur.expect_byte(b')')?;
        return Ok(PredicateExpr::Atom(AtomicPredicate::HasText(needle)));
    }
    if cur.peek() == Some(b'@') {
        cur.pos += 1;
    }
    let key = cur.read_ident().to_ascii_lowercase();
    if key.is_empty() {
        return Err(cur.err("expected predicate attribute name"));
    }
    let op = parse_compare_op(cur)?;
    cur.skip_ws();
    let atom = build_attr_atom(cur, &key, op)?;
    Ok(PredicateExpr::Atom(atom))
}

fn parse_compare_op(cur: &mut Cursor<'_>) -> Result<CompareOp, SelectorParseError> {
    cur.skip_ws();
    if cur.starts_with("!=") {
        cur.pos += 2;
        Ok(CompareOp::Ne)
    } else if cur.starts_with("<=") {
        cur.pos += 2;
        Ok(CompareOp::Le)
    } else if cur.starts_with(">=") {
        cur.pos += 2;
        Ok(CompareOp::Ge)
    } else if cur.starts_with("*=") {
        cur.pos += 2;
        Ok(CompareOp::Contains)
    } else if cur.starts_with("^=") {
        cur.pos += 2;
        Ok(CompareOp::StartsWith)
    } else if cur.peek() == Some(b'=') {
        cur.pos += 1;
        Ok(CompareOp::Eq)
    } else if cur.peek() == Some(b'<') {
        cur.pos += 1;
        Ok(CompareOp::Lt)
    } else if cur.peek() == Some(b'>') {
        cur.pos += 1;
        Ok(CompareOp::Gt)
    } else {
        Err(cur.err("expected comparison operator"))
    }
}

fn build_attr_atom(
    cur: &mut Cursor<'_>,
    key: &str,
    op: CompareOp,
) -> Result<AtomicPredicate, SelectorParseError> {
    match key {
        "style" | "style_id" => Ok(AtomicPredicate::StyleEquals(cur.read_quoted()?)),
        "author" => Ok(AtomicPredicate::AuthorEquals(cur.read_quoted()?)),
        "token" => Ok(AtomicPredicate::HasToken(cur.read_quoted()?)),
        "text" => Ok(AtomicPredicate::HasText(cur.read_quoted()?)),
        "bookmark" => Ok(AtomicPredicate::HasBookmark(Some(cur.read_quoted()?))),
        "bold" => Ok(AtomicPredicate::Bold(parse_bool_lit(cur)?)),
        "italic" => Ok(AtomicPredicate::Italic(parse_bool_lit(cur)?)),
        "ins" => {
            let _ = parse_bool_lit(cur)?;
            Ok(AtomicPredicate::HasInsertions)
        }
        "del" => {
            let _ = parse_bool_lit(cur)?;
            Ok(AtomicPredicate::HasDeletions)
        }
        "font_size" | "size_pt" => {
            let v = cur
                .read_number_str()?
                .parse::<f32>()
                .map_err(|_| cur.err("bad float"))?;
            Ok(AtomicPredicate::FontSizePt { op, value: v })
        }
        "indent_left" => {
            let v = cur
                .read_number_str()?
                .parse::<i32>()
                .map_err(|_| cur.err("bad int"))?;
            Ok(AtomicPredicate::IndentLeftTwip { op, value: v })
        }
        "outline" | "outline_lvl" => {
            let v = cur
                .read_number_str()?
                .parse::<u8>()
                .map_err(|_| cur.err("bad u8"))?;
            Ok(AtomicPredicate::OutlineLevel { op, value: v })
        }
        "rows" => {
            let v = cur
                .read_number_str()?
                .parse::<usize>()
                .map_err(|_| cur.err("bad usize"))?;
            Ok(AtomicPredicate::TableRows { op, value: v })
        }
        "cols" => {
            let v = cur
                .read_number_str()?
                .parse::<usize>()
                .map_err(|_| cur.err("bad usize"))?;
            Ok(AtomicPredicate::TableCols { op, value: v })
        }
        _ => Err(cur.err("unsupported predicate attribute key")),
    }
}

fn parse_bool_lit(cur: &mut Cursor<'_>) -> Result<bool, SelectorParseError> {
    cur.skip_ws();
    let ident = cur.read_ident().to_ascii_lowercase();
    match ident.as_str() {
        "true" | "1" | "yes" => Ok(true),
        "false" | "0" | "no" => Ok(false),
        _ => Err(cur.err("expected boolean literal (true/false)")),
    }
}
