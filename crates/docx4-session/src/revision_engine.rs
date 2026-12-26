// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tracked-changes revision engine with genuine Myers O(ND) word-and-character
//! diffing, run-formatting change detection, revision querying/navigation, and
//! accept/reject operations by ID, author, document range, or all.

use std::collections::BTreeMap;

use docx4_collab::DocPos;
use docx4_model::{
    Block, InlineNode, Paragraph, RevisionMeta, Run, RunItem, RunProps, WordDocument,
};

/// Granularity used when diffing original and updated text into tracked revisions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffGranularity {
    Word,
    Char,
    WordThenChar,
}

/// Elementary diff operation emitted by Myers O(ND) sequence alignment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiffEdit<T> {
    Equal(T),
    Delete(T),
    Insert(T),
}

/// Semantic kind of a tracked document revision.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(clippy::large_enum_variant)]
pub enum RevisionKind {
    Insertion,
    Deletion,
    FormatChange { before: RunProps, after: RunProps },
    MoveFrom,
    MoveTo,
}

/// Tag used by `RevisionFilter` to match specific `RevisionKind` categories.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RevisionKindTag {
    Insertion,
    Deletion,
    FormatChange,
    MoveFrom,
    MoveTo,
}

impl RevisionKind {
    /// Returns the lightweight discriminant tag for filtering.
    #[inline]
    pub const fn tag(&self) -> RevisionKindTag {
        match self {
            Self::Insertion => RevisionKindTag::Insertion,
            Self::Deletion => RevisionKindTag::Deletion,
            Self::FormatChange { .. } => RevisionKindTag::FormatChange,
            Self::MoveFrom => RevisionKindTag::MoveFrom,
            Self::MoveTo => RevisionKindTag::MoveTo,
        }
    }
}

/// Tracked revision entry with author, ISO-8601 timestamp, location, and payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackedRevision {
    pub id: String,
    pub kind: RevisionKind,
    pub author: String,
    pub timestamp_iso: String,
    pub block_index: usize,
    pub start_utf8: usize,
    pub end_utf8: usize,
    pub text: String,
}

/// Query filter for selecting subsets of tracked revisions.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RevisionFilter {
    pub author: Option<String>,
    pub kinds: Vec<RevisionKindTag>,
    pub block_range: Option<(usize, usize)>,
    pub doc_range: Option<(DocPos, DocPos)>,
    pub after_iso: Option<String>,
    pub before_iso: Option<String>,
}

impl RevisionFilter {
    /// Returns `true` when `rev` satisfies every active predicate in `self`.
    pub fn matches(&self, rev: &TrackedRevision) -> bool {
        if let Some(a) = &self.author {
            if rev.author != *a {
                return false;
            }
        }
        if !self.kinds.is_empty() && !self.kinds.contains(&rev.kind.tag()) {
            return false;
        }
        if let Some((b_start, b_end)) = self.block_range {
            if rev.block_index < b_start || rev.block_index >= b_end {
                return false;
            }
        }
        if let Some((start_pos, end_pos)) = self.doc_range {
            if !revision_overlaps_doc_range(rev, start_pos, end_pos) {
                return false;
            }
        }
        if let Some(after) = &self.after_iso {
            if rev.timestamp_iso.as_str() < after.as_str() {
                return false;
            }
        }
        if let Some(before) = &self.before_iso {
            if rev.timestamp_iso.as_str() > before.as_str() {
                return false;
            }
        }
        true
    }
}

/// Summary statistics across all tracked revisions in a document.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RevisionSummary {
    pub total: usize,
    pub insertions: usize,
    pub deletions: usize,
    pub format_changes: usize,
    pub by_author: BTreeMap<String, usize>,
}

