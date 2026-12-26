// SPDX-License-Identifier: MIT OR Apache-2.0
//! Structural Operational Transformation covering formatting spans, paragraph
//! properties, block insertion/deletion/movement, and table row/column/cell
//! mutations alongside text insert/delete/split/join.

use std::collections::{BTreeMap, VecDeque};

use docx4_model::{
    Block, CellVAlign, DocumentSettings, FontSlots, InlineNode, Justification, Paragraph,
    ParagraphProps, Run, RunItem, RunProps, Table, TableCell, TableRow, UnderlineSpec, VMergeState,
    VertAlignRun, WordDocument,
};

use crate::{transform_doc_pos, transform_pair, CollabOp, DocPos, OpId};

macro_rules! mk_twip {
    ($v:expr) => {{
        let mut t = DocumentSettings::default().default_tab_stop;
        t.0 = $v;
        t
    }};
}

/// Sparse inline run formatting patch applied over a UTF-8 byte span.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FormatPatch {
    pub bold: Option<Option<bool>>,
    pub italic: Option<Option<bool>>,
    pub underline: Option<Option<bool>>,
    pub strike: Option<Option<bool>>,
    pub color_hex: Option<Option<String>>,
    pub highlight: Option<Option<String>>,
    pub size_hps: Option<Option<i32>>,
    pub font_family: Option<Option<String>>,
    pub vert_align: Option<Option<VertAlignRun>>,
}

impl FormatPatch {
    /// Returns `true` when no formatting field is modified.
    pub fn is_empty(&self) -> bool {
        self.bold.is_none()
            && self.italic.is_none()
            && self.underline.is_none()
            && self.strike.is_none()
            && self.color_hex.is_none()
            && self.highlight.is_none()
            && self.size_hps.is_none()
            && self.font_family.is_none()
            && self.vert_align.is_none()
    }

    /// Applies this sparse patch onto a `RunProps`.
    pub(crate) fn apply_to_run_props(&self, rp: &mut RunProps) {
        if self.is_empty() {
            return;
        }
        rp.present = true;
        if let Some(v) = self.bold {
            rp.bold = v;
        }
        if let Some(v) = self.italic {
            rp.italic = v;
        }
        if let Some(v) = self.strike {
            rp.strike = v;
        }
        if let Some(v) = self.underline {
            rp.underline = v.and_then(make_underline_spec);
        }
        if let Some(v) = &self.color_hex {
            rp.color_hex = v.clone();
        }
        if let Some(v) = &self.highlight {
            rp.highlight = v.clone();
        }
        if let Some(v) = self.size_hps {
            match v {
                Some(hps) => {
                    rp.size_hps = Some(Default::default());
                    if let Some(slot) = rp.size_hps.as_mut() {
                        slot.0 = hps;
                    }
                }
                None => rp.size_hps = None,
            }
        }
        if let Some(v) = &self.font_family {
            rp.fonts = v.as_deref().map(make_font_slots);
        }
        if let Some(v) = self.vert_align {
            rp.vert_align = v;
        }
    }

    /// Strips fields present in `winner` so two concurrent patches converge deterministically.
    pub(crate) fn subtract_overridden_by(&self, winner: &Self) -> Self {
        Self {
            bold: if winner.bold.is_some() {
                None
            } else {
                self.bold
            },
            italic: if winner.italic.is_some() {
                None
            } else {
                self.italic
            },
            underline: if winner.underline.is_some() {
                None
            } else {
                self.underline
            },
            strike: if winner.strike.is_some() {
                None
            } else {
                self.strike
            },
            color_hex: if winner.color_hex.is_some() {
                None
            } else {
                self.color_hex.clone()
            },
            highlight: if winner.highlight.is_some() {
                None
            } else {
                self.highlight.clone()
            },
            size_hps: if winner.size_hps.is_some() {
                None
            } else {
                self.size_hps
            },
            font_family: if winner.font_family.is_some() {
                None
            } else {
                self.font_family.clone()
            },
            vert_align: if winner.vert_align.is_some() {
                None
            } else {
                self.vert_align
            },
        }
    }
}

/// Sparse paragraph-level property patch for structural OT convergence.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ParagraphPropsPatch {
    pub style_id: Option<Option<String>>,
    pub justification: Option<Option<Justification>>,
    pub indent_left_twip: Option<Option<i32>>,
    pub indent_right_twip: Option<Option<i32>>,
    pub space_before_twip: Option<Option<i32>>,
    pub space_after_twip: Option<Option<i32>>,
    pub keep_next: Option<Option<bool>>,
    pub keep_lines: Option<Option<bool>>,
    pub page_break_before: Option<Option<bool>>,
    pub shading_fill_hex: Option<Option<String>>,
    pub outline_lvl: Option<Option<u8>>,
}

impl ParagraphPropsPatch {
    /// Returns `true` when no paragraph property field is modified.
    pub fn is_empty(&self) -> bool {
        self.style_id.is_none()
            && self.justification.is_none()
            && self.indent_left_twip.is_none()
            && self.indent_right_twip.is_none()
            && self.space_before_twip.is_none()
            && self.space_after_twip.is_none()
            && self.keep_next.is_none()
            && self.keep_lines.is_none()
            && self.page_break_before.is_none()
            && self.shading_fill_hex.is_none()
            && self.outline_lvl.is_none()
    }

    /// Applies this patch onto a `ParagraphProps`.
    pub(crate) fn apply_to_para_props(&self, pp: &mut ParagraphProps) {
        if self.is_empty() {
            return;
        }
        pp.present = true;
        if let Some(v) = &self.style_id {
            pp.style_id = v.clone();
        }
        if let Some(v) = self.justification {
            pp.justification = v;
        }
        if let Some(v) = self.indent_left_twip {
            pp.indent_left = v.map(|x| mk_twip!(x));
        }
        if let Some(v) = self.indent_right_twip {
            pp.indent_right = v.map(|x| mk_twip!(x));
        }
        if let Some(v) = self.space_before_twip {
            pp.space_before = v.map(|x| mk_twip!(x));
        }
        if let Some(v) = self.space_after_twip {
            pp.space_after = v.map(|x| mk_twip!(x));
        }
        if let Some(v) = self.keep_next {
            pp.keep_next = v;
        }
        if let Some(v) = self.keep_lines {
            pp.keep_lines = v;
        }
        if let Some(v) = self.page_break_before {
            pp.page_break_before = v;
        }
        if let Some(v) = &self.shading_fill_hex {
            pp.shading_fill_hex = v.clone();
        }
        if let Some(v) = self.outline_lvl {
            pp.outline_lvl = v;
        }
    }

