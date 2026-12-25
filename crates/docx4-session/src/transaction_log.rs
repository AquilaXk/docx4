// SPDX-License-Identifier: MIT OR Apache-2.0
//! Structural transaction log supporting atomic compound transactions, exact
//! structural inverse undo/redo deltas, named savepoints with partial rollback,
//! adjacent typing coalescing, and bounded memory-budget history compaction.

use std::collections::{BTreeMap, VecDeque};
use std::fmt;

use docx4_model::{
    Block, InlineNode, Paragraph, ParagraphProps, Run, RunItem, RunProps, Table, TableCell,
    TableRow, WordDocument,
};
use docx4_units::Twip;

/// Error returned by structural transaction, clipboard, or revision operations.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum SessionError {
    BlockOutOfBounds(usize),
    NotAParagraph(usize),
    NotATable(usize),
    InvalidUtf8Boundary { block: usize, offset: usize },
    InvalidRange { start: usize, end: usize },
    TableIndexOutOfBounds { row: usize, col: usize },
    NoOpenTransaction,
    TransactionAlreadyOpen,
    SavepointNotFound(SavepointId),
    EmptyOperation,
}

impl fmt::Display for SessionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BlockOutOfBounds(i) => write!(f, "block index {} out of bounds", i),
            Self::NotAParagraph(i) => write!(f, "block {} is not a paragraph", i),
            Self::NotATable(i) => write!(f, "block {} is not a table", i),
            Self::InvalidUtf8Boundary { block, offset } => {
                write!(
                    f,
                    "offset {} in block {} is not a UTF-8 boundary",
                    offset, block
                )
            }
            Self::InvalidRange { start, end } => write!(f, "invalid byte range {}..{}", start, end),
            Self::TableIndexOutOfBounds { row, col } => {
                write!(f, "table coordinate ({}, {}) out of bounds", row, col)
            }
            Self::NoOpenTransaction => write!(f, "no open transaction"),
            Self::TransactionAlreadyOpen => write!(f, "transaction is already open"),
            Self::SavepointNotFound(id) => write!(f, "savepoint {} not found", id.0),
            Self::EmptyOperation => write!(f, "empty structural operation"),
        }
    }
}

impl std::error::Error for SessionError {}

/// Unique monotonic identifier for a committed `TransactionGroup`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TransactionId(pub u64);

/// Unique identifier for a named savepoint within an open or committed history.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SavepointId(pub u64);

/// Exact invertible structural document mutation.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(clippy::large_enum_variant)]
pub enum StructuralDelta {
    InsertText {
        block_index: usize,
        utf8_offset: usize,
        text: String,
        run_props: RunProps,
    },
    DeleteText {
        block_index: usize,
        utf8_offset: usize,
        deleted_text: String,
        run_props: RunProps,
    },
    SplitParagraph {
        block_index: usize,
        utf8_offset: usize,
        right_props: ParagraphProps,
    },
    MergeParagraph {
        block_index: usize,
        split_offset: usize,
        right_props: ParagraphProps,
    },
    FormatRuns {
        block_index: usize,
        before_inlines: Vec<InlineNode>,
        after_inlines: Vec<InlineNode>,
    },
    ParagraphPropsDelta {
        block_index: usize,
        before: ParagraphProps,
        after: ParagraphProps,
    },
    InsertBlock {
        index: usize,
        block: Block,
    },
    DeleteBlock {
        index: usize,
        block: Block,
    },
    MoveBlock {
        from_index: usize,
        to_index: usize,
    },
    TableInsertRow {
        block_index: usize,
        row_index: usize,
        row: TableRow,
    },
    TableDeleteRow {
        block_index: usize,
        row_index: usize,
        row: TableRow,
    },
    TableInsertCol {
        block_index: usize,
        col_index: usize,
        col_width: Twip,
        cells: Vec<TableCell>,
    },
    TableDeleteCol {
        block_index: usize,
        col_index: usize,
        col_width: Twip,
        cells: Vec<TableCell>,
    },
    TableCellMutation {
        block_index: usize,
        row_index: usize,
        col_index: usize,
        before: TableCell,
        after: TableCell,
    },
}