/// Runs Myers' O(ND) shortest-edit-script diff algorithm on arbitrary `Eq` slices,
/// bounded by `max_d` before falling back to deterministic chunk replacement.
pub fn myers_diff<T: Eq + Clone>(old: &[T], new: &[T]) -> Vec<DiffEdit<T>> {
    let n = old.len();
    let m = new.len();
    if n == 0 {
        return new.iter().cloned().map(DiffEdit::Insert).collect();
    }
    if m == 0 {
        return old.iter().cloned().map(DiffEdit::Delete).collect();
    }
    let max_d = (n + m).min(2048);
    let offset = max_d as isize;
    let mut v = vec![0isize; 2 * max_d + 1];
    let mut trace: Vec<Vec<isize>> = Vec::new();
    for d in 0..=max_d {
        trace.push(v.clone());
        if step_myers_diagonal(old, new, d as isize, offset, &mut v) {
            return backtrack_myers(old, new, &trace, offset);
        }
    }
    let mut fallback = Vec::with_capacity(n + m);
    fallback.extend(old.iter().cloned().map(DiffEdit::Delete));
    fallback.extend(new.iter().cloned().map(DiffEdit::Insert));
    fallback
}

fn step_myers_diagonal<T: Eq>(
    old: &[T],
    new: &[T],
    d: isize,
    offset: isize,
    v: &mut [isize],
) -> bool {
    let n = old.len() as isize;
    let m = new.len() as isize;
    let mut k = -d;
    while k <= d {
        let idx = (k + offset) as usize;
        let mut x = if k == -d || (k != d && v[idx - 1] < v[idx + 1]) {
            v[idx + 1]
        } else {
            v[idx - 1] + 1
        };
        let mut y = x - k;
        while x < n && y < m && old[x as usize] == new[y as usize] {
            x += 1;
            y += 1;
        }
        v[idx] = x;
        if x >= n && y >= m {
            return true;
        }
        k += 2;
    }
    false
}

fn backtrack_myers<T: Clone>(
    old: &[T],
    new: &[T],
    trace: &[Vec<isize>],
    offset: isize,
) -> Vec<DiffEdit<T>> {
    let mut x = old.len() as isize;
    let mut y = new.len() as isize;
    let mut rev_edits = Vec::new();
    for (d_idx, v) in trace.iter().enumerate().rev() {
        let d = d_idx as isize;
        let k = x - y;
        let idx = (k + offset) as usize;
        let prev_k = if k == -d || (k != d && v[idx - 1] < v[idx + 1]) {
            k + 1
        } else {
            k - 1
        };
        let prev_x = v[(prev_k + offset) as usize];
        let prev_y = prev_x - prev_k;
        while x > prev_x && y > prev_y {
            x -= 1;
            y -= 1;
            rev_edits.push(DiffEdit::Equal(old[x as usize].clone()));
        }
        if d > 0 {
            if x == prev_x {
                y -= 1;
                rev_edits.push(DiffEdit::Insert(new[y as usize].clone()));
            } else {
                x -= 1;
                rev_edits.push(DiffEdit::Delete(old[x as usize].clone()));
            }
        }
    }
    rev_edits.reverse();
    rev_edits
}

/// Tokenizes Unicode text into words, whitespace runs, CJK/Hangul segments, and punctuation.
pub fn tokenize_words(text: &str) -> Vec<&str> {
    let mut tokens = Vec::new();
    let mut start: Option<(usize, u8)> = None;
    for (idx, ch) in text.char_indices() {
        let cls = word_token_class(ch);
        match start {
            None => start = Some((idx, cls)),
            Some((s, prev_cls)) if prev_cls != cls || cls == 3 => {
                tokens.push(&text[s..idx]);
                start = Some((idx, cls));
            }
            Some(_) => {}
        }
    }
    if let Some((s, _)) = start {
        tokens.push(&text[s..]);
    }
    tokens
}

fn word_token_class(ch: char) -> u8 {
    if ch.is_whitespace() {
        0
    } else if ch.is_ascii_alphanumeric() || ch == '_' || ('\u{AC00}'..='\u{D7AF}').contains(&ch) {
        1
    } else if ('\u{4E00}'..='\u{9FFF}').contains(&ch) || ('\u{3040}'..='\u{30FF}').contains(&ch) {
        2
    } else {
        3
    }
}

/// Diffs two UTF-8 strings at word, character, or two-stage word-then-character granularity.
pub fn diff_text(old: &str, new: &str, granularity: DiffGranularity) -> Vec<DiffEdit<String>> {
    match granularity {
        DiffGranularity::Char => diff_chars_merged(old, new),
        DiffGranularity::Word => {
            let a = tokenize_words(old);
            let b = tokenize_words(new);
            coalesce_string_edits(
                myers_diff(&a, &b)
                    .into_iter()
                    .map(|e| match e {
                        DiffEdit::Equal(s) => DiffEdit::Equal(s.to_string()),
                        DiffEdit::Delete(s) => DiffEdit::Delete(s.to_string()),
                        DiffEdit::Insert(s) => DiffEdit::Insert(s.to_string()),
                    })
                    .collect(),
            )
        }
        DiffGranularity::WordThenChar => refine_word_diff_with_chars(old, new),
    }
}