    /// Strips fields overridden by a higher-priority concurrent patch.
    pub(crate) fn subtract_overridden_by(&self, winner: &Self) -> Self {
        Self {
            style_id: if winner.style_id.is_some() {
                None
            } else {
                self.style_id.clone()
            },
            justification: if winner.justification.is_some() {
                None
            } else {
                self.justification
            },
            indent_left_twip: if winner.indent_left_twip.is_some() {
                None
            } else {
                self.indent_left_twip
            },
            indent_right_twip: if winner.indent_right_twip.is_some() {
                None
            } else {
                self.indent_right_twip
            },
            space_before_twip: if winner.space_before_twip.is_some() {
                None
            } else {
                self.space_before_twip
            },
            space_after_twip: if winner.space_after_twip.is_some() {
                None
            } else {
                self.space_after_twip
            },
            keep_next: if winner.keep_next.is_some() {
                None
            } else {
                self.keep_next
            },
            keep_lines: if winner.keep_lines.is_some() {
                None
            } else {
                self.keep_lines
            },
            page_break_before: if winner.page_break_before.is_some() {
                None
            } else {
                self.page_break_before
            },
            shading_fill_hex: if winner.shading_fill_hex.is_some() {
                None
            } else {
                self.shading_fill_hex.clone()
            },
            outline_lvl: if winner.outline_lvl.is_some() {
                None
            } else {
                self.outline_lvl
            },
        }
    }
}

/// Cell-level property patch for collaborative table editing.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TableCellPatch {
    pub shading_fill_hex: Option<Option<String>>,
    pub v_align: Option<CellVAlign>,
    pub grid_span: Option<u32>,
    pub v_merge: Option<Option<VMergeState>>,
    pub width_twip: Option<Option<i32>>,
}

impl TableCellPatch {
    /// Returns `true` when no cell property is modified.
    pub fn is_empty(&self) -> bool {
        self.shading_fill_hex.is_none()
            && self.v_align.is_none()
            && self.grid_span.is_none()
            && self.v_merge.is_none()
            && self.width_twip.is_none()
    }

    /// Applies this patch to an OOXML `TableCell`.
    pub(crate) fn apply_to_cell(&self, cell: &mut TableCell) {
        if let Some(v) = &self.shading_fill_hex {
            cell.shading_fill_hex = v.clone();
        }
        if let Some(v) = self.v_align {
            cell.v_align = v;
        }
        if let Some(v) = self.grid_span {
            cell.grid_span = v.max(1);
        }
        if let Some(v) = self.v_merge {
            cell.v_merge = v;
        }
        if let Some(v) = self.width_twip {
            cell.width_twip = v.map(|x| mk_twip!(x));
        }
    }

    /// Strips fields overridden by a higher-priority concurrent cell patch.
    pub(crate) fn subtract_overridden_by(&self, winner: &Self) -> Self {
        Self {
            shading_fill_hex: if winner.shading_fill_hex.is_some() {
                None
            } else {
                self.shading_fill_hex.clone()
            },
            v_align: if winner.v_align.is_some() {
                None
            } else {
                self.v_align
            },
            grid_span: if winner.grid_span.is_some() {
                None
            } else {
                self.grid_span
            },
            v_merge: if winner.v_merge.is_some() {
                None
            } else {
                self.v_merge
            },
            width_twip: if winner.width_twip.is_some() {
                None
            } else {
                self.width_twip
            },
        }
    }
}

/// Table-level structural operation closed under concurrent OT row/column shifts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TableOp {
    InsertRow {
        row_index: u32,
        cell_texts: Vec<String>,
    },
    DeleteRow {
        row_index: u32,
    },
    InsertCol {
        col_index: u32,
        width_twip: i32,
    },
    DeleteCol {
        col_index: u32,
    },
    EditCell {
        row_index: u32,
        col_index: u32,
        op: CollabOp,
    },
    FormatCell {
        row_index: u32,
        col_index: u32,
        patch: TableCellPatch,
    },
}

/// Extended structural OT operation algebra unifying text, formatting spans,
/// paragraph properties, block operations, and table mutations.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(clippy::large_enum_variant)]
pub enum StructuralOp {
    NoOp,
    Text(CollabOp),
    FormatSpan {
        block: u32,
        start: u32,
        end: u32,
        patch: FormatPatch,
    },
    SetParagraphProps {
        block: u32,
        patch: ParagraphPropsPatch,
    },
    InsertBlock {
        index: u32,
        block: Block,
    },
    DeleteBlock {
        index: u32,
    },
    TableMutation {
        block: u32,
        table_op: TableOp,
    },
    Batch(Vec<StructuralOp>),
}

impl From<CollabOp> for StructuralOp {
    fn from(op: CollabOp) -> Self {
        if op.is_noop() {
            Self::NoOp
        } else {
            Self::Text(op)
        }
    }
}

impl StructuralOp {
    /// Returns `true` if applying `self` leaves every document unchanged.
    pub fn is_noop(&self) -> bool {
        match self {
            Self::NoOp => true,
            Self::Text(c) => c.is_noop(),
            Self::FormatSpan {
                start, end, patch, ..
            } => start >= end || patch.is_empty(),
            Self::SetParagraphProps { patch, .. } => patch.is_empty(),
            Self::TableMutation {
                table_op: TableOp::EditCell { op, .. },
                ..
            } => op.is_noop(),
            Self::TableMutation {
                table_op: TableOp::FormatCell { patch, .. },
                ..
            } => patch.is_empty(),
            Self::Batch(ops) => ops.iter().all(Self::is_noop),
            _ => false,
        }
    }

    /// Normalizes and flattens nested batches, stripping no-ops.
    pub fn normalize(self) -> Self {
        match self {
            Self::Text(c) => {
                let nc = c.normalize();
                if nc.is_noop() {
                    Self::NoOp
                } else {
                    Self::Text(nc)
                }
            }
            Self::FormatSpan {
                start,
                end,
                ref patch,
                ..
            } if start >= end || patch.is_empty() => Self::NoOp,
            Self::SetParagraphProps { ref patch, .. } if patch.is_empty() => Self::NoOp,
            Self::Batch(ops) => {
                let mut flat = Vec::new();
                flatten_structural(ops, &mut flat);
                match flat.len() {
                    0 => Self::NoOp,
                    1 => flat.into_iter().next().unwrap_or(Self::NoOp),
                    _ => Self::Batch(flat),
                }
            }
            other => other,
        }
    }

    /// Applies this structural OT operation to a `WordDocument`.
    pub fn apply_to_document(&self, doc: &mut WordDocument) -> Result<(), &'static str> {
        match self {
            Self::NoOp => Ok(()),
            Self::Text(c) => c.apply_to_document(doc, None),
            Self::FormatSpan {
                block,
                start,
                end,
                patch,
            } => apply_format_span(doc, *block as usize, *start as usize, *end as usize, patch),
            Self::SetParagraphProps { block, patch } => {
                apply_para_props_patch(doc, *block as usize, patch)
            }
            Self::InsertBlock { index, block } => {
                let idx = (*index as usize).min(doc.body.blocks.len());
                doc.body.blocks.insert(idx, block.clone());
                Ok(())
            }
            Self::DeleteBlock { index } => {
                let idx = *index as usize;
                if idx >= doc.body.blocks.len() {
                    return Err("DeleteBlock index out of bounds");
                }
                doc.body.blocks.remove(idx);
                Ok(())
            }
            Self::TableMutation { block, table_op } => {
                apply_table_op(doc, *block as usize, table_op)
            }
            Self::Batch(ops) => {
                for sub in ops {
                    sub.apply_to_document(doc)?;
                }
                Ok(())
            }
        }
    }
}

