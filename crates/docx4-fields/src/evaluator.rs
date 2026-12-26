// SPDX-License-Identifier: MIT OR Apache-2.0
//! Full ECMA-376 §17.16 field evaluation engine supporting nested fields, formulas,
//! mail-merge records, document properties, style references, and picture switches.

use std::collections::BTreeMap;

use docx4_numbering::{format_number_value, NumFmt};

use crate::datetime::{format_datetime_picture, FieldDateTime};
use crate::formula::{evaluate_formula, format_formula_number, FormulaEnv};
use crate::numeric_picture::format_numeric_picture;
use crate::parser::{FieldArgNode, FieldAst, MAX_FIELD_NESTING_DEPTH};
use crate::{FieldEvalContext, FieldFormatSwitch, FieldKind, ParsedField};

/// Evaluates a `ParsedField` against `ctx` at recursion depth `depth`.
pub(crate) fn evaluate_parsed_field(
    ctx: &mut FieldEvalContext,
    field: &ParsedField,
    cached_display: Option<&str>,
    depth: usize,
) -> String {
    if depth > MAX_FIELD_NESTING_DEPTH {
        return cached_display.unwrap_or("").to_string();
    }
    let raw_out = eval_layout_or_ref(ctx, field, cached_display)
        .or_else(|| eval_logic_or_merge(ctx, field, cached_display, depth))
        .unwrap_or_else(|| eval_meta_or_date(ctx, field, cached_display));
    apply_text_switches(raw_out, &field.format_switches)
}

fn eval_layout_or_ref(
    ctx: &mut FieldEvalContext,
    field: &ParsedField,
    cached_display: Option<&str>,
) -> Option<String> {
    let pic = field.numeric_picture.as_deref();
    let sw = &field.format_switches;
    Some(match &field.kind {
        FieldKind::Page => format_number_field(ctx.current_page_1based as f64, pic, sw),
        FieldKind::NumPages => format_number_field(ctx.total_pages.max(1) as f64, pic, sw),
        FieldKind::SectionPages => {
            format_number_field(ctx.current_section_pages.max(1) as f64, pic, sw)
        }
        FieldKind::Section => {
            format_number_field(ctx.current_section_1based.max(1) as f64, pic, sw)
        }
        FieldKind::PageRef { bookmark } => {
            let p = ctx.bookmark_pages.get(bookmark).copied().unwrap_or(1);
            format_number_field(p as f64, pic, sw)
        }
        FieldKind::Ref { bookmark } => evaluate_ref(ctx, bookmark, field, cached_display),
        FieldKind::Seq {
            identifier,
            reset_to,
            repeat_current,
        } => evaluate_seq(ctx, identifier, *reset_to, *repeat_current, field),
        FieldKind::Toc {
            min_level,
            max_level,
            caption_identifier,
            ..
        } => evaluate_toc(
            ctx,
            *min_level,
            *max_level,
            caption_identifier.as_deref(),
            cached_display,
        ),
        FieldKind::Hyperlink { target } => cached_display
            .filter(|s| !s.is_empty())
            .unwrap_or(target.as_str())
            .to_string(),
        FieldKind::Xe {
            main_entry,
            sub_entry,
        } => evaluate_xe(ctx, main_entry, sub_entry.as_deref()),
        FieldKind::Index { heading_prefix, .. } => {
            evaluate_index(ctx, heading_prefix.as_deref(), cached_display)
        }
        FieldKind::StyleRef {
            style_name,
            search_bottom_up,
        } => evaluate_styleref(ctx, style_name, *search_bottom_up, cached_display),
        _ => return None,
    })
}

