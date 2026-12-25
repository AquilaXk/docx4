// SPDX-License-Identifier: MIT OR Apache-2.0
//! Deterministic Replicated Growable Array (RGA) sequence CRDT with Lamport clocks,
//! vector clocks, non-interleaving sibling tie-breaking, tombstone GC with stability
//! horizon, UTF-8 boundary indexing, and anti-entropy delta extraction.

use std::collections::{BTreeMap, BTreeSet};

use crate::crdt_clock::{ElemId, LamportClock, SiteId, VectorClock};

/// Single character node stored inside an `RgaTextCrdt`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RgaNode {
    pub id: ElemId,
    pub origin_left: ElemId,
    pub origin_right: Option<ElemId>,
    pub ch: char,
    pub deleted: bool,
    pub deleted_at: Option<ElemId>,
    pub origin_seq: u64,
    pub deleted_seq: Option<(SiteId, u64)>,
}

/// Replicated operation emitted and consumed by `RgaTextCrdt`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RgaOp {
    Insert {
        id: ElemId,
        origin_left: ElemId,
        origin_right: Option<ElemId>,
        ch: char,
        site_seq: u64,
    },
    Delete {
        target: ElemId,
        deleted_at: ElemId,
        site_seq: u64,
    },
    Batch(Vec<RgaOp>),
}

impl RgaOp {
    /// Returns the highest Lamport clock referenced by this operation.
    pub fn max_lamport(&self) -> u64 {
        match self {
            RgaOp::Insert { id, .. } => id.clock,
            RgaOp::Delete { deleted_at, .. } => deleted_at.clock,
            RgaOp::Batch(ops) => ops.iter().map(RgaOp::max_lamport).max().unwrap_or(0),
        }
    }

    /// Returns the number of atomic character operations contained in `self`.
    pub fn atomic_len(&self) -> usize {
        match self {
            RgaOp::Insert { .. } | RgaOp::Delete { .. } => 1,
            RgaOp::Batch(ops) => ops.iter().map(RgaOp::atomic_len).sum(),
        }
    }
}

/// Summary statistics produced by stability-horizon tombstone garbage collection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TombstoneGcStats {
    pub inspected: usize,
    pub collected: usize,
    pub retained_tombstones: usize,
    pub reanchored_origins: usize,
}

/// Deterministic sequence CRDT for UTF-8 text supporting concurrent multi-peer edits,
/// idempotent out-of-order replay, and safe stability-horizon tombstone compaction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RgaTextCrdt {
    site: SiteId,
    lamport: LamportClock,
    vclock: VectorClock,
    nodes: Vec<RgaNode>,
    index_by_id: BTreeMap<ElemId, usize>,
    visible_char_count: usize,
    visible_utf8_bytes: usize,
    tombstone_count: usize,
    op_log: Vec<(SiteId, u64, RgaOp)>,
}

impl RgaTextCrdt {
    /// Creates an empty RGA sequence CRDT bound to `site`.
    pub fn new(site: SiteId) -> Self {
        Self {
            site,
            lamport: LamportClock::default(),
            vclock: VectorClock::new(),
            nodes: Vec::new(),
            index_by_id: BTreeMap::new(),
            visible_char_count: 0,
            visible_utf8_bytes: 0,
            tombstone_count: 0,
            op_log: Vec::new(),
        }
    }

    /// Initializes an RGA replica populated with initial UTF-8 text from a canonical origin.
    pub fn with_initial_text(site: SiteId, initial_site: SiteId, text: &str) -> Self {
        let mut crdt = Self::new(initial_site);
        if !text.is_empty() {
            let _ops = crdt.local_insert_str(0, text);
        }
        crdt.site = site;
        crdt
    }

    /// Returns the owning site identifier.
    #[inline]
    pub const fn site(&self) -> SiteId {
        self.site
    }

    /// Returns the current Lamport logical clock value.
    #[inline]
    pub const fn lamport_clock(&self) -> u64 {
        self.lamport.0
    }

    /// Returns the replica's current vector clock.
    #[inline]
    pub fn vector_clock(&self) -> &VectorClock {
        &self.vclock
    }

    /// Returns the number of visible Unicode scalar values.
    #[inline]
    pub const fn visible_char_len(&self) -> usize {
        self.visible_char_count
    }

    /// Returns the visible UTF-8 byte length.
    #[inline]
    pub const fn visible_utf8_len(&self) -> usize {
        self.visible_utf8_bytes
    }

    /// Returns the total internal node count including tombstones.
    #[inline]
    pub fn total_node_count(&self) -> usize {
        self.nodes.len()
    }

