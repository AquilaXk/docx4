// SPDX-License-Identifier: MIT OR Apache-2.0
//! Deterministic multi-peer network simulator (reordering, duplication, partition,
//! healing, anti-entropy sync) and Presence/Awareness cursor & selection projection
//! across concurrent OT and CRDT operations.

use std::collections::{BTreeMap, BTreeSet};

use crate::crdt_clock::{CausalDeliveryBuffer, CausalEnvelope, ElemId, SiteId, VectorClock};
use crate::crdt_peritext::{RichCrdtDocument, RichCrdtOp};
use crate::crdt_rga::{RgaOp, RgaTextCrdt};
use crate::structural_ot::{transform_doc_pos_structural, StructuralOp};
use crate::{transform_doc_pos, CollabOp, DocPos};

/// Remote peer selection range (collapsed when `anchor == focus`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PeerSelection {
    pub anchor: DocPos,
    pub focus: DocPos,
}

impl PeerSelection {
    /// Creates a collapsed caret selection at `pos`.
    #[inline]
    pub const fn collapsed(pos: DocPos) -> Self {
        Self {
            anchor: pos,
            focus: pos,
        }
    }

    /// Creates a selection range from `anchor` to `focus`.
    #[inline]
    pub const fn range(anchor: DocPos, focus: DocPos) -> Self {
        Self { anchor, focus }
    }

    /// Returns `true` when the selection is collapsed to a single caret.
    #[inline]
    pub const fn is_collapsed(&self) -> bool {
        self.anchor.block == self.focus.block && self.anchor.utf8_offset == self.focus.utf8_offset
    }

    /// Projects both endpoints across a `CollabOp`.
    pub(crate) fn project_against_collab_op(&self, op: &CollabOp) -> Self {
        if self.is_collapsed() {
            let p = transform_doc_pos(self.focus, op, true);
            Self::collapsed(p)
        } else {
            Self {
                anchor: transform_doc_pos(self.anchor, op, false),
                focus: transform_doc_pos(self.focus, op, true),
            }
        }
    }

    /// Projects both endpoints across a `StructuralOp`.
    pub(crate) fn project_against_structural_op(&self, op: &StructuralOp) -> Self {
        if self.is_collapsed() {
            let p = transform_doc_pos_structural(self.focus, op, true);
            Self::collapsed(p)
        } else {
            Self {
                anchor: transform_doc_pos_structural(self.anchor, op, false),
                focus: transform_doc_pos_structural(self.focus, op, true),
            }
        }
    }
}

/// CRDT-anchored peer cursor/selection pinned to stable `ElemId`s so remote
/// edits automatically preserve exact semantic caret placement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CrdtAnchoredSelection {
    pub para_id: ElemId,
    pub anchor_elem: Option<ElemId>,
    pub focus_elem: Option<ElemId>,
}

impl CrdtAnchoredSelection {
    /// Resolves this CRDT-anchored selection into current `(anchor_utf8, focus_utf8)` offsets.
    pub(crate) fn resolve_utf8_in(&self, crdt: &RgaTextCrdt) -> (usize, usize) {
        let a = self
            .anchor_elem
            .and_then(|id| crdt.utf8_offset_of_elem(id))
            .unwrap_or_else(|| crdt.visible_utf8_len());
        let f = self
            .focus_elem
            .and_then(|id| crdt.utf8_offset_of_elem(id))
            .unwrap_or_else(|| crdt.visible_utf8_len());
        (a, f)
    }

    /// Anchors a `(anchor_utf8, focus_utf8)` selection against the current `RgaTextCrdt` elements.
    pub fn anchor_from_utf8(
        para_id: ElemId,
        crdt: &RgaTextCrdt,
        anchor_utf8: usize,
        focus_utf8: usize,
    ) -> Self {
        Self {
            para_id,
            anchor_elem: crdt.elem_id_at_utf8_offset(anchor_utf8),
            focus_elem: crdt.elem_id_at_utf8_offset(focus_utf8),
        }
    }
}

/// Live presence & awareness record for a single remote collaborator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerAwarenessState {
    pub site: SiteId,
    pub author: String,
    pub color_hex: String,
    pub selection: PeerSelection,
    pub crdt_selection: Option<CrdtAnchoredSelection>,
    pub active_table_cell: Option<(u32, u32, u32)>,
    pub last_heartbeat_ms: u64,
    pub state_version: u64,
}

/// Tracks awareness state for all remote collaborators, projecting selections
/// through local and remote OT/CRDT edits and pruning stale disconnected peers.
#[derive(Debug, Clone, Default)]
pub struct PresenceTracker {
    peers: BTreeMap<SiteId, PeerAwarenessState>,
}

impl PresenceTracker {
    /// Creates an empty presence tracker.
    pub fn new() -> Self {
        Self::default()
    }

    /// Inserts or updates a remote peer's awareness state if `state_version` is newer.
    pub fn upsert_peer(&mut self, incoming: PeerAwarenessState) -> bool {
        if let Some(existing) = self.peers.get(&incoming.site) {
            if incoming.state_version < existing.state_version {
                return false;
            }
        }
        self.peers.insert(incoming.site, incoming);
        true
    }

