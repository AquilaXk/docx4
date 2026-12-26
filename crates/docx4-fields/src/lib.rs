// SPDX-License-Identifier: MIT OR Apache-2.0
//! Pure-Rust WordprocessingML Field Parser, Formula/DateTime/Numeric-Picture Evaluators,
//! Dependency Graph Planner, and Multi-Pass Convergence Engine (ECMA-376 Part 1 §17.16).

#![forbid(unsafe_code)]

pub mod bibliography;
pub mod datetime;
#[doc(hidden)]
pub mod dep_graph;
mod evaluator;
mod formula;
mod numeric_picture;
mod parser;

pub use bibliography::{
    parse_ooxml_sources_xml, serialize_ooxml_sources_xml, BibliographyCatalog, BibliographyError,
    BibliographyLimits, BibliographyPerson, BibliographySource, BibliographyStyle,
    BIBLIOGRAPHY_FIELD_NAMES, BIBLIOGRAPHY_NAMESPACE, BIBLIOGRAPHY_SOURCE_TYPES,
};
pub use datetime::{
    days_in_month, format_datetime_picture, is_leap_year, DateTimePicture, DateTimePictureToken,
    FieldDateTime,
};
pub use dep_graph::{
    FieldDependencyEdge, FieldDependencyGraph, FieldDependencyKind, FieldGraphNode, FieldGraphPlan,
    FieldNodeId, MultiPassEvalReport,
};
pub use evaluator::{apply_text_switches, eval_arg_node, evaluate_if_condition, wildcard_eq};
pub use formula::{
    evaluate_formula, format_formula_number, CellRef, DirectionalRange, FormulaEnv, FormulaError,
    TableFormulaGrid, MAX_FORMULA_DEPTH,
};
pub use numeric_picture::{
    format_numeric_picture, NumericPicture, NumericPictureSection, NumericSlot,
};
pub use parser::{
    parse_format_switch_token, FieldArgNode, FieldAst, FieldSwitch, MAX_FIELD_NESTING_DEPTH,
};

use std::collections::BTreeMap;

