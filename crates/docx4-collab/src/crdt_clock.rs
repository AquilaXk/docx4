// SPDX-License-Identifier: MIT OR Apache-2.0
//! Logical clocks, vector clocks, stability horizons, and causal delivery buffering
//! for deterministic multi-peer CRDT convergence.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

/// Unique collaborator replica identifier in a CRDT session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct SiteId(pub u32);

/// Monotonic Lamport logical timestamp.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct LamportClock(pub u64);

impl LamportClock {
    /// Advances the local clock by one tick and returns the new value.
    #[inline]
    pub fn tick(&mut self) -> u64 {
        self.0 = self.0.saturating_add(1);
        self.0
    }

    /// Updates the local clock upon receiving a remote timestamp.
    #[inline]
    pub fn witness(&mut self, remote: u64) -> u64 {
        self.0 = self.0.max(remote).saturating_add(1);
        self.0
    }
}

/// Globally unique, totally ordered element identifier `(clock, site)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct ElemId {
    pub clock: u64,
    pub site: SiteId,
}

impl ElemId {
    /// Constructs a new element identifier.
    #[inline]
    pub const fn new(clock: u64, site: SiteId) -> Self {
        Self { clock, site }
    }

    /// Sentinel root identifier preceding all inserted elements.
    pub const ROOT: Self = Self {
        clock: 0,
        site: SiteId(0),
    };

    /// Returns `true` if `self` wins RGA sibling precedence over `other`
    /// (higher Lamport clock first, tie-breaking by higher `SiteId`).
    #[inline]
    pub const fn precedes_rga_sibling(self, other: Self) -> bool {
        self.clock > other.clock || (self.clock == other.clock && self.site.0 > other.site.0)
    }
}

impl Ord for ElemId {
    #[inline]
    fn cmp(&self, other: &Self) -> Ordering {
        self.clock
            .cmp(&other.clock)
            .then_with(|| self.site.cmp(&other.site))
    }
}

impl PartialOrd for ElemId {
    #[inline]
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Vector clock tracking the highest contiguous per-site sequence number observed.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct VectorClock {
    entries: BTreeMap<SiteId, u64>,
}

impl VectorClock {
    /// Creates an empty vector clock.
    pub fn new() -> Self {
        Self {
            entries: BTreeMap::new(),
        }
    }

    /// Returns the observed sequence number for `site` (0 if unseen).
    #[inline]
    pub fn get(&self, site: SiteId) -> u64 {
        self.entries.get(&site).copied().unwrap_or(0)
    }

    /// Sets the sequence counter for `site` if higher than current value.
    pub fn observe(&mut self, site: SiteId, seq: u64) {
        let entry = self.entries.entry(site).or_insert(0);
        if seq > *entry {
            *entry = seq;
        }
    }

    /// Increments the sequence counter for `site` and returns the new value.
    pub fn increment(&mut self, site: SiteId) -> u64 {
        let entry = self.entries.entry(site).or_insert(0);
        *entry = entry.saturating_add(1);
        *entry
    }

    /// Merges another vector clock using pointwise maximum.
    pub fn merge(&mut self, other: &Self) {
        for (&site, &seq) in &other.entries {
            self.observe(site, seq);
        }
    }

    /// Returns `true` if every component in `other` is `<=` the corresponding component in `self`.
    pub fn dominates(&self, other: &Self) -> bool {
        other
            .entries
            .iter()
            .all(|(&site, &seq)| self.get(site) >= seq)
    }

    /// Returns `true` if `self` strictly happens before `other`.
    pub fn happens_before(&self, other: &Self) -> bool {
        other.dominates(self) && self != other
    }

    /// Returns `true` if neither clock dominates the other.
    pub fn is_concurrent_with(&self, other: &Self) -> bool {
        !self.dominates(other) && !other.dominates(self)
    }

