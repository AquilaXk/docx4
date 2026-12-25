// SPDX-License-Identifier: MIT OR Apache-2.0
//! O(1) structural block fingerprinting, copy-on-write (`Arc<Block>`) document snapshots,
//! and prefix/suffix trimmed block diffing with dirty-range invalidation plans.

use std::collections::HashMap;
use std::sync::Arc;

use crate::prop_bits::{ParagraphPropsBits, RunPropsBits};
use crate::{Block, InlineNode, Paragraph, Run, RunItem, Table, WordDocument};

const MIX_SEED: u64 = 0x9E37_79B9_7F4A_7C15;
const MIX_MUL1: u64 = 0xBF58_476D_1CE4_E5B9;
const MIX_MUL2: u64 = 0x94D0_49BB_1331_11EB;

#[inline]
const fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(MIX_SEED);
    x = (x ^ (x >> 30)).wrapping_mul(MIX_MUL1);
    x = (x ^ (x >> 27)).wrapping_mul(MIX_MUL2);
    x ^ (x >> 31)
}

#[inline]
fn mix_u64(acc: u64, val: u64) -> u64 {
    splitmix64(acc ^ val.wrapping_mul(MIX_MUL1))
}

#[inline]
fn mix_bytes(mut acc: u64, bytes: &[u8]) -> u64 {
    let (chunks, rem) = bytes.as_chunks::<8>();
    for &ch in chunks {
        let w = u64::from_le_bytes(ch);
        acc = mix_u64(acc, w);
    }
    if !rem.is_empty() {
        let mut tail = [0u8; 8];
        tail[..rem.len()].copy_from_slice(rem);
        acc = mix_u64(acc, u64::from_le_bytes(tail) ^ (rem.len() as u64));
    }
    acc
}

/// Compact multi-aspect structural fingerprint of a `Block` enabling O(1) equality screening
/// and fine-grained classification of text-only vs style-only vs structural mutations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BlockFingerprint {
    /// Combined hash covering text, properties, and nested structure.
    pub content_hash: u64,
    /// Hash covering only visible/deleted textual payload.
    pub text_hash: u64,
    /// Hash covering paragraph/run/table style and formatting properties.
    pub style_hash: u64,
    /// Kind tag: `1` = Paragraph, `2` = Table, `3` = Opaque XML.
    pub kind_tag: u8,
    /// Approximate UTF-8 text length in bytes.
    pub text_bytes: u32,
}

impl BlockFingerprint {
    /// Computes the deterministic structural fingerprint for any `Block`.
    pub fn compute(block: &Block) -> Self {
        match block {
            Block::Paragraph(p) => Self::for_paragraph(p),
            Block::Table(t) => Self::for_table(t),
            Block::Sdt(s) => {
                let mut style_h = mix_u64(0x41, s.blocks.len() as u64);
                let mut text_h = 0x42u64;
                let mut text_bytes = 0u32;
                if let Some(t) = s.tag() {
                    style_h = mix_bytes(style_h, t.as_bytes());
                }
                for cb in &s.blocks {
                    let cfp = Self::compute(cb);
                    text_h = mix_u64(text_h, cfp.text_hash);
                    style_h = mix_u64(style_h, cfp.style_hash);
                    text_bytes = text_bytes.saturating_add(cfp.text_bytes);
                }
                Self {
                    content_hash: mix_u64(text_h, style_h),
                    text_hash: text_h,
                    style_hash: style_h,
                    kind_tag: 4,
                    text_bytes,
                }
            }
            Block::Opaque(el) => {
                let mut h = mix_bytes(0x03, el.qname.as_bytes());
                for (k, v) in &el.attrs {
                    h = mix_bytes(mix_bytes(h, k.as_bytes()), v.as_bytes());
                }
                let txt = el.deep_text_concat();
                let th = mix_bytes(0x31, txt.as_bytes());
                Self {
                    content_hash: mix_u64(h, th),
                    text_hash: th,
                    style_hash: h,
                    kind_tag: 3,
                    text_bytes: txt.len() as u32,
                }
            }
        }
    }