/// Transforms concurrent structural OT operations `(op_a, op_b)` into `(op_a', op_b')`
/// satisfying TP1 convergence across text, formatting, paragraph props, blocks, and tables.
pub fn transform_structural_pair(
    op_a: &StructuralOp,
    op_b: &StructuralOp,
    tie_a_lt_b: bool,
) -> (StructuralOp, StructuralOp) {
    let (ra, rb) = transform_structural_raw(op_a, op_b, tie_a_lt_b);
    (ra.normalize(), rb.normalize())
}

fn transform_structural_raw(
    op_a: &StructuralOp,
    op_b: &StructuralOp,
    tie_a_lt_b: bool,
) -> (StructuralOp, StructuralOp) {
    if op_a.is_noop() || op_b.is_noop() {
        return (op_a.clone(), op_b.clone());
    }
    if let StructuralOp::Batch(list_a) = op_a {
        return transform_batch_left(list_a, op_b, tie_a_lt_b);
    }
    if let StructuralOp::Batch(list_b) = op_b {
        return transform_batch_right(op_a, list_b, tie_a_lt_b);
    }
    match (op_a, op_b) {
        (StructuralOp::Text(ca), StructuralOp::Text(cb)) => {
            let (ap, bp) = transform_pair(ca, cb, tie_a_lt_b);
            (StructuralOp::from(ap), StructuralOp::from(bp))
        }
        (
            StructuralOp::FormatSpan {
                block,
                start,
                end,
                patch,
            },
            StructuralOp::Text(t),
        ) => (
            transform_format_span_against_text(*block, *start, *end, patch, t),
            op_b.clone(),
        ),
        (
            StructuralOp::Text(t),
            StructuralOp::FormatSpan {
                block,
                start,
                end,
                patch,
            },
        ) => (
            op_a.clone(),
            transform_format_span_against_text(*block, *start, *end, patch, t),
        ),
        (
            StructuralOp::FormatSpan {
                block: b1,
                start: s1,
                end: e1,
                patch: p1,
            },
            StructuralOp::FormatSpan {
                block: b2,
                start: s2,
                end: e2,
                patch: p2,
            },
        ) => transform_format_vs_format(*b1, *s1, *e1, p1, *b2, *s2, *e2, p2, tie_a_lt_b),
        (
            StructuralOp::SetParagraphProps {
                block: b1,
                patch: p1,
            },
            StructuralOp::SetParagraphProps {
                block: b2,
                patch: p2,
            },
        ) => transform_para_props_vs_props(*b1, p1, *b2, p2, tie_a_lt_b),
        (
            StructuralOp::TableMutation {
                block: b1,
                table_op: t1,
            },
            StructuralOp::TableMutation {
                block: b2,
                table_op: t2,
            },
        ) if b1 == b2 => transform_table_ops(*b1, t1, t2, tie_a_lt_b),
        _ => transform_block_index_interactions(op_a, op_b, tie_a_lt_b),
    }
}

fn transform_batch_left(
    list_a: &[StructuralOp],
    op_b: &StructuralOp,
    tie_a_lt_b: bool,
) -> (StructuralOp, StructuralOp) {
    let mut cur_b = op_b.clone();
    let mut out_a = Vec::with_capacity(list_a.len());
    for item_a in list_a {
        let (ia_p, next_b) = transform_structural_raw(item_a, &cur_b, tie_a_lt_b);
        out_a.push(ia_p);
        cur_b = next_b;
    }
    (StructuralOp::Batch(out_a), cur_b)
}

fn transform_batch_right(
    op_a: &StructuralOp,
    list_b: &[StructuralOp],
    tie_a_lt_b: bool,
) -> (StructuralOp, StructuralOp) {
    let mut cur_a = op_a.clone();
    let mut out_b = Vec::with_capacity(list_b.len());
    for item_b in list_b {
        let (next_a, ib_p) = transform_structural_raw(&cur_a, item_b, tie_a_lt_b);
        out_b.push(ib_p);
        cur_a = next_a;
    }
    (cur_a, StructuralOp::Batch(out_b))
}

fn transform_format_span_against_text(
    block: u32,
    start: u32,
    end: u32,
    patch: &FormatPatch,
    text_op: &CollabOp,
) -> StructuralOp {
    if let CollabOp::SplitParagraph { pos } = text_op {
        if pos.block == block {
            return split_format_span_at(block, start, end, pos.utf8_offset, patch);
        }
    }
    let ns = transform_doc_pos(DocPos::new(block, start), text_op, true);
    let ne = transform_doc_pos(DocPos::new(block, end), text_op, false);
    if ns.block != ne.block || ns.utf8_offset >= ne.utf8_offset {
        StructuralOp::NoOp
    } else {
        StructuralOp::FormatSpan {
            block: ns.block,
            start: ns.utf8_offset,
            end: ne.utf8_offset,
            patch: patch.clone(),
        }
    }
}

fn split_format_span_at(
    block: u32,
    start: u32,
    end: u32,
    split_off: u32,
    patch: &FormatPatch,
) -> StructuralOp {
    if split_off <= start {
        StructuralOp::FormatSpan {
            block: block + 1,
            start: start - split_off,
            end: end - split_off,
            patch: patch.clone(),
        }
    } else if split_off >= end {
        StructuralOp::FormatSpan {
            block,
            start,
            end,
            patch: patch.clone(),
        }
    } else {
        StructuralOp::Batch(vec![
            StructuralOp::FormatSpan {
                block,
                start,
                end: split_off,
                patch: patch.clone(),
            },
            StructuralOp::FormatSpan {
                block: block + 1,
                start: 0,
                end: end - split_off,
                patch: patch.clone(),
            },
        ])
    }
}

#[allow(clippy::too_many_arguments)]
fn transform_format_vs_format(
    b1: u32,
    s1: u32,
    e1: u32,
    p1: &FormatPatch,
    b2: u32,
    s2: u32,
    e2: u32,
    p2: &FormatPatch,
    tie_a_lt_b: bool,
) -> (StructuralOp, StructuralOp) {
    if b1 != b2 || e1 <= s2 || e2 <= s1 {
        return (
            StructuralOp::FormatSpan {
                block: b1,
                start: s1,
                end: e1,
                patch: p1.clone(),
            },
            StructuralOp::FormatSpan {
                block: b2,
                start: s2,
                end: e2,
                patch: p2.clone(),
            },
        );
    }
    let ov_s = s1.max(s2);
    let ov_e = e1.min(e2);
    if tie_a_lt_b {
        let reduced_a = p1.subtract_overridden_by(p2);
        let a_parts = split_format_around_overlap(b1, s1, e1, ov_s, ov_e, p1, &reduced_a);
        let b_full = StructuralOp::FormatSpan {
            block: b2,
            start: s2,
            end: e2,
            patch: p2.clone(),
        };
        (a_parts, b_full)
    } else {
        let reduced_b = p2.subtract_overridden_by(p1);
        let a_full = StructuralOp::FormatSpan {
            block: b1,
            start: s1,
            end: e1,
            patch: p1.clone(),
        };
        let b_parts = split_format_around_overlap(b2, s2, e2, ov_s, ov_e, p2, &reduced_b);
        (a_full, b_parts)
    }
}