fn eval_logic_or_merge(
    ctx: &mut FieldEvalContext,
    field: &ParsedField,
    cached_display: Option<&str>,
    depth: usize,
) -> Option<String> {
    Some(match &field.kind {
        FieldKind::Formula {
            expression,
            numeric_picture,
        } => evaluate_formula_field(
            ctx,
            expression,
            numeric_picture
                .as_deref()
                .or(field.numeric_picture.as_deref()),
            &field.format_switches,
            depth,
        ),
        FieldKind::If {
            left,
            op,
            right,
            true_text,
            false_text,
        } => evaluate_if_field(ctx, field, left, op, right, true_text, false_text, depth),
        FieldKind::MergeField { name } => evaluate_merge_field(ctx, name, field, cached_display),
        FieldKind::Next => evaluate_next_record(ctx),
        FieldKind::NextIf { left, op, right } => {
            evaluate_next_if(ctx, field, left, op, right, depth)
        }
        FieldKind::SkipIf { left, op, right } => {
            evaluate_skip_if(ctx, field, left, op, right, depth)
        }
        FieldKind::Set { bookmark, value } => evaluate_set(ctx, field, bookmark, value, depth),
        FieldKind::Ask {
            bookmark,
            default_response,
            once,
            ..
        } => evaluate_ask(ctx, bookmark, default_response.as_deref(), *once),
        FieldKind::Citation {
            tag,
            page,
            prefix,
            suffix,
            suppress_author,
            suppress_year,
        } => evaluate_citation(
            ctx,
            tag,
            page.as_deref(),
            prefix.as_deref(),
            suffix.as_deref(),
            *suppress_author,
            *suppress_year,
            cached_display,
        ),
        FieldKind::Bibliography { style, .. } => {
            evaluate_bibliography(ctx, style.as_deref(), cached_display)
        }
        _ => return None,
    })
}

fn eval_meta_or_date(
    ctx: &FieldEvalContext,
    field: &ParsedField,
    cached_display: Option<&str>,
) -> String {
    let pic = field.numeric_picture.as_deref();
    let sw = &field.format_switches;
    match &field.kind {
        FieldKind::Date { pattern } => evaluate_date_kind(
            ctx,
            DateFieldSource::Current,
            pattern.as_deref(),
            cached_display,
        ),
        FieldKind::Time { pattern } => evaluate_date_kind(
            ctx,
            DateFieldSource::TimeOnly,
            pattern.as_deref(),
            cached_display,
        ),
        FieldKind::CreateDate { pattern } => evaluate_date_kind(
            ctx,
            DateFieldSource::Create,
            pattern.as_deref(),
            cached_display,
        ),
        FieldKind::SaveDate { pattern } => evaluate_date_kind(
            ctx,
            DateFieldSource::Save,
            pattern.as_deref(),
            cached_display,
        ),
        FieldKind::PrintDate { pattern } => evaluate_date_kind(
            ctx,
            DateFieldSource::Print,
            pattern.as_deref(),
            cached_display,
        ),
        FieldKind::DocProperty { name } => evaluate_doc_property(ctx, name, cached_display),
        FieldKind::Author => non_empty_or(&ctx.doc_author, cached_display),
        FieldKind::Title => non_empty_or(&ctx.doc_title, cached_display),
        FieldKind::FileName { include_path } => {
            evaluate_filename(ctx, *include_path, cached_display)
        }
        FieldKind::Subject => non_empty_or(&ctx.doc_subject, cached_display),
        FieldKind::Keywords => non_empty_or(&ctx.doc_keywords, cached_display),
        FieldKind::Comments => non_empty_or(&ctx.doc_comments, cached_display),
        FieldKind::NumWords => format_number_field(ctx.doc_num_words as f64, pic, sw),
        FieldKind::NumChars => format_number_field(ctx.doc_num_chars as f64, pic, sw),
        _ => cached_display.unwrap_or("").to_string(),
    }
}

#[derive(Clone, Copy)]
enum DateFieldSource {
    Current,
    TimeOnly,
    Create,
    Save,
    Print,
}