    /// Checks whether all causal dependencies in `deps` are satisfied by `self`,
    /// excluding `origin_site` at `origin_seq` which must be exactly `self.get(origin_site) + 1`.
    pub(crate) fn satisfies_causal_ready(
        &self,
        origin_site: SiteId,
        origin_seq: u64,
        deps: &Self,
    ) -> bool {
        let current = self.get(origin_site);
        if origin_seq != current.saturating_add(1) {
            return false;
        }
        for (&site, &req_seq) in &deps.entries {
            if site == origin_site {
                if req_seq > current {
                    return false;
                }
            } else if self.get(site) < req_seq {
                return false;
            }
        }
        true
    }

    /// Computes the pointwise minimum stability horizon across a known peer group.
    /// An operation `(site, seq)` is globally stable when `horizon.get(site) >= seq`.
    pub fn stability_horizon(peer_clocks: &[&Self], participants: &[SiteId]) -> Self {
        let mut horizon = Self::new();
        if peer_clocks.is_empty() {
            return horizon;
        }
        for &site in participants {
            let mut min_seq = u64::MAX;
            for clk in peer_clocks {
                min_seq = min_seq.min(clk.get(site));
            }
            if min_seq > 0 && min_seq < u64::MAX {
                horizon.entries.insert(site, min_seq);
            }
        }
        horizon
    }

    /// Computes missing `(site, start_seq..=end_seq)` ranges that `self` has and `remote` lacks.
    pub fn missing_ranges_for(&self, remote: &Self) -> Vec<(SiteId, u64, u64)> {
        let mut ranges = Vec::new();
        for (&site, &local_seq) in &self.entries {
            let rem_seq = remote.get(site);
            if local_seq > rem_seq {
                ranges.push((site, rem_seq.saturating_add(1), local_seq));
            }
        }
        ranges
    }

    /// Returns the number of tracked sites.
    #[inline]
    pub fn site_count(&self) -> usize {
        self.entries.len()
    }

    /// Iterates over `(SiteId, seq)` entries in deterministic key order.
    pub fn iter(&self) -> impl Iterator<Item = (SiteId, u64)> + '_ {
        self.entries.iter().map(|(&s, &v)| (s, v))
    }

    /// Returns the sum of all per-site sequence counters.
    pub fn total_events(&self) -> u64 {
        self.entries
            .values()
            .copied()
            .fold(0u64, u64::saturating_add)
    }
}

/// Network envelope carrying causal metadata alongside a CRDT payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CausalEnvelope<T> {
    pub origin_site: SiteId,
    pub origin_seq: u64,
    pub lamport_clock: u64,
    pub causal_deps: VectorClock,
    pub payload: T,
}

impl<T> CausalEnvelope<T> {
    /// Returns the unique `(origin_site, origin_seq)` delivery key.
    #[inline]
    pub const fn delivery_key(&self) -> (SiteId, u64) {
        (self.origin_site, self.origin_seq)
    }
}

/// Bounded causal delivery buffer holding out-of-order packets until their
/// vector-clock dependencies are satisfied, deduplicating retransmissions.
#[derive(Debug, Clone)]
pub struct CausalDeliveryBuffer<T> {
    delivered: VectorClock,
    pending: BTreeMap<(SiteId, u64), CausalEnvelope<T>>,
    seen_duplicates: usize,
    max_pending: usize,
}

impl<T> Default for CausalDeliveryBuffer<T> {
    fn default() -> Self {
        Self::new(4096)
    }
}

impl<T> CausalDeliveryBuffer<T> {
    /// Creates a causal delivery buffer with a maximum pending packet budget.
    pub fn new(max_pending: usize) -> Self {
        Self {
            delivered: VectorClock::new(),
            pending: BTreeMap::new(),
            seen_duplicates: 0,
            max_pending: max_pending.max(1),
        }
    }

    /// Returns the current delivered vector clock frontier.
    #[inline]
    pub(crate) fn delivered_clock(&self) -> &VectorClock {
        &self.delivered
    }

