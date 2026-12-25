// SPDX-License-Identifier: MIT OR Apache-2.0
//! Incremental layout dependency invalidation graph, block-range diffing, bookmark/field
//! propagation, and page-checkpoint reconvergence verification for sub-ms relayout.

use std::collections::{BTreeMap, BTreeSet};

use docx4_model::{Block, InlineNode, Paragraph, WordDocument};
use docx4_units::BlockSummaryMask;

/// Categorizes why a block or downstream range must be re-laid out after an edit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvalidationReason {
    DirectContentEdit,
    SectionPropertiesChanged,
    NumberingSequenceCascade,
    BookmarkTargetMoved,
    TocHeadingChanged,
    FootnoteOrEndnoteChanged,
    StyleOrFontChanged,
}

/// Range of block indices invalidated by a document mutation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirtyBlockSpan {
    pub old_start: usize,
    pub old_end: usize,
    pub new_start: usize,
    pub new_end: usize,
    pub block_delta: isize,
    pub reasons: Vec<InvalidationReason>,
}

impl DirtyBlockSpan {
    /// Returns true if zero blocks changed between the two snapshots.
    #[inline]
    pub fn is_clean(&self) -> bool {
        self.old_start == self.old_end
            && self.new_start == self.new_end
            && self.block_delta == 0
            && self.reasons.is_empty()
    }

    /// Returns true if global two-pass references (TOC, bookmarks, continuous line numbers)
    /// were touched and require a full document pass.
    pub(crate) fn requires_global_second_pass(&self) -> bool {
        self.reasons.iter().any(|r| {
            matches!(
                r,
                InvalidationReason::SectionPropertiesChanged
                    | InvalidationReason::BookmarkTargetMoved
                    | InvalidationReason::TocHeadingChanged
                    | InvalidationReason::StyleOrFontChanged
            )
        })
    }
}

/// Extracted cross-block dependency graph over bookmarks, TOC headings, SEQ counters, and lists.
#[derive(Debug, Clone, Default)]
pub struct DocumentDependencyGraph {
    pub bookmark_blocks: BTreeMap<String, usize>,
    pub heading_blocks: BTreeSet<usize>,
    pub numbered_list_blocks: BTreeMap<i32, Vec<usize>>,
    pub field_consumer_blocks: Vec<usize>,
    pub section_break_blocks: Vec<usize>,
}

impl DocumentDependencyGraph {
    /// Scans all blocks in a `WordDocument` in a single linear pass to build the dependency graph.
    pub fn build(doc: &WordDocument) -> Self {
        let mut graph = Self::default();
        for (idx, block) in doc.body.blocks.iter().enumerate() {
            match block {
                Block::Paragraph(p) => graph.index_paragraph(idx, p),
                Block::Table(t) => {
                    if t.summary_mask.may_match(BlockSummaryMask::HAS_FIELD, 0) {
                        graph.field_consumer_blocks.push(idx);
                    }
                }
                Block::Sdt(s) => {
                    if s.summary_mask.may_match(BlockSummaryMask::HAS_FIELD, 0) {
                        graph.field_consumer_blocks.push(idx);
                    }
                }
                Block::Opaque(_) => {}
            }
        }
        graph
    }

    fn index_paragraph(&mut self, idx: usize, p: &Paragraph) {
        if p.props.sect_pr.is_some() {
            self.section_break_blocks.push(idx);
        }
        if let Some(nid) = p.props.num_id {
            if nid > 0 {
                self.numbered_list_blocks.entry(nid).or_default().push(idx);
            }
        }
        if p.props.outline_lvl.is_some()
            || p.props
                .style_id
                .as_deref()
                .map(|s| s.to_ascii_lowercase().starts_with("heading"))
                .unwrap_or(false)
        {
            self.heading_blocks.insert(idx);
        }
        if p.summary_mask.may_match(BlockSummaryMask::HAS_FIELD, 0) {
            self.field_consumer_blocks.push(idx);
        }
        for node in &p.inlines {
            if let InlineNode::BookmarkStart { name, .. } = node {
                if !name.is_empty() && !name.starts_with('_') {
                    self.bookmark_blocks.insert(name.clone(), idx);
                }
            }
        }
    }

    /// Computes all downstream blocks transitively affected by edits inside `[dirty_start, dirty_end)`.
    pub fn compute_transitive_dirty_blocks(
        &self,
        dirty_start: usize,
        dirty_end: usize,
    ) -> BTreeSet<usize> {
        let mut affected = BTreeSet::new();
        for b in dirty_start..dirty_end {
            affected.insert(b);
        }
        for blocks in self.numbered_list_blocks.values() {
            if let Some(first_hit) = blocks
                .iter()
                .position(|&bi| bi >= dirty_start && bi < dirty_end)
            {
                for &downstream in &blocks[first_hit..] {
                    affected.insert(downstream);
                }
            }
        }
        let touched_heading = self
            .heading_blocks
            .range(dirty_start..dirty_end)
            .next()
            .is_some();
        let touched_bookmark = self
            .bookmark_blocks
            .values()
            .any(|&bi| bi >= dirty_start && bi < dirty_end);
        if touched_heading || touched_bookmark {
            for &fc in &self.field_consumer_blocks {
                affected.insert(fc);
            }
        }
        affected
    }
}