fn evaluate_date_kind(
    ctx: &FieldEvalContext,
    src: DateFieldSource,
    pattern: Option<&str>,
    cached_display: Option<&str>,
) -> String {
    let dt_opt = match src {
        DateFieldSource::Current | DateFieldSource::TimeOnly => ctx
            .current_datetime
            .or_else(|| FieldDateTime::parse_iso(&ctx.fixed_iso_date)),
        DateFieldSource::Create => ctx
            .create_datetime
            .or(ctx.current_datetime)
            .or_else(|| FieldDateTime::parse_iso(&ctx.fixed_iso_date)),
        DateFieldSource::Save => ctx
            .save_datetime
            .or(ctx.current_datetime)
            .or_else(|| FieldDateTime::parse_iso(&ctx.fixed_iso_date)),
        DateFieldSource::Print => ctx
            .print_datetime
            .or(ctx.current_datetime)
            .or_else(|| FieldDateTime::parse_iso(&ctx.fixed_iso_date)),
    };

    if let Some(pat) = pattern {
        if let Some(dt) = dt_opt {
            return format_datetime_picture(dt, pat);
        }
    }

    if let Some(c) = cached_display.filter(|s| !s.trim().is_empty()) {
        return c.to_string();
    }

    match (src, dt_opt) {
        (DateFieldSource::TimeOnly, Some(dt)) => format_datetime_picture(dt, "HH:mm:ss"),
        (_, Some(dt)) => dt.to_iso_date(),
        _ => ctx.fixed_iso_date.clone(),
    }
}

fn evaluate_ref(
    ctx: &FieldEvalContext,
    bookmark: &str,
    field: &ParsedField,
    cached_display: Option<&str>,
) -> String {
    let val = ctx
        .bookmark_texts
        .get(bookmark)
        .cloned()
        .or_else(|| cached_display.map(str::to_string))
        .unwrap_or_default();
    if let (Some(pic), Ok(num)) = (field.numeric_picture.as_deref(), val.trim().parse::<f64>()) {
        return format_numeric_picture(num, pic);
    }
    val
}

fn evaluate_seq(
    ctx: &mut FieldEvalContext,
    identifier: &str,
    reset_to: Option<i32>,
    repeat_current: bool,
    field: &ParsedField,
) -> String {
    let hidden = field.ast.as_ref().is_some_and(|a| a.has_switch('h'));
    let entry = ctx.seq_counters.entry(identifier.to_string()).or_insert(0);
    if let Some(r) = reset_to {
        *entry = r;
    } else if !repeat_current {
        *entry += 1;
    }
    let cur_val = *entry;
    if hidden {
        return String::new();
    }
    format_number_field(
        cur_val as f64,
        field.numeric_picture.as_deref(),
        &field.format_switches,
    )
}

fn evaluate_toc(
    ctx: &FieldEvalContext,
    min_level: u8,
    max_level: u8,
    caption_identifier: Option<&str>,
    cached_display: Option<&str>,
) -> String {
    let mut lines = Vec::new();
    if let Some(cap_id) = caption_identifier {
        for (seq_id, cap_title, pg) in &ctx.toc_captions {
            if seq_id.eq_ignore_ascii_case(cap_id) {
                lines.push(format!("{} ........ {}", cap_title, pg));
            }
        }
    } else {
        for h in &ctx.toc_headings {
            if h.outline_level >= min_level && h.outline_level <= max_level {
                let indent = "  ".repeat((h.outline_level.saturating_sub(min_level)) as usize);
                lines.push(format!(
                    "{}{} ........ {}",
                    indent, h.title, h.page_number_1based
                ));
            }
        }
    }
    if lines.is_empty() {
        cached_display.unwrap_or("").to_string()
    } else {
        lines.join("\n")
    }
}

fn evaluate_formula_field(
    ctx: &mut FieldEvalContext,
    expression: &str,
    numeric_picture: Option<&str>,
    format_switches: &[FieldFormatSwitch],
    depth: usize,
) -> String {
    let expanded = expand_nested_braces_in_str(ctx, expression, depth);
    let env = FormulaEnv {
        bookmarks: &ctx.bookmark_texts,
        table_grid: ctx.table_grid.as_ref(),
    };
    match evaluate_formula(&expanded, &env) {
        Ok(val) => format_number_field(val, numeric_picture, format_switches),
        Err(err) => err.to_word_error_text(),
    }
}