impl StructuralDelta {
    /// Computes the exact algebraic inverse delta restoring the prior document state.
    pub fn inverse(&self) -> Self {
        match self {
            Self::InsertText {
                block_index,
                utf8_offset,
                text,
                run_props,
            } => Self::DeleteText {
                block_index: *block_index,
                utf8_offset: *utf8_offset,
                deleted_text: text.clone(),
                run_props: run_props.clone(),
            },
            Self::DeleteText {
                block_index,
                utf8_offset,
                deleted_text,
                run_props,
            } => Self::InsertText {
                block_index: *block_index,
                utf8_offset: *utf8_offset,
                text: deleted_text.clone(),
                run_props: run_props.clone(),
            },
            Self::SplitParagraph {
                block_index,
                utf8_offset,
                right_props,
            } => Self::MergeParagraph {
                block_index: *block_index,
                split_offset: *utf8_offset,
                right_props: right_props.clone(),
            },
            Self::MergeParagraph {
                block_index,
                split_offset,
                right_props,
            } => Self::SplitParagraph {
                block_index: *block_index,
                utf8_offset: *split_offset,
                right_props: right_props.clone(),
            },
            Self::FormatRuns {
                block_index,
                before_inlines,
                after_inlines,
            } => Self::FormatRuns {
                block_index: *block_index,
                before_inlines: after_inlines.clone(),
                after_inlines: before_inlines.clone(),
            },
            Self::ParagraphPropsDelta {
                block_index,
                before,
                after,
            } => Self::ParagraphPropsDelta {
                block_index: *block_index,
                before: after.clone(),
                after: before.clone(),
            },
            Self::InsertBlock { index, block } => Self::DeleteBlock {
                index: *index,
                block: block.clone(),
            },
            Self::DeleteBlock { index, block } => Self::InsertBlock {
                index: *index,
                block: block.clone(),
            },
            Self::MoveBlock {
                from_index,
                to_index,
            } => Self::MoveBlock {
                from_index: *to_index,
                to_index: *from_index,
            },
            _ => self.inverse_table_delta(),
        }
    }

    fn inverse_table_delta(&self) -> Self {
        match self {
            Self::TableInsertRow {
                block_index,
                row_index,
                row,
            } => Self::TableDeleteRow {
                block_index: *block_index,
                row_index: *row_index,
                row: row.clone(),
            },
            Self::TableDeleteRow {
                block_index,
                row_index,
                row,
            } => Self::TableInsertRow {
                block_index: *block_index,
                row_index: *row_index,
                row: row.clone(),
            },
            Self::TableInsertCol {
                block_index,
                col_index,
                col_width,
                cells,
            } => Self::TableDeleteCol {
                block_index: *block_index,
                col_index: *col_index,
                col_width: *col_width,
                cells: cells.clone(),
            },
            Self::TableDeleteCol {
                block_index,
                col_index,
                col_width,
                cells,
            } => Self::TableInsertCol {
                block_index: *block_index,
                col_index: *col_index,
                col_width: *col_width,
                cells: cells.clone(),
            },
            Self::TableCellMutation {
                block_index,
                row_index,
                col_index,
                before,
                after,
            } => Self::TableCellMutation {
                block_index: *block_index,
                row_index: *row_index,
                col_index: *col_index,
                before: after.clone(),
                after: before.clone(),
            },
            other => other.clone(),
        }
    }

    /// Applies this delta to `doc`, maintaining `summary_mask` integrity.
    pub fn apply(&self, doc: &mut WordDocument) -> Result<(), SessionError> {
        match self {
            Self::InsertText {
                block_index,
                utf8_offset,
                text,
                run_props,
            } => apply_insert_text(doc, *block_index, *utf8_offset, text, run_props),
            Self::DeleteText {
                block_index,
                utf8_offset,
                deleted_text,
                ..
            } => apply_delete_text(doc, *block_index, *utf8_offset, deleted_text.len()),
            Self::SplitParagraph {
                block_index,
                utf8_offset,
                right_props,
            } => apply_split_paragraph(doc, *block_index, *utf8_offset, right_props),
            Self::MergeParagraph { block_index, .. } => apply_merge_paragraph(doc, *block_index),
            Self::FormatRuns {
                block_index,
                after_inlines,
                ..
            } => {
                let p = get_para_mut(doc, *block_index)?;
                p.inlines = after_inlines.clone();
                p.recompute_summary_mask();
                Ok(())
            }
            Self::ParagraphPropsDelta {
                block_index, after, ..
            } => {
                let p = get_para_mut(doc, *block_index)?;
                p.props = after.clone();
                p.recompute_summary_mask();
                Ok(())
            }
            Self::InsertBlock { index, block } => {
                let pos = (*index).min(doc.body.blocks.len());
                doc.body.blocks.insert(pos, block.clone());
                Ok(())
            }
            Self::DeleteBlock { index, .. } => {
                if *index >= doc.body.blocks.len() {
                    return Err(SessionError::BlockOutOfBounds(*index));
                }
                doc.body.blocks.remove(*index);
                Ok(())
            }
            Self::MoveBlock {
                from_index,
                to_index,
            } => apply_move_block(doc, *from_index, *to_index),
            _ => self.apply_table_delta(doc),
        }
    }