fn diff_chars_merged(old: &str, new: &str) -> Vec<DiffEdit<String>> {
    let a: Vec<char> = old.chars().collect();
    let b: Vec<char> = new.chars().collect();
    let edits = myers_diff(&a, &b)
        .into_iter()
        .map(|e| match e {
            DiffEdit::Equal(c) => DiffEdit::Equal(c.to_string()),
            DiffEdit::Delete(c) => DiffEdit::Delete(c.to_string()),
            DiffEdit::Insert(c) => DiffEdit::Insert(c.to_string()),
        })
        .collect();
    coalesce_string_edits(edits)
}

fn refine_word_diff_with_chars(old: &str, new: &str) -> Vec<DiffEdit<String>> {
    let coarse = diff_text(old, new, DiffGranularity::Word);
    let mut out = Vec::with_capacity(coarse.len());
    let mut i = 0usize;
    while i < coarse.len() {
        if let (Some(DiffEdit::Delete(d)), Some(DiffEdit::Insert(ins))) =
            (coarse.get(i), coarse.get(i + 1))
        {
            if d.len() <= 256 && ins.len() <= 256 {
                out.extend(diff_chars_merged(d, ins));
                i += 2;
                continue;
            }
        }
        out.push(coarse[i].clone());
        i += 1;
    }
    coalesce_string_edits(out)
}

fn coalesce_string_edits(edits: Vec<DiffEdit<String>>) -> Vec<DiffEdit<String>> {
    let mut out: Vec<DiffEdit<String>> = Vec::with_capacity(edits.len());
    for edit in edits {
        let merged = match (out.last_mut(), &edit) {
            (Some(DiffEdit::Equal(a)), DiffEdit::Equal(b)) => {
                a.push_str(b);
                true
            }
            (Some(DiffEdit::Delete(a)), DiffEdit::Delete(b)) => {
                a.push_str(b);
                true
            }
            (Some(DiffEdit::Insert(a)), DiffEdit::Insert(b)) => {
                a.push_str(b);
                true
            }
            _ => false,
        };
        if !merged {
            out.push(edit);
        }
    }
    out
}

/// Stateful tracked-changes engine managing revision IDs, format-change records,
/// diff-to-markup generation, querying/navigation, and accept/reject execution.
#[derive(Debug, Clone)]
pub struct RevisionEngine {
    next_id: u64,
    format_revisions: Vec<TrackedRevision>,
}

impl Default for RevisionEngine {
    fn default() -> Self {
        Self::new(1000)
    }
}

impl RevisionEngine {
    /// Creates a revision engine starting ID allocation at `initial_id`.
    pub fn new(initial_id: u64) -> Self {
        Self {
            next_id: initial_id,
            format_revisions: Vec::new(),
        }
    }

    /// Allocates the next monotonic string revision identifier.
    pub fn alloc_id(&mut self) -> String {
        let id = self.next_id;
        self.next_id += 1;
        id.to_string()
    }

    /// Records a run-formatting tracked revision entry.
    #[allow(clippy::too_many_arguments)]
    pub fn record_format_change(
        &mut self,
        author: impl Into<String>,
        timestamp_iso: impl Into<String>,
        block_index: usize,
        start_utf8: usize,
        end_utf8: usize,
        text: impl Into<String>,
        before: RunProps,
        after: RunProps,
    ) -> TrackedRevision {
        let rev = TrackedRevision {
            id: self.alloc_id(),
            kind: RevisionKind::FormatChange { before, after },
            author: author.into(),
            timestamp_iso: timestamp_iso.into(),
            block_index,
            start_utf8,
            end_utf8,
            text: text.into(),
        };
        self.format_revisions.push(rev.clone());
        rev
    }

