// SPDX-License-Identifier: MIT OR Apache-2.0
//! Pure-Rust ECMA-376 document template compiler (`{{var}}`, `{{#if}}`, `{{#each}}`, pipes)
//! operating structurally over `WordDocument` paragraphs and repeating table rows.

use std::collections::BTreeMap;

use crate::diff_merge::{block_plain_text, paragraph_plain_text};
use docx4_model::{Block, InlineNode, Paragraph, Run, RunItem, Table, TableRow, WordDocument};

/// Template data value supporting scalars, booleans, lists, and nested records.
#[derive(Debug, Clone, PartialEq)]
pub enum TemplateValue {
    Null,
    Bool(bool),
    Number(f64),
    Text(String),
    List(Vec<TemplateValue>),
    Map(BTreeMap<String, TemplateValue>),
}

impl TemplateValue {
    pub(crate) fn is_truthy(&self) -> bool {
        match self {
            Self::Null => false,
            Self::Bool(b) => *b,
            Self::Number(n) => *n != 0.0 && !n.is_nan(),
            Self::Text(s) => !s.is_empty(),
            Self::List(v) => !v.is_empty(),
            Self::Map(m) => !m.is_empty(),
        }
    }

    pub(crate) fn render_scalar(&self) -> String {
        match self {
            Self::Null => String::new(),
            Self::Bool(b) => if *b { "true" } else { "false" }.to_string(),
            Self::Number(n) => {
                if (n.fract()).abs() < 1e-9 {
                    format!("{:.0}", n)
                } else {
                    format!("{:.2}", n)
                }
            }
            Self::Text(s) => s.clone(),
            Self::List(v) => format!("[{} items]", v.len()),
            Self::Map(m) => format!("{{{} keys}}", m.len()),
        }
    }
}

/// Evaluation context for ECMA-376 document templates.
#[derive(Debug, Clone, Default)]
pub struct TemplateContext {
    vars: BTreeMap<String, TemplateValue>,
}

impl TemplateContext {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_str(mut self, key: impl Into<String>, val: impl Into<String>) -> Self {
        self.vars
            .insert(key.into(), TemplateValue::Text(val.into()));
        self
    }

    pub fn set_bool(mut self, key: impl Into<String>, val: bool) -> Self {
        self.vars.insert(key.into(), TemplateValue::Bool(val));
        self
    }

    pub fn set_number(mut self, key: impl Into<String>, val: f64) -> Self {
        self.vars.insert(key.into(), TemplateValue::Number(val));
        self
    }

    pub fn set_value(mut self, key: impl Into<String>, val: TemplateValue) -> Self {
        self.vars.insert(key.into(), val);
        self
    }

    pub fn lookup(&self, path: &str) -> Option<&TemplateValue> {
        let mut parts = path.trim().split('.');
        let first = parts.next()?;
        let mut cur = self.vars.get(first)?;
        for seg in parts {
            match cur {
                TemplateValue::Map(m) => cur = m.get(seg)?,
                _ => return None,
            }
        }
        Some(cur)
    }

    fn with_scope(&self, item: &TemplateValue) -> Self {
        let mut child = self.clone();
        child.vars.insert("this".to_string(), item.clone());
        if let TemplateValue::Map(m) = item {
            for (k, v) in m {
                child.vars.insert(k.clone(), v.clone());
            }
        }
        child
    }
}

/// Statistics returned after rendering a template into a `WordDocument`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TemplateRenderStats {
    pub placeholders_replaced: usize,
    pub rows_expanded: usize,
    pub blocks_removed: usize,
}

fn apply_pipe(val: &str, pipe: &str) -> String {
    let p = pipe.trim();
    if p.eq_ignore_ascii_case("upper") {
        val.to_uppercase()
    } else if p.eq_ignore_ascii_case("lower") {
        val.to_lowercase()
    } else if p.eq_ignore_ascii_case("trim") {
        val.trim().to_string()
    } else if p.eq_ignore_ascii_case("currency") {
        if let Ok(num) = val.parse::<f64>() {
            format!("${:.2}", num)
        } else {
            val.to_string()
        }
    } else if let Some(rest) = p.strip_prefix("default:") {
        if val.is_empty() {
            rest.trim().to_string()
        } else {
            val.to_string()
        }
    } else {
        val.to_string()
    }
}

