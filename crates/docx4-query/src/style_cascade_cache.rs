// SPDX-License-Identifier: MIT OR Apache-2.0
//! `StyleCascadeCachePolicy` (cache vs recompute trade-off calculator) and bounded epoch-invalidated
//! `StyleCascadeCache` for resolved paragraph/run style cascades.

use std::collections::HashMap;

use docx4_model::{Justification, Paragraph, ParagraphProps, RunProps, WordDocument};
use docx4_units::{HalfPt, Twip};

/// Resolved cascaded formatting snapshot for a single paragraph block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedBlockStyle {
    pub style_id: String,
    pub font_size_hps: HalfPt,
    pub bold: bool,
    pub italic: bool,
    pub indent_left: Twip,
    pub space_before: Twip,
    pub space_after: Twip,
    pub justification: Justification,
    pub outline_lvl: Option<u8>,
}

impl Default for ResolvedBlockStyle {
    fn default() -> Self {
        Self {
            style_id: "Normal".to_string(),
            font_size_hps: HalfPt(22),
            bold: false,
            italic: false,
            indent_left: Twip(0),
            space_before: Twip(0),
            space_after: Twip(160),
            justification: Justification::Start,
            outline_lvl: None,
        }
    }
}

/// Trade-off decision produced by `StyleCascadeCachePolicy`.
#[derive(Debug, Clone, PartialEq)]
pub enum StyleCacheDecision {
    /// Cache every block's resolved style cascade for O(1) lookup.
    CacheAll {
        estimated_memory_bytes: usize,
        expected_net_benefit_us: f64,
    },
    /// Cache only hot blocks up to `max_entries` under a memory ceiling.
    CacheHotBounded {
        max_entries: usize,
        estimated_memory_bytes: usize,
        expected_net_benefit_us: f64,
    },
    /// Recompute on demand because memory budget is too tight or mutation/invalidation rate dominates.
    RecomputeOnDemand {
        reason: String,
        recompute_cost_us: f64,
        cache_cost_us: f64,
    },
}

/// Inputs characterizing the workload for cache-vs-recompute trade-off analysis.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StyleCacheWorkload {
    pub block_count: usize,
    pub avg_style_chain_depth: f64,
    pub expected_queries_before_mutation: f64,
    pub mutation_fraction_per_edit: f64,
    pub memory_budget_bytes: usize,
    pub latency_weight: f64,
    pub invalidation_weight: f64,
    pub relayout_cost_factor: f64,
}

/// Trade-off calculator deciding whether to materialize a full, bounded, or zero style cascade cache.
pub struct StyleCascadeCachePolicy;

impl StyleCascadeCachePolicy {
    /// Estimated heap footprint of one cached `ResolvedBlockStyle` entry in bytes.
    pub const BYTES_PER_ENTRY: usize = 96;