    /// Records that a local event was already applied directly at this replica.
    pub(crate) fn record_local_event(&mut self, site: SiteId, seq: u64) {
        self.delivered.observe(site, seq);
    }

    /// Returns the number of packets currently buffered awaiting dependencies.
    #[inline]
    pub fn pending_count(&self) -> usize {
        self.pending.len()
    }

    /// Returns the count of duplicate packets safely ignored.
    #[inline]
    pub fn duplicate_count(&self) -> usize {
        self.seen_duplicates
    }

    /// Enqueues an incoming envelope and drains all newly causally ready envelopes
    /// in deterministic `(lamport_clock, origin_site, origin_seq)` order.
    pub fn push_and_drain(
        &mut self,
        env: CausalEnvelope<T>,
    ) -> Result<Vec<CausalEnvelope<T>>, &'static str> {
        let key = env.delivery_key();
        if self.delivered.get(env.origin_site) >= env.origin_seq {
            self.seen_duplicates += 1;
            return Ok(Vec::new());
        }
        if self.pending.contains_key(&key) {
            self.seen_duplicates += 1;
            return Ok(Vec::new());
        }
        if self.pending.len() >= self.max_pending {
            return Err("causal delivery buffer capacity exceeded");
        }
        self.pending.insert(key, env);
        Ok(self.drain_ready())
    }

    /// Drains all buffered envelopes whose causal dependencies are currently met.
    pub(crate) fn drain_ready(&mut self) -> Vec<CausalEnvelope<T>> {
        let mut ready_out = Vec::new();
        loop {
            let next_key = self.find_next_ready_key();
            let Some(key) = next_key else {
                break;
            };
            if let Some(env) = self.pending.remove(&key) {
                self.delivered.observe(env.origin_site, env.origin_seq);
                ready_out.push(env);
            }
        }
        ready_out
    }

    fn find_next_ready_key(&self) -> Option<(SiteId, u64)> {
        let mut best: Option<(u64, SiteId, u64)> = None;
        for (&(site, seq), env) in &self.pending {
            if self
                .delivered
                .satisfies_causal_ready(site, seq, &env.causal_deps)
            {
                let candidate = (env.lamport_clock, site, seq);
                let replace = match best {
                    None => true,
                    Some(prev) => candidate < prev,
                };
                if replace {
                    best = Some(candidate);
                }
            }
        }
        best.map(|(_, site, seq)| (site, seq))
    }

    /// Lists site IDs with gaps currently blocking buffered packets.
    pub fn blocked_missing_sites(&self) -> BTreeSet<SiteId> {
        let mut missing = BTreeSet::new();
        for env in self.pending.values() {
            if self.delivered.get(env.origin_site).saturating_add(1) < env.origin_seq {
                missing.insert(env.origin_site);
            }
            for (dep_site, dep_seq) in env.causal_deps.iter() {
                if self.delivered.get(dep_site) < dep_seq {
                    missing.insert(dep_site);
                }
            }
        }
        missing
    }
}

/// Last-Writer-Wins (LWW) CRDT register resolving concurrent updates via `(clock, site)` ordering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LwwRegister<T> {
    pub value: T,
    pub version: ElemId,
}

impl<T: Default> Default for LwwRegister<T> {
    fn default() -> Self {
        Self {
            value: T::default(),
            version: ElemId::ROOT,
        }
    }
}

impl<T: Clone> LwwRegister<T> {
    /// Creates an LWW register initialized at the given version.
    pub fn new(value: T, version: ElemId) -> Self {
        Self { value, version }
    }

    /// Applies an update if `version > self.version`, returning `true` when accepted.
    pub fn apply(&mut self, value: T, version: ElemId) -> bool {
        if version > self.version {
            self.value = value;
            self.version = version;
            true
        } else {
            false
        }
    }

    /// Merges another LWW register into `self` deterministically.
    pub fn merge(&mut self, other: &Self) -> bool {
        self.apply(other.value.clone(), other.version)
    }
}
