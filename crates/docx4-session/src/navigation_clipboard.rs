// SPDX-License-Identifier: MIT OR Apache-2.0
//! Unicode-aware word/sentence/paragraph cursor & selection navigation,
//! multi-format session clipboard (plain + rich run fragments), and
//! `EditorSession` structural invariant validator.

use std::collections::VecDeque;

use docx4_layout::CaretAffinity;
use docx4_model::{
    Block, InlineNode, Paragraph, ParagraphProps, Run, RunItem, RunProps, Table, VMergeState,
    WordDocument,
};
use docx4_units::BlockSummaryMask;

use crate::transaction_log::{SessionError, StructuralDelta};
use crate::{CaretPos, EditorSession, ImeState, Selection};

/// Semantic navigation granularity for cursor movement and selection expansion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavUnit {
    Char,
    Word,
    Sentence,
    Paragraph,
    Document,
}

/// Direction of cursor or selection boundary movement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavDirection {
    Backward,
    Forward,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CharBoundaryClass {
    Whitespace,
    Word,
    Cjk,
    Punctuation,
}

fn classify_char(ch: char) -> CharBoundaryClass {
    if ch.is_whitespace() {
        CharBoundaryClass::Whitespace
    } else if ch.is_alphanumeric() || ch == '_' || ('\u{AC00}'..='\u{D7AF}').contains(&ch) {
        if ('\u{4E00}'..='\u{9FFF}').contains(&ch) || ('\u{3040}'..='\u{30FF}').contains(&ch) {
            CharBoundaryClass::Cjk
        } else {
            CharBoundaryClass::Word
        }
    } else {
        CharBoundaryClass::Punctuation
    }
}

/// Computes the next UTF-8 word boundary strictly after `utf8_offset`.
pub fn next_word_boundary(text: &str, utf8_offset: usize) -> usize {
    let start = clamp_utf8(text, utf8_offset);
    if start >= text.len() {
        return text.len();
    }
    let mut iter = text[start..].char_indices().peekable();
    let Some((_, first_ch)) = iter.next() else {
        return text.len();
    };
    let mut cls = classify_char(first_ch);
    while let Some(&(rel, ch)) = iter.peek() {
        let next_cls = classify_char(ch);
        if next_cls != cls {
            if cls == CharBoundaryClass::Whitespace {
                cls = next_cls;
                iter.next();
                continue;
            }
            return start + rel;
        }
        iter.next();
    }
    text.len()
}

/// Computes the previous UTF-8 word boundary strictly before `utf8_offset`.
pub fn prev_word_boundary(text: &str, utf8_offset: usize) -> usize {
    let end = clamp_utf8(text, utf8_offset);
    if end == 0 {
        return 0;
    }
    let prefix = &text[..end];
    let mut rev = prefix.char_indices().rev().peekable();
    while let Some(&(_, ch)) = rev.peek() {
        if classify_char(ch) == CharBoundaryClass::Whitespace {
            rev.next();
        } else {
            break;
        }
    }
    let Some((mut boundary, first_ch)) = rev.next() else {
        return 0;
    };
    let cls = classify_char(first_ch);
    for (idx, ch) in rev {
        if classify_char(ch) != cls {
            return boundary;
        }
        boundary = idx;
    }
    0
}

/// Returns the `(start_utf8, end_utf8)` span of the word containing `utf8_offset`.
pub fn word_range_at(text: &str, utf8_offset: usize) -> (usize, usize) {
    let pos = clamp_utf8(text, utf8_offset);
    if text.is_empty() {
        return (0, 0);
    }
    let probe = if pos == text.len() {
        text.char_indices().last().map(|(i, _)| i).unwrap_or(0)
    } else {
        pos
    };
    let Some(target_ch) = text[probe..].chars().next() else {
        return (pos, pos);
    };
    let cls = classify_char(target_ch);
    let mut start = probe;
    for (idx, ch) in text[..probe].char_indices().rev() {
        if classify_char(ch) != cls {
            break;
        }
        start = idx;
    }
    let mut end = probe + target_ch.len_utf8();
    for (rel, ch) in text[end..].char_indices() {
        if classify_char(ch) != cls {
            break;
        }
        end = probe + target_ch.len_utf8() + rel + ch.len_utf8();
    }
    (start, end)
}