fn expand_nested_braces_in_str(ctx: &mut FieldEvalContext, src: &str, depth: usize) -> String {
    if !src.contains('{') || depth >= MAX_FIELD_NESTING_DEPTH {
        return src.to_string();
    }
    let mut out = String::with_capacity(src.len());
    let mut chars = src.char_indices().peekable();
    while let Some((idx, ch)) = chars.next() {
        if ch != '{' {
            out.push(ch);
            continue;
        }
        let inner_start = idx + 1;
        let mut nest = 1usize;
        let mut inner_end = src.len();
        for (j, c2) in chars.by_ref() {
            if c2 == '{' {
                nest += 1;
            } else if c2 == '}' {
                nest -= 1;
                if nest == 0 {
                    inner_end = j;
                    break;
                }
            }
        }
        let sub_field = ParsedField::parse(&src[inner_start..inner_end]);
        out.push_str(&evaluate_parsed_field(ctx, &sub_field, None, depth + 1));
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn evaluate_if_field(
    ctx: &mut FieldEvalContext,
    field: &ParsedField,
    left: &str,
    op: &str,
    right: &str,
    true_text: &str,
    false_text: &str,
    depth: usize,
) -> String {
    if let Some(ast) = &field.ast {
        if let Some((lhs_n, op_s, rhs_n, t_n, f_n)) = split_if_ast_args(ast) {
            let lhs_raw = eval_arg_node(ctx, lhs_n, depth + 1);
            let rhs_raw = eval_arg_node(ctx, rhs_n, depth + 1);
            let lhs = resolve_bookmark_if_atom(ctx, lhs_n, lhs_raw);
            let rhs = resolve_bookmark_if_atom(ctx, rhs_n, rhs_raw);
            let matched = evaluate_if_condition(&lhs, op_s, &rhs);
            let branch = if matched { t_n } else { f_n };
            return branch
                .map(|n| eval_arg_node(ctx, n, depth + 1))
                .unwrap_or_default();
        }
    }
    let lhs = ctx
        .bookmark_texts
        .get(left)
        .cloned()
        .unwrap_or_else(|| left.to_string());
    let rhs = ctx
        .bookmark_texts
        .get(right)
        .cloned()
        .unwrap_or_else(|| right.to_string());
    if evaluate_if_condition(&lhs, op, &rhs) {
        true_text.to_string()
    } else {
        false_text.to_string()
    }
}

type SplitIfAstArgs<'a> = (
    &'a FieldArgNode,
    &'a str,
    &'a FieldArgNode,
    Option<&'a FieldArgNode>,
    Option<&'a FieldArgNode>,
);

fn split_if_ast_args(ast: &FieldAst) -> Option<SplitIfAstArgs<'_>> {
    let op_pos = ast.args.iter().position(|n| {
        matches!(
            n,
            FieldArgNode::Operator(s)
                if matches!(s.as_str(), "=" | "==" | "<>" | "!=" | "<" | "<=" | ">" | ">=")
        )
    })?;
    if op_pos == 0 || op_pos + 1 >= ast.args.len() {
        return None;
    }
    let op_s = match &ast.args[op_pos] {
        FieldArgNode::Operator(s) => s.as_str(),
        _ => return None,
    };
    Some((
        &ast.args[op_pos - 1],
        op_s,
        &ast.args[op_pos + 1],
        ast.args.get(op_pos + 2),
        ast.args.get(op_pos + 3),
    ))
}

fn resolve_bookmark_if_atom(ctx: &FieldEvalContext, node: &FieldArgNode, val: String) -> String {
    if matches!(node, FieldArgNode::Atom(_)) {
        ctx.bookmark_texts.get(&val).cloned().unwrap_or(val)
    } else {
        val
    }
}