    fn apply_table_delta(&self, doc: &mut WordDocument) -> Result<(), SessionError> {
        match self {
            Self::TableInsertRow {
                block_index,
                row_index,
                row,
            } => {
                let t = get_table_mut(doc, *block_index)?;
                let pos = (*row_index).min(t.rows.len());
                t.rows.insert(pos, row.clone());
                t.recompute_summary_mask();
                Ok(())
            }
            Self::TableDeleteRow {
                block_index,
                row_index,
                ..
            } => {
                let t = get_table_mut(doc, *block_index)?;
                if *row_index >= t.rows.len() {
                    return Err(SessionError::TableIndexOutOfBounds {
                        row: *row_index,
                        col: 0,
                    });
                }
                t.rows.remove(*row_index);
                t.recompute_summary_mask();
                Ok(())
            }
            Self::TableInsertCol {
                block_index,
                col_index,
                col_width,
                cells,
            } => apply_table_insert_col(doc, *block_index, *col_index, *col_width, cells),
            Self::TableDeleteCol {
                block_index,
                col_index,
                ..
            } => apply_table_delete_col(doc, *block_index, *col_index),
            Self::TableCellMutation {
                block_index,
                row_index,
                col_index,
                after,
                ..
            } => {
                let t = get_table_mut(doc, *block_index)?;
                let cell = t
                    .rows
                    .get_mut(*row_index)
                    .and_then(|r| r.cells.get_mut(*col_index))
                    .ok_or(SessionError::TableIndexOutOfBounds {
                        row: *row_index,
                        col: *col_index,
                    })?;
                *cell = after.clone();
                t.recompute_summary_mask();
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// Estimates heap memory footprint in bytes for bounded memory-budget compaction.
    pub fn estimated_bytes(&self) -> usize {
        match self {
            Self::InsertText { text, .. } => 96 + text.len(),
            Self::DeleteText { deleted_text, .. } => 96 + deleted_text.len(),
            Self::SplitParagraph { .. } | Self::MergeParagraph { .. } => 160,
            Self::FormatRuns {
                before_inlines,
                after_inlines,
                ..
            } => {
                128 + estimate_inlines_bytes(before_inlines) + estimate_inlines_bytes(after_inlines)
            }
            Self::ParagraphPropsDelta { .. } => 256,
            Self::InsertBlock { block, .. } | Self::DeleteBlock { block, .. } => {
                128 + estimate_block_bytes(block)
            }
            Self::MoveBlock { .. } => 48,
            Self::TableInsertRow { row, .. } | Self::TableDeleteRow { row, .. } => {
                128 + row.cells.iter().map(estimate_cell_bytes).sum::<usize>()
            }
            Self::TableInsertCol { cells, .. } | Self::TableDeleteCol { cells, .. } => {
                128 + cells.iter().map(estimate_cell_bytes).sum::<usize>()
            }
            Self::TableCellMutation { before, after, .. } => {
                128 + estimate_cell_bytes(before) + estimate_cell_bytes(after)
            }
        }
    }

    /// Attempts to coalesce adjacent typing inserts or contiguous backspaces into one delta.
    pub(crate) fn try_coalesce(&self, next: &Self) -> Option<Self> {
        match (self, next) {
            (
                Self::InsertText {
                    block_index: b1,
                    utf8_offset: o1,
                    text: t1,
                    run_props: r1,
                },
                Self::InsertText {
                    block_index: b2,
                    utf8_offset: o2,
                    text: t2,
                    run_props: r2,
                },
            ) if b1 == b2
                && r1 == r2
                && *o2 == o1 + t1.len()
                && !t1.ends_with('\n')
                && !t2.contains('\n')
                && !(t1.ends_with(' ') && !t2.starts_with(' ')) =>
            {
                let mut combined = String::with_capacity(t1.len() + t2.len());
                combined.push_str(t1);
                combined.push_str(t2);
                Some(Self::InsertText {
                    block_index: *b1,
                    utf8_offset: *o1,
                    text: combined,
                    run_props: r1.clone(),
                })
            }
            (
                Self::DeleteText {
                    block_index: b1,
                    utf8_offset: o1,
                    deleted_text: d1,
                    run_props: r1,
                },
                Self::DeleteText {
                    block_index: b2,
                    utf8_offset: o2,
                    deleted_text: d2,
                    run_props: r2,
                },
            ) if b1 == b2 && r1 == r2 && *o2 + d2.len() == *o1 => {
                let mut combined = String::with_capacity(d2.len() + d1.len());
                combined.push_str(d2);
                combined.push_str(d1);
                Some(Self::DeleteText {
                    block_index: *b1,
                    utf8_offset: *o2,
                    deleted_text: combined,
                    run_props: r1.clone(),
                })
            }
            _ => None,
        }
    }
}

/// Atomic group of structural deltas committed as a single undo/redo unit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransactionGroup {
    pub id: TransactionId,
    pub label: String,
    pub author: String,
    pub timestamp_ms: u64,
    pub deltas: Vec<StructuralDelta>,
    pub estimated_bytes: usize,
    pub allow_coalesce: bool,
}

impl TransactionGroup {
    /// Applies every delta in this transaction group in forward order.
    pub(crate) fn apply_forward(&self, doc: &mut WordDocument) -> Result<(), SessionError> {
        for (idx, delta) in self.deltas.iter().enumerate() {
            if let Err(err) = delta.apply(doc) {
                for prev in self.deltas[..idx].iter().rev() {
                    if prev.inverse().apply(doc).is_err() {
                        break;
                    }
                }
                return Err(err);
            }
        }
        Ok(())
    }

    /// Reverses every delta in this transaction group in reverse order.
    pub(crate) fn apply_inverse(&self, doc: &mut WordDocument) -> Result<(), SessionError> {
        for delta in self.deltas.iter().rev() {
            delta.inverse().apply(doc)?;
        }
        Ok(())
    }
}

/// Memory and coalescing budget policy for `TransactionLog`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CompactionPolicy {
    pub max_memory_bytes: usize,
    pub max_transactions: usize,
    pub coalesce_window_ms: u64,
}

impl Default for CompactionPolicy {
    fn default() -> Self {
        Self {
            max_memory_bytes: 4 * 1024 * 1024,
            max_transactions: 1024,
            coalesce_window_ms: 1_500,
        }
    }
}

/// Metrics emitted by a bounded memory-budget compaction sweep.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CompactionStats {
    pub evicted_transactions: usize,
    pub freed_bytes: usize,
    pub remaining_transactions: usize,
    pub remaining_bytes: usize,
}