    /// Computes the fingerprint of a `Paragraph`.
    pub fn for_paragraph(p: &Paragraph) -> Self {
        let pbits = ParagraphPropsBits::from_para_props(&p.props).bits();
        let mut style_h = mix_u64(0x11, pbits);
        if let Some(sid) = &p.props.style_id {
            style_h = mix_bytes(style_h, sid.as_bytes());
        }
        if let Some(sb) = p.props.space_before {
            style_h = mix_u64(style_h, sb.0 as u64);
        }
        if let Some(sa) = p.props.space_after {
            style_h = mix_u64(style_h, sa.0 as u64);
        }
        if let Some(il) = p.props.indent_left {
            style_h = mix_u64(style_h, il.0 as u64);
        }
        if let Some(nid) = p.props.num_id {
            style_h = mix_u64(style_h, nid as u64);
        }
        if let Some(jc) = p.props.justification {
            style_h = mix_u64(style_h, jc as u64);
        }

        let mut text_h = 0x12u64;
        let mut text_bytes = 0u32;
        for inline in &p.inlines {
            hash_inline(inline, &mut text_h, &mut style_h, &mut text_bytes);
        }
        let content_hash = mix_u64(mix_u64(text_h, style_h), p.summary_mask.flags() as u64);
        Self {
            content_hash,
            text_hash: text_h,
            style_hash: style_h,
            kind_tag: 1,
            text_bytes,
        }
    }

    /// Computes the fingerprint of a `Table`.
    pub fn for_table(t: &Table) -> Self {
        let mut style_h = mix_u64(0x21, t.tbl_grid.len() as u64);
        for col in &t.tbl_grid {
            style_h = mix_u64(style_h, col.0 as u64);
        }
        let mut text_h = mix_u64(0x22, t.rows.len() as u64);
        let mut text_bytes = 0u32;
        for row in &t.rows {
            style_h = mix_u64(
                style_h,
                ((row.is_header as u64) << 1) | (row.cant_split as u64),
            );
            text_h = mix_u64(text_h, row.cells.len() as u64);
            for cell in &row.cells {
                style_h = mix_u64(style_h, cell.grid_span as u64);
                for cb in &cell.blocks {
                    let cfp = Self::compute(cb);
                    text_h = mix_u64(text_h, cfp.text_hash);
                    style_h = mix_u64(style_h, cfp.style_hash);
                    text_bytes = text_bytes.saturating_add(cfp.text_bytes);
                }
            }
        }
        let content_hash = mix_u64(mix_u64(text_h, style_h), t.summary_mask.flags() as u64);
        Self {
            content_hash,
            text_hash: text_h,
            style_hash: style_h,
            kind_tag: 2,
            text_bytes,
        }
    }
}