/// Recursively evaluates a single `FieldArgNode` (resolving nested `{ ... }` fields inline).
pub fn eval_arg_node(ctx: &mut FieldEvalContext, node: &FieldArgNode, depth: usize) -> String {
    match node {
        FieldArgNode::Atom(s) | FieldArgNode::Quoted(s) | FieldArgNode::Operator(s) => s.clone(),
        FieldArgNode::Nested(ast) => {
            let sub = ParsedField::from_ast((**ast).clone());
            evaluate_parsed_field(ctx, &sub, None, depth + 1)
        }
        FieldArgNode::Composite(parts) => parts
            .iter()
            .map(|p| eval_arg_node(ctx, p, depth + 1))
            .collect(),
    }
}

fn evaluate_merge_field(
    ctx: &FieldEvalContext,
    name: &str,
    field: &ParsedField,
    cached_display: Option<&str>,
) -> String {
    let before = field.ast.as_ref().and_then(|a| a.switch_value('b'));
    let after = field.ast.as_ref().and_then(|a| a.switch_value('f'));
    let mapped_lookup = field.ast.as_ref().is_some_and(|a| a.has_switch('m'));

    let resolved_name = if mapped_lookup {
        ctx.merge_field_aliases
            .get(name)
            .map(String::as_str)
            .unwrap_or(name)
    } else {
        name
    };

    if let Some(val) = ctx.current_merge_value(resolved_name) {
        if val.is_empty() {
            return String::new();
        }
        let mut out = String::new();
        if let Some(b) = before {
            out.push_str(&b);
        }
        out.push_str(val);
        if let Some(f) = after {
            out.push_str(&f);
        }
        return out;
    }

    cached_display
        .map(str::to_string)
        .unwrap_or_else(|| format!("«{}»", name))
}

fn evaluate_next_record(ctx: &mut FieldEvalContext) -> String {
    if ctx.merge_record_index + 1 < ctx.merge_records.len() {
        ctx.merge_record_index += 1;
    }
    String::new()
}

fn evaluate_next_if(
    ctx: &mut FieldEvalContext,
    field: &ParsedField,
    left: &str,
    op: &str,
    right: &str,
    depth: usize,
) -> String {
    if evaluate_condition_from_field(ctx, field, left, op, right, depth)
        && ctx.merge_record_index + 1 < ctx.merge_records.len()
    {
        ctx.merge_record_index += 1;
    }
    String::new()
}

fn evaluate_skip_if(
    ctx: &mut FieldEvalContext,
    field: &ParsedField,
    left: &str,
    op: &str,
    right: &str,
    depth: usize,
) -> String {
    if evaluate_condition_from_field(ctx, field, left, op, right, depth) {
        ctx.merge_record_skipped = true;
    }
    String::new()
}

fn evaluate_condition_from_field(
    ctx: &mut FieldEvalContext,
    field: &ParsedField,
    left: &str,
    op: &str,
    right: &str,
    depth: usize,
) -> bool {
    if let Some(ast) = &field.ast {
        if let Some((lhs_n, op_s, rhs_n, _, _)) = split_if_ast_args(ast) {
            let l_raw = eval_arg_node(ctx, lhs_n, depth + 1);
            let r_raw = eval_arg_node(ctx, rhs_n, depth + 1);
            let lhs = resolve_bookmark_if_atom(ctx, lhs_n, l_raw);
            let rhs = resolve_bookmark_if_atom(ctx, rhs_n, r_raw);
            return evaluate_if_condition(&lhs, op_s, &rhs);
        }
    }
    let lhs = ctx
        .bookmark_texts
        .get(left)
        .cloned()
        .unwrap_or_else(|| left.to_string());
    let rhs = ctx
        .bookmark_texts
        .get(right)
        .cloned()
        .unwrap_or_else(|| right.to_string());
    evaluate_if_condition(&lhs, op, &rhs)
}