fn split_format_around_overlap(
    block: u32,
    start: u32,
    end: u32,
    ov_s: u32,
    ov_e: u32,
    full: &FormatPatch,
    reduced: &FormatPatch,
) -> StructuralOp {
    let mut parts = Vec::new();
    if start < ov_s {
        parts.push(StructuralOp::FormatSpan {
            block,
            start,
            end: ov_s,
            patch: full.clone(),
        });
    }
    if ov_s < ov_e && !reduced.is_empty() {
        parts.push(StructuralOp::FormatSpan {
            block,
            start: ov_s,
            end: ov_e,
            patch: reduced.clone(),
        });
    }
    if ov_e < end {
        parts.push(StructuralOp::FormatSpan {
            block,
            start: ov_e,
            end,
            patch: full.clone(),
        });
    }
    StructuralOp::Batch(parts)
}

fn transform_para_props_vs_props(
    b1: u32,
    p1: &ParagraphPropsPatch,
    b2: u32,
    p2: &ParagraphPropsPatch,
    tie_a_lt_b: bool,
) -> (StructuralOp, StructuralOp) {
    if b1 != b2 {
        return (
            StructuralOp::SetParagraphProps {
                block: b1,
                patch: p1.clone(),
            },
            StructuralOp::SetParagraphProps {
                block: b2,
                patch: p2.clone(),
            },
        );
    }
    if tie_a_lt_b {
        (
            StructuralOp::SetParagraphProps {
                block: b1,
                patch: p1.subtract_overridden_by(p2),
            },
            StructuralOp::SetParagraphProps {
                block: b2,
                patch: p2.clone(),
            },
        )
    } else {
        (
            StructuralOp::SetParagraphProps {
                block: b1,
                patch: p1.clone(),
            },
            StructuralOp::SetParagraphProps {
                block: b2,
                patch: p2.subtract_overridden_by(p1),
            },
        )
    }
}

fn transform_table_ops(
    block: u32,
    t1: &TableOp,
    t2: &TableOp,
    tie_a_lt_b: bool,
) -> (StructuralOp, StructuralOp) {
    let (r1, r2) = match (t1, t2) {
        (
            TableOp::InsertRow {
                row_index: a,
                cell_texts: c1,
            },
            TableOp::InsertRow {
                row_index: b,
                cell_texts: c2,
            },
        ) => {
            let (na, nb) = order_insert_indices(*a, *b, tie_a_lt_b);
            (
                Some(TableOp::InsertRow {
                    row_index: na,
                    cell_texts: c1.clone(),
                }),
                Some(TableOp::InsertRow {
                    row_index: nb,
                    cell_texts: c2.clone(),
                }),
            )
        }
        (TableOp::DeleteRow { row_index: a }, TableOp::DeleteRow { row_index: b }) => {
            let (na, nb) = order_delete_indices(*a, *b);
            (
                na.map(|row_index| TableOp::DeleteRow { row_index }),
                nb.map(|row_index| TableOp::DeleteRow { row_index }),
            )
        }
        (
            TableOp::InsertCol {
                col_index: a,
                width_twip: w1,
            },
            TableOp::InsertCol {
                col_index: b,
                width_twip: w2,
            },
        ) => {
            let (na, nb) = order_insert_indices(*a, *b, tie_a_lt_b);
            (
                Some(TableOp::InsertCol {
                    col_index: na,
                    width_twip: *w1,
                }),
                Some(TableOp::InsertCol {
                    col_index: nb,
                    width_twip: *w2,
                }),
            )
        }
        (TableOp::DeleteCol { col_index: a }, TableOp::DeleteCol { col_index: b }) => {
            let (na, nb) = order_delete_indices(*a, *b);
            (
                na.map(|col_index| TableOp::DeleteCol { col_index }),
                nb.map(|col_index| TableOp::DeleteCol { col_index }),
            )
        }
        _ => transform_table_cell_or_cross(t1, t2, tie_a_lt_b),
    };
    (wrap_table_op(block, r1), wrap_table_op(block, r2))
}

fn wrap_table_op(block: u32, op: Option<TableOp>) -> StructuralOp {
    op.map(|table_op| StructuralOp::TableMutation { block, table_op })
        .unwrap_or(StructuralOp::NoOp)
}

fn transform_table_cell_or_cross(
    t1: &TableOp,
    t2: &TableOp,
    tie_a_lt_b: bool,
) -> (Option<TableOp>, Option<TableOp>) {
    match (t1, t2) {
        (
            TableOp::EditCell {
                row_index: r1,
                col_index: c1,
                op: o1,
            },
            TableOp::EditCell {
                row_index: r2,
                col_index: c2,
                op: o2,
            },
        ) if r1 == r2 && c1 == c2 => {
            let (o1_p, o2_p) = transform_pair(o1, o2, tie_a_lt_b);
            (
                Some(TableOp::EditCell {
                    row_index: *r1,
                    col_index: *c1,
                    op: o1_p,
                }),
                Some(TableOp::EditCell {
                    row_index: *r2,
                    col_index: *c2,
                    op: o2_p,
                }),
            )
        }
        (
            TableOp::FormatCell {
                row_index: r1,
                col_index: c1,
                patch: p1,
            },
            TableOp::FormatCell {
                row_index: r2,
                col_index: c2,
                patch: p2,
            },
        ) if r1 == r2 && c1 == c2 => transform_cell_patch_pair(*r1, *c1, p1, p2, tie_a_lt_b),
        _ => (
            shift_table_op_against(t1, t2),
            shift_table_op_against(t2, t1),
        ),
    }
}

fn order_insert_indices(a: u32, b: u32, tie_a_lt_b: bool) -> (u32, u32) {
    if a < b || (a == b && tie_a_lt_b) {
        (a, b + 1)
    } else {
        (a + 1, b)
    }
}

fn order_delete_indices(a: u32, b: u32) -> (Option<u32>, Option<u32>) {
    if a == b {
        (None, None)
    } else if a < b {
        (Some(a), Some(b - 1))
    } else {
        (Some(a - 1), Some(b))
    }
}

fn shift_after_delete(idx: u32, del_idx: u32) -> Option<u32> {
    if idx == del_idx {
        None
    } else if idx > del_idx {
        Some(idx - 1)
    } else {
        Some(idx)
    }
}

fn transform_cell_patch_pair(
    row: u32,
    col: u32,
    p1: &TableCellPatch,
    p2: &TableCellPatch,
    tie_a_lt_b: bool,
) -> (Option<TableOp>, Option<TableOp>) {
    if tie_a_lt_b {
        (
            Some(TableOp::FormatCell {
                row_index: row,
                col_index: col,
                patch: p1.subtract_overridden_by(p2),
            }),
            Some(TableOp::FormatCell {
                row_index: row,
                col_index: col,
                patch: p2.clone(),
            }),
        )
    } else {
        (
            Some(TableOp::FormatCell {
                row_index: row,
                col_index: col,
                patch: p1.clone(),
            }),
            Some(TableOp::FormatCell {
                row_index: row,
                col_index: col,
                patch: p2.subtract_overridden_by(p1),
            }),
        )
    }
}