    /// Returns the number of tombstoned nodes currently retained.
    #[inline]
    pub const fn tombstone_count(&self) -> usize {
        self.tombstone_count
    }

    /// Materializes the current visible UTF-8 string in `O(n)`.
    pub fn to_plain_string(&self) -> String {
        let mut out = String::with_capacity(self.visible_utf8_bytes);
        for node in &self.nodes {
            if !node.deleted {
                out.push(node.ch);
            }
        }
        out
    }

    /// Returns the `ElemId` of the visible character at UTF-8 byte offset `utf8_offset`.
    pub fn elem_id_at_utf8_offset(&self, utf8_offset: usize) -> Option<ElemId> {
        let mut bytes = 0usize;
        for node in &self.nodes {
            if node.deleted {
                continue;
            }
            if bytes == utf8_offset {
                return Some(node.id);
            }
            bytes += node.ch.len_utf8();
            if bytes > utf8_offset {
                return None;
            }
        }
        None
    }

    /// Returns the visible UTF-8 byte offset of `id` (or the position where it would lie if deleted).
    pub fn utf8_offset_of_elem(&self, id: ElemId) -> Option<usize> {
        let target_idx = *self.index_by_id.get(&id)?;
        let mut bytes = 0usize;
        for node in &self.nodes[..target_idx] {
            if !node.deleted {
                bytes += node.ch.len_utf8();
            }
        }
        Some(bytes)
    }

    /// Returns the visible character index (0-based) of `id`, or `None` if absent.
    pub fn visible_char_index_of(&self, id: ElemId) -> Option<usize> {
        let target_idx = *self.index_by_id.get(&id)?;
        let mut count = 0usize;
        for node in &self.nodes[..target_idx] {
            if !node.deleted {
                count += 1;
            }
        }
        Some(count)
    }

    /// Returns the `ElemId` immediately before `utf8_offset` (or `ElemId::ROOT` at offset 0)
    /// and the optional `ElemId` immediately at `utf8_offset`.
    pub fn boundary_neighbors_at_utf8(&self, utf8_offset: usize) -> (ElemId, Option<ElemId>) {
        let mut bytes = 0usize;
        let mut left = ElemId::ROOT;
        for node in &self.nodes {
            if node.deleted {
                continue;
            }
            if bytes >= utf8_offset {
                return (left, Some(node.id));
            }
            left = node.id;
            bytes += node.ch.len_utf8();
        }
        (left, None)
    }

    /// Performs a local UTF-8 string insertion at `utf8_offset`, returning the emitted `RgaOp`.
    pub fn local_insert_str(&mut self, utf8_offset: usize, text: &str) -> RgaOp {
        if text.is_empty() {
            return RgaOp::Batch(Vec::new());
        }
        let clamped = utf8_offset.min(self.visible_utf8_bytes);
        let (mut prev_id, right_id) = self.boundary_neighbors_at_utf8(clamped);
        let mut ops = Vec::with_capacity(text.chars().count());
        for ch in text.chars() {
            let clock = self.lamport.tick();
            let seq = self.vclock.increment(self.site);
            let id = ElemId::new(clock, self.site);
            let op = RgaOp::Insert {
                id,
                origin_left: prev_id,
                origin_right: right_id,
                ch,
                site_seq: seq,
            };
            self.integrate_insert(id, prev_id, right_id, ch, seq);
            self.op_log.push((self.site, seq, op.clone()));
            ops.push(op);
            prev_id = id;
        }
        if ops.len() == 1 {
            ops.into_iter().next().unwrap_or(RgaOp::Batch(Vec::new()))
        } else {
            RgaOp::Batch(ops)
        }
    }

    /// Performs a local deletion of visible characters overlapping `[start_utf8, end_utf8)`.
    pub fn local_delete_utf8_range(&mut self, start_utf8: usize, end_utf8: usize) -> RgaOp {
        if start_utf8 >= end_utf8 || start_utf8 >= self.visible_utf8_bytes {
            return RgaOp::Batch(Vec::new());
        }
        let targets = self.collect_visible_ids_in_range(start_utf8, end_utf8);
        let mut ops = Vec::with_capacity(targets.len());
        for target in targets {
            let clock = self.lamport.tick();
            let seq = self.vclock.increment(self.site);
            let deleted_at = ElemId::new(clock, self.site);
            let op = RgaOp::Delete {
                target,
                deleted_at,
                site_seq: seq,
            };
            self.integrate_delete(target, deleted_at, seq);
            self.op_log.push((self.site, seq, op.clone()));
            ops.push(op);
        }
        if ops.len() == 1 {
            ops.into_iter().next().unwrap_or(RgaOp::Batch(Vec::new()))
        } else {
            RgaOp::Batch(ops)
        }
    }