fn evaluate_set(
    ctx: &mut FieldEvalContext,
    field: &ParsedField,
    bookmark: &str,
    value: &str,
    depth: usize,
) -> String {
    let resolved = field
        .ast
        .as_ref()
        .and_then(|a| a.args.get(1))
        .map(|n| eval_arg_node(ctx, n, depth + 1))
        .unwrap_or_else(|| value.to_string());
    if !bookmark.is_empty() {
        ctx.bookmark_texts.insert(bookmark.to_string(), resolved);
    }
    String::new()
}

fn evaluate_ask(
    ctx: &mut FieldEvalContext,
    bookmark: &str,
    default_response: Option<&str>,
    once: bool,
) -> String {
    if bookmark.is_empty() {
        return String::new();
    }
    if once && ctx.bookmark_texts.contains_key(bookmark) {
        return String::new();
    }
    let answer = ctx
        .ask_responses
        .get(bookmark)
        .cloned()
        .or_else(|| default_response.map(str::to_string))
        .unwrap_or_default();
    ctx.bookmark_texts.insert(bookmark.to_string(), answer);
    String::new()
}

#[allow(clippy::too_many_arguments)]
fn evaluate_citation(
    ctx: &mut FieldEvalContext,
    tag: &str,
    page: Option<&str>,
    prefix: Option<&str>,
    suffix: Option<&str>,
    suppress_author: bool,
    suppress_year: bool,
    cached_display: Option<&str>,
) -> String {
    if !tag.is_empty() && !ctx.cited_tags.iter().any(|t| t.eq_ignore_ascii_case(tag)) {
        ctx.cited_tags.push(tag.to_string());
    }
    if let Some(catalog) = &ctx.bibliography {
        if let Some(rendered) = catalog.format_citation(
            tag,
            catalog.style,
            &ctx.cited_tags,
            page,
            prefix,
            suffix,
            suppress_author,
            suppress_year,
        ) {
            return rendered;
        }
    }
    if let Some((author, year)) = ctx.citations.get(tag) {
        let mut parts = Vec::new();
        if !suppress_author && !author.is_empty() {
            parts.push(author.clone());
        }
        if !suppress_year && !year.is_empty() {
            parts.push(year.clone());
        }
        if let Some(pg) = page {
            parts.push(format!("p. {}", pg));
        }
        let core = parts.join(", ");
        format!("({}{}{})", prefix.unwrap_or(""), core, suffix.unwrap_or(""))
    } else if let Some(c) = cached_display.filter(|s| !s.trim().is_empty()) {
        c.to_string()
    } else if let Some(pg) = page {
        format!("({}, p. {})", tag, pg)
    } else {
        format!("({})", tag)
    }
}

fn evaluate_bibliography(
    ctx: &FieldEvalContext,
    style_override: Option<&str>,
    cached_display: Option<&str>,
) -> String {
    if let Some(catalog) = &ctx.bibliography {
        let style = style_override
            .and_then(crate::BibliographyStyle::from_name)
            .unwrap_or(catalog.style);
        let cited = if ctx.cited_tags.is_empty() {
            None
        } else {
            Some(ctx.cited_tags.as_slice())
        };
        let entries = catalog.format_bibliography_entries(style, cited);
        if !entries.is_empty() {
            return entries.join("\n");
        }
    }
    cached_display.unwrap_or("").to_string()
}

fn evaluate_xe(ctx: &mut FieldEvalContext, main_entry: &str, sub_entry: Option<&str>) -> String {
    if !main_entry.is_empty() {
        let tup = (
            main_entry.to_string(),
            sub_entry.map(str::to_string),
            ctx.current_page_1based.max(1),
        );
        if !ctx.index_entries.contains(&tup) {
            ctx.index_entries.push(tup);
        }
    }
    String::new()
}

type GroupedIndexEntries = BTreeMap<String, (Vec<u32>, BTreeMap<String, Vec<u32>>)>;