#[derive(Debug, Clone)]
struct OpenTransaction {
    label: String,
    author: String,
    timestamp_ms: u64,
    deltas: Vec<StructuralDelta>,
    savepoints: BTreeMap<SavepointId, (String, usize)>,
    allow_coalesce: bool,
}

#[derive(Debug, Clone)]
struct CommittedSavepoint {
    name: String,
    tx_index: usize,
}

/// Structural transaction log supporting atomic compound edits, named savepoints
/// with partial rollback, adjacent typing coalescing, and bounded history compaction.
#[derive(Debug, Clone)]
pub struct TransactionLog {
    policy: CompactionPolicy,
    undo_stack: VecDeque<TransactionGroup>,
    redo_stack: Vec<TransactionGroup>,
    open_tx: Option<OpenTransaction>,
    committed_savepoints: BTreeMap<SavepointId, CommittedSavepoint>,
    next_tx_id: u64,
    next_savepoint_id: u64,
    total_bytes: usize,
}

impl Default for TransactionLog {
    fn default() -> Self {
        Self::new(CompactionPolicy::default())
    }
}

impl TransactionLog {
    /// Creates a new transaction log governed by `policy`.
    pub fn new(policy: CompactionPolicy) -> Self {
        Self {
            policy,
            undo_stack: VecDeque::new(),
            redo_stack: Vec::new(),
            open_tx: None,
            committed_savepoints: BTreeMap::new(),
            next_tx_id: 1,
            next_savepoint_id: 1,
            total_bytes: 0,
        }
    }

    /// Returns the number of committed transactions available to undo.
    #[inline]
    pub fn undo_len(&self) -> usize {
        self.undo_stack.len()
    }

    /// Returns the number of undone transactions available to redo.
    #[inline]
    pub fn redo_len(&self) -> usize {
        self.redo_stack.len()
    }

    /// Returns the currently tracked memory footprint in bytes.
    #[inline]
    pub const fn estimated_memory_bytes(&self) -> usize {
        self.total_bytes
    }

    /// Returns `true` if a compound transaction is currently open.
    #[inline]
    pub const fn has_open_transaction(&self) -> bool {
        self.open_tx.is_some()
    }