    /// Evaluates the cost trade-off between caching resolved style cascades vs recomputing on demand.
    pub fn decide(w: &StyleCacheWorkload) -> StyleCacheDecision {
        let blocks = w.block_count.max(1);
        let full_mem = blocks.saturating_mul(Self::BYTES_PER_ENTRY);
        let per_recompute_us = 0.8 + 0.45 * w.avg_style_chain_depth.max(1.0);
        let per_cache_hit_us = 0.08;
        let queries = w.expected_queries_before_mutation.max(1.0);

        let recompute_total_us = (blocks as f64) * per_recompute_us * queries * w.latency_weight;
        let cache_build_us = (blocks as f64) * per_recompute_us;
        let cache_probe_us = (blocks as f64) * per_cache_hit_us * queries;
        let invalidation_us = (blocks as f64)
            * w.mutation_fraction_per_edit.clamp(0.0, 1.0)
            * per_recompute_us
            * w.invalidation_weight
            * w.relayout_cost_factor.max(0.5);
        let cache_total_us = (cache_build_us + cache_probe_us) * w.latency_weight + invalidation_us;

        if w.memory_budget_bytes < Self::BYTES_PER_ENTRY * 4 {
            return StyleCacheDecision::RecomputeOnDemand {
                reason: format!(
                    "memory budget ({} B) below minimum cache floor ({} B)",
                    w.memory_budget_bytes,
                    Self::BYTES_PER_ENTRY * 4
                ),
                recompute_cost_us: recompute_total_us,
                cache_cost_us: cache_total_us,
            };
        }

        if cache_total_us >= recompute_total_us {
            return StyleCacheDecision::RecomputeOnDemand {
                reason: format!(
                    "cache build+invalidation cost ({:.1}us) >= on-demand recompute ({:.1}us)",
                    cache_total_us, recompute_total_us
                ),
                recompute_cost_us: recompute_total_us,
                cache_cost_us: cache_total_us,
            };
        }

        let benefit = recompute_total_us - cache_total_us;
        if full_mem <= w.memory_budget_bytes {
            StyleCacheDecision::CacheAll {
                estimated_memory_bytes: full_mem,
                expected_net_benefit_us: benefit,
            }
        } else {
            let max_entries = (w.memory_budget_bytes / Self::BYTES_PER_ENTRY).max(1);
            let coverage = (max_entries as f64) / (blocks as f64);
            let bounded_benefit = benefit * coverage;
            if bounded_benefit <= 0.0 || max_entries < 8 {
                StyleCacheDecision::RecomputeOnDemand {
                    reason: format!(
                        "bounded cache capacity ({max_entries} entries) too small for {blocks} blocks"
                    ),
                    recompute_cost_us: recompute_total_us,
                    cache_cost_us: cache_total_us,
                }
            } else {
                StyleCacheDecision::CacheHotBounded {
                    max_entries,
                    estimated_memory_bytes: max_entries * Self::BYTES_PER_ENTRY,
                    expected_net_benefit_us: bounded_benefit,
                }
            }
        }
    }
}

/// Runtime telemetry counters for `StyleCascadeCache`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StyleCacheStats {
    pub hits: u64,
    pub misses: u64,
    pub evictions: u64,
    pub invalidations: u64,
}

#[derive(Debug, Clone)]
struct CacheEntry {
    style: ResolvedBlockStyle,
    last_access_tick: u64,
    epoch: u64,
}

/// Bounded LRU + epoch-invalidated cache of resolved paragraph style cascades.
#[derive(Debug, Clone)]
pub struct StyleCascadeCache {
    max_entries: usize,
    epoch: u64,
    tick: u64,
    map: HashMap<usize, CacheEntry>,
    style_sheet_defaults: HashMap<String, ResolvedBlockStyle>,
    stats: StyleCacheStats,
}

impl StyleCascadeCache {
    /// Creates a bounded style cascade cache holding at most `max_entries` resolved blocks.
    pub fn new(max_entries: usize) -> Self {
        let mut defaults = HashMap::new();
        defaults.insert("normal".to_string(), ResolvedBlockStyle::default());
        for lvl in 1u8..=6 {
            defaults.insert(
                format!("heading{lvl}"),
                ResolvedBlockStyle {
                    style_id: format!("Heading{lvl}"),
                    font_size_hps: HalfPt(36i32.saturating_sub((lvl as i32) * 2).max(20)),
                    bold: true,
                    italic: false,
                    indent_left: Twip(0),
                    space_before: Twip(240),
                    space_after: Twip(120),
                    justification: Justification::Start,
                    outline_lvl: Some(lvl - 1),
                },
            );
        }
        Self {
            max_entries,
            epoch: 1,
            tick: 0,
            map: HashMap::new(),
            style_sheet_defaults: defaults,
            stats: StyleCacheStats::default(),
        }
    }

    /// Registers a named base style override in the style sheet lookup table.
    pub fn register_base_style(&mut self, style_id: &str, style: ResolvedBlockStyle) {
        self.style_sheet_defaults
            .insert(style_id.to_ascii_lowercase(), style);
        self.invalidate_all();
    }

    /// Returns current cache statistics.
    #[inline]
    pub fn stats(&self) -> StyleCacheStats {
        self.stats
    }

    /// Returns current cached entry count.
    #[inline]
    pub fn len(&self) -> usize {
        self.map.len()
    }

    /// Returns `true` if empty.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    /// Approximate memory footprint in bytes.
    #[inline]
    pub fn memory_bytes(&self) -> usize {
        self.map.len() * StyleCascadeCachePolicy::BYTES_PER_ENTRY
    }