/// Computes the next sentence boundary strictly after `utf8_offset`, skipping decimals.
pub fn next_sentence_boundary(text: &str, utf8_offset: usize) -> usize {
    let start = clamp_utf8(text, utf8_offset);
    if start >= text.len() {
        return text.len();
    }
    let mut chars = text[start..].char_indices().peekable();
    while let Some((rel, ch)) = chars.next() {
        if is_sentence_terminator(ch) && !is_decimal_dot(text, start + rel, ch) {
            let mut end = start + rel + ch.len_utf8();
            while let Some(&(nrel, nch)) = chars.peek() {
                if nch.is_whitespace() || matches!(nch, '"' | '\'' | ')' | ']' | '”' | '’') {
                    end = start + nrel + nch.len_utf8();
                    chars.next();
                } else {
                    break;
                }
            }
            return end;
        }
    }
    text.len()
}

/// Computes the start offset of the sentence preceding `utf8_offset`.
pub fn prev_sentence_boundary(text: &str, utf8_offset: usize) -> usize {
    let end = clamp_utf8(text, utf8_offset);
    if end == 0 {
        return 0;
    }
    let mut last_start = 0usize;
    let mut cursor = 0usize;
    while cursor < end {
        let next = next_sentence_boundary(text, cursor);
        if next >= end {
            return last_start;
        }
        last_start = next;
        if next <= cursor {
            break;
        }
        cursor = next;
    }
    last_start
}

/// Returns the `(start_utf8, end_utf8)` span of the sentence containing `utf8_offset`.
pub fn sentence_range_at(text: &str, utf8_offset: usize) -> (usize, usize) {
    let pos = clamp_utf8(text, utf8_offset);
    let mut cursor = 0usize;
    while cursor < text.len() {
        let next = next_sentence_boundary(text, cursor);
        if pos < next || next >= text.len() {
            return (cursor, next);
        }
        if next <= cursor {
            break;
        }
        cursor = next;
    }
    (0, text.len())
}

/// Normalizes a `Selection` into ordered `(start, end)` `CaretPos` endpoints.
pub fn normalized_selection_endpoints(sel: &Selection) -> (CaretPos, CaretPos) {
    match sel {
        Selection::Collapsed(c) => (c.clone(), c.clone()),
        Selection::TextRange { anchor, focus } => {
            if anchor.to_doc_pos() <= focus.to_doc_pos() {
                (anchor.clone(), focus.clone())
            } else {
                (focus.clone(), anchor.clone())
            }
        }
    }
}

/// Moves the caret (or extends selection when `extend == true`) by `(unit, dir)`.
pub fn move_selection_by(
    doc: &WordDocument,
    selection: &Selection,
    unit: NavUnit,
    dir: NavDirection,
    extend: bool,
) -> Selection {
    let cur = selection.caret().clone();
    let target = compute_nav_target(doc, &cur, unit, dir);
    if extend {
        let anchor = match selection {
            Selection::Collapsed(c) => c.clone(),
            Selection::TextRange { anchor, .. } => anchor.clone(),
        };
        Selection::TextRange {
            anchor,
            focus: target,
        }
    } else {
        Selection::Collapsed(target)
    }
}