/// Computes the minimal dirty block span between two block hash/flag/section snapshots.
pub fn diff_block_snapshots(
    old_hashes: &[u64],
    old_flags: &[u32],
    old_sects: &[u16],
    new_hashes: &[u64],
    new_flags: &[u32],
    new_sects: &[u16],
) -> DirtyBlockSpan {
    let (old_n, new_n) = (old_hashes.len(), new_hashes.len());
    let prefix = count_common_prefix(old_hashes, old_sects, new_hashes, new_sects);
    if prefix == old_n && old_n == new_n {
        return DirtyBlockSpan {
            old_start: prefix,
            old_end: prefix,
            new_start: prefix,
            new_end: prefix,
            block_delta: 0,
            reasons: Vec::new(),
        };
    }
    let suffix = count_common_suffix(old_hashes, old_sects, new_hashes, new_sects, prefix);
    let (old_end, new_end) = (old_n - suffix, new_n - suffix);
    let mut reasons = vec![InvalidationReason::DirectContentEdit];
    collect_flag_invalidation_reasons(&old_flags[prefix..old_end], &mut reasons);
    collect_flag_invalidation_reasons(&new_flags[prefix..new_end], &mut reasons);
    DirtyBlockSpan {
        old_start: prefix,
        old_end,
        new_start: prefix,
        new_end,
        block_delta: (new_n as isize) - (old_n as isize),
        reasons,
    }
}

fn count_common_prefix(oh: &[u64], os: &[u16], nh: &[u64], ns: &[u16]) -> usize {
    let min_n = oh.len().min(nh.len());
    let mut p = 0usize;
    while p < min_n && oh[p] == nh[p] && os.get(p) == ns.get(p) {
        p += 1;
    }
    p
}

fn count_common_suffix(oh: &[u64], os: &[u16], nh: &[u64], ns: &[u16], prefix: usize) -> usize {
    let (old_n, new_n) = (oh.len(), nh.len());
    let max_suf = old_n.min(new_n) - prefix;
    let mut s = 0usize;
    while s < max_suf
        && oh[old_n - 1 - s] == nh[new_n - 1 - s]
        && os.get(old_n - 1 - s) == ns.get(new_n - 1 - s)
    {
        s += 1;
    }
    s
}

fn collect_flag_invalidation_reasons(flags: &[u32], out: &mut Vec<InvalidationReason>) {
    let mut combined = 0u32;
    for &f in flags {
        combined |= f;
    }
    if (combined & BlockSummaryMask::HAS_SECT_BREAK) != 0 {
        push_unique_reason(out, InvalidationReason::SectionPropertiesChanged);
    }
    if (combined & BlockSummaryMask::HAS_BOOKMARK) != 0 {
        push_unique_reason(out, InvalidationReason::BookmarkTargetMoved);
    }
    if (combined & BlockSummaryMask::HAS_OUTLINE_HEADING) != 0 {
        push_unique_reason(out, InvalidationReason::TocHeadingChanged);
    }
    if (combined & BlockSummaryMask::HAS_FIELD) != 0 {
        push_unique_reason(out, InvalidationReason::FootnoteOrEndnoteChanged);
    }
}

fn push_unique_reason(out: &mut Vec<InvalidationReason>, reason: InvalidationReason) {
    if !out.contains(&reason) {
        out.push(reason);
    }
}

/// Summary of an incremental page reuse plan computed before re-laying out dirty pages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CheckpointResumePlan {
    pub resume_page_index: usize,
    pub resume_block_index: usize,
    pub min_reconverge_block: usize,
    pub can_reuse_suffix: bool,
}

/// Chooses the latest safe page checkpoint strictly before `dirty.new_start` and determines
/// whether suffix page reconvergence is valid.
pub fn plan_checkpoint_resume(
    checkpoint_start_blocks: &[Option<usize>],
    dirty: &DirtyBlockSpan,
    had_second_pass: bool,
) -> CheckpointResumePlan {
    let mut resume_page = 0usize;
    let mut resume_block = 0usize;
    for (p_idx, ck) in checkpoint_start_blocks.iter().enumerate() {
        if let Some(sb) = *ck {
            if sb < dirty.new_start {
                resume_page = p_idx;
                resume_block = sb;
            } else {
                break;
            }
        }
    }
    let can_reuse_suffix = !had_second_pass && !dirty.requires_global_second_pass();
    CheckpointResumePlan {
        resume_page_index: resume_page,
        resume_block_index: resume_block,
        min_reconverge_block: dirty.new_end,
        can_reuse_suffix,
    }
}