    /// Diffs `before` against `after` and returns all insertion, deletion, and format-change revisions.
    pub fn diff_documents_to_revisions(
        &mut self,
        before: &WordDocument,
        after: &WordDocument,
        author: &str,
        timestamp_iso: &str,
        granularity: DiffGranularity,
    ) -> Vec<TrackedRevision> {
        let mut revs = Vec::new();
        let max_blocks = before.body.blocks.len().max(after.body.blocks.len());
        for idx in 0..max_blocks {
            match (before.body.blocks.get(idx), after.body.blocks.get(idx)) {
                (Some(Block::Paragraph(p1)), Some(Block::Paragraph(p2))) => {
                    self.diff_paragraph_pair(
                        idx,
                        p1,
                        p2,
                        author,
                        timestamp_iso,
                        granularity,
                        &mut revs,
                    );
                }
                (Some(Block::Paragraph(p1)), None) => {
                    let t = p1.plain_text();
                    if !t.is_empty() {
                        revs.push(self.make_rev(
                            RevisionKind::Deletion,
                            author,
                            timestamp_iso,
                            idx,
                            0,
                            t.len(),
                            t,
                        ));
                    }
                }
                (None, Some(Block::Paragraph(p2))) => {
                    let t = p2.plain_text();
                    if !t.is_empty() {
                        revs.push(self.make_rev(
                            RevisionKind::Insertion,
                            author,
                            timestamp_iso,
                            idx,
                            0,
                            t.len(),
                            t,
                        ));
                    }
                }
                _ => {}
            }
        }
        revs
    }

    /// Rewrites `target` in place with OOXML `<w:ins>` / `<w:del>` tracked-change markup
    /// representing the Myers diff from `target` to `updated`.
    pub fn apply_diff_as_tracked_changes(
        &mut self,
        target: &mut WordDocument,
        updated: &WordDocument,
        author: &str,
        timestamp_iso: &str,
        granularity: DiffGranularity,
    ) -> Vec<TrackedRevision> {
        let mut produced = Vec::new();
        let count = target.body.blocks.len().min(updated.body.blocks.len());
        for idx in 0..count {
            if let (Block::Paragraph(dst), Block::Paragraph(src)) =
                (&mut target.body.blocks[idx], &updated.body.blocks[idx])
            {
                self.rewrite_paragraph_with_tracked_diff(
                    idx,
                    dst,
                    src,
                    author,
                    timestamp_iso,
                    granularity,
                    &mut produced,
                );
            }
        }
        produced
    }

    /// Scans `doc` and engine format records for all tracked revisions in document order.
    pub fn scan_document_revisions(&self, doc: &WordDocument) -> Vec<TrackedRevision> {
        let mut out = Vec::new();
        for (b_idx, block) in doc.body.blocks.iter().enumerate() {
            if let Block::Paragraph(p) = block {
                scan_paragraph_revisions(b_idx, p, &mut out);
            }
        }
        out.extend(self.format_revisions.iter().cloned());
        out.sort_by_key(|r| (r.block_index, r.start_utf8, r.id.clone()));
        out
    }

    /// Queries tracked revisions matching `filter`.
    pub fn query(&self, doc: &WordDocument, filter: &RevisionFilter) -> Vec<TrackedRevision> {
        self.scan_document_revisions(doc)
            .into_iter()
            .filter(|r| filter.matches(r))
            .collect()
    }

    /// Returns the next tracked revision at or after `from_pos`.
    pub fn next_revision(&self, doc: &WordDocument, from_pos: DocPos) -> Option<TrackedRevision> {
        self.scan_document_revisions(doc).into_iter().find(|r| {
            r.block_index > from_pos.block as usize
                || (r.block_index == from_pos.block as usize
                    && r.start_utf8 >= from_pos.utf8_offset as usize)
        })
    }

    /// Returns the previous tracked revision strictly before `from_pos`.
    pub fn prev_revision(&self, doc: &WordDocument, from_pos: DocPos) -> Option<TrackedRevision> {
        self.scan_document_revisions(doc)
            .into_iter()
            .rev()
            .find(|r| {
                r.block_index < from_pos.block as usize
                    || (r.block_index == from_pos.block as usize
                        && r.start_utf8 < from_pos.utf8_offset as usize)
            })
    }