    /// Invalidates a single block entry.
    pub fn invalidate_block(&mut self, block_idx: usize) {
        if self.map.remove(&block_idx).is_some() {
            self.stats.invalidations += 1;
        }
    }

    /// Invalidates all entries in O(1) by advancing the epoch generation.
    pub fn invalidate_all(&mut self) {
        self.epoch += 1;
        self.stats.invalidations += self.map.len() as u64;
        self.map.clear();
    }

    /// Populates the cache up to `max_entries` from `doc`.
    pub fn warm_from_document(&mut self, doc: &WordDocument) {
        if self.max_entries == 0 {
            return;
        }
        for (idx, blk) in doc.body.blocks.iter().enumerate().take(self.max_entries) {
            if let docx4_model::Block::Paragraph(p) = blk {
                let resolved = self.resolve_paragraph_uncached(p);
                self.insert_entry(idx, resolved);
            }
        }
    }

    /// Looks up or resolves the cascaded style for `paragraph` at `block_idx`.
    pub fn get_or_resolve(&mut self, block_idx: usize, p: &Paragraph) -> ResolvedBlockStyle {
        self.tick += 1;
        if let Some(entry) = self.map.get_mut(&block_idx) {
            if entry.epoch == self.epoch {
                entry.last_access_tick = self.tick;
                self.stats.hits += 1;
                return entry.style.clone();
            }
        }
        self.stats.misses += 1;
        let resolved = self.resolve_paragraph_uncached(p);
        if self.max_entries > 0 {
            self.insert_entry(block_idx, resolved.clone());
        }
        resolved
    }

    /// Resolves paragraph + first run direct overrides over the base style without mutating cache state.
    pub fn resolve_paragraph_uncached(&self, p: &Paragraph) -> ResolvedBlockStyle {
        let base_key = p
            .props
            .style_id
            .as_deref()
            .unwrap_or("Normal")
            .to_ascii_lowercase();
        let mut style = self
            .style_sheet_defaults
            .get(&base_key)
            .cloned()
            .unwrap_or_else(|| ResolvedBlockStyle {
                style_id: p
                    .props
                    .style_id
                    .clone()
                    .unwrap_or_else(|| "Normal".to_string()),
                ..ResolvedBlockStyle::default()
            });
        apply_para_direct_overrides(&mut style, &p.props);
        if let Some(first_rpr) = first_run_props(p) {
            apply_run_direct_overrides(&mut style, first_rpr);
        }
        style
    }

    fn insert_entry(&mut self, block_idx: usize, style: ResolvedBlockStyle) {
        if self.map.len() >= self.max_entries && !self.map.contains_key(&block_idx) {
            if let Some((&victim, _)) = self.map.iter().min_by_key(|(_, e)| e.last_access_tick) {
                self.map.remove(&victim);
                self.stats.evictions += 1;
            }
        }
        self.map.insert(
            block_idx,
            CacheEntry {
                style,
                last_access_tick: self.tick,
                epoch: self.epoch,
            },
        );
    }
}

fn apply_para_direct_overrides(style: &mut ResolvedBlockStyle, props: &ParagraphProps) {
    if let Some(sid) = &props.style_id {
        style.style_id = sid.clone();
    }
    if let Some(il) = props.indent_left {
        style.indent_left = il;
    }
    if let Some(sb) = props.space_before {
        style.space_before = sb;
    }
    if let Some(sa) = props.space_after {
        style.space_after = sa;
    }
    if let Some(jc) = props.justification {
        style.justification = jc;
    }
    if props.outline_lvl.is_some() {
        style.outline_lvl = props.outline_lvl;
    }
}

fn first_run_props(p: &Paragraph) -> Option<&RunProps> {
    for inline in &p.inlines {
        if let docx4_model::InlineNode::Run(r) = inline {
            return Some(&r.props);
        }
    }
    None
}

fn apply_run_direct_overrides(style: &mut ResolvedBlockStyle, rpr: &RunProps) {
    if let Some(b) = rpr.bold {
        style.bold = b;
    }
    if let Some(i) = rpr.italic {
        style.italic = i;
    }
    if let Some(sz) = rpr.size_hps {
        style.font_size_hps = sz;
    }
}