fn shift_table_op_against(op: &TableOp, other: &TableOp) -> Option<TableOp> {
    match other {
        TableOp::InsertRow {
            row_index: ins_r, ..
        } => Some(shift_row_index(op, *ins_r, 1)),
        TableOp::DeleteRow { row_index: del_r } => delete_row_adjust(op, *del_r),
        TableOp::InsertCol {
            col_index: ins_c, ..
        } => Some(shift_col_index(op, *ins_c, 1)),
        TableOp::DeleteCol { col_index: del_c } => delete_col_adjust(op, *del_c),
        TableOp::EditCell { .. } | TableOp::FormatCell { .. } => Some(op.clone()),
    }
}

fn shift_row_index(op: &TableOp, pivot: u32, delta: u32) -> TableOp {
    match op {
        TableOp::InsertRow {
            row_index,
            cell_texts,
        } => TableOp::InsertRow {
            row_index: if *row_index >= pivot {
                *row_index + delta
            } else {
                *row_index
            },
            cell_texts: cell_texts.clone(),
        },
        TableOp::DeleteRow { row_index } => TableOp::DeleteRow {
            row_index: if *row_index >= pivot {
                *row_index + delta
            } else {
                *row_index
            },
        },
        TableOp::EditCell {
            row_index,
            col_index,
            op,
        } => TableOp::EditCell {
            row_index: if *row_index >= pivot {
                *row_index + delta
            } else {
                *row_index
            },
            col_index: *col_index,
            op: op.clone(),
        },
        TableOp::FormatCell {
            row_index,
            col_index,
            patch,
        } => TableOp::FormatCell {
            row_index: if *row_index >= pivot {
                *row_index + delta
            } else {
                *row_index
            },
            col_index: *col_index,
            patch: patch.clone(),
        },
        other => other.clone(),
    }
}

fn delete_row_adjust(op: &TableOp, del_r: u32) -> Option<TableOp> {
    match op {
        TableOp::InsertRow {
            row_index,
            cell_texts,
        } => Some(TableOp::InsertRow {
            row_index: if *row_index > del_r {
                *row_index - 1
            } else {
                *row_index
            },
            cell_texts: cell_texts.clone(),
        }),
        TableOp::EditCell {
            row_index,
            col_index,
            op,
        } => {
            if *row_index == del_r {
                None
            } else {
                Some(TableOp::EditCell {
                    row_index: if *row_index > del_r {
                        *row_index - 1
                    } else {
                        *row_index
                    },
                    col_index: *col_index,
                    op: op.clone(),
                })
            }
        }
        TableOp::FormatCell {
            row_index,
            col_index,
            patch,
        } => {
            if *row_index == del_r {
                None
            } else {
                Some(TableOp::FormatCell {
                    row_index: if *row_index > del_r {
                        *row_index - 1
                    } else {
                        *row_index
                    },
                    col_index: *col_index,
                    patch: patch.clone(),
                })
            }
        }
        other => Some(other.clone()),
    }
}

fn shift_col_index(op: &TableOp, pivot: u32, delta: u32) -> TableOp {
    match op {
        TableOp::InsertCol {
            col_index,
            width_twip,
        } => TableOp::InsertCol {
            col_index: if *col_index >= pivot {
                *col_index + delta
            } else {
                *col_index
            },
            width_twip: *width_twip,
        },
        TableOp::DeleteCol { col_index } => TableOp::DeleteCol {
            col_index: if *col_index >= pivot {
                *col_index + delta
            } else {
                *col_index
            },
        },
        TableOp::EditCell {
            row_index,
            col_index,
            op,
        } => TableOp::EditCell {
            row_index: *row_index,
            col_index: if *col_index >= pivot {
                *col_index + delta
            } else {
                *col_index
            },
            op: op.clone(),
        },
        TableOp::FormatCell {
            row_index,
            col_index,
            patch,
        } => TableOp::FormatCell {
            row_index: *row_index,
            col_index: if *col_index >= pivot {
                *col_index + delta
            } else {
                *col_index
            },
            patch: patch.clone(),
        },
        TableOp::InsertRow {
            row_index,
            cell_texts,
        } => {
            let mut cells = cell_texts.clone();
            let pos = (pivot as usize).min(cells.len());
            cells.insert(pos, String::new());
            TableOp::InsertRow {
                row_index: *row_index,
                cell_texts: cells,
            }
        }
        other => other.clone(),
    }
}

fn delete_col_adjust(op: &TableOp, del_c: u32) -> Option<TableOp> {
    match op {
        TableOp::InsertCol {
            col_index,
            width_twip,
        } => Some(TableOp::InsertCol {
            col_index: if *col_index > del_c {
                *col_index - 1
            } else {
                *col_index
            },
            width_twip: *width_twip,
        }),
        TableOp::EditCell {
            row_index,
            col_index,
            op,
        } => {
            if *col_index == del_c {
                None
            } else {
                Some(TableOp::EditCell {
                    row_index: *row_index,
                    col_index: if *col_index > del_c {
                        *col_index - 1
                    } else {
                        *col_index
                    },
                    op: op.clone(),
                })
            }
        }
        TableOp::FormatCell {
            row_index,
            col_index,
            patch,
        } => {
            if *col_index == del_c {
                None
            } else {
                Some(TableOp::FormatCell {
                    row_index: *row_index,
                    col_index: if *col_index > del_c {
                        *col_index - 1
                    } else {
                        *col_index
                    },
                    patch: patch.clone(),
                })
            }
        }
        TableOp::InsertRow {
            row_index,
            cell_texts,
        } => {
            let mut cells = cell_texts.clone();
            if (del_c as usize) < cells.len() {
                cells.remove(del_c as usize);
            }
            Some(TableOp::InsertRow {
                row_index: *row_index,
                cell_texts: cells,
            })
        }
        other => Some(other.clone()),
    }
}

fn transform_block_index_interactions(
    op_a: &StructuralOp,
    op_b: &StructuralOp,
    tie_a_lt_b: bool,
) -> (StructuralOp, StructuralOp) {
    match (op_a, op_b) {
        (
            StructuralOp::InsertBlock {
                index: i1,
                block: b1,
            },
            StructuralOp::InsertBlock {
                index: i2,
                block: b2,
            },
        ) => {
            let (na, nb) = order_insert_indices(*i1, *i2, tie_a_lt_b);
            (
                StructuralOp::InsertBlock {
                    index: na,
                    block: b1.clone(),
                },
                StructuralOp::InsertBlock {
                    index: nb,
                    block: b2.clone(),
                },
            )
        }
        (StructuralOp::DeleteBlock { index: i1 }, StructuralOp::DeleteBlock { index: i2 }) => {
            let (na, nb) = order_delete_indices(*i1, *i2);
            (
                na.map(|index| StructuralOp::DeleteBlock { index })
                    .unwrap_or(StructuralOp::NoOp),
                nb.map(|index| StructuralOp::DeleteBlock { index })
                    .unwrap_or(StructuralOp::NoOp),
            )
        }
        _ => (
            shift_structural_block_ref(op_a, op_b),
            shift_structural_block_ref(op_b, op_a),
        ),
    }
}