    /// Applies a remote `RgaOp` idempotently, updating Lamport and vector clocks.
    pub fn apply_remote_op(&mut self, op: &RgaOp) -> bool {
        match op {
            RgaOp::Insert {
                id,
                origin_left,
                origin_right,
                ch,
                site_seq,
            } => {
                self.lamport.witness(id.clock);
                self.vclock.observe(id.site, *site_seq);
                let changed =
                    self.integrate_insert(*id, *origin_left, *origin_right, *ch, *site_seq);
                if changed {
                    self.op_log.push((id.site, *site_seq, op.clone()));
                }
                changed
            }
            RgaOp::Delete {
                target,
                deleted_at,
                site_seq,
            } => {
                self.lamport.witness(deleted_at.clock);
                self.vclock.observe(deleted_at.site, *site_seq);
                let changed = self.integrate_delete(*target, *deleted_at, *site_seq);
                if changed {
                    self.op_log.push((deleted_at.site, *site_seq, op.clone()));
                }
                changed
            }
            RgaOp::Batch(ops) => {
                let mut any = false;
                for sub in ops {
                    if self.apply_remote_op(sub) {
                        any = true;
                    }
                }
                any
            }
        }
    }

    /// Extracts operations unknown to `remote_clock` for anti-entropy synchronization.
    pub fn extract_delta_since(&self, remote_clock: &VectorClock) -> Vec<RgaOp> {
        let mut out = Vec::new();
        for (site, seq, op) in &self.op_log {
            if *seq > remote_clock.get(*site) {
                out.push(op.clone());
            }
        }
        out
    }

    /// Runs tombstone garbage collection for deleted nodes stably observed by every
    /// peer in `stability_horizon`, re-anchoring dependent `origin_left` links safely.
    pub fn gc_tombstones(&mut self, stability_horizon: &VectorClock) -> TombstoneGcStats {
        let (inspected, removable) = self.find_collectible_tombstones(stability_horizon);
        let mut stats = TombstoneGcStats {
            inspected,
            retained_tombstones: self.tombstone_count,
            ..TombstoneGcStats::default()
        };
        if removable.is_empty() {
            return stats;
        }
        let replacement = self.compute_reanchor_map(&removable);
        let mut kept = Vec::with_capacity(self.nodes.len().saturating_sub(removable.len()));
        for mut node in self.nodes.drain(..) {
            if removable.contains(&node.id) {
                stats.collected += 1;
                continue;
            }
            if let Some(&new_left) = replacement.get(&node.origin_left) {
                node.origin_left = new_left;
                stats.reanchored_origins += 1;
            }
            if node
                .origin_right
                .map(|or| removable.contains(&or))
                .unwrap_or(false)
            {
                node.origin_right = None;
            }
            kept.push(node);
        }
        self.nodes = kept;
        self.rebuild_index();
        self.tombstone_count = self.tombstone_count.saturating_sub(stats.collected);
        stats.retained_tombstones = self.tombstone_count;
        stats
    }

    fn find_collectible_tombstones(&self, horizon: &VectorClock) -> (usize, BTreeSet<ElemId>) {
        let mut inspected = 0usize;
        let mut removable = BTreeSet::new();
        for node in &self.nodes {
            if !node.deleted {
                continue;
            }
            inspected += 1;
            let insert_stable = horizon.get(node.id.site) >= node.origin_seq;
            let delete_stable = node
                .deleted_seq
                .map(|(dsite, dseq)| horizon.get(dsite) >= dseq)
                .unwrap_or(false);
            if insert_stable && delete_stable {
                removable.insert(node.id);
            }
        }
        (inspected, removable)
    }

    /// Iterates over all visible `(ElemId, char, utf8_offset)` triples in document order.
    pub fn visible_elements(&self) -> Vec<(ElemId, char, usize)> {
        let mut out = Vec::with_capacity(self.visible_char_count);
        let mut off = 0usize;
        for node in &self.nodes {
            if !node.deleted {
                out.push((node.id, node.ch, off));
                off += node.ch.len_utf8();
            }
        }
        out
    }