    /// Returns the configured compaction policy.
    #[inline]
    pub const fn policy(&self) -> CompactionPolicy {
        self.policy
    }

    /// Opens a compound atomic transaction.
    pub fn begin_transaction(
        &mut self,
        label: impl Into<String>,
        author: impl Into<String>,
        timestamp_ms: u64,
        allow_coalesce: bool,
    ) -> Result<(), SessionError> {
        if self.open_tx.is_some() {
            return Err(SessionError::TransactionAlreadyOpen);
        }
        self.open_tx = Some(OpenTransaction {
            label: label.into(),
            author: author.into(),
            timestamp_ms,
            deltas: Vec::new(),
            savepoints: BTreeMap::new(),
            allow_coalesce,
        });
        Ok(())
    }

    /// Applies `delta` to `doc` and appends it to the currently open transaction.
    pub fn apply_and_record(
        &mut self,
        doc: &mut WordDocument,
        delta: StructuralDelta,
    ) -> Result<(), SessionError> {
        let Some(open) = self.open_tx.as_mut() else {
            return Err(SessionError::NoOpenTransaction);
        };
        delta.apply(doc)?;
        open.deltas.push(delta);
        Ok(())
    }

    /// Records an already-applied single delta as a standalone transaction with optional coalescing.
    pub fn record_standalone(
        &mut self,
        label: impl Into<String>,
        author: impl Into<String>,
        timestamp_ms: u64,
        delta: StructuralDelta,
        allow_coalesce: bool,
    ) -> TransactionId {
        self.redo_stack.clear();
        let author_s = author.into();
        if allow_coalesce {
            if let Some(id) = self.try_coalesce_into_latest(&author_s, timestamp_ms, &delta) {
                return id;
            }
        }
        let est = delta.estimated_bytes() + 64;
        let id = TransactionId(self.next_tx_id);
        self.next_tx_id += 1;
        let group = TransactionGroup {
            id,
            label: label.into(),
            author: author_s,
            timestamp_ms,
            deltas: vec![delta],
            estimated_bytes: est,
            allow_coalesce,
        };
        self.push_committed_group(group);
        id
    }

    /// Commits the open compound transaction, coalescing with the previous group when eligible.
    pub fn commit_transaction(&mut self) -> Result<Option<TransactionId>, SessionError> {
        let Some(open) = self.open_tx.take() else {
            return Err(SessionError::NoOpenTransaction);
        };
        if open.deltas.is_empty() {
            return Ok(None);
        }
        self.redo_stack.clear();
        if open.allow_coalesce && open.deltas.len() == 1 {
            if let Some(single) = open.deltas.first() {
                if let Some(id) =
                    self.try_coalesce_into_latest(&open.author, open.timestamp_ms, single)
                {
                    return Ok(Some(id));
                }
            }
        }
        let est = open
            .deltas
            .iter()
            .map(StructuralDelta::estimated_bytes)
            .sum::<usize>()
            + 64;
        let id = TransactionId(self.next_tx_id);
        self.next_tx_id += 1;
        let group = TransactionGroup {
            id,
            label: open.label,
            author: open.author,
            timestamp_ms: open.timestamp_ms,
            deltas: open.deltas,
            estimated_bytes: est,
            allow_coalesce: open.allow_coalesce,
        };
        self.push_committed_group(group);
        Ok(Some(id))
    }

    /// Aborts the open transaction and rolls back all recorded deltas in reverse order.
    pub fn abort_transaction(&mut self, doc: &mut WordDocument) -> Result<usize, SessionError> {
        let Some(open) = self.open_tx.take() else {
            return Err(SessionError::NoOpenTransaction);
        };
        let count = open.deltas.len();
        for delta in open.deltas.iter().rev() {
            delta.inverse().apply(doc)?;
        }
        Ok(count)
    }

    /// Creates a named savepoint inside the open transaction or at the current committed tip.
    pub fn create_savepoint(&mut self, name: impl Into<String>) -> SavepointId {
        let sp_id = SavepointId(self.next_savepoint_id);
        self.next_savepoint_id += 1;
        let label = name.into();
        if let Some(open) = self.open_tx.as_mut() {
            open.savepoints.insert(sp_id, (label, open.deltas.len()));
        } else {
            self.committed_savepoints.insert(
                sp_id,
                CommittedSavepoint {
                    name: label,
                    tx_index: self.undo_stack.len(),
                },
            );
        }
        sp_id
    }