/// Render inline `{{key | pipe}}` expressions inside a string.
pub fn render_inline_template(input: &str, ctx: &TemplateContext, replaced: &mut usize) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        if let Some(end) = after.find("}}") {
            let expr = after[..end].trim();
            if expr.starts_with('#') || expr.starts_with('/') {
                out.push_str("{{");
                out.push_str(&after[..end]);
                out.push_str("}}");
            } else {
                let mut segs = expr.split('|');
                let key = segs.next().unwrap_or("").trim();
                let mut rendered = ctx
                    .lookup(key)
                    .map(TemplateValue::render_scalar)
                    .unwrap_or_default();
                for pipe in segs {
                    rendered = apply_pipe(&rendered, pipe);
                }
                out.push_str(&rendered);
                *replaced += 1;
            }
            rest = &after[end + 2..];
        } else {
            out.push_str("{{");
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

fn render_paragraph_in_place(p: &mut Paragraph, ctx: &TemplateContext, replaced: &mut usize) {
    let full = paragraph_plain_text(p);
    if !full.contains("{{") {
        return;
    }
    let rendered = render_inline_template(&full, ctx, replaced);
    if rendered == full {
        return;
    }
    let first_props = p
        .inlines
        .iter()
        .find_map(|n| match n {
            InlineNode::Run(r) => Some(r.props.clone()),
            _ => None,
        })
        .unwrap_or_default();
    p.inlines = vec![InlineNode::Run(Run {
        attrs: Vec::new(),
        props: first_props,
        items: vec![RunItem::Text(rendered)],
    })];
    p.recompute_summary_mask();
}

fn row_text(row: &TableRow) -> String {
    let mut s = String::new();
    for cell in &row.cells {
        for blk in &cell.blocks {
            s.push_str(&block_plain_text(blk));
        }
    }
    s
}

fn render_row_in_place(row: &mut TableRow, ctx: &TemplateContext, replaced: &mut usize) {
    for cell in &mut row.cells {
        for blk in &mut cell.blocks {
            if let Block::Paragraph(p) = blk {
                render_paragraph_in_place(p, ctx, replaced);
            }
        }
    }
}

fn strip_each_tags(row: &mut TableRow, list_key: &str) {
    let open = format!("{{{{#each {}}}}}", list_key);
    let close = "{{/each}}";
    for cell in &mut row.cells {
        for blk in &mut cell.blocks {
            if let Block::Paragraph(p) = blk {
                for node in &mut p.inlines {
                    if let InlineNode::Run(r) = node {
                        for item in &mut r.items {
                            if let RunItem::Text(t) = item {
                                if t.contains(&open) {
                                    *t = t.replace(&open, "");
                                }
                                if t.contains(close) {
                                    *t = t.replace(close, "");
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn render_table_in_place(tbl: &mut Table, ctx: &TemplateContext, stats: &mut TemplateRenderStats) {
    let mut new_rows = Vec::with_capacity(tbl.rows.len());
    for mut row in std::mem::take(&mut tbl.rows) {
        let rt = row_text(&row);
        if let Some(s) = rt.find("{{#each ") {
            if let Some(e) = rt[s + 8..].find("}}") {
                let list_key = rt[s + 8..s + 8 + e].trim().to_string();
                strip_each_tags(&mut row, &list_key);
                if let Some(TemplateValue::List(items)) = ctx.lookup(&list_key) {
                    for item in items {
                        let scoped = ctx.with_scope(item);
                        let mut cloned = row.clone();
                        render_row_in_place(&mut cloned, &scoped, &mut stats.placeholders_replaced);
                        new_rows.push(cloned);
                        stats.rows_expanded += 1;
                    }
                    continue;
                }
            }
        }
        render_row_in_place(&mut row, ctx, &mut stats.placeholders_replaced);
        new_rows.push(row);
    }
    tbl.rows = new_rows;
}

/// Apply template rendering (`{{var | pipe}}`, `{{#if key}}...{{/if}}`, table-row `{{#each list}}`)
/// to a `WordDocument` in place.
pub fn render_document_template(
    doc: &mut WordDocument,
    ctx: &TemplateContext,
) -> TemplateRenderStats {
    let mut stats = TemplateRenderStats::default();
    let old_blocks = std::mem::take(&mut doc.body.blocks);
    let mut out_blocks = Vec::with_capacity(old_blocks.len());
    let mut i = 0usize;

    while i < old_blocks.len() {
        let blk = &old_blocks[i];
        if let Block::Paragraph(p) = blk {
            let txt = paragraph_plain_text(p);
            let trimmed = txt.trim();
            if let Some(rest) = trimmed.strip_prefix("{{#if ") {
                if let Some(key) = rest.strip_suffix("}}") {
                    let cond = ctx
                        .lookup(key.trim())
                        .map(TemplateValue::is_truthy)
                        .unwrap_or(false);
                    let mut end_idx = old_blocks.len();
                    let mut j = i + 1;
                    while j < old_blocks.len() {
                        if let Block::Paragraph(ep) = &old_blocks[j] {
                            if paragraph_plain_text(ep).trim() == "{{/if}}" {
                                end_idx = j;
                                break;
                            }
                        }
                        j += 1;
                    }
                    if cond {
                        for orig_blk in &old_blocks[(i + 1)..end_idx] {
                            let mut inner = orig_blk.clone();
                            match &mut inner {
                                Block::Paragraph(ip) => render_paragraph_in_place(
                                    ip,
                                    ctx,
                                    &mut stats.placeholders_replaced,
                                ),
                                Block::Table(it) => render_table_in_place(it, ctx, &mut stats),
                                Block::Sdt(s) => {
                                    for cb in &mut s.blocks {
                                        if let Block::Paragraph(p) = cb {
                                            render_paragraph_in_place(
                                                p,
                                                ctx,
                                                &mut stats.placeholders_replaced,
                                            );
                                        }
                                    }
                                }
                                Block::Opaque(_) => {}
                            }
                            out_blocks.push(inner);
                        }
                    } else {
                        stats.blocks_removed += end_idx.saturating_sub(i + 1);
                    }
                    stats.blocks_removed += 1;
                    i = if end_idx < old_blocks.len() {
                        end_idx + 1
                    } else {
                        old_blocks.len()
                    };
                    continue;
                }
            }
        }

        let mut cloned = blk.clone();
        match &mut cloned {
            Block::Paragraph(p) => {
                render_paragraph_in_place(p, ctx, &mut stats.placeholders_replaced)
            }
            Block::Table(t) => render_table_in_place(t, ctx, &mut stats),
            Block::Sdt(s) => {
                for cb in &mut s.blocks {
                    if let Block::Paragraph(p) = cb {
                        render_paragraph_in_place(p, ctx, &mut stats.placeholders_replaced);
                    }
                }
            }
            Block::Opaque(_) => {}
        }
        out_blocks.push(cloned);
        i += 1;
    }

    doc.body.blocks = out_blocks;
    stats
}