fn shift_structural_block_ref(op: &StructuralOp, against: &StructuralOp) -> StructuralOp {
    match against {
        StructuralOp::InsertBlock { index, .. } => shift_block_index_insert(op, *index),
        StructuralOp::DeleteBlock { index } => shift_block_index_delete(op, *index),
        StructuralOp::Text(CollabOp::SplitParagraph { pos }) => {
            shift_block_index_insert(op, pos.block + 1)
        }
        StructuralOp::Text(CollabOp::JoinParagraph { block, .. }) => {
            shift_block_index_delete(op, *block + 1)
        }
        _ => op.clone(),
    }
}

fn shift_block_index_insert(op: &StructuralOp, ins_idx: u32) -> StructuralOp {
    match op {
        StructuralOp::Text(c) => StructuralOp::Text(shift_collab_block_insert(c, ins_idx)),
        StructuralOp::FormatSpan {
            block,
            start,
            end,
            patch,
        } => StructuralOp::FormatSpan {
            block: if *block >= ins_idx {
                *block + 1
            } else {
                *block
            },
            start: *start,
            end: *end,
            patch: patch.clone(),
        },
        StructuralOp::SetParagraphProps { block, patch } => StructuralOp::SetParagraphProps {
            block: if *block >= ins_idx {
                *block + 1
            } else {
                *block
            },
            patch: patch.clone(),
        },
        StructuralOp::InsertBlock { index, block } => StructuralOp::InsertBlock {
            index: if *index >= ins_idx {
                *index + 1
            } else {
                *index
            },
            block: block.clone(),
        },
        StructuralOp::DeleteBlock { index } => StructuralOp::DeleteBlock {
            index: if *index >= ins_idx {
                *index + 1
            } else {
                *index
            },
        },
        StructuralOp::TableMutation { block, table_op } => StructuralOp::TableMutation {
            block: if *block >= ins_idx {
                *block + 1
            } else {
                *block
            },
            table_op: table_op.clone(),
        },
        other => other.clone(),
    }
}

fn shift_block_index_delete(op: &StructuralOp, del_idx: u32) -> StructuralOp {
    match op {
        StructuralOp::Text(c) => shift_collab_block_delete(c, del_idx)
            .map(StructuralOp::Text)
            .unwrap_or(StructuralOp::NoOp),
        StructuralOp::FormatSpan {
            block,
            start,
            end,
            patch,
        } => shift_after_delete(*block, del_idx)
            .map(|b| StructuralOp::FormatSpan {
                block: b,
                start: *start,
                end: *end,
                patch: patch.clone(),
            })
            .unwrap_or(StructuralOp::NoOp),
        StructuralOp::SetParagraphProps { block, patch } => shift_after_delete(*block, del_idx)
            .map(|b| StructuralOp::SetParagraphProps {
                block: b,
                patch: patch.clone(),
            })
            .unwrap_or(StructuralOp::NoOp),
        StructuralOp::InsertBlock { index, block } => StructuralOp::InsertBlock {
            index: if *index > del_idx { *index - 1 } else { *index },
            block: block.clone(),
        },
        StructuralOp::DeleteBlock { index } => shift_after_delete(*index, del_idx)
            .map(|i| StructuralOp::DeleteBlock { index: i })
            .unwrap_or(StructuralOp::NoOp),
        StructuralOp::TableMutation { block, table_op } => shift_after_delete(*block, del_idx)
            .map(|b| StructuralOp::TableMutation {
                block: b,
                table_op: table_op.clone(),
            })
            .unwrap_or(StructuralOp::NoOp),
        other => other.clone(),
    }
}

fn shift_collab_block_insert(op: &CollabOp, ins_idx: u32) -> CollabOp {
    match op {
        CollabOp::NoOp => CollabOp::NoOp,
        CollabOp::InsertText { pos, text } => CollabOp::InsertText {
            pos: DocPos::new(
                if pos.block >= ins_idx {
                    pos.block + 1
                } else {
                    pos.block
                },
                pos.utf8_offset,
            ),
            text: text.clone(),
        },
        CollabOp::DeleteText {
            block,
            start,
            deleted_text,
        } => CollabOp::DeleteText {
            block: if *block >= ins_idx {
                *block + 1
            } else {
                *block
            },
            start: *start,
            deleted_text: deleted_text.clone(),
        },
        CollabOp::SplitParagraph { pos } => CollabOp::SplitParagraph {
            pos: DocPos::new(
                if pos.block >= ins_idx {
                    pos.block + 1
                } else {
                    pos.block
                },
                pos.utf8_offset,
            ),
        },
        CollabOp::JoinParagraph {
            block,
            split_offset,
        } => CollabOp::JoinParagraph {
            block: if *block >= ins_idx {
                *block + 1
            } else {
                *block
            },
            split_offset: *split_offset,
        },
        CollabOp::Batch(ops) => CollabOp::Batch(
            ops.iter()
                .map(|s| shift_collab_block_insert(s, ins_idx))
                .collect(),
        ),
    }
}

fn shift_collab_block_delete(op: &CollabOp, del_idx: u32) -> Option<CollabOp> {
    match op {
        CollabOp::NoOp => Some(CollabOp::NoOp),
        CollabOp::InsertText { pos, text } => {
            shift_after_delete(pos.block, del_idx).map(|b| CollabOp::InsertText {
                pos: DocPos::new(b, pos.utf8_offset),
                text: text.clone(),
            })
        }
        CollabOp::DeleteText {
            block,
            start,
            deleted_text,
        } => shift_after_delete(*block, del_idx).map(|b| CollabOp::DeleteText {
            block: b,
            start: *start,
            deleted_text: deleted_text.clone(),
        }),
        CollabOp::SplitParagraph { pos } => {
            shift_after_delete(pos.block, del_idx).map(|b| CollabOp::SplitParagraph {
                pos: DocPos::new(b, pos.utf8_offset),
            })
        }
        CollabOp::JoinParagraph {
            block,
            split_offset,
        } => {
            if *block == del_idx || *block + 1 == del_idx {
                None
            } else {
                let b = if *block > del_idx { *block - 1 } else { *block };
                Some(CollabOp::JoinParagraph {
                    block: b,
                    split_offset: *split_offset,
                })
            }
        }
        CollabOp::Batch(ops) => Some(CollabOp::Batch(
            ops.iter()
                .filter_map(|s| shift_collab_block_delete(s, del_idx))
                .collect(),
        )),
    }
}