    /// Verifies internal RGA structural invariants (index alignment, counters, uniqueness).
    pub fn verify_invariants(&self) -> Result<(), &'static str> {
        if self.index_by_id.len() != self.nodes.len() {
            return Err("RGA index map length mismatch");
        }
        let mut vis_chars = 0usize;
        let mut vis_bytes = 0usize;
        let mut tombs = 0usize;
        for (idx, node) in self.nodes.iter().enumerate() {
            if self.index_by_id.get(&node.id) != Some(&idx) {
                return Err("RGA index entry does not match vector position");
            }
            if node.deleted {
                tombs += 1;
            } else {
                vis_chars += 1;
                vis_bytes += node.ch.len_utf8();
            }
        }
        if vis_chars != self.visible_char_count
            || vis_bytes != self.visible_utf8_bytes
            || tombs != self.tombstone_count
        {
            return Err("RGA cached visible/tombstone counters diverged");
        }
        Ok(())
    }

    fn collect_visible_ids_in_range(&self, start_utf8: usize, end_utf8: usize) -> Vec<ElemId> {
        let mut targets = Vec::new();
        let mut off = 0usize;
        for node in &self.nodes {
            if node.deleted {
                continue;
            }
            let next_off = off + node.ch.len_utf8();
            if next_off > start_utf8 && off < end_utf8 {
                targets.push(node.id);
            }
            off = next_off;
            if off >= end_utf8 {
                break;
            }
        }
        targets
    }

    fn integrate_insert(
        &mut self,
        id: ElemId,
        origin_left: ElemId,
        origin_right: Option<ElemId>,
        ch: char,
        origin_seq: u64,
    ) -> bool {
        if self.index_by_id.contains_key(&id) {
            return false;
        }
        let insert_pos = self.find_insertion_slot(id, origin_left);
        self.nodes.insert(
            insert_pos,
            RgaNode {
                id,
                origin_left,
                origin_right,
                ch,
                deleted: false,
                deleted_at: None,
                origin_seq,
                deleted_seq: None,
            },
        );
        self.visible_char_count += 1;
        self.visible_utf8_bytes += ch.len_utf8();
        self.rebuild_index_from(insert_pos);
        true
    }

    fn find_insertion_slot(&self, id: ElemId, origin_left: ElemId) -> usize {
        let start = if origin_left == ElemId::ROOT {
            0
        } else {
            match self.index_by_id.get(&origin_left) {
                Some(&idx) => idx + 1,
                None => 0,
            }
        };
        let mut pos = start;
        while pos < self.nodes.len() {
            let existing = &self.nodes[pos];
            if existing.id.precedes_rga_sibling(id) {
                pos = self.skip_subtree_after(pos);
            } else {
                break;
            }
        }
        pos
    }

    fn skip_subtree_after(&self, root_idx: usize) -> usize {
        let mut descendants = BTreeSet::new();
        descendants.insert(self.nodes[root_idx].id);
        let mut pos = root_idx + 1;
        while pos < self.nodes.len() {
            if descendants.contains(&self.nodes[pos].origin_left) {
                descendants.insert(self.nodes[pos].id);
                pos += 1;
            } else {
                break;
            }
        }
        pos
    }

    fn integrate_delete(&mut self, target: ElemId, deleted_at: ElemId, site_seq: u64) -> bool {
        let Some(&idx) = self.index_by_id.get(&target) else {
            return false;
        };
        let node = &mut self.nodes[idx];
        if node.deleted {
            if node
                .deleted_at
                .map(|prev| deleted_at > prev)
                .unwrap_or(true)
            {
                node.deleted_at = Some(deleted_at);
                node.deleted_seq = Some((deleted_at.site, site_seq));
            }
            return false;
        }
        node.deleted = true;
        node.deleted_at = Some(deleted_at);
        node.deleted_seq = Some((deleted_at.site, site_seq));
        self.visible_char_count = self.visible_char_count.saturating_sub(1);
        self.visible_utf8_bytes = self.visible_utf8_bytes.saturating_sub(node.ch.len_utf8());
        self.tombstone_count += 1;
        true
    }

    fn compute_reanchor_map(&self, removable: &BTreeSet<ElemId>) -> BTreeMap<ElemId, ElemId> {
        let mut map = BTreeMap::new();
        let mut last_kept = ElemId::ROOT;
        for node in &self.nodes {
            if removable.contains(&node.id) {
                map.insert(node.id, last_kept);
            } else {
                last_kept = node.id;
            }
        }
        map
    }

    fn rebuild_index(&mut self) {
        self.index_by_id.clear();
        for (idx, node) in self.nodes.iter().enumerate() {
            self.index_by_id.insert(node.id, idx);
        }
    }

    fn rebuild_index_from(&mut self, start: usize) {
        for (offset, node) in self.nodes[start..].iter().enumerate() {
            self.index_by_id.insert(node.id, start + offset);
        }
    }
}