    /// Computes summary counts across all tracked revisions in `doc`.
    pub fn summarize(&self, doc: &WordDocument) -> RevisionSummary {
        let mut sum = RevisionSummary::default();
        for rev in self.scan_document_revisions(doc) {
            sum.total += 1;
            *sum.by_author.entry(rev.author).or_insert(0) += 1;
            match rev.kind {
                RevisionKind::Insertion | RevisionKind::MoveTo => sum.insertions += 1,
                RevisionKind::Deletion | RevisionKind::MoveFrom => sum.deletions += 1,
                RevisionKind::FormatChange { .. } => sum.format_changes += 1,
            }
        }
        sum
    }

    /// Accepts a single revision by ID (`<w:ins>` unwrapped to runs, `<w:del>` removed).
    pub fn accept_by_id(&mut self, doc: &mut WordDocument, rev_id: &str) -> bool {
        self.resolve_matching(doc, true, |meta, _, _, _| meta.id == rev_id) > 0
            || self.resolve_format_revisions(doc, true, |r| r.id == rev_id) > 0
    }

    /// Rejects a single revision by ID (`<w:ins>` removed, `<w:del>` restored to normal runs).
    pub fn reject_by_id(&mut self, doc: &mut WordDocument, rev_id: &str) -> bool {
        self.resolve_matching(doc, false, |meta, _, _, _| meta.id == rev_id) > 0
            || self.resolve_format_revisions(doc, false, |r| r.id == rev_id) > 0
    }

    /// Accepts every revision authored by `author`.
    pub fn accept_by_author(&mut self, doc: &mut WordDocument, author: &str) -> usize {
        self.resolve_matching(doc, true, |meta, _, _, _| meta.author == author)
            + self.resolve_format_revisions(doc, true, |r| r.author == author)
    }

    /// Rejects every revision authored by `author`.
    pub fn reject_by_author(&mut self, doc: &mut WordDocument, author: &str) -> usize {
        self.resolve_matching(doc, false, |meta, _, _, _| meta.author == author)
            + self.resolve_format_revisions(doc, false, |r| r.author == author)
    }

    /// Accepts all revisions overlapping `[start_pos, end_pos)`.
    pub fn accept_in_range(&mut self, doc: &mut WordDocument, start: DocPos, end: DocPos) -> usize {
        self.resolve_matching(doc, true, |_, b, s, e| {
            span_overlaps_doc_range(b, s, e, start, end)
        }) + self
            .resolve_format_revisions(doc, true, |r| revision_overlaps_doc_range(r, start, end))
    }

    /// Rejects all revisions overlapping `[start_pos, end_pos)`.
    pub fn reject_in_range(&mut self, doc: &mut WordDocument, start: DocPos, end: DocPos) -> usize {
        self.resolve_matching(doc, false, |_, b, s, e| {
            span_overlaps_doc_range(b, s, e, start, end)
        }) + self
            .resolve_format_revisions(doc, false, |r| revision_overlaps_doc_range(r, start, end))
    }

    /// Accepts all tracked revisions in `doc`.
    pub fn accept_all(&mut self, doc: &mut WordDocument) -> usize {
        self.resolve_matching(doc, true, |_, _, _, _| true)
            + self.resolve_format_revisions(doc, true, |_| true)
    }

    /// Rejects all tracked revisions in `doc`.
    pub fn reject_all(&mut self, doc: &mut WordDocument) -> usize {
        self.resolve_matching(doc, false, |_, _, _, _| true)
            + self.resolve_format_revisions(doc, false, |_| true)
    }