    /// Rolls back either the open transaction or committed history to `sp_id`.
    pub fn rollback_to_savepoint(
        &mut self,
        sp_id: SavepointId,
        doc: &mut WordDocument,
    ) -> Result<usize, SessionError> {
        if let Some(open) = self.open_tx.as_mut() {
            if let Some(&(_, delta_idx)) = open.savepoints.get(&sp_id) {
                let mut rolled = 0usize;
                while open.deltas.len() > delta_idx {
                    if let Some(d) = open.deltas.pop() {
                        d.inverse().apply(doc)?;
                        rolled += 1;
                    }
                }
                open.savepoints.retain(|_, &mut (_, pos)| pos <= delta_idx);
                return Ok(rolled);
            }
        }
        let target_idx = self
            .committed_savepoints
            .get(&sp_id)
            .map(|sp| sp.tx_index)
            .ok_or(SessionError::SavepointNotFound(sp_id))?;
        let mut rolled = 0usize;
        if self.open_tx.is_some() {
            rolled += self.abort_transaction(doc)?;
        }
        while self.undo_stack.len() > target_idx {
            if let Some(group) = self.undo_stack.pop_back() {
                self.total_bytes = self.total_bytes.saturating_sub(group.estimated_bytes);
                group.apply_inverse(doc)?;
                rolled += group.deltas.len();
            }
        }
        self.redo_stack.clear();
        self.committed_savepoints
            .retain(|_, sp| sp.tx_index <= target_idx);
        Ok(rolled)
    }

    /// Undoes the most recent committed transaction atomically.
    pub fn undo(&mut self, doc: &mut WordDocument) -> Result<Option<TransactionId>, SessionError> {
        if self.open_tx.is_some() {
            return Err(SessionError::TransactionAlreadyOpen);
        }
        let Some(group) = self.undo_stack.pop_back() else {
            return Ok(None);
        };
        group.apply_inverse(doc)?;
        let id = group.id;
        self.redo_stack.push(group);
        Ok(Some(id))
    }

    /// Redoes the most recently undone transaction atomically.
    pub fn redo(&mut self, doc: &mut WordDocument) -> Result<Option<TransactionId>, SessionError> {
        if self.open_tx.is_some() {
            return Err(SessionError::TransactionAlreadyOpen);
        }
        let Some(group) = self.redo_stack.pop() else {
            return Ok(None);
        };
        group.apply_forward(doc)?;
        let id = group.id;
        self.undo_stack.push_back(group);
        Ok(Some(id))
    }

    /// Evicts oldest committed transactions until memory and count budgets are satisfied.
    pub(crate) fn compact_if_needed(&mut self) -> CompactionStats {
        let mut stats = CompactionStats::default();
        while (self.total_bytes > self.policy.max_memory_bytes
            || self.undo_stack.len() > self.policy.max_transactions)
            && self.undo_stack.len() > 1
        {
            if let Some(evicted) = self.undo_stack.pop_front() {
                self.total_bytes = self.total_bytes.saturating_sub(evicted.estimated_bytes);
                stats.evicted_transactions += 1;
                stats.freed_bytes += evicted.estimated_bytes;
                self.shift_savepoints_after_eviction();
            }
        }
        stats.remaining_transactions = self.undo_stack.len();
        stats.remaining_bytes = self.total_bytes;
        stats
    }

    /// Returns metadata of active committed savepoints `(SavepointId, name, tx_index)`.
    pub fn list_savepoints(&self) -> Vec<(SavepointId, &str, usize)> {
        self.committed_savepoints
            .iter()
            .map(|(&id, sp)| (id, sp.name.as_str(), sp.tx_index))
            .collect()
    }

    /// Returns a slice-like iterator over committed undo groups from oldest to newest.
    pub fn undo_groups(&self) -> impl Iterator<Item = &TransactionGroup> {
        self.undo_stack.iter()
    }

    fn push_committed_group(&mut self, group: TransactionGroup) {
        self.total_bytes = self.total_bytes.saturating_add(group.estimated_bytes);
        self.undo_stack.push_back(group);
        self.compact_if_needed();
    }

    fn try_coalesce_into_latest(
        &mut self,
        author: &str,
        timestamp_ms: u64,
        incoming: &StructuralDelta,
    ) -> Option<TransactionId> {
        let has_savepoint_at_tip = self
            .committed_savepoints
            .values()
            .any(|sp| sp.tx_index == self.undo_stack.len());
        if has_savepoint_at_tip {
            return None;
        }
        let last = self.undo_stack.back_mut()?;
        if !last.allow_coalesce || last.author != author || last.deltas.len() != 1 {
            return None;
        }
        if timestamp_ms.saturating_sub(last.timestamp_ms) > self.policy.coalesce_window_ms {
            return None;
        }
        let merged = last.deltas.first()?.try_coalesce(incoming)?;
        let old_bytes = last.estimated_bytes;
        let new_bytes = merged.estimated_bytes() + 64;
        last.deltas[0] = merged;
        last.timestamp_ms = timestamp_ms;
        last.estimated_bytes = new_bytes;
        self.total_bytes = self
            .total_bytes
            .saturating_sub(old_bytes)
            .saturating_add(new_bytes);
        Some(last.id)
    }