use docx4_units::FieldDirtyMask;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldFormatSwitch {
    None,
    Arabic,
    UpperRoman,
    LowerRoman,
    UpperAlpha,
    LowerAlpha,
    Ordinal,
    KoreanGanada,
    UpperText,
    LowerText,
    FirstCap,
    TitleCase,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldKind {
    Page,
    NumPages,
    SectionPages,
    Section,
    PageRef {
        bookmark: String,
    },
    Ref {
        bookmark: String,
    },
    Seq {
        identifier: String,
        reset_to: Option<i32>,
        repeat_current: bool,
    },
    Toc {
        min_level: u8,
        max_level: u8,
        hyperlinks: bool,
        caption_identifier: Option<String>,
    },
    Citation {
        tag: String,
        page: Option<String>,
        prefix: Option<String>,
        suffix: Option<String>,
        suppress_author: bool,
        suppress_year: bool,
    },
    Bibliography {
        locale: Option<String>,
        style: Option<String>,
        filter: Option<String>,
    },
    Xe {
        main_entry: String,
        sub_entry: Option<String>,
    },
    Index {
        columns: u8,
        heading_prefix: Option<String>,
    },
    If {
        left: String,
        op: String,
        right: String,
        true_text: String,
        false_text: String,
    },
    Formula {
        expression: String,
        numeric_picture: Option<String>,
    },
    Hyperlink {
        target: String,
    },
    Date {
        pattern: Option<String>,
    },
    Time {
        pattern: Option<String>,
    },
    CreateDate {
        pattern: Option<String>,
    },
    SaveDate {
        pattern: Option<String>,
    },
    PrintDate {
        pattern: Option<String>,
    },
    Author,
    Title,
    FileName {
        include_path: bool,
    },
    Subject,
    Keywords,
    Comments,
    NumWords,
    NumChars,
    DocProperty {
        name: String,
    },
    StyleRef {
        style_name: String,
        search_bottom_up: bool,
    },
    MergeField {
        name: String,
    },
    Next,
    NextIf {
        left: String,
        op: String,
        right: String,
    },
    SkipIf {
        left: String,
        op: String,
        right: String,
    },
    Set {
        bookmark: String,
        value: String,
    },
    Ask {
        bookmark: String,
        prompt: String,
        default_response: Option<String>,
        once: bool,
    },
    Unknown {
        keyword: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedField {
    pub raw_instruction: String,
    pub kind: FieldKind,
    pub format_switches: Vec<FieldFormatSwitch>,
    pub dirty_mask: FieldDirtyMask,
    pub numeric_picture: Option<String>,
    pub ast: Option<FieldAst>,
}

impl ParsedField {
    /// Parses an ECMA-376 field instruction string using the recursive-descent parser.
    pub fn parse(instr: &str) -> Self {
        let ast = FieldAst::parse(instr);
        Self::from_ast(ast)
    }

    /// Lowers a parsed `FieldAst` into a `ParsedField` with computed `FieldDirtyMask`.
    pub fn from_ast(ast: FieldAst) -> Self {
        let (kind, mut dirty_mask) = lower_ast_to_kind(&ast);
        for nested in ast.nested_children() {
            let sub = Self::from_ast(nested.clone());
            dirty_mask = dirty_mask.union(sub.dirty_mask);
        }
        Self {
            raw_instruction: ast.raw_instruction.clone(),
            kind,
            format_switches: ast.format_switches.clone(),
            dirty_mask,
            numeric_picture: ast.numeric_picture.clone(),
            ast: Some(ast),
        }
    }
}

fn lower_ast_to_kind(ast: &FieldAst) -> (FieldKind, FieldDirtyMask) {
    let mut mask = FieldDirtyMask::empty();
    if ast.is_formula {
        return (
            FieldKind::Formula {
                expression: ast.formula_body.clone().unwrap_or_default(),
                numeric_picture: ast.numeric_picture.clone(),
            },
            mask,
        );
    }
    let kind = lower_layout_and_ref_kind(ast, &mut mask)
        .or_else(|| lower_date_and_logic_kind(ast, &mut mask))
        .unwrap_or_else(|| lower_doc_meta_kind(ast, &mut mask));
    (kind, mask)
}

fn ast_arg(ast: &FieldAst, idx: usize) -> String {
    ast.args
        .get(idx)
        .map(FieldArgNode::to_plain_string)
        .unwrap_or_default()
}

fn lower_layout_and_ref_kind(ast: &FieldAst, mask: &mut FieldDirtyMask) -> Option<FieldKind> {
    Some(match ast.keyword.as_str() {
        "PAGE" => {
            mask.insert(FieldDirtyMask::DIRTY_PAGE);
            FieldKind::Page
        }
        "NUMPAGES" => {
            mask.insert(FieldDirtyMask::DIRTY_NUMPAGES);
            FieldKind::NumPages
        }
        "SECTIONPAGES" => {
            mask.insert(FieldDirtyMask::DIRTY_SECTIONPAGES);
            FieldKind::SectionPages
        }
        "SECTION" => {
            mask.insert(FieldDirtyMask::DIRTY_PAGE);
            FieldKind::Section
        }
        "PAGEREF" => {
            mask.insert(FieldDirtyMask::DIRTY_PAGEREF);
            FieldKind::PageRef {
                bookmark: ast_arg(ast, 0),
            }
        }
        "REF" => {
            mask.insert(FieldDirtyMask::DIRTY_REF);
            FieldKind::Ref {
                bookmark: ast_arg(ast, 0),
            }
        }
        "SEQ" => lower_seq(ast, mask),
        "TOC" => lower_toc(ast, mask),
        "HYPERLINK" => FieldKind::Hyperlink {
            target: ast_arg(ast, 0),
        },
        "CITATION" => lower_citation(ast),
        "BIBLIOGRAPHY" => FieldKind::Bibliography {
            locale: ast.switch_value('l'),
            style: ast.switch_value('s'),
            filter: ast.switch_value('f'),
        },
        "XE" => lower_xe(ast),
        "INDEX" => lower_index(ast, mask),
        "STYLEREF" => FieldKind::StyleRef {
            style_name: ast_arg(ast, 0),
            search_bottom_up: ast.has_switch('l'),
        },
        _ => return None,
    })
}

fn lower_date_and_logic_kind(ast: &FieldAst, mask: &mut FieldDirtyMask) -> Option<FieldKind> {
    Some(match ast.keyword.as_str() {
        "DATE" => {
            mask.insert(FieldDirtyMask::DIRTY_DATE);
            FieldKind::Date {
                pattern: ast.datetime_picture.clone(),
            }
        }
        "TIME" => {
            mask.insert(FieldDirtyMask::DIRTY_DATE);
            FieldKind::Time {
                pattern: ast.datetime_picture.clone(),
            }
        }
        "CREATEDATE" => {
            mask.insert(FieldDirtyMask::DIRTY_DATE);
            FieldKind::CreateDate {
                pattern: ast.datetime_picture.clone(),
            }
        }
        "SAVEDATE" => {
            mask.insert(FieldDirtyMask::DIRTY_DATE);
            FieldKind::SaveDate {
                pattern: ast.datetime_picture.clone(),
            }
        }
        "PRINTDATE" => {
            mask.insert(FieldDirtyMask::DIRTY_DATE);
            FieldKind::PrintDate {
                pattern: ast.datetime_picture.clone(),
            }
        }
        "IF" => lower_if(ast),
        "MERGEFIELD" => FieldKind::MergeField {
            name: ast_arg(ast, 0),
        },
        "NEXT" => FieldKind::Next,
        "NEXTIF" => lower_cond_record(ast, true),
        "SKIPIF" => lower_cond_record(ast, false),
        "SET" => FieldKind::Set {
            bookmark: ast_arg(ast, 0),
            value: ast_arg(ast, 1),
        },
        "ASK" => FieldKind::Ask {
            bookmark: ast_arg(ast, 0),
            prompt: ast_arg(ast, 1),
            default_response: ast.switch_value('d'),
            once: ast.has_switch('o'),
        },
        _ => return None,
    })
}

fn lower_doc_meta_kind(ast: &FieldAst, mask: &mut FieldDirtyMask) -> FieldKind {
    let kind = match ast.keyword.as_str() {
        "AUTHOR" => FieldKind::Author,
        "TITLE" => FieldKind::Title,
        "FILENAME" => FieldKind::FileName {
            include_path: ast.has_switch('p'),
        },
        "SUBJECT" => FieldKind::Subject,
        "KEYWORDS" => FieldKind::Keywords,
        "COMMENTS" => FieldKind::Comments,
        "NUMWORDS" => FieldKind::NumWords,
        "NUMCHARS" => FieldKind::NumChars,
        "DOCPROPERTY" => FieldKind::DocProperty {
            name: ast_arg(ast, 0),
        },
        _ => {
            return FieldKind::Unknown {
                keyword: ast.keyword.clone(),
            }
        }
    };
    mask.insert(FieldDirtyMask::DIRTY_DOCPROP);
    kind
}

fn lower_seq(ast: &FieldAst, mask: &mut FieldDirtyMask) -> FieldKind {
    mask.insert(FieldDirtyMask::DIRTY_SEQ);
    let identifier = ast
        .args
        .first()
        .map(FieldArgNode::to_plain_string)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "default".to_string());
    let reset_to = ast.switch_value('r').and_then(|s| s.parse::<i32>().ok());
    let repeat_current = ast.has_switch('c');
    FieldKind::Seq {
        identifier,
        reset_to,
        repeat_current,
    }
}

fn lower_toc(ast: &FieldAst, mask: &mut FieldDirtyMask) -> FieldKind {
    mask.insert(FieldDirtyMask::DIRTY_TOC);
    let (min_level, max_level) = ast
        .switch_value('o')
        .as_deref()
        .and_then(parse_outline_range)
        .unwrap_or((1, 3));
    FieldKind::Toc {
        min_level,
        max_level,
        hyperlinks: ast.has_switch('h'),
        caption_identifier: ast.switch_value('c'),
    }
}

fn lower_citation(ast: &FieldAst) -> FieldKind {
    FieldKind::Citation {
        tag: ast
            .args
            .first()
            .map(FieldArgNode::to_plain_string)
            .unwrap_or_default(),
        page: ast.switch_value('p'),
        prefix: ast.switch_value('f'),
        suffix: ast.switch_value('s'),
        suppress_author: ast.has_switch('n'),
        suppress_year: ast.has_switch('y'),
    }
}

fn lower_xe(ast: &FieldAst) -> FieldKind {
    let raw_entry = ast
        .args
        .first()
        .map(FieldArgNode::to_plain_string)
        .unwrap_or_default();
    let (main_entry, sub_entry) = match raw_entry.split_once(':') {
        Some((m, s)) => (m.trim().to_string(), Some(s.trim().to_string())),
        None => (raw_entry.trim().to_string(), None),
    };
    FieldKind::Xe {
        main_entry,
        sub_entry,
    }
}

fn lower_index(ast: &FieldAst, mask: &mut FieldDirtyMask) -> FieldKind {
    mask.insert(FieldDirtyMask::DIRTY_TOC);
    let columns = ast
        .switch_value('c')
        .and_then(|s| s.parse::<u8>().ok())
        .unwrap_or(1)
        .clamp(1, 4);
    FieldKind::Index {
        columns,
        heading_prefix: ast.switch_value('h'),
    }
}

fn lower_if(ast: &FieldAst) -> FieldKind {
    let plain: Vec<String> = ast.args.iter().map(FieldArgNode::to_plain_string).collect();
    let (left, op, right, true_text, false_text) = parse_if_arguments(&plain);
    FieldKind::If {
        left,
        op,
        right,
        true_text,
        false_text,
    }
}

fn lower_cond_record(ast: &FieldAst, is_next: bool) -> FieldKind {
    let plain: Vec<String> = ast.args.iter().map(FieldArgNode::to_plain_string).collect();
    let (left, op, right, _, _) = parse_if_arguments(&plain);
    if is_next {
        FieldKind::NextIf { left, op, right }
    } else {
        FieldKind::SkipIf { left, op, right }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TocHeadingEntry {
    pub outline_level: u8,
    pub title: String,
    pub page_number_1based: u32,
    pub bookmark_anchor: Option<String>,
}

/// Oracle supplied by layout and document metadata to evaluate all fields deterministically.
#[derive(Debug, Clone, Default)]
pub struct FieldEvalContext {
    pub current_page_1based: u32,
    pub total_pages: u32,
    pub current_section_pages: u32,
    pub current_section_1based: u32,
    pub bookmark_pages: BTreeMap<String, u32>,
    pub bookmark_texts: BTreeMap<String, String>,
    pub toc_headings: Vec<TocHeadingEntry>,
    pub toc_captions: Vec<(String, String, u32)>,
    pub citations: BTreeMap<String, (String, String)>,
    pub bibliography: Option<BibliographyCatalog>,
    pub cited_tags: Vec<String>,
    pub index_entries: Vec<(String, Option<String>, u32)>,
    pub doc_author: String,
    pub doc_title: String,
    pub doc_file_name: String,
    pub doc_file_path: String,
    pub doc_subject: String,
    pub doc_keywords: String,
    pub doc_comments: String,
    pub doc_num_words: u32,
    pub doc_num_chars: u32,
    pub doc_properties: BTreeMap<String, String>,
    pub style_ref_texts: BTreeMap<String, Vec<String>>,
    pub fixed_iso_date: String,
    pub current_datetime: Option<FieldDateTime>,
    pub create_datetime: Option<FieldDateTime>,
    pub save_datetime: Option<FieldDateTime>,
    pub print_datetime: Option<FieldDateTime>,
    pub seq_counters: BTreeMap<String, i32>,
    pub merge_records: Vec<BTreeMap<String, String>>,
    pub merge_record_index: usize,
    pub merge_record_skipped: bool,
    pub merge_field_aliases: BTreeMap<String, String>,
    pub ask_responses: BTreeMap<String, String>,
    pub table_grid: Option<TableFormulaGrid>,
}

impl FieldEvalContext {
    /// Creates a deterministic evaluation context initialized to page 1 / section 1 and current UTC date.
    pub fn new() -> Self {
        let now = FieldDateTime::now_utc();
        Self {
            current_page_1based: 1,
            total_pages: 1,
            current_section_pages: 1,
            current_section_1based: 1,
            fixed_iso_date: now.to_iso_date(),
            current_datetime: Some(now),
            ..Self::default()
        }
    }

    /// Resets all `SEQ` sequence counters.
    pub fn reset_sequences(&mut self) {
        self.seq_counters.clear();
    }

    /// Looks up a merge field value from the currently active mail-merge record.
    pub fn current_merge_value(&self, field_name: &str) -> Option<&str> {
        let rec = self.merge_records.get(self.merge_record_index)?;
        if let Some(v) = rec.get(field_name) {
            return Some(v.as_str());
        }
        rec.iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(field_name))
            .map(|(_, v)| v.as_str())
    }

    /// Evaluates a parsed field against the current layout and document state.
    pub fn evaluate(&mut self, field: &ParsedField, cached_display: Option<&str>) -> String {
        evaluator::evaluate_parsed_field(self, field, cached_display, 0)
    }
}

fn parse_outline_range(s: &str) -> Option<(u8, u8)> {
    let cleaned = s.trim_matches('"');
    let mut parts = cleaned.split('-');
    let a = parts.next()?.trim().parse::<u8>().ok()?;
    let b = parts
        .next()
        .and_then(|p| p.trim().parse::<u8>().ok())
        .unwrap_or(a);
    Some((a.max(1), b.max(a).min(9)))
}

fn parse_if_arguments(args: &[String]) -> (String, String, String, String, String) {
    if let Some(op_pos) = args.iter().position(|a| {
        matches!(
            a.as_str(),
            "=" | "==" | "<>" | "!=" | "<" | "<=" | ">" | ">="
        )
    }) {
        let left = args[..op_pos].join(" ");
        let op = args[op_pos].clone();
        let right = args.get(op_pos + 1).cloned().unwrap_or_default();
        let true_text = args.get(op_pos + 2).cloned().unwrap_or_default();
        let false_text = args.get(op_pos + 3).cloned().unwrap_or_default();
        (left, op, right, true_text, false_text)
    } else {
        let left = args.first().cloned().unwrap_or_default();
        let op = args.get(1).cloned().unwrap_or_else(|| "=".to_string());
        let right = args.get(2).cloned().unwrap_or_default();
        let true_text = args.get(3).cloned().unwrap_or_default();
        let false_text = args.get(4).cloned().unwrap_or_default();
        (left, op, right, true_text, false_text)
    }
}

/// Legacy flat tokenizer preserved for 100% public API compatibility.
pub fn tokenize_field_instruction(instr: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = instr.trim().chars().peekable();
    while let Some(&ch) = chars.peek() {
        if ch.is_whitespace() {
            chars.next();
            continue;
        }
        if ch == '"' {
            out.push(read_legacy_quoted(&mut chars));
        } else if matches!(ch, '=' | '<' | '>' | '!') {
            out.push(read_legacy_op(&mut chars));
        } else if ch == '\\' {
            out.push(read_legacy_switch(&mut chars));
        } else {
            out.push(read_legacy_word(&mut chars));
        }
    }
    out
}

fn read_legacy_quoted(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> String {
    chars.next();
    let mut quoted = String::new();
    while let Some(c) = chars.next() {
        if c == '"' {
            break;
        }
        if c == '\\' {
            if let Some(&nxt) = chars.peek() {
                if nxt == '"' || nxt == '\\' {
                    quoted.push(nxt);
                    chars.next();
                    continue;
                }
            }
        }
        quoted.push(c);
    }
    quoted
}

fn read_legacy_op(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> String {
    let mut op = String::new();
    if let Some(ch) = chars.next() {
        op.push(ch);
        if let Some(&c2) = chars.peek() {
            if (ch == '<' && (c2 == '>' || c2 == '='))
                || (ch == '>' && c2 == '=')
                || (ch == '!' && c2 == '=')
                || (ch == '=' && c2 == '=')
            {
                op.push(c2);
                chars.next();
            }
        }
    }
    op
}

fn read_legacy_switch(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> String {
    chars.next();
    let mut sw = String::from("\\");
    if let Some(&c2) = chars.peek() {
        if matches!(c2, '*' | '@' | '#' | '!') {
            sw.push(c2);
            chars.next();
            return sw;
        }
    }
    while let Some(&c2) = chars.peek() {
        if c2.is_whitespace() || c2 == '"' || c2 == '\\' || matches!(c2, '=' | '<' | '>' | '!') {
            break;
        }
        sw.push(c2);
        chars.next();
    }
    sw
}

fn read_legacy_word(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> String {
    let mut word = String::new();
    while let Some(&c2) = chars.peek() {
        if c2.is_whitespace() || c2 == '"' || c2 == '\\' || matches!(c2, '=' | '<' | '>' | '!') {
            break;
        }
        word.push(c2);
        chars.next();
    }
    word
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn field_instruction_parsing_switches_and_two_pass_evaluation_work() {
        let f_page = ParsedField::parse(" PAGE \\* Roman ");
        assert_eq!(f_page.kind, FieldKind::Page);
        assert!(!f_page.dirty_mask.requires_second_layout_pass());

        let f_numpages = ParsedField::parse("NUMPAGES \\* Arabic \\* MERGEFORMAT");
        assert!(f_numpages.dirty_mask.requires_second_layout_pass());

        let f_toc = ParsedField::parse("TOC \\o \"1-2\" \\h \\z \\u");
        assert_eq!(
            f_toc.kind,
            FieldKind::Toc {
                min_level: 1,
                max_level: 2,
                hyperlinks: true,
                caption_identifier: None,
            }
        );

        let mut ctx = FieldEvalContext::new();
        ctx.current_page_1based = 4;
        ctx.total_pages = 12;
        ctx.bookmark_pages.insert("ClauseLiability".to_string(), 9);
        ctx.toc_headings.push(TocHeadingEntry {
            outline_level: 1,
            title: "1. 아키텍처 개요".to_string(),
            page_number_1based: 1,
            bookmark_anchor: None,
        });
        ctx.toc_headings.push(TocHeadingEntry {
            outline_level: 2,
            title: "1.1 비트 레벨 최적화".to_string(),
            page_number_1based: 3,
            bookmark_anchor: None,
        });

        assert_eq!(ctx.evaluate(&f_page, None), "IV");
        assert_eq!(ctx.evaluate(&f_numpages, None), "12");
        let f_pref = ParsedField::parse("PAGEREF ClauseLiability");
        assert_eq!(ctx.evaluate(&f_pref, None), "9");
        let toc_str = ctx.evaluate(&f_toc, None);
        assert!(toc_str.contains("1. 아키텍처 개요 ........ 1"));
        assert!(toc_str.contains("  1.1 비트 레벨 최적화 ........ 3"));

        let f_seq1 = ParsedField::parse("SEQ Figure \\* Arabic");
        assert_eq!(ctx.evaluate(&f_seq1, None), "1");
        assert_eq!(ctx.evaluate(&f_seq1, None), "2");

        let mut ctx2 = FieldEvalContext::new();
        assert_ne!(ctx2.fixed_iso_date, "2026-12-22");
        ctx2.citations.insert(
            "Knuth1981".to_string(),
            ("Knuth".to_string(), "1981".to_string()),
        );
        let f_cit = ParsedField::parse(r#"CITATION Knuth1981 \p 42"#);
        assert_eq!(ctx2.evaluate(&f_cit, None), "(Knuth, 1981, p. 42)");

        ctx2.current_page_1based = 3;
        let f_xe1 = ParsedField::parse(r#"XE "Layout:Pagination""#);
        let f_xe2 = ParsedField::parse(r#"XE "Cryptography""#);
        assert_eq!(ctx2.evaluate(&f_xe1, None), "");
        assert_eq!(ctx2.evaluate(&f_xe2, None), "");
        let f_idx = ParsedField::parse(r#"INDEX \c 2 \h "A""#);
        let idx_out = ctx2.evaluate(&f_idx, None);
        assert!(idx_out.contains("Cryptography, 3") && idx_out.contains("  Pagination, 3"));

        ctx2.toc_captions
            .push(("Figure".to_string(), "Figure 1: Pipeline".to_string(), 5));
        let f_tocc = ParsedField::parse(r#"TOC \c "Figure""#);
        assert_eq!(
            ctx2.evaluate(&f_tocc, None),
            "Figure 1: Pipeline ........ 5"
        );

        let f_if_t = ParsedField::parse(r#"IF 12 >= 10 "Approved" "Rejected""#);
        let f_if_f = ParsedField::parse(r#"IF "draft" = "final" "Ship" "Hold""#);
        assert_eq!(ctx2.evaluate(&f_if_t, None), "Approved");
        assert_eq!(ctx2.evaluate(&f_if_f, None), "Hold");
    }
}