fn compute_nav_target(
    doc: &WordDocument,
    cur: &CaretPos,
    unit: NavUnit,
    dir: NavDirection,
) -> CaretPos {
    if doc.body.blocks.is_empty() {
        return CaretPos {
            block_index: 0,
            utf8_offset: 0,
            affinity: CaretAffinity::Downstream,
        };
    }
    match unit {
        NavUnit::Document => match dir {
            NavDirection::Backward => CaretPos {
                block_index: 0,
                utf8_offset: 0,
                affinity: CaretAffinity::Downstream,
            },
            NavDirection::Forward => last_paragraph_end(doc),
        },
        NavUnit::Paragraph => move_by_paragraph(doc, cur, dir),
        NavUnit::Char => move_by_char(doc, cur, dir),
        NavUnit::Word => {
            move_within_or_cross_para(doc, cur, dir, next_word_boundary, prev_word_boundary)
        }
        NavUnit::Sentence => move_within_or_cross_para(
            doc,
            cur,
            dir,
            next_sentence_boundary,
            prev_sentence_boundary,
        ),
    }
}

fn move_by_paragraph(doc: &WordDocument, cur: &CaretPos, dir: NavDirection) -> CaretPos {
    let text = para_text(doc, cur.block_index);
    match dir {
        NavDirection::Backward => {
            if cur.utf8_offset > 0 {
                CaretPos {
                    block_index: cur.block_index,
                    utf8_offset: 0,
                    affinity: CaretAffinity::Downstream,
                }
            } else if let Some(prev_b) = prev_para_block(doc, cur.block_index) {
                CaretPos {
                    block_index: prev_b,
                    utf8_offset: 0,
                    affinity: CaretAffinity::Downstream,
                }
            } else {
                cur.clone()
            }
        }
        NavDirection::Forward => {
            if cur.utf8_offset < text.len() {
                CaretPos {
                    block_index: cur.block_index,
                    utf8_offset: text.len(),
                    affinity: CaretAffinity::Upstream,
                }
            } else if let Some(next_b) = next_para_block(doc, cur.block_index) {
                let nlen = para_text(doc, next_b).len();
                CaretPos {
                    block_index: next_b,
                    utf8_offset: nlen,
                    affinity: CaretAffinity::Upstream,
                }
            } else {
                cur.clone()
            }
        }
    }
}

fn move_by_char(doc: &WordDocument, cur: &CaretPos, dir: NavDirection) -> CaretPos {
    let text = para_text(doc, cur.block_index);
    let off = clamp_utf8(&text, cur.utf8_offset);
    match dir {
        NavDirection::Backward => {
            if off > 0 {
                let prev = text[..off]
                    .char_indices()
                    .last()
                    .map(|(i, _)| i)
                    .unwrap_or(0);
                CaretPos {
                    block_index: cur.block_index,
                    utf8_offset: prev,
                    affinity: CaretAffinity::Downstream,
                }
            } else if let Some(pb) = prev_para_block(doc, cur.block_index) {
                CaretPos {
                    block_index: pb,
                    utf8_offset: para_text(doc, pb).len(),
                    affinity: CaretAffinity::Upstream,
                }
            } else {
                cur.clone()
            }
        }
        NavDirection::Forward => {
            if off < text.len() {
                let ch_len = text[off..].chars().next().map(char::len_utf8).unwrap_or(0);
                CaretPos {
                    block_index: cur.block_index,
                    utf8_offset: off + ch_len,
                    affinity: CaretAffinity::Upstream,
                }
            } else if let Some(nb) = next_para_block(doc, cur.block_index) {
                CaretPos {
                    block_index: nb,
                    utf8_offset: 0,
                    affinity: CaretAffinity::Downstream,
                }
            } else {
                cur.clone()
            }
        }
    }
}