fn hash_inline(inline: &InlineNode, text_h: &mut u64, style_h: &mut u64, text_bytes: &mut u32) {
    match inline {
        InlineNode::Run(r) => hash_run(r, text_h, style_h, text_bytes),
        InlineNode::Inserted { meta, runs, .. }
        | InlineNode::Deleted { meta, runs, .. }
        | InlineNode::MovedFrom { meta, runs, .. }
        | InlineNode::MovedTo { meta, runs, .. } => {
            *style_h = mix_bytes(*style_h, meta.author.as_bytes());
            for r in runs {
                hash_run(r, text_h, style_h, text_bytes);
            }
        }
        InlineNode::BookmarkStart { id, name, .. } => {
            *style_h = mix_bytes(mix_bytes(*style_h, id.as_bytes()), name.as_bytes());
        }
        InlineNode::BookmarkEnd { id, .. }
        | InlineNode::CommentRangeStart { id, .. }
        | InlineNode::CommentRangeEnd { id, .. } => {
            *style_h = mix_bytes(*style_h, id.as_bytes());
        }
        InlineNode::Hyperlink(hl) => {
            if let Some(rid) = &hl.r_id {
                *style_h = mix_bytes(*style_h, rid.as_bytes());
            }
            if let Some(anc) = &hl.anchor {
                *style_h = mix_bytes(*style_h, anc.as_bytes());
            }
            for ch in &hl.children {
                hash_inline(ch, text_h, style_h, text_bytes);
            }
        }
        InlineNode::SimpleField(fld) => {
            *style_h = mix_bytes(*style_h, fld.instr.as_bytes());
            for ch in &fld.children {
                hash_inline(ch, text_h, style_h, text_bytes);
            }
        }
        InlineNode::Sdt(sdt) => {
            if let Some(t) = sdt.tag() {
                *style_h = mix_bytes(*style_h, t.as_bytes());
            }
            for ch in &sdt.children {
                hash_inline(ch, text_h, style_h, text_bytes);
            }
        }
        InlineNode::SmartTag(st) => {
            *style_h = mix_bytes(*style_h, st.element.as_bytes());
            for ch in &st.children {
                hash_inline(ch, text_h, style_h, text_bytes);
            }
        }
        InlineNode::Opaque(el) => {
            let txt = el.deep_text_concat();
            *text_h = mix_bytes(*text_h, txt.as_bytes());
            *style_h = mix_bytes(*style_h, el.qname.as_bytes());
            *text_bytes = text_bytes.saturating_add(txt.len() as u32);
        }
    }
}

fn hash_run(r: &Run, text_h: &mut u64, style_h: &mut u64, text_bytes: &mut u32) {
    let rbits = RunPropsBits::from_run_props(&r.props).bits();
    *style_h = mix_u64(*style_h, rbits);
    if let Some(sz) = r.props.size_hps {
        *style_h = mix_u64(*style_h, sz.0 as u64);
    }
    if let Some(col) = &r.props.color_hex {
        *style_h = mix_bytes(*style_h, col.as_bytes());
    }
    for item in &r.items {
        match item {
            RunItem::Text(t) | RunItem::DeletedText(t) => {
                *text_h = mix_bytes(*text_h, t.as_bytes());
                *text_bytes = text_bytes.saturating_add(t.len() as u32);
            }
            RunItem::Tab => {
                *text_h = mix_u64(*text_h, 0x09);
                *text_bytes = text_bytes.saturating_add(1);
            }
            RunItem::Break(kind) => {
                *text_h = mix_u64(*text_h, 0x0A);
                if let Some(k) = kind {
                    *style_h = mix_bytes(*style_h, k.as_bytes());
                }
            }
            RunItem::FootnoteReference { id, .. } | RunItem::EndnoteReference { id, .. } => {
                *style_h = mix_u64(*style_h, *id as u64);
            }
            RunItem::CommentReference { id, .. } => {
                *style_h = mix_bytes(*style_h, id.as_bytes());
            }
            RunItem::Opaque(el) => {
                *style_h = mix_bytes(*style_h, el.qname.as_bytes());
            }
        }
    }
}

/// Copy-on-write document block snapshot using `Arc<Block>` with cached per-block fingerprints.
/// Cloning a snapshot is O(N) pointer bumps (no deep `Block` clone), and mutating a single block
/// clones only that one block via `Arc::make_mut` while updating its fingerprint in O(1).
#[derive(Debug, Clone)]
pub struct CowDocumentSnapshot {
    blocks: Vec<Arc<Block>>,
    fingerprints: Vec<BlockFingerprint>,
    generation: u64,
}

impl CowDocumentSnapshot {
    /// Builds a COW snapshot from a `WordDocument`.
    pub fn from_document(doc: &WordDocument) -> Self {
        let mut blocks = Vec::with_capacity(doc.body.blocks.len());
        let mut fingerprints = Vec::with_capacity(doc.body.blocks.len());
        for b in &doc.body.blocks {
            fingerprints.push(BlockFingerprint::compute(b));
            blocks.push(Arc::new(b.clone()));
        }
        Self {
            blocks,
            fingerprints,
            generation: 1,
        }
    }