    fn shift_savepoints_after_eviction(&mut self) {
        self.committed_savepoints.retain(|_, sp| {
            if sp.tx_index == 0 {
                false
            } else {
                sp.tx_index -= 1;
                true
            }
        });
    }
}

fn get_para_mut(doc: &mut WordDocument, idx: usize) -> Result<&mut Paragraph, SessionError> {
    match doc.body.blocks.get_mut(idx) {
        Some(Block::Paragraph(p)) => Ok(p),
        Some(_) => Err(SessionError::NotAParagraph(idx)),
        None => Err(SessionError::BlockOutOfBounds(idx)),
    }
}

fn get_table_mut(doc: &mut WordDocument, idx: usize) -> Result<&mut Table, SessionError> {
    match doc.body.blocks.get_mut(idx) {
        Some(Block::Table(t)) => Ok(t),
        Some(_) => Err(SessionError::NotATable(idx)),
        None => Err(SessionError::BlockOutOfBounds(idx)),
    }
}

fn apply_insert_text(
    doc: &mut WordDocument,
    block_idx: usize,
    utf8_offset: usize,
    text: &str,
    run_props: &RunProps,
) -> Result<(), SessionError> {
    let p = get_para_mut(doc, block_idx)?;
    let full = p.plain_text();
    if utf8_offset > full.len() || !full.is_char_boundary(utf8_offset) {
        return Err(SessionError::InvalidUtf8Boundary {
            block: block_idx,
            offset: utf8_offset,
        });
    }
    let mut next = String::with_capacity(full.len() + text.len());
    next.push_str(&full[..utf8_offset]);
    next.push_str(text);
    next.push_str(&full[utf8_offset..]);
    replace_para_visible_text(p, &next, run_props);
    Ok(())
}

fn apply_delete_text(
    doc: &mut WordDocument,
    block_idx: usize,
    start: usize,
    len: usize,
) -> Result<(), SessionError> {
    let p = get_para_mut(doc, block_idx)?;
    let full = p.plain_text();
    let end = start.saturating_add(len);
    if end > full.len() || !full.is_char_boundary(start) || !full.is_char_boundary(end) {
        return Err(SessionError::InvalidRange { start, end });
    }
    let props = first_run_props(p);
    let mut next = String::with_capacity(full.len() - len);
    next.push_str(&full[..start]);
    next.push_str(&full[end..]);
    replace_para_visible_text(p, &next, &props);
    Ok(())
}

fn apply_split_paragraph(
    doc: &mut WordDocument,
    block_idx: usize,
    utf8_offset: usize,
    right_props: &ParagraphProps,
) -> Result<(), SessionError> {
    let p = get_para_mut(doc, block_idx)?;
    let full = p.plain_text();
    if utf8_offset > full.len() || !full.is_char_boundary(utf8_offset) {
        return Err(SessionError::InvalidUtf8Boundary {
            block: block_idx,
            offset: utf8_offset,
        });
    }
    let rpr = first_run_props(p);
    let left_text = full[..utf8_offset].to_string();
    let right_text = full[utf8_offset..].to_string();
    replace_para_visible_text(p, &left_text, &rpr);
    let mut right = Paragraph {
        attrs: p.attrs.clone(),
        props: right_props.clone(),
        inlines: Vec::new(),
        summary_mask: Default::default(),
        content_hash: 0,
    };
    replace_para_visible_text(&mut right, &right_text, &rpr);
    doc.body
        .blocks
        .insert(block_idx + 1, Block::Paragraph(right));
    Ok(())
}

fn apply_merge_paragraph(doc: &mut WordDocument, block_idx: usize) -> Result<(), SessionError> {
    if block_idx + 1 >= doc.body.blocks.len() {
        return Err(SessionError::BlockOutOfBounds(block_idx + 1));
    }
    let right_txt = match &doc.body.blocks[block_idx + 1] {
        Block::Paragraph(rp) => rp.plain_text(),
        _ => return Err(SessionError::NotAParagraph(block_idx + 1)),
    };
    let lp = get_para_mut(doc, block_idx)?;
    let rpr = first_run_props(lp);
    let mut combined = lp.plain_text();
    combined.push_str(&right_txt);
    replace_para_visible_text(lp, &combined, &rpr);
    doc.body.blocks.remove(block_idx + 1);
    Ok(())
}