/// Projects a document position across a `StructuralOp`.
pub fn transform_doc_pos_structural(
    pos: DocPos,
    against: &StructuralOp,
    bias_right: bool,
) -> DocPos {
    match against {
        StructuralOp::NoOp
        | StructuralOp::FormatSpan { .. }
        | StructuralOp::SetParagraphProps { .. }
        | StructuralOp::TableMutation { .. } => pos,
        StructuralOp::Text(c) => transform_doc_pos(pos, c, bias_right),
        StructuralOp::InsertBlock { index, .. } => {
            if pos.block >= *index {
                DocPos::new(pos.block + 1, pos.utf8_offset)
            } else {
                pos
            }
        }
        StructuralOp::DeleteBlock { index } => {
            if pos.block > *index {
                DocPos::new(pos.block - 1, pos.utf8_offset)
            } else if pos.block == *index {
                DocPos::new(pos.block.saturating_sub(1), 0)
            } else {
                pos
            }
        }
        StructuralOp::Batch(ops) => {
            let mut cur = pos;
            for sub in ops {
                cur = transform_doc_pos_structural(cur, sub, bias_right);
            }
            cur
        }
    }
}

/// Authoritative Jupiter OT hub for `StructuralOp` streams.
#[derive(Debug, Clone, Default)]
pub struct StructuralOtHub {
    pub server_rev: u64,
    pub log: Vec<(u64, OpId, StructuralOp)>,
}

impl StructuralOtHub {
    /// Creates an empty structural OT hub.
    pub fn new() -> Self {
        Self::default()
    }

    /// Reconciles an incoming client structural op against concurrent server history.
    pub fn receive_op(
        &mut self,
        op_id: OpId,
        base_rev: u64,
        mut op: StructuralOp,
    ) -> (u64, OpId, StructuralOp) {
        let start = (base_rev as usize).min(self.log.len());
        for &(_, past_id, ref past_op) in &self.log[start..] {
            if past_id.replica_id() == op_id.replica_id() {
                continue;
            }
            let tie = op_id.replica_id() < past_id.replica_id();
            let (op_prime, _) = transform_structural_pair(&op, past_op, tie);
            op = op_prime;
        }
        self.server_rev += 1;
        let entry = (self.server_rev, op_id, op);
        self.log.push(entry.clone());
        entry
    }
}

/// Client-side Jupiter OT state machine for `StructuralOp` streams.
#[derive(Debug, Clone)]
pub struct StructuralOtClient {
    pub replica_id: u16,
    pub synced_rev: u64,
    seq: u32,
    in_flight: VecDeque<(OpId, StructuralOp)>,
    pub peer_cursors: BTreeMap<u16, (DocPos, DocPos)>,
}

impl StructuralOtClient {
    /// Creates a new structural OT client replica.
    pub fn new(replica_id: u16) -> Self {
        Self {
            replica_id,
            synced_rev: 0,
            seq: 0,
            in_flight: VecDeque::new(),
            peer_cursors: BTreeMap::new(),
        }
    }

    /// Stages a local structural op and projects all known remote peer selections.
    pub fn stage_local(&mut self, op: StructuralOp) -> (OpId, u64, StructuralOp) {
        self.seq += 1;
        let op_id = OpId::pack(self.replica_id, self.seq, 0);
        for (anchor, focus) in self.peer_cursors.values_mut() {
            *anchor = transform_doc_pos_structural(*anchor, &op, false);
            *focus = transform_doc_pos_structural(*focus, &op, true);
        }
        self.in_flight.push_back((op_id, op.clone()));
        (op_id, self.synced_rev, op)
    }

    /// Reconciles a hub broadcast, returning the transformed remote op to apply locally.
    pub fn receive_broadcast(
        &mut self,
        server_rev: u64,
        origin_id: OpId,
        remote_op: &StructuralOp,
    ) -> Option<StructuralOp> {
        self.synced_rev = server_rev;
        if origin_id.replica_id() == self.replica_id {
            if let Some((front_id, _)) = self.in_flight.front() {
                if *front_id == origin_id {
                    self.in_flight.pop_front();
                }
            }
            return None;
        }
        let mut incoming = remote_op.clone();
        for (loc_id, loc_op) in &mut self.in_flight {
            let tie = loc_id.replica_id() < origin_id.replica_id();
            let (loc_p, inc_p) = transform_structural_pair(loc_op, &incoming, tie);
            *loc_op = loc_p;
            incoming = inc_p;
        }
        for (anchor, focus) in self.peer_cursors.values_mut() {
            *anchor = transform_doc_pos_structural(*anchor, &incoming, false);
            *focus = transform_doc_pos_structural(*focus, &incoming, true);
        }
        Some(incoming)
    }
}

fn flatten_structural(ops: Vec<StructuralOp>, out: &mut Vec<StructuralOp>) {
    for op in ops {
        match op {
            StructuralOp::NoOp => {}
            StructuralOp::Batch(inner) => flatten_structural(inner, out),
            other if !other.is_noop() => out.push(other),
            _ => {}
        }
    }
}

fn make_underline_spec(active: bool) -> Option<UnderlineSpec> {
    if active {
        Some(UnderlineSpec {
            val: "single".to_string(),
            color_hex: None,
            theme_color: None,
            theme_tint: None,
            theme_shade: None,
        })
    } else {
        None
    }
}

fn make_font_slots(name: &str) -> FontSlots {
    FontSlots {
        ascii: Some(name.to_string()),
        h_ansi: Some(name.to_string()),
        east_asia: Some(name.to_string()),
        ..FontSlots::default()
    }
}

fn apply_para_props_patch(
    doc: &mut WordDocument,
    block_idx: usize,
    patch: &ParagraphPropsPatch,
) -> Result<(), &'static str> {
    let Some(Block::Paragraph(p)) = doc.body.blocks.get_mut(block_idx) else {
        return Err("SetParagraphProps target is not a valid Paragraph");
    };
    patch.apply_to_para_props(&mut p.props);
    p.recompute_summary_mask();
    Ok(())
}

fn apply_format_span(
    doc: &mut WordDocument,
    block_idx: usize,
    start: usize,
    end: usize,
    patch: &FormatPatch,
) -> Result<(), &'static str> {
    let Some(Block::Paragraph(p)) = doc.body.blocks.get_mut(block_idx) else {
        return Err("FormatSpan target is not a valid Paragraph");
    };
    if start >= end || patch.is_empty() {
        return Ok(());
    }
    let mut cursor = 0usize;
    let mut new_inlines = Vec::with_capacity(p.inlines.len() + 2);
    for node in &p.inlines {
        if let InlineNode::Run(run) = node {
            let text = run_visible_text(run);
            let seg_end = cursor + text.len();
            if end <= cursor || start >= seg_end {
                new_inlines.push(node.clone());
            } else {
                split_and_patch_run(
                    &text,
                    &run.props,
                    cursor,
                    start,
                    end,
                    patch,
                    &mut new_inlines,
                );
            }
            cursor = seg_end;
        } else {
            new_inlines.push(node.clone());
        }
    }
    p.inlines = coalesce_adjacent_runs(new_inlines);
    p.recompute_summary_mask();
    Ok(())
}