    /// Number of blocks in this snapshot.
    #[inline]
    pub fn len(&self) -> usize {
        self.blocks.len()
    }

    /// Returns `true` if the snapshot contains zero blocks.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }

    /// Returns the monotonic mutation generation counter.
    #[inline]
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Borrows all cached fingerprints.
    #[inline]
    pub fn fingerprints(&self) -> &[BlockFingerprint] {
        &self.fingerprints
    }

    /// Borrows a block by index.
    #[inline]
    pub fn get(&self, idx: usize) -> Option<&Block> {
        self.blocks.get(idx).map(Arc::as_ref)
    }

    /// Returns the `Arc` strong reference count for block `idx` (proves COW sharing).
    #[inline]
    pub fn ref_count(&self, idx: usize) -> Option<usize> {
        self.blocks.get(idx).map(Arc::strong_count)
    }

    /// Mutates a single block copy-on-write, recomputing its summary mask and fingerprint.
    pub fn update_block<F>(&mut self, idx: usize, f: F) -> bool
    where
        F: FnOnce(&mut Block),
    {
        let Some(slot) = self.blocks.get_mut(idx) else {
            return false;
        };
        let block = Arc::make_mut(slot);
        f(block);
        block.recompute_summary_mask();
        self.fingerprints[idx] = BlockFingerprint::compute(block);
        self.generation += 1;
        true
    }

    /// Inserts a new block at `idx`.
    pub fn insert_block(&mut self, idx: usize, mut block: Block) {
        block.recompute_summary_mask();
        let fp = BlockFingerprint::compute(&block);
        let clamped = idx.min(self.blocks.len());
        self.blocks.insert(clamped, Arc::new(block));
        self.fingerprints.insert(clamped, fp);
        self.generation += 1;
    }

    /// Removes the block at `idx`, returning its `Arc<Block>` if in range.
    pub fn remove_block(&mut self, idx: usize) -> Option<Arc<Block>> {
        if idx >= self.blocks.len() {
            return None;
        }
        self.fingerprints.remove(idx);
        self.generation += 1;
        Some(self.blocks.remove(idx))
    }

    /// Computes a prefix/suffix COW diff plan transforming `self` into `next`.
    pub fn diff_to(&self, next: &Self) -> BlockDiffPlan {
        diff_block_fingerprints(&self.fingerprints, &next.fingerprints)
    }
}

/// Granular block-level diff operation produced by `diff_block_fingerprints`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BlockDiffOp {
    Keep {
        old_idx: usize,
        new_idx: usize,
    },
    Modify {
        old_idx: usize,
        new_idx: usize,
        text_changed: bool,
        style_changed: bool,
    },
    Insert {
        new_idx: usize,
    },
    Delete {
        old_idx: usize,
    },
    Move {
        old_idx: usize,
        new_idx: usize,
    },
}

/// Complete diff plan between two document snapshots, including prefix/suffix skip counts
/// and dirty-range bounds for incremental layout and query index invalidation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockDiffPlan {
    pub unchanged_prefix: usize,
    pub unchanged_suffix: usize,
    pub ops: Vec<BlockDiffOp>,
    pub dirty_old_range: Option<(usize, usize)>,
    pub dirty_new_range: Option<(usize, usize)>,
}

impl BlockDiffPlan {
    /// Returns `true` if both snapshots have identical block sequences.
    #[inline]
    pub fn is_identical(&self) -> bool {
        self.dirty_old_range.is_none() && self.dirty_new_range.is_none()
    }

    /// Counts non-`Keep` mutation operations in this diff plan.
    pub fn mutation_count(&self) -> usize {
        self.ops
            .iter()
            .filter(|op| !matches!(op, BlockDiffOp::Keep { .. }))
            .count()
    }
}