fn move_within_or_cross_para(
    doc: &WordDocument,
    cur: &CaretPos,
    dir: NavDirection,
    fwd_fn: fn(&str, usize) -> usize,
    bwd_fn: fn(&str, usize) -> usize,
) -> CaretPos {
    let text = para_text(doc, cur.block_index);
    match dir {
        NavDirection::Forward => {
            if cur.utf8_offset < text.len() {
                CaretPos {
                    block_index: cur.block_index,
                    utf8_offset: fwd_fn(&text, cur.utf8_offset),
                    affinity: CaretAffinity::Upstream,
                }
            } else if let Some(nb) = next_para_block(doc, cur.block_index) {
                CaretPos {
                    block_index: nb,
                    utf8_offset: 0,
                    affinity: CaretAffinity::Downstream,
                }
            } else {
                cur.clone()
            }
        }
        NavDirection::Backward => {
            if cur.utf8_offset > 0 {
                CaretPos {
                    block_index: cur.block_index,
                    utf8_offset: bwd_fn(&text, cur.utf8_offset),
                    affinity: CaretAffinity::Downstream,
                }
            } else if let Some(pb) = prev_para_block(doc, cur.block_index) {
                CaretPos {
                    block_index: pb,
                    utf8_offset: para_text(doc, pb).len(),
                    affinity: CaretAffinity::Upstream,
                }
            } else {
                cur.clone()
            }
        }
    }
}

/// Extracts plain text covered by `selection` (paragraphs separated by `\n`).
pub fn extract_selected_text(doc: &WordDocument, selection: &Selection) -> String {
    let (start, end) = normalized_selection_endpoints(selection);
    if start.to_doc_pos() == end.to_doc_pos() {
        return String::new();
    }
    let mut parts = Vec::new();
    for b_idx in start.block_index..=end.block_index.min(doc.body.blocks.len().saturating_sub(1)) {
        if let Some(Block::Paragraph(p)) = doc.body.blocks.get(b_idx) {
            let full = p.plain_text();
            let s = if b_idx == start.block_index {
                clamp_utf8(&full, start.utf8_offset)
            } else {
                0
            };
            let e = if b_idx == end.block_index {
                clamp_utf8(&full, end.utf8_offset)
            } else {
                full.len()
            };
            parts.push(full[s..e.max(s)].to_string());
        }
    }
    parts.join("\n")
}

/// Formatting mode used when pasting a multi-format `ClipboardFragment`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasteMode {
    KeepSourceFormatting,
    MatchDestinationFormatting,
    PlainTextOnly,
}

/// Rich block payload stored inside a `ClipboardFragment`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(clippy::large_enum_variant)]
pub enum RichClipboardBlock {
    Paragraph {
        props: ParagraphProps,
        runs: Vec<Run>,
    },
    Table(Table),
}

/// Multi-format session clipboard entry holding both plain text and rich run/block slices.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ClipboardFragment {
    pub plain_text: String,
    pub blocks: Vec<RichClipboardBlock>,
    pub source_author: String,
}

impl ClipboardFragment {
    /// Returns `true` if the clipboard fragment holds no text or rich blocks.
    pub fn is_empty(&self) -> bool {
        self.plain_text.is_empty() && self.blocks.is_empty()
    }
}

/// Bounded multi-entry clipboard history ring attached to `EditorSession`.
#[derive(Debug, Clone)]
pub struct ClipboardRing {
    entries: VecDeque<ClipboardFragment>,
    max_entries: usize,
}

impl Default for ClipboardRing {
    fn default() -> Self {
        Self::new(16)
    }
}

impl ClipboardRing {
    /// Creates a clipboard history ring retaining at most `max_entries` items.
    pub fn new(max_entries: usize) -> Self {
        Self {
            entries: VecDeque::new(),
            max_entries: max_entries.max(1),
        }
    }

    /// Pushes a non-empty fragment to the front of the clipboard ring.
    pub fn push(&mut self, fragment: ClipboardFragment) {
        if fragment.is_empty() {
            return;
        }
        if self.entries.len() >= self.max_entries {
            self.entries.pop_back();
        }
        self.entries.push_front(fragment);
    }

    /// Returns the most recently copied fragment.
    pub fn latest(&self) -> Option<&ClipboardFragment> {
        self.entries.front()
    }

    /// Returns the fragment at ring index `idx` (0 = most recent).
    pub fn get(&self, idx: usize) -> Option<&ClipboardFragment> {
        self.entries.get(idx)
    }