fn split_and_patch_run(
    text: &str,
    base_props: &RunProps,
    cursor: usize,
    start: usize,
    end: usize,
    patch: &FormatPatch,
    out: &mut Vec<InlineNode>,
) {
    let ls = clamp_char_boundary(text, start.saturating_sub(cursor));
    let le = clamp_char_boundary(text, end.saturating_sub(cursor)).max(ls);
    if !text[..ls].is_empty() {
        out.push(InlineNode::Run(make_run(&text[..ls], base_props.clone())));
    }
    if !text[ls..le].is_empty() {
        let mut patched = base_props.clone();
        patch.apply_to_run_props(&mut patched);
        out.push(InlineNode::Run(make_run(&text[ls..le], patched)));
    }
    if !text[le..].is_empty() {
        out.push(InlineNode::Run(make_run(&text[le..], base_props.clone())));
    }
}

fn coalesce_adjacent_runs(inlines: Vec<InlineNode>) -> Vec<InlineNode> {
    let mut out: Vec<InlineNode> = Vec::with_capacity(inlines.len());
    for node in inlines {
        let merged = match (out.last_mut(), &node) {
            (Some(InlineNode::Run(prev)), InlineNode::Run(cur))
                if prev.props == cur.props
                    && prev.attrs == cur.attrs
                    && prev.items.len() == 1
                    && cur.items.len() == 1 =>
            {
                if let (Some(RunItem::Text(pt)), Some(RunItem::Text(ct))) =
                    (prev.items.first_mut(), cur.items.first())
                {
                    pt.push_str(ct);
                    true
                } else {
                    false
                }
            }
            _ => false,
        };
        if !merged {
            out.push(node);
        }
    }
    out
}

fn apply_table_op(
    doc: &mut WordDocument,
    block_idx: usize,
    table_op: &TableOp,
) -> Result<(), &'static str> {
    let Some(Block::Table(table)) = doc.body.blocks.get_mut(block_idx) else {
        return Err("TableMutation target is not a valid Table");
    };
    match table_op {
        TableOp::InsertRow {
            row_index,
            cell_texts,
        } => {
            apply_table_insert_row(table, *row_index as usize, cell_texts);
        }
        TableOp::DeleteRow { row_index } => {
            let idx = *row_index as usize;
            if idx >= table.rows.len() {
                return Err("DeleteRow index out of bounds");
            }
            table.rows.remove(idx);
        }
        TableOp::InsertCol {
            col_index,
            width_twip,
        } => {
            apply_table_insert_col(table, *col_index as usize, *width_twip);
        }
        TableOp::DeleteCol { col_index } => {
            apply_table_delete_col(table, *col_index as usize)?;
        }
        TableOp::EditCell {
            row_index,
            col_index,
            op,
        } => {
            apply_table_edit_cell(table, *row_index as usize, *col_index as usize, op)?;
        }
        TableOp::FormatCell {
            row_index,
            col_index,
            patch,
        } => {
            let cell = table
                .rows
                .get_mut(*row_index as usize)
                .and_then(|r| r.cells.get_mut(*col_index as usize))
                .ok_or("FormatCell coordinate out of bounds")?;
            patch.apply_to_cell(cell);
        }
    }
    table.recompute_summary_mask();
    Ok(())
}

fn apply_table_insert_row(table: &mut Table, row_idx: usize, cell_texts: &[String]) {
    let col_count = table
        .tbl_grid
        .len()
        .max(table.rows.first().map(|r| r.cells.len()).unwrap_or(0))
        .max(cell_texts.len())
        .max(1);
    let mut cells = Vec::with_capacity(col_count);
    for c in 0..col_count {
        let txt = cell_texts.get(c).map(String::as_str).unwrap_or("");
        cells.push(make_text_cell(txt, table.tbl_grid.get(c).map(|t| t.0)));
    }
    let idx = row_idx.min(table.rows.len());
    table.rows.insert(
        idx,
        TableRow {
            attrs: Vec::new(),
            tr_pr: None,
            is_header: false,
            cant_split: false,
            cells,
            child_slots: Vec::new(),
        },
    );
}

fn apply_table_insert_col(table: &mut Table, col_idx: usize, width_twip: i32) {
    let g_idx = col_idx.min(table.tbl_grid.len());
    table.tbl_grid.insert(g_idx, mk_twip!(width_twip));
    for row in &mut table.rows {
        let c_idx = col_idx.min(row.cells.len());
        row.cells
            .insert(c_idx, make_text_cell("", Some(width_twip)));
    }
}

fn apply_table_delete_col(table: &mut Table, col_idx: usize) -> Result<(), &'static str> {
    if col_idx < table.tbl_grid.len() {
        table.tbl_grid.remove(col_idx);
    }
    let mut removed_any = false;
    for row in &mut table.rows {
        if col_idx < row.cells.len() {
            row.cells.remove(col_idx);
            removed_any = true;
        }
    }
    if removed_any || table.rows.is_empty() {
        Ok(())
    } else {
        Err("DeleteCol index out of bounds")
    }
}

fn apply_table_edit_cell(
    table: &mut Table,
    row_idx: usize,
    col_idx: usize,
    op: &CollabOp,
) -> Result<(), &'static str> {
    let cell = table
        .rows
        .get_mut(row_idx)
        .and_then(|r| r.cells.get_mut(col_idx))
        .ok_or("EditCell coordinate out of bounds")?;
    if cell.blocks.is_empty() {
        cell.blocks.push(Block::Paragraph(Paragraph::default()));
    }
    let mut temp_doc = WordDocument {
        declaration: None,
        root_qname: "w:document".to_string(),
        root_attrs: Vec::new(),
        namespaces: Default::default(),
        pre_body_elements: Vec::new(),
        body: docx4_model::Body {
            attrs: Vec::new(),
            blocks: std::mem::take(&mut cell.blocks),
            final_sect_pr: None,
        },
        post_body_elements: Vec::new(),
    };
    let res = op.apply_to_document(&mut temp_doc, None);
    cell.blocks = temp_doc.body.blocks;
    res
}

fn make_text_cell(text: &str, width: Option<i32>) -> TableCell {
    let mut para = Paragraph::default();
    if !text.is_empty() {
        para.inlines
            .push(InlineNode::Run(make_run(text, RunProps::default())));
    }
    para.recompute_summary_mask();
    TableCell {
        attrs: Vec::new(),
        tc_pr: None,
        width_twip: width.map(|x| mk_twip!(x)),
        shading_fill_hex: None,
        grid_span: 1,
        v_merge: None,
        v_align: CellVAlign::Top,
        blocks: vec![Block::Paragraph(para)],
    }
}

fn make_run(text: &str, props: RunProps) -> Run {
    Run {
        attrs: Vec::new(),
        props,
        items: vec![RunItem::Text(text.to_string())],
    }
}

fn run_visible_text(run: &Run) -> String {
    run.items
        .iter()
        .filter_map(|it| match it {
            RunItem::Text(t) => Some(t.as_str()),
            _ => None,
        })
        .collect()
}

fn clamp_char_boundary(s: &str, idx: usize) -> usize {
    let bytes = s.as_bytes();
    let mut pos = idx.min(bytes.len());
    while pos > 0 && pos < bytes.len() && (bytes[pos] & 0xC0) == 0x80 {
        pos -= 1;
    }
    pos
}