/// Performs O(prefix + suffix) fast trimming followed by unique-fingerprint move/LCS matching
/// on the mutated middle window.
pub fn diff_block_fingerprints(
    old_fps: &[BlockFingerprint],
    new_fps: &[BlockFingerprint],
) -> BlockDiffPlan {
    let mut prefix = 0usize;
    while prefix < old_fps.len() && prefix < new_fps.len() && old_fps[prefix] == new_fps[prefix] {
        prefix += 1;
    }

    let mut suffix = 0usize;
    while prefix + suffix < old_fps.len()
        && prefix + suffix < new_fps.len()
        && old_fps[old_fps.len() - 1 - suffix] == new_fps[new_fps.len() - 1 - suffix]
    {
        suffix += 1;
    }

    let old_end = old_fps.len() - suffix;
    let new_end = new_fps.len() - suffix;
    if prefix == old_end && prefix == new_end {
        return BlockDiffPlan {
            unchanged_prefix: prefix,
            unchanged_suffix: suffix,
            ops: Vec::new(),
            dirty_old_range: None,
            dirty_new_range: None,
        };
    }

    let ops = diff_middle_window(old_fps, new_fps, prefix, old_end, new_end);
    BlockDiffPlan {
        unchanged_prefix: prefix,
        unchanged_suffix: suffix,
        ops,
        dirty_old_range: Some((prefix, old_end)),
        dirty_new_range: Some((prefix, new_end)),
    }
}

fn diff_middle_window(
    old_fps: &[BlockFingerprint],
    new_fps: &[BlockFingerprint],
    prefix: usize,
    old_end: usize,
    new_end: usize,
) -> Vec<BlockDiffOp> {
    let mut new_hash_buckets: HashMap<u64, Vec<usize>> = HashMap::new();
    for (rel, fp) in new_fps[prefix..new_end].iter().enumerate() {
        new_hash_buckets
            .entry(fp.content_hash)
            .or_default()
            .push(prefix + rel);
    }

    let mut matched_old = vec![false; old_end - prefix];
    let mut matched_new = vec![false; new_end - prefix];
    let mut ops = Vec::new();

    for (rel_o, fp) in old_fps[prefix..old_end].iter().enumerate() {
        let old_idx = prefix + rel_o;
        if let Some(bucket) = new_hash_buckets.get_mut(&fp.content_hash) {
            if let Some(pos) = bucket
                .iter()
                .position(|&ni| !matched_new[ni - prefix] && new_fps[ni] == *fp)
            {
                let new_idx = bucket.remove(pos);
                matched_old[rel_o] = true;
                matched_new[new_idx - prefix] = true;
                if old_idx == new_idx {
                    ops.push(BlockDiffOp::Keep { old_idx, new_idx });
                } else {
                    ops.push(BlockDiffOp::Move { old_idx, new_idx });
                }
            }
        }
    }

    let rem_old: Vec<usize> = (prefix..old_end)
        .filter(|&i| !matched_old[i - prefix])
        .collect();
    let rem_new: Vec<usize> = (prefix..new_end)
        .filter(|&i| !matched_new[i - prefix])
        .collect();

    let pair_len = rem_old.len().min(rem_new.len());
    for k in 0..pair_len {
        let oi = rem_old[k];
        let ni = rem_new[k];
        let ofp = old_fps[oi];
        let nfp = new_fps[ni];
        if ofp.kind_tag == nfp.kind_tag {
            ops.push(BlockDiffOp::Modify {
                old_idx: oi,
                new_idx: ni,
                text_changed: ofp.text_hash != nfp.text_hash,
                style_changed: ofp.style_hash != nfp.style_hash,
            });
        } else {
            ops.push(BlockDiffOp::Delete { old_idx: oi });
            ops.push(BlockDiffOp::Insert { new_idx: ni });
        }
    }
    for &oi in &rem_old[pair_len..] {
        ops.push(BlockDiffOp::Delete { old_idx: oi });
    }
    for &ni in &rem_new[pair_len..] {
        ops.push(BlockDiffOp::Insert { new_idx: ni });
    }
    ops
}