    /// Returns the number of stored clipboard entries.
    #[inline]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns `true` when no clipboard entries are stored.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Copies the selected document range into a multi-format `ClipboardFragment`
/// preserving run-level formatting on exact UTF-8 character boundaries.
pub fn copy_selection_to_fragment(
    doc: &WordDocument,
    selection: &Selection,
    author: &str,
) -> ClipboardFragment {
    let (start, end) = normalized_selection_endpoints(selection);
    if start.to_doc_pos() == end.to_doc_pos() || doc.body.blocks.is_empty() {
        return ClipboardFragment::default();
    }
    let last_b = end.block_index.min(doc.body.blocks.len() - 1);
    let mut blocks = Vec::new();
    let mut plain_parts = Vec::new();
    if let Some(slice) = doc.body.blocks.get(start.block_index..=last_b) {
        for (offset, blk) in slice.iter().enumerate() {
            let b_idx = start.block_index + offset;
            match blk {
                Block::Paragraph(p) => {
                    let full = p.plain_text();
                    let s = if b_idx == start.block_index {
                        clamp_utf8(&full, start.utf8_offset)
                    } else {
                        0
                    };
                    let e = if b_idx == end.block_index {
                        clamp_utf8(&full, end.utf8_offset)
                    } else {
                        full.len()
                    };
                    plain_parts.push(full[s..e.max(s)].to_string());
                    blocks.push(RichClipboardBlock::Paragraph {
                        props: p.props.clone(),
                        runs: slice_paragraph_runs(p, s, e.max(s)),
                    });
                }
                Block::Table(t) => {
                    blocks.push(RichClipboardBlock::Table(t.clone()));
                    plain_parts.push("[Table]".to_string());
                }
                Block::Sdt(sdt) => {
                    let t = sdt.plain_text();
                    if !t.is_empty() {
                        plain_parts.push(t);
                    }
                }
                Block::Opaque(_) => {}
            }
        }
    }
    ClipboardFragment {
        plain_text: plain_parts.join("\n"),
        blocks,
        source_author: author.to_string(),
    }
}

/// Builds invertible `StructuralDelta`s to paste `fragment` at `caret` in `mode`.
pub fn build_paste_deltas(
    doc: &WordDocument,
    caret: &CaretPos,
    fragment: &ClipboardFragment,
    mode: PasteMode,
) -> Result<(Vec<StructuralDelta>, CaretPos), SessionError> {
    if fragment.is_empty() {
        return Err(SessionError::EmptyOperation);
    }
    let Some(Block::Paragraph(target_p)) = doc.body.blocks.get(caret.block_index) else {
        return Err(SessionError::NotAParagraph(caret.block_index));
    };
    let dest_props = first_run_props_or_default(target_p);
    let mut deltas = Vec::new();
    let mut cur_block = caret.block_index;
    let mut cur_off = clamp_utf8(&target_p.plain_text(), caret.utf8_offset);
    if mode == PasteMode::PlainTextOnly || fragment.blocks.is_empty() {
        paste_plain_lines(
            &fragment.plain_text,
            &dest_props,
            &mut cur_block,
            &mut cur_off,
            &mut deltas,
        );
    } else {
        paste_rich_blocks(
            &fragment.blocks,
            mode,
            &dest_props,
            &mut cur_block,
            &mut cur_off,
            &mut deltas,
        );
    }
    Ok((
        deltas,
        CaretPos {
            block_index: cur_block,
            utf8_offset: cur_off,
            affinity: CaretAffinity::Upstream,
        },
    ))
}

fn paste_plain_lines(
    plain: &str,
    dest_props: &RunProps,
    cur_block: &mut usize,
    cur_off: &mut usize,
    deltas: &mut Vec<StructuralDelta>,
) {
    for (idx, line) in plain.split('\n').enumerate() {
        if idx > 0 {
            deltas.push(StructuralDelta::SplitParagraph {
                block_index: *cur_block,
                utf8_offset: *cur_off,
                right_props: ParagraphProps::default(),
            });
            *cur_block += 1;
            *cur_off = 0;
        }
        if !line.is_empty() {
            deltas.push(StructuralDelta::InsertText {
                block_index: *cur_block,
                utf8_offset: *cur_off,
                text: line.to_string(),
                run_props: dest_props.clone(),
            });
            *cur_off += line.len();
        }
    }
}

fn paste_rich_blocks(
    blocks: &[RichClipboardBlock],
    mode: PasteMode,
    dest_props: &RunProps,
    cur_block: &mut usize,
    cur_off: &mut usize,
    deltas: &mut Vec<StructuralDelta>,
) {
    for (idx, blk) in blocks.iter().enumerate() {
        match blk {
            RichClipboardBlock::Paragraph { props, runs } => {
                if idx > 0 {
                    deltas.push(StructuralDelta::SplitParagraph {
                        block_index: *cur_block,
                        utf8_offset: *cur_off,
                        right_props: props.clone(),
                    });
                    *cur_block += 1;
                    *cur_off = 0;
                }
                emit_rich_run_inserts(runs, mode, dest_props, *cur_block, cur_off, deltas);
            }
            RichClipboardBlock::Table(tbl) => {
                *cur_block += 1;
                *cur_off = 0;
                deltas.push(StructuralDelta::InsertBlock {
                    index: *cur_block,
                    block: Block::Table(tbl.clone()),
                });
            }
        }
    }
}

fn emit_rich_run_inserts(
    runs: &[Run],
    mode: PasteMode,
    dest_props: &RunProps,
    cur_block: usize,
    cur_off: &mut usize,
    deltas: &mut Vec<StructuralDelta>,
) {
    for run in runs {
        let txt = extract_run_text(run);
        if txt.is_empty() {
            continue;
        }
        let rpr = match mode {
            PasteMode::KeepSourceFormatting => run.props.clone(),
            PasteMode::MatchDestinationFormatting | PasteMode::PlainTextOnly => dest_props.clone(),
        };
        deltas.push(StructuralDelta::InsertText {
            block_index: cur_block,
            utf8_offset: *cur_off,
            text: txt.clone(),
            run_props: rpr,
        });
        *cur_off += txt.len();
    }
}

/// Severity of an invariant violation discovered by `SessionInvariantValidator`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvariantSeverity {
    Error,
    Warning,
}