fn evaluate_index(
    ctx: &FieldEvalContext,
    heading_prefix: Option<&str>,
    cached_display: Option<&str>,
) -> String {
    if ctx.index_entries.is_empty() {
        return cached_display.unwrap_or("").to_string();
    }
    let mut grouped: GroupedIndexEntries = BTreeMap::new();
    for (main_e, sub_opt, pg) in &ctx.index_entries {
        let slot = grouped
            .entry(main_e.clone())
            .or_insert_with(|| (Vec::new(), BTreeMap::new()));
        if let Some(sub_e) = sub_opt {
            let sp = slot.1.entry(sub_e.clone()).or_default();
            if !sp.contains(pg) {
                sp.push(*pg);
            }
        } else if !slot.0.contains(pg) {
            slot.0.push(*pg);
        }
    }
    format_grouped_index(grouped, heading_prefix.is_some())
}

fn format_grouped_index(grouped: GroupedIndexEntries, emit_headings: bool) -> String {
    let mut lines = Vec::new();
    let mut last_initial: Option<char> = None;
    for (main_e, (mut main_pgs, subs)) in grouped {
        if emit_headings {
            if let Some(ch0) = main_e.chars().next().and_then(|c| c.to_uppercase().next()) {
                if last_initial != Some(ch0) {
                    lines.push(ch0.to_string());
                    last_initial = Some(ch0);
                }
            }
        }
        main_pgs.sort_unstable();
        if main_pgs.is_empty() {
            lines.push(main_e);
        } else {
            let pstr = main_pgs
                .iter()
                .map(u32::to_string)
                .collect::<Vec<_>>()
                .join(", ");
            lines.push(format!("{}, {}", main_e, pstr));
        }
        for (sub_e, mut sub_pgs) in subs {
            sub_pgs.sort_unstable();
            let pstr = sub_pgs
                .iter()
                .map(u32::to_string)
                .collect::<Vec<_>>()
                .join(", ");
            lines.push(format!("  {}, {}", sub_e, pstr));
        }
    }
    lines.join("\n")
}

fn evaluate_styleref(
    ctx: &FieldEvalContext,
    style_name: &str,
    search_bottom_up: bool,
    cached_display: Option<&str>,
) -> String {
    if let Some(entries) = ctx.style_ref_texts.get(style_name) {
        let picked = if search_bottom_up {
            entries.last()
        } else {
            entries.first()
        };
        if let Some(text) = picked {
            return text.clone();
        }
    }
    cached_display.unwrap_or("").to_string()
}

fn evaluate_doc_property(
    ctx: &FieldEvalContext,
    name: &str,
    cached_display: Option<&str>,
) -> String {
    if let Some(val) = ctx.doc_properties.get(name) {
        return val.clone();
    }
    for (k, v) in &ctx.doc_properties {
        if k.eq_ignore_ascii_case(name) {
            return v.clone();
        }
    }
    match name.to_ascii_lowercase().as_str() {
        "author" => non_empty_or(&ctx.doc_author, cached_display),
        "title" => non_empty_or(&ctx.doc_title, cached_display),
        "subject" => non_empty_or(&ctx.doc_subject, cached_display),
        "keywords" => non_empty_or(&ctx.doc_keywords, cached_display),
        "comments" => non_empty_or(&ctx.doc_comments, cached_display),
        _ => cached_display.unwrap_or("").to_string(),
    }
}

fn evaluate_filename(
    ctx: &FieldEvalContext,
    include_path: bool,
    cached_display: Option<&str>,
) -> String {
    if include_path && !ctx.doc_file_path.is_empty() {
        return ctx.doc_file_path.clone();
    }
    if !ctx.doc_file_name.is_empty() {
        return ctx.doc_file_name.clone();
    }
    if !ctx.doc_file_path.is_empty() {
        return ctx
            .doc_file_path
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(&ctx.doc_file_path)
            .to_string();
    }
    cached_display.unwrap_or("").to_string()
}

fn non_empty_or(val: &str, cached: Option<&str>) -> String {
    if !val.is_empty() {
        val.to_string()
    } else {
        cached.unwrap_or("").to_string()
    }
}