    /// Returns a peer's current awareness state.
    pub fn peer(&self, site: SiteId) -> Option<&PeerAwarenessState> {
        self.peers.get(&site)
    }

    /// Returns the count of currently tracked peers.
    #[inline]
    pub fn peer_count(&self) -> usize {
        self.peers.len()
    }

    /// Projects all peers (except `exclude_site`) across an applied `CollabOp`.
    pub fn project_all_against_collab_op(&mut self, op: &CollabOp, exclude_site: Option<SiteId>) {
        for (&site, state) in &mut self.peers {
            if exclude_site == Some(site) {
                continue;
            }
            state.selection = state.selection.project_against_collab_op(op);
        }
    }

    /// Projects all peers (except `exclude_site`) across an applied `StructuralOp`.
    pub fn project_all_against_structural_op(
        &mut self,
        op: &StructuralOp,
        exclude_site: Option<SiteId>,
    ) {
        for (&site, state) in &mut self.peers {
            if exclude_site == Some(site) {
                continue;
            }
            state.selection = state.selection.project_against_structural_op(op);
        }
    }

    /// Refreshes every CRDT-anchored peer's resolved `DocPos` selection against `doc`.
    pub fn refresh_crdt_selections(&mut self, doc: &RichCrdtDocument) {
        let vis_ids = doc.visible_paragraph_ids();
        for state in self.peers.values_mut() {
            let Some(anchored) = state.crdt_selection else {
                continue;
            };
            let Some(block_idx) = vis_ids.iter().position(|&id| id == anchored.para_id) else {
                continue;
            };
            if let Some(para) = doc.paragraph(anchored.para_id) {
                let (a_off, f_off) = anchored.resolve_utf8_in(&para.text);
                state.selection = PeerSelection::range(
                    DocPos::new(block_idx as u32, a_off as u32),
                    DocPos::new(block_idx as u32, f_off as u32),
                );
            }
        }
    }

    /// Removes peers whose last heartbeat is older than `now_ms - ttl_ms`.
    pub fn prune_stale_peers(&mut self, now_ms: u64, ttl_ms: u64) -> Vec<SiteId> {
        let cutoff = now_ms.saturating_sub(ttl_ms);
        let stale: Vec<SiteId> = self
            .peers
            .iter()
            .filter_map(|(&site, st)| {
                if st.last_heartbeat_ms < cutoff {
                    Some(site)
                } else {
                    None
                }
            })
            .collect();
        for site in &stale {
            self.peers.remove(site);
        }
        stale
    }
}

/// Complete CRDT peer replica pairing a `RichCrdtDocument` with a `CausalDeliveryBuffer`.
#[derive(Debug, Clone)]
pub struct CrdtPeerNode {
    pub doc: RichCrdtDocument,
    pub buffer: CausalDeliveryBuffer<RichCrdtOp>,
    pub outbox: Vec<CausalEnvelope<RichCrdtOp>>,
    next_packet_seq: u64,
}

impl CrdtPeerNode {
    /// Creates a peer node initialized from a shared seed document.
    pub fn new(doc: RichCrdtDocument) -> Self {
        let mut buffer = CausalDeliveryBuffer::default();
        for (site, seq) in doc.vector_clock().iter() {
            buffer.record_local_event(site, seq);
        }
        Self {
            doc,
            buffer,
            outbox: Vec::new(),
            next_packet_seq: 0,
        }
    }

    /// Wraps a locally produced `RichCrdtOp` into a causally-tagged envelope.
    pub fn enqueue_local_op(&mut self, op: RichCrdtOp) -> CausalEnvelope<RichCrdtOp> {
        let site = self.doc.site();
        let deps = self.buffer.delivered_clock().clone();
        self.next_packet_seq = self.next_packet_seq.saturating_add(1);
        let seq = self.next_packet_seq;
        self.buffer.record_local_event(site, seq);
        let env = CausalEnvelope {
            origin_site: site,
            origin_seq: seq,
            lamport_clock: self.doc.lamport_clock(),
            causal_deps: deps,
            payload: op,
        };
        self.outbox.push(env.clone());
        env
    }

    /// Receives a potentially out-of-order or duplicate causal envelope and applies
    /// every packet that becomes causally ready.
    pub(crate) fn receive_envelope(
        &mut self,
        env: CausalEnvelope<RichCrdtOp>,
    ) -> Result<usize, &'static str> {
        let ready = self.buffer.push_and_drain(env)?;
        let count = ready.len();
        for pkt in ready {
            self.doc.apply_remote_op(&pkt.payload);
        }
        Ok(count)
    }

    /// Synchronizes directly with another peer by exchanging missing anti-entropy deltas.
    pub fn anti_entropy_pull_from(&mut self, other: &Self) -> usize {
        let missing = other.doc.extract_delta_since(self.doc.vector_clock());
        let mut applied = 0usize;
        for op in &missing {
            if self.doc.apply_remote_op(op) {
                applied += 1;
            }
        }
        for (site, seq) in other.buffer.delivered_clock().iter() {
            self.buffer.record_local_event(site, seq);
        }
        applied
    }
}