/// Structured invariant violation report item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvariantViolation {
    pub severity: InvariantSeverity,
    pub code: &'static str,
    pub block_index: Option<usize>,
    pub message: String,
}

/// Aggregate result of validating an `EditorSession` or `WordDocument`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SessionValidationReport {
    pub violations: Vec<InvariantViolation>,
}

impl SessionValidationReport {
    /// Returns `true` when zero `Error`-level invariant violations were found.
    pub fn is_valid(&self) -> bool {
        !self
            .violations
            .iter()
            .any(|v| v.severity == InvariantSeverity::Error)
    }

    /// Returns the number of error-severity violations.
    pub fn error_count(&self) -> usize {
        self.violations
            .iter()
            .filter(|v| v.severity == InvariantSeverity::Error)
            .count()
    }
}

/// Validates structural invariants across `EditorSession` and its `WordDocument`.
pub struct SessionInvariantValidator;

impl SessionInvariantValidator {
    /// Validates caret/selection UTF-8 bounds, IME anchor, document masks, tables, and revisions.
    pub fn validate_session(session: &EditorSession) -> SessionValidationReport {
        let mut report = Self::validate_document(&session.doc);
        validate_caret(
            &session.doc,
            session.selection.caret(),
            "CARET_BOUNDS",
            &mut report,
        );
        if let Selection::TextRange { anchor, .. } = &session.selection {
            validate_caret(&session.doc, anchor, "SELECTION_ANCHOR", &mut report);
        }
        if let ImeState::Composing {
            anchor,
            preedit_utf8,
            ..
        } = &session.ime
        {
            validate_caret(&session.doc, anchor, "IME_ANCHOR", &mut report);
            if preedit_utf8.is_empty() {
                report.violations.push(InvariantViolation {
                    severity: InvariantSeverity::Warning,
                    code: "IME_EMPTY_PREEDIT",
                    block_index: Some(anchor.block_index),
                    message: "IME is Composing with empty preedit_utf8".to_string(),
                });
            }
        }
        report
    }