    #[allow(clippy::too_many_arguments)]
    fn diff_paragraph_pair(
        &mut self,
        block_idx: usize,
        p1: &Paragraph,
        p2: &Paragraph,
        author: &str,
        timestamp_iso: &str,
        granularity: DiffGranularity,
        out: &mut Vec<TrackedRevision>,
    ) {
        let t1 = p1.plain_text();
        let t2 = p2.plain_text();
        let mut cursor = 0usize;
        for edit in diff_text(&t1, &t2, granularity) {
            match edit {
                DiffEdit::Equal(s) => cursor += s.len(),
                DiffEdit::Delete(s) => {
                    let end = cursor + s.len();
                    out.push(self.make_rev(
                        RevisionKind::Deletion,
                        author,
                        timestamp_iso,
                        block_idx,
                        cursor,
                        end,
                        s,
                    ));
                }
                DiffEdit::Insert(s) => {
                    let end = cursor + s.len();
                    out.push(self.make_rev(
                        RevisionKind::Insertion,
                        author,
                        timestamp_iso,
                        block_idx,
                        cursor,
                        end,
                        s,
                    ));
                    cursor = end;
                }
            }
        }
        if t1 == t2 && !t1.is_empty() {
            let (r1, r2) = (first_para_run_props(p1), first_para_run_props(p2));
            if r1 != r2 {
                let kind = RevisionKind::FormatChange {
                    before: r1,
                    after: r2,
                };
                out.push(self.make_rev(kind, author, timestamp_iso, block_idx, 0, t1.len(), t1));
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn rewrite_paragraph_with_tracked_diff(
        &mut self,
        block_idx: usize,
        dst: &mut Paragraph,
        src: &Paragraph,
        author: &str,
        timestamp_iso: &str,
        granularity: DiffGranularity,
        produced: &mut Vec<TrackedRevision>,
    ) {
        let (t1, t2, base_rpr) = (
            dst.plain_text(),
            src.plain_text(),
            first_para_run_props(dst),
        );
        let mut inlines = Vec::new();
        let mut cursor = 0usize;
        for edit in diff_text(&t1, &t2, granularity) {
            self.emit_tracked_diff_edit(
                block_idx,
                edit,
                author,
                timestamp_iso,
                &base_rpr,
                &mut cursor,
                &mut inlines,
                produced,
            );
        }
        dst.inlines = coalesce_plain_runs(inlines);
        dst.recompute_summary_mask();
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_tracked_diff_edit(
        &mut self,
        block_idx: usize,
        edit: DiffEdit<String>,
        author: &str,
        timestamp_iso: &str,
        base_rpr: &RunProps,
        cursor: &mut usize,
        inlines: &mut Vec<InlineNode>,
        produced: &mut Vec<TrackedRevision>,
    ) {
        match edit {
            DiffEdit::Equal(s) if !s.is_empty() => {
                *cursor += s.len();
                inlines.push(InlineNode::Run(make_plain_run(&s, base_rpr.clone())));
            }
            DiffEdit::Delete(s) if !s.is_empty() => {
                let rev = self.make_rev(
                    RevisionKind::Deletion,
                    author,
                    timestamp_iso,
                    block_idx,
                    *cursor,
                    *cursor + s.len(),
                    s.clone(),
                );
                inlines.push(make_deleted_node(
                    &rev.id,
                    author,
                    timestamp_iso,
                    &s,
                    base_rpr.clone(),
                ));
                produced.push(rev);
            }
            DiffEdit::Insert(s) if !s.is_empty() => {
                let end = *cursor + s.len();
                let rev = self.make_rev(
                    RevisionKind::Insertion,
                    author,
                    timestamp_iso,
                    block_idx,
                    *cursor,
                    end,
                    s.clone(),
                );
                inlines.push(make_inserted_node(
                    &rev.id,
                    author,
                    timestamp_iso,
                    &s,
                    base_rpr.clone(),
                ));
                produced.push(rev);
                *cursor = end;
            }
            _ => {}
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn make_rev(
        &mut self,
        kind: RevisionKind,
        author: &str,
        timestamp_iso: &str,
        block_index: usize,
        start_utf8: usize,
        end_utf8: usize,
        text: String,
    ) -> TrackedRevision {
        TrackedRevision {
            id: self.alloc_id(),
            kind,
            author: author.to_string(),
            timestamp_iso: timestamp_iso.to_string(),
            block_index,
            start_utf8,
            end_utf8,
            text,
        }
    }

    fn resolve_matching<F>(&self, doc: &mut WordDocument, accept: bool, pred: F) -> usize
    where
        F: Fn(&RevisionMeta, usize, usize, usize) -> bool,
    {
        let mut resolved = 0usize;
        for (b_idx, block) in doc.body.blocks.iter_mut().enumerate() {
            if let Block::Paragraph(p) = block {
                resolved += resolve_para_revisions(b_idx, p, accept, &pred);
            }
        }
        resolved
    }

    fn resolve_format_revisions<F>(
        &mut self,
        doc: &mut WordDocument,
        accept: bool,
        pred: F,
    ) -> usize
    where
        F: Fn(&TrackedRevision) -> bool,
    {
        let mut count = 0usize;
        let mut kept = Vec::with_capacity(self.format_revisions.len());
        for rev in self.format_revisions.drain(..) {
            if pred(&rev) {
                if !accept {
                    if let RevisionKind::FormatChange { ref before, .. } = rev.kind {
                        restore_format_props(
                            doc,
                            rev.block_index,
                            rev.start_utf8,
                            rev.end_utf8,
                            before,
                        );
                    }
                }
                count += 1;
            } else {
                kept.push(rev);
            }
        }
        self.format_revisions = kept;
        count
    }
}

fn resolve_para_revisions<F>(block_idx: usize, p: &mut Paragraph, accept: bool, pred: &F) -> usize
where
    F: Fn(&RevisionMeta, usize, usize, usize) -> bool,
{
    let (mut cursor, mut resolved) = (0usize, 0usize);
    let mut out = Vec::with_capacity(p.inlines.len());
    for node in p.inlines.drain(..) {
        match node {
            InlineNode::Inserted {
                meta,
                runs,
                residual,
            } => {
                let len = runs_text(&runs, false).len();
                if pred(&meta, block_idx, cursor, cursor + len) {
                    resolved += 1;
                    if accept {
                        out.extend(runs.into_iter().map(InlineNode::Run));
                    }
                } else {
                    out.push(InlineNode::Inserted {
                        meta,
                        runs,
                        residual,
                    });
                }
                cursor += len;
            }
            InlineNode::Deleted {
                meta,
                runs,
                residual,
            } => {
                let len = runs_text(&runs, true).len();
                if pred(&meta, block_idx, cursor, cursor + len) {
                    resolved += 1;
                    if !accept {
                        out.extend(
                            runs.into_iter()
                                .map(restore_deleted_run)
                                .map(InlineNode::Run),
                        );
                    }
                } else {
                    out.push(InlineNode::Deleted {
                        meta,
                        runs,
                        residual,
                    });
                }
            }
            InlineNode::Run(r) => {
                cursor += run_text(&r, false).len();
                out.push(InlineNode::Run(r));
            }
            other => out.push(other),
        }
    }
    p.inlines = coalesce_plain_runs(out);
    p.recompute_summary_mask();
    resolved
}

fn scan_paragraph_revisions(block_idx: usize, p: &Paragraph, out: &mut Vec<TrackedRevision>) {
    let mut cursor = 0usize;
    for node in &p.inlines {
        match node {
            InlineNode::Run(r) => cursor += run_text(r, false).len(),
            InlineNode::Inserted { meta, runs, .. } => {
                let text = runs_text(runs, false);
                let end = cursor + text.len();
                out.push(tracked_from_meta(
                    meta,
                    RevisionKind::Insertion,
                    block_idx,
                    cursor,
                    end,
                    text,
                ));
                cursor = end;
            }
            InlineNode::Deleted { meta, runs, .. } => {
                let text = runs_text(runs, true);
                out.push(tracked_from_meta(
                    meta,
                    RevisionKind::Deletion,
                    block_idx,
                    cursor,
                    cursor + text.len(),
                    text,
                ));
            }
            InlineNode::MovedFrom { meta, runs, .. } => {
                let text = runs_text(runs, false);
                out.push(tracked_from_meta(
                    meta,
                    RevisionKind::MoveFrom,
                    block_idx,
                    cursor,
                    cursor + text.len(),
                    text,
                ));
            }
            InlineNode::MovedTo { meta, runs, .. } => {
                let text = runs_text(runs, false);
                let end = cursor + text.len();
                out.push(tracked_from_meta(
                    meta,
                    RevisionKind::MoveTo,
                    block_idx,
                    cursor,
                    end,
                    text,
                ));
                cursor = end;
            }
            _ => {}
        }
    }
}

fn tracked_from_meta(
    meta: &RevisionMeta,
    kind: RevisionKind,
    block_index: usize,
    start_utf8: usize,
    end_utf8: usize,
    text: String,
) -> TrackedRevision {
    TrackedRevision {
        id: meta.id.clone(),
        kind,
        author: meta.author.clone(),
        timestamp_iso: meta.date.clone().unwrap_or_default(),
        block_index,
        start_utf8,
        end_utf8,
        text,
    }
}

fn revision_overlaps_doc_range(rev: &TrackedRevision, start: DocPos, end: DocPos) -> bool {
    span_overlaps_doc_range(rev.block_index, rev.start_utf8, rev.end_utf8, start, end)
}

fn span_overlaps_doc_range(
    block: usize,
    s: usize,
    e: usize,
    range_start: DocPos,
    range_end: DocPos,
) -> bool {
    let (rs, re) = if range_start <= range_end {
        (range_start, range_end)
    } else {
        (range_end, range_start)
    };
    let b = block as u32;
    if b < rs.block || b > re.block {
        return false;
    }
    let min_off = if b == rs.block {
        rs.utf8_offset as usize
    } else {
        0
    };
    let max_off = if b == re.block {
        re.utf8_offset as usize
    } else {
        usize::MAX
    };
    e > min_off && s < max_off
}

fn restore_format_props(
    doc: &mut WordDocument,
    block_idx: usize,
    start: usize,
    end: usize,
    before: &RunProps,
) {
    let Some(Block::Paragraph(p)) = doc.body.blocks.get_mut(block_idx) else {
        return;
    };
    let mut cursor = 0usize;
    for node in &mut p.inlines {
        if let InlineNode::Run(r) = node {
            let len = run_text(r, false).len();
            if cursor + len > start && cursor < end {
                r.props = before.clone();
            }
            cursor += len;
        }
    }
    p.recompute_summary_mask();
}

fn restore_deleted_run(mut run: Run) -> Run {
    for item in &mut run.items {
        if let RunItem::DeletedText(t) = item {
            *item = RunItem::Text(t.clone());
        }
    }
    run
}

fn make_inserted_node(
    id: &str,
    author: &str,
    timestamp_iso: &str,
    text: &str,
    rpr: RunProps,
) -> InlineNode {
    InlineNode::Inserted {
        meta: RevisionMeta {
            id: id.to_string(),
            author: author.to_string(),
            date: Some(timestamp_iso.to_string()),
            extra_attrs: Vec::new(),
            child_order: Vec::new(),
        },
        runs: vec![make_plain_run(text, rpr)],
        residual: Vec::new(),
    }
}

fn make_deleted_node(
    id: &str,
    author: &str,
    timestamp_iso: &str,
    text: &str,
    rpr: RunProps,
) -> InlineNode {
    InlineNode::Deleted {
        meta: RevisionMeta {
            id: id.to_string(),
            author: author.to_string(),
            date: Some(timestamp_iso.to_string()),
            extra_attrs: Vec::new(),
            child_order: Vec::new(),
        },
        runs: vec![Run {
            attrs: Vec::new(),
            props: rpr,
            items: vec![RunItem::DeletedText(text.to_string())],
        }],
        residual: Vec::new(),
    }
}

fn make_plain_run(text: &str, props: RunProps) -> Run {
    Run {
        attrs: Vec::new(),
        props,
        items: vec![RunItem::Text(text.to_string())],
    }
}

fn run_text(r: &Run, deleted: bool) -> String {
    r.items
        .iter()
        .filter_map(|it| match (it, deleted) {
            (RunItem::Text(t), false) => Some(t.as_str()),
            (RunItem::DeletedText(t), true) => Some(t.as_str()),
            _ => None,
        })
        .collect()
}

fn runs_text(runs: &[Run], deleted: bool) -> String {
    runs.iter().map(|r| run_text(r, deleted)).collect()
}

fn first_para_run_props(p: &Paragraph) -> RunProps {
    p.inlines
        .iter()
        .find_map(|n| match n {
            InlineNode::Run(r) => Some(r.props.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

fn coalesce_plain_runs(inlines: Vec<InlineNode>) -> Vec<InlineNode> {
    let mut out: Vec<InlineNode> = Vec::with_capacity(inlines.len());
    for node in inlines {
        let merged = match (out.last_mut(), &node) {
            (Some(InlineNode::Run(a)), InlineNode::Run(b))
                if a.props == b.props
                    && a.attrs == b.attrs
                    && a.items.len() == 1
                    && b.items.len() == 1 =>
            {
                if let (Some(RunItem::Text(ta)), Some(RunItem::Text(tb))) =
                    (a.items.first_mut(), b.items.first())
                {
                    ta.push_str(tb);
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