/// Deterministic multi-peer mesh network simulator supporting arbitrary packet
/// permutations, duplicate injection, and network partitions/healing.
#[derive(Debug, Clone, Default)]
pub struct DeterministicMeshSim {
    in_flight: Vec<(SiteId, CausalEnvelope<RichCrdtOp>)>,
    blocked_links: BTreeSet<(SiteId, SiteId)>,
    delivered_packets: usize,
}

impl DeterministicMeshSim {
    /// Creates an empty deterministic mesh simulator.
    pub fn new() -> Self {
        Self::default()
    }

    /// Broadcasts `env` from `sender` to all `recipients`.
    pub fn broadcast(
        &mut self,
        sender: SiteId,
        recipients: &[SiteId],
        env: &CausalEnvelope<RichCrdtOp>,
    ) {
        for &target in recipients {
            if target != sender {
                self.in_flight.push((target, env.clone()));
            }
        }
    }

    /// Partitions two peer groups so messages between them cannot cross until healed.
    pub fn partition(&mut self, group_a: &[SiteId], group_b: &[SiteId]) {
        for &a in group_a {
            for &b in group_b {
                self.blocked_links.insert((a, b));
                self.blocked_links.insert((b, a));
            }
        }
    }

    /// Heals all active network partitions.
    pub fn heal_all_partitions(&mut self) {
        self.blocked_links.clear();
    }

    /// Deterministically permutes in-flight packets using an xorshift64 PRNG seed.
    pub fn shuffle_in_flight(&mut self, mut seed: u64) {
        if seed == 0 {
            seed = 0x9E37_79B9_7F4A_7C15;
        }
        let n = self.in_flight.len();
        for i in (1..n).rev() {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let j = (seed as usize) % (i + 1);
            self.in_flight.swap(i, j);
        }
    }

    /// Duplicates every `stride`-th in-flight packet to test idempotency under retransmits.
    pub fn inject_duplicates(&mut self, stride: usize) {
        if stride == 0 {
            return;
        }
        let extra: Vec<_> = self
            .in_flight
            .iter()
            .enumerate()
            .filter_map(|(i, item)| {
                if i % stride == 0 {
                    Some(item.clone())
                } else {
                    None
                }
            })
            .collect();
        self.in_flight.extend(extra);
    }

    /// Delivers all non-partitioned in-flight packets to `peers`, leaving blocked packets queued.
    pub fn deliver_available(
        &mut self,
        peers: &mut BTreeMap<SiteId, CrdtPeerNode>,
    ) -> Result<usize, &'static str> {
        let queued = std::mem::take(&mut self.in_flight);
        let mut kept = Vec::new();
        let mut count = 0usize;
        for (target, env) in queued {
            if self.blocked_links.contains(&(env.origin_site, target)) {
                kept.push((target, env));
                continue;
            }
            if let Some(node) = peers.get_mut(&target) {
                node.receive_envelope(env)?;
                count += 1;
                self.delivered_packets += 1;
            }
        }
        self.in_flight = kept;
        Ok(count)
    }

    /// Returns the total packets delivered so far.
    #[inline]
    pub const fn delivered_count(&self) -> usize {
        self.delivered_packets
    }

    /// Returns the number of packets still in flight or held behind a partition.
    #[inline]
    pub fn in_flight_count(&self) -> usize {
        self.in_flight.len()
    }
}

/// Applies an `RgaOp` list in any permutation to a fresh replica and verifies
/// that all permutations converge to identical text and vector clocks.
pub fn verify_rga_permutation_convergence(
    initial_text: &str,
    ops: &[RgaOp],
    order_a: &[usize],
    order_b: &[usize],
) -> bool {
    let mut rep_a = RgaTextCrdt::with_initial_text(SiteId(100), SiteId(0), initial_text);
    let mut rep_b = RgaTextCrdt::with_initial_text(SiteId(200), SiteId(0), initial_text);
    for &idx in order_a {
        if let Some(op) = ops.get(idx) {
            rep_a.apply_remote_op(op);
        }
    }
    for &idx in order_b {
        if let Some(op) = ops.get(idx) {
            rep_b.apply_remote_op(op);
        }
    }
    rep_a.to_plain_string() == rep_b.to_plain_string()
        && rep_a.vector_clock() == rep_b.vector_clock()
        && rep_a.verify_invariants().is_ok()
        && rep_b.verify_invariants().is_ok()
}

/// Computes the global stability horizon across a set of `CrdtPeerNode`s.
pub fn compute_cluster_stability_horizon(peers: &BTreeMap<SiteId, CrdtPeerNode>) -> VectorClock {
    let sites: Vec<SiteId> = peers.keys().copied().collect();
    let clocks: Vec<&VectorClock> = peers.values().map(|p| p.doc.vector_clock()).collect();
    VectorClock::stability_horizon(&clocks, &sites)
}