    /// Validates document block structure, summary masks, tables, and revision nodes.
    pub(crate) fn validate_document(doc: &WordDocument) -> SessionValidationReport {
        let mut report = SessionValidationReport::default();
        for (idx, block) in doc.body.blocks.iter().enumerate() {
            match block {
                Block::Paragraph(p) => validate_paragraph(idx, p, &mut report),
                Block::Table(t) => validate_table(idx, t, &mut report),
                Block::Sdt(s) => {
                    for cb in &s.blocks {
                        match cb {
                            Block::Paragraph(p) => validate_paragraph(idx, p, &mut report),
                            Block::Table(t) => validate_table(idx, t, &mut report),
                            _ => {}
                        }
                    }
                }
                Block::Opaque(_) => {}
            }
        }
        report
    }
}

fn validate_caret(
    doc: &WordDocument,
    caret: &CaretPos,
    code: &'static str,
    report: &mut SessionValidationReport,
) {
    if doc.body.blocks.is_empty() && caret.block_index == 0 && caret.utf8_offset == 0 {
        return;
    }
    let Some(Block::Paragraph(p)) = doc.body.blocks.get(caret.block_index) else {
        report.violations.push(InvariantViolation {
            severity: InvariantSeverity::Error,
            code,
            block_index: Some(caret.block_index),
            message: format!(
                "caret targets missing or non-paragraph block {}",
                caret.block_index
            ),
        });
        return;
    };
    let text = p.plain_text();
    if caret.utf8_offset > text.len() || !text.is_char_boundary(caret.utf8_offset) {
        report.violations.push(InvariantViolation {
            severity: InvariantSeverity::Error,
            code,
            block_index: Some(caret.block_index),
            message: format!(
                "caret offset {} invalid for text len {}",
                caret.utf8_offset,
                text.len()
            ),
        });
    }
}

fn validate_paragraph(idx: usize, p: &Paragraph, report: &mut SessionValidationReport) {
    let mut has_ins = false;
    let mut has_del = false;
    for node in &p.inlines {
        match node {
            InlineNode::Inserted { meta, runs, .. } => {
                has_ins = true;
                if meta.id.is_empty() || runs.is_empty() {
                    report.violations.push(InvariantViolation {
                        severity: InvariantSeverity::Error,
                        code: "REV_INVALID_INS",
                        block_index: Some(idx),
                        message: "Inserted revision node has empty id or no runs".to_string(),
                    });
                }
            }
            InlineNode::Deleted { meta, runs, .. } => {
                has_del = true;
                if meta.id.is_empty() || runs.is_empty() {
                    report.violations.push(InvariantViolation {
                        severity: InvariantSeverity::Error,
                        code: "REV_INVALID_DEL",
                        block_index: Some(idx),
                        message: "Deleted revision node has empty id or no runs".to_string(),
                    });
                }
            }
            _ => {}
        }
    }
    if (has_ins && (p.summary_mask.flags() & BlockSummaryMask::HAS_INS) == 0)
        || (has_del && (p.summary_mask.flags() & BlockSummaryMask::HAS_DEL) == 0)
    {
        report.violations.push(InvariantViolation {
            severity: InvariantSeverity::Error,
            code: "STALE_SUMMARY_MASK",
            block_index: Some(idx),
            message: "paragraph summary_mask is stale relative to tracked-change nodes".to_string(),
        });
    }
}