fn apply_move_block(doc: &mut WordDocument, from: usize, to: usize) -> Result<(), SessionError> {
    if from >= doc.body.blocks.len() {
        return Err(SessionError::BlockOutOfBounds(from));
    }
    let blk = doc.body.blocks.remove(from);
    let dst = to.min(doc.body.blocks.len());
    doc.body.blocks.insert(dst, blk);
    Ok(())
}

fn apply_table_insert_col(
    doc: &mut WordDocument,
    block_idx: usize,
    col_idx: usize,
    col_width: Twip,
    cells: &[TableCell],
) -> Result<(), SessionError> {
    let t = get_table_mut(doc, block_idx)?;
    let g_pos = col_idx.min(t.tbl_grid.len());
    t.tbl_grid.insert(g_pos, col_width);
    for (r_idx, row) in t.rows.iter_mut().enumerate() {
        let cell = cells.get(r_idx).cloned().unwrap_or_else(|| TableCell {
            width_twip: Some(col_width),
            grid_span: 1,
            blocks: vec![Block::Paragraph(Paragraph::default())],
            ..TableCell::default()
        });
        let c_pos = col_idx.min(row.cells.len());
        row.cells.insert(c_pos, cell);
    }
    t.recompute_summary_mask();
    Ok(())
}

fn apply_table_delete_col(
    doc: &mut WordDocument,
    block_idx: usize,
    col_idx: usize,
) -> Result<(), SessionError> {
    let t = get_table_mut(doc, block_idx)?;
    if col_idx < t.tbl_grid.len() {
        t.tbl_grid.remove(col_idx);
    }
    for (r_idx, row) in t.rows.iter_mut().enumerate() {
        if col_idx >= row.cells.len() {
            return Err(SessionError::TableIndexOutOfBounds {
                row: r_idx,
                col: col_idx,
            });
        }
        row.cells.remove(col_idx);
    }
    t.recompute_summary_mask();
    Ok(())
}

fn first_run_props(p: &Paragraph) -> RunProps {
    p.inlines
        .iter()
        .find_map(|n| match n {
            InlineNode::Run(r) => Some(r.props.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

fn replace_para_visible_text(p: &mut Paragraph, text: &str, rpr: &RunProps) {
    let mut kept: Vec<InlineNode> = p
        .inlines
        .iter()
        .filter(|n| matches!(n, InlineNode::Opaque(_) | InlineNode::Deleted { .. }))
        .cloned()
        .collect();
    if !text.is_empty() {
        kept.push(InlineNode::Run(Run {
            attrs: Vec::new(),
            props: rpr.clone(),
            items: vec![RunItem::Text(text.to_string())],
        }));
    }
    p.inlines = kept;
    p.recompute_summary_mask();
}

fn estimate_inlines_bytes(inlines: &[InlineNode]) -> usize {
    inlines
        .iter()
        .map(|n| match n {
            InlineNode::Run(r) => 64 + estimate_run_bytes(r),
            InlineNode::Inserted { runs, .. }
            | InlineNode::Deleted { runs, .. }
            | InlineNode::MovedFrom { runs, .. }
            | InlineNode::MovedTo { runs, .. } => {
                128 + runs.iter().map(estimate_run_bytes).sum::<usize>()
            }
            _ => 64,
        })
        .sum()
}

fn estimate_run_bytes(r: &Run) -> usize {
    r.items
        .iter()
        .map(|it| match it {
            RunItem::Text(t) | RunItem::DeletedText(t) => 24 + t.len(),
            _ => 32,
        })
        .sum()
}

fn estimate_block_bytes(b: &Block) -> usize {
    match b {
        Block::Paragraph(p) => 128 + estimate_inlines_bytes(&p.inlines),
        Block::Table(t) => {
            128 + t
                .rows
                .iter()
                .flat_map(|r| &r.cells)
                .map(estimate_cell_bytes)
                .sum::<usize>()
        }
        Block::Sdt(s) => 128 + s.blocks.iter().map(estimate_block_bytes).sum::<usize>(),
        Block::Opaque(_) => 128,
    }
}

fn estimate_cell_bytes(c: &TableCell) -> usize {
    64 + c.blocks.iter().map(estimate_block_bytes).sum::<usize>()
}