fn format_number_field(
    value: f64,
    numeric_picture: Option<&str>,
    switches: &[FieldFormatSwitch],
) -> String {
    if let Some(pic) = numeric_picture {
        return format_numeric_picture(value, pic);
    }
    let as_int = value.round() as i32;
    for sw in switches {
        match sw {
            FieldFormatSwitch::Arabic => return format_number_value(as_int, NumFmt::Decimal),
            FieldFormatSwitch::UpperRoman => {
                return format_number_value(as_int, NumFmt::UpperRoman)
            }
            FieldFormatSwitch::LowerRoman => {
                return format_number_value(as_int, NumFmt::LowerRoman)
            }
            FieldFormatSwitch::UpperAlpha => {
                return format_number_value(as_int, NumFmt::UpperLetter)
            }
            FieldFormatSwitch::LowerAlpha => {
                return format_number_value(as_int, NumFmt::LowerLetter)
            }
            FieldFormatSwitch::Ordinal => return format_number_value(as_int, NumFmt::Ordinal),
            FieldFormatSwitch::KoreanGanada => {
                return format_number_value(as_int, NumFmt::KoreanGanada)
            }
            _ => {}
        }
    }
    format_formula_number(value)
}

/// Applies general case-transform `\*` switches (`Upper`, `Lower`, `FirstCap`, `Title`).
pub fn apply_text_switches(mut text: String, switches: &[FieldFormatSwitch]) -> String {
    for sw in switches {
        match sw {
            FieldFormatSwitch::UpperText => text = text.to_uppercase(),
            FieldFormatSwitch::LowerText => text = text.to_lowercase(),
            FieldFormatSwitch::FirstCap => {
                let mut chs = text.chars();
                if let Some(first) = chs.next() {
                    text = first.to_uppercase().collect::<String>() + &chs.as_str().to_lowercase();
                }
            }
            FieldFormatSwitch::TitleCase => {
                text = text
                    .split_whitespace()
                    .map(|w| {
                        let mut c = w.chars();
                        match c.next() {
                            Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                            None => String::new(),
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(" ");
            }
            _ => {}
        }
    }
    text
}

/// Evaluates an `IF` / `NEXTIF` / `SKIPIF` comparison supporting numeric and `*`/`?` wildcard matching.
pub fn evaluate_if_condition(lhs: &str, op: &str, rhs: &str) -> bool {
    if let (Ok(ln), Ok(rn)) = (lhs.trim().parse::<f64>(), rhs.trim().parse::<f64>()) {
        return match op {
            "=" | "==" => (ln - rn).abs() <= f64::EPSILON,
            "<>" | "!=" => (ln - rn).abs() > f64::EPSILON,
            "<" => ln < rn,
            "<=" => ln <= rn,
            ">" => ln > rn,
            ">=" => ln >= rn,
            _ => false,
        };
    }
    match op {
        "=" | "==" => wildcard_eq(lhs, rhs),
        "<>" | "!=" => !wildcard_eq(lhs, rhs),
        "<" => lhs < rhs,
        "<=" => lhs <= rhs,
        ">" => lhs > rhs,
        ">=" => lhs >= rhs,
        _ => false,
    }
}

/// Matches `text` against an ECMA-376 `IF` wildcard pattern supporting `*` (0+ chars) and `?` (single char).
pub fn wildcard_eq(text: &str, pat: &str) -> bool {
    if !pat.contains('*') && !pat.contains('?') {
        return text == pat;
    }
    let t: Vec<char> = text.chars().collect();
    let p: Vec<char> = pat.chars().collect();
    let (mut ti, mut pi) = (0usize, 0usize);
    let (mut star_pi, mut match_ti) = (None, 0usize);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            ti += 1;
            pi += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_pi = Some(pi);
            match_ti = ti;
            pi += 1;
        } else if let Some(sp) = star_pi {
            pi = sp + 1;
            match_ti += 1;
            ti = match_ti;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}