fn validate_table(idx: usize, t: &Table, report: &mut SessionValidationReport) {
    for (r_idx, row) in t.rows.iter().enumerate() {
        for (c_idx, cell) in row.cells.iter().enumerate() {
            if cell.blocks.is_empty() {
                report.violations.push(InvariantViolation {
                    severity: InvariantSeverity::Error,
                    code: "TABLE_EMPTY_CELL",
                    block_index: Some(idx),
                    message: format!(
                        "table cell ({}, {}) has zero blocks (invalid OOXML)",
                        r_idx, c_idx
                    ),
                });
            }
            if cell.v_merge == Some(VMergeState::Continue) && r_idx == 0 {
                report.violations.push(InvariantViolation {
                    severity: InvariantSeverity::Error,
                    code: "TABLE_ORPHAN_VMERGE",
                    block_index: Some(idx),
                    message: format!(
                        "first-row table cell (0, {}) has orphan vMerge Continue",
                        c_idx
                    ),
                });
            }
        }
    }
}

fn slice_paragraph_runs(p: &Paragraph, start: usize, end: usize) -> Vec<Run> {
    let mut cursor = 0usize;
    let mut out = Vec::new();
    for node in &p.inlines {
        if let InlineNode::Run(r) = node {
            let txt = extract_run_text(r);
            let seg_end = cursor + txt.len();
            if seg_end > start && cursor < end {
                let ls = clamp_utf8(&txt, start.saturating_sub(cursor));
                let le = clamp_utf8(&txt, end.saturating_sub(cursor)).max(ls);
                if ls < le {
                    out.push(Run {
                        attrs: r.attrs.clone(),
                        props: r.props.clone(),
                        items: vec![RunItem::Text(txt[ls..le].to_string())],
                    });
                }
            }
            cursor = seg_end;
        }
    }
    out
}

fn extract_run_text(run: &Run) -> String {
    run.items
        .iter()
        .filter_map(|it| match it {
            RunItem::Text(t) => Some(t.as_str()),
            _ => None,
        })
        .collect()
}

fn first_run_props_or_default(p: &Paragraph) -> RunProps {
    p.inlines
        .iter()
        .find_map(|n| match n {
            InlineNode::Run(r) => Some(r.props.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

fn para_text(doc: &WordDocument, block_idx: usize) -> String {
    match doc.body.blocks.get(block_idx) {
        Some(Block::Paragraph(p)) => p.plain_text(),
        _ => String::new(),
    }
}

fn prev_para_block(doc: &WordDocument, from: usize) -> Option<usize> {
    (0..from)
        .rev()
        .find(|&i| matches!(doc.body.blocks.get(i), Some(Block::Paragraph(_))))
}

fn next_para_block(doc: &WordDocument, from: usize) -> Option<usize> {
    ((from + 1)..doc.body.blocks.len())
        .find(|&i| matches!(doc.body.blocks.get(i), Some(Block::Paragraph(_))))
}

fn last_paragraph_end(doc: &WordDocument) -> CaretPos {
    for (i, blk) in doc.body.blocks.iter().enumerate().rev() {
        if let Block::Paragraph(p) = blk {
            return CaretPos {
                block_index: i,
                utf8_offset: p.plain_text().len(),
                affinity: CaretAffinity::Upstream,
            };
        }
    }
    CaretPos {
        block_index: 0,
        utf8_offset: 0,
        affinity: CaretAffinity::Downstream,
    }
}

fn is_sentence_terminator(ch: char) -> bool {
    matches!(ch, '.' | '!' | '?' | '。' | '！' | '？')
}

fn is_decimal_dot(text: &str, dot_idx: usize, ch: char) -> bool {
    if ch != '.' {
        return false;
    }
    let prev_digit = text[..dot_idx]
        .chars()
        .last()
        .map(|c| c.is_ascii_digit())
        .unwrap_or(false);
    let next_digit = text[dot_idx + 1..]
        .chars()
        .next()
        .map(|c| c.is_ascii_digit())
        .unwrap_or(false);
    prev_digit && next_digit
}

fn clamp_utf8(s: &str, idx: usize) -> usize {
    let bytes = s.as_bytes();
    let mut pos = idx.min(bytes.len());
    while pos > 0 && pos < bytes.len() && (bytes[pos] & 0xC0) == 0x80 {
        pos -= 1;
    }
    pos
}
