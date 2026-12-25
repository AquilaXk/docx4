// SPDX-License-Identifier: MIT OR Apache-2.0
//! Cost-aware, memory-bounded LRU+cost style cascade cache with epoch invalidation and full metrics.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use docx4_model::{ParagraphProps, RunProps};

use crate::masks::{sync_legacy_toggles_mask, ParagraphPropsMask, RunPropsMask};
use crate::table_look::TableRegionMask;
use crate::{ResolvedParagraphStyle, ResolvedRunStyle, StyleSheet, TableCellContext};

/// Configuration controlling capacity, memory budget, and cost-vs-recency eviction weights.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StyleCascadeCacheConfig {
    pub max_entries: usize,
    pub max_memory_bytes: usize,
    pub cost_weight: f64,
    pub recency_weight: f64,
}

impl Default for StyleCascadeCacheConfig {
    fn default() -> Self {
        Self {
            max_entries: 4096,
            max_memory_bytes: 2 * 1024 * 1024,
            cost_weight: 0.65,
            recency_weight: 0.35,
        }
    }
}

/// Telemetry counters and memory utilization metrics for `StyleCascadeCache`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StyleCascadeCacheMetrics {
    pub para_hits: u64,
    pub para_misses: u64,
    pub run_hits: u64,
    pub run_misses: u64,
    pub evictions_capacity: u64,
    pub evictions_memory: u64,
    pub epoch_invalidations: u64,
    pub style_invalidations: u64,
    pub estimated_bytes: usize,
    pub peak_bytes: usize,
    pub entry_count: usize,
    pub total_saved_cost_units: u64,
    pub total_recompute_cost_units: u64,
}

impl StyleCascadeCacheMetrics {
    /// Returns overall cache hit ratio in `[0.0, 1.0]`.
    pub fn hit_rate(&self) -> f64 {
        let hits = self.para_hits + self.run_hits;
        let total = hits + self.para_misses + self.run_misses;
        if total == 0 {
            0.0
        } else {
            (hits as f64) / (total as f64)
        }
    }

    /// Returns average estimated memory footprint per live cache entry in bytes.
    pub fn avg_entry_bytes(&self) -> usize {
        self.estimated_bytes
            .checked_div(self.entry_count)
            .unwrap_or(0)
    }
}

/// Compact hashable lookup key uniquely identifying a paragraph or run cascade query.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct StyleCascadeCacheKey {
    pub kind_tag: u8,
    pub epoch: u64,
    pub sheet_fingerprint: u64,
    pub para_style_id: Option<String>,
    pub char_style_id: Option<String>,
    pub table_style_id: Option<String>,
    pub active_regions_bits: u16,
    pub direct_para_hash: u64,
    pub direct_run_hash: u64,
}

impl StyleCascadeCacheKey {
    /// Builds a cache key for a paragraph resolution query.
    pub fn for_paragraph(
        epoch: u64,
        sheet_fingerprint: u64,
        direct: &ParagraphProps,
        table_ctx: Option<TableCellContext<'_>>,
    ) -> Self {
        let regions = table_ctx
            .map(|t| TableRegionMask::from_regions(t.active_regions).bits())
            .unwrap_or(0);
        Self {
            kind_tag: 0,
            epoch,
            sheet_fingerprint,
            para_style_id: direct.style_id.clone(),
            char_style_id: None,
            table_style_id: table_ctx.and_then(|t| t.table_style_id).map(str::to_string),
            active_regions_bits: regions,
            direct_para_hash: hash_para_props(direct),
            direct_run_hash: 0,
        }
    }

    /// Builds a cache key for a run resolution query.
    pub(crate) fn for_run(
        epoch: u64,
        sheet_fingerprint: u64,
        para_direct: &ParagraphProps,
        run_direct: &RunProps,
        table_ctx: Option<TableCellContext<'_>>,
    ) -> Self {
        let regions = table_ctx
            .map(|t| TableRegionMask::from_regions(t.active_regions).bits())
            .unwrap_or(0);
        Self {
            kind_tag: 1,
            epoch,
            sheet_fingerprint,
            para_style_id: para_direct.style_id.clone(),
            char_style_id: run_direct.style_id.clone(),
            table_style_id: table_ctx.and_then(|t| t.table_style_id).map(str::to_string),
            active_regions_bits: regions,
            direct_para_hash: 0,
            direct_run_hash: hash_run_props(run_direct),
        }
    }

    fn estimated_key_bytes(&self) -> usize {
        std::mem::size_of::<Self>()
            + self.para_style_id.as_ref().map_or(0, String::capacity)
            + self.char_style_id.as_ref().map_or(0, String::capacity)
            + self.table_style_id.as_ref().map_or(0, String::capacity)
    }

    fn references_style(&self, style_id: &str) -> bool {
        self.para_style_id.as_deref() == Some(style_id)
            || self.char_style_id.as_deref() == Some(style_id)
            || self.table_style_id.as_deref() == Some(style_id)
    }
}

#[derive(Debug, Clone)]
enum CachedValue {
    Paragraph(Box<ResolvedParagraphStyle>),
    Run(Box<ResolvedRunStyle>),
}

#[derive(Debug, Clone)]
struct CacheEntry {
    value: CachedValue,
    estimated_bytes: usize,
    recompute_cost: u32,
    hit_count: u64,
    last_access_tick: u64,
}

impl CacheEntry {
    /// GreedyDual-Size-Frequency / LRU+cost retention score; lower scores are evicted first.
    fn retention_score(&self, now_tick: u64, cfg: &StyleCascadeCacheConfig) -> f64 {
        let age = now_tick.saturating_sub(self.last_access_tick) as f64;
        let recency = 1.0 / (1.0 + age * 0.05);
        let bytes = (self.estimated_bytes.max(64)) as f64;
        let freq = (1.0 + (self.hit_count as f64)).ln_1p();
        let cost_density = ((self.recompute_cost.max(1) as f64) * freq) / (bytes / 128.0);
        cfg.cost_weight * cost_density + cfg.recency_weight * recency
    }
}

/// Bounded, cost-aware LRU+cost cache for resolved paragraph and run style cascades.
#[derive(Debug, Clone)]
pub struct StyleCascadeCache {
    config: StyleCascadeCacheConfig,
    epoch: u64,
    last_fingerprint: Option<u64>,
    access_tick: u64,
    entries: HashMap<StyleCascadeCacheKey, CacheEntry>,
    metrics: StyleCascadeCacheMetrics,
}

impl Default for StyleCascadeCache {
    fn default() -> Self {
        Self::new(StyleCascadeCacheConfig::default())
    }
}

impl StyleCascadeCache {
    /// Creates a new empty cache with the given capacity and memory limits.
    pub fn new(config: StyleCascadeCacheConfig) -> Self {
        Self {
            config,
            epoch: 1,
            last_fingerprint: None,
            access_tick: 0,
            entries: HashMap::new(),
            metrics: StyleCascadeCacheMetrics::default(),
        }
    }

    /// Returns the active cache epoch/generation counter.
    #[inline]
    pub const fn epoch(&self) -> u64 {
        self.epoch
    }

    /// Returns a snapshot of live cache metrics.
    #[inline]
    pub fn metrics(&self) -> &StyleCascadeCacheMetrics {
        &self.metrics
    }

    /// Returns the active cache configuration.
    #[inline]
    pub const fn config(&self) -> &StyleCascadeCacheConfig {
        &self.config
    }

    /// Invalidates the entire cache by advancing the epoch and freeing all entries.
    pub fn invalidate_all(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
        self.entries.clear();
        self.metrics.estimated_bytes = 0;
        self.metrics.entry_count = 0;
        self.metrics.epoch_invalidations += 1;
    }

    /// Invalidates all entries referencing `style_id` directly.
    pub fn invalidate_style(&mut self, style_id: &str) -> usize {
        let mut removed = 0usize;
        let mut freed_bytes = 0usize;
        self.entries.retain(|k, v| {
            if k.references_style(style_id) {
                removed += 1;
                freed_bytes += v.estimated_bytes;
                false
            } else {
                true
            }
        });
        if removed > 0 {
            self.metrics.estimated_bytes = self.metrics.estimated_bytes.saturating_sub(freed_bytes);
            self.metrics.entry_count = self.entries.len();
            self.metrics.style_invalidations += 1;
        }
        removed
    }

    /// Synchronizes cache state with `sheet_fingerprint`, advancing epoch on stylesheet mutation.
    pub(crate) fn sync_fingerprint(&mut self, sheet_fingerprint: u64) {
        if let Some(prev) = self.last_fingerprint {
            if prev != sheet_fingerprint {
                self.invalidate_all();
            }
        }
        self.last_fingerprint = Some(sheet_fingerprint);
    }

    /// Looks up or computes `ResolvedParagraphStyle`, updating hit/miss/cost metrics and enforcing budgets.
    pub fn get_or_resolve_paragraph(
        &mut self,
        sheet: &StyleSheet,
        direct: &ParagraphProps,
        table_ctx: Option<TableCellContext<'_>>,
    ) -> ResolvedParagraphStyle {
        let fp = sheet.fingerprint();
        self.sync_fingerprint(fp);
        let key = StyleCascadeCacheKey::for_paragraph(self.epoch, fp, direct, table_ctx);
        self.access_tick = self.access_tick.wrapping_add(1);
        let tick = self.access_tick;

        if let Some(entry) = self.entries.get_mut(&key) {
            if let CachedValue::Paragraph(ref val) = entry.value {
                entry.hit_count += 1;
                entry.last_access_tick = tick;
                self.metrics.para_hits += 1;
                self.metrics.total_saved_cost_units += entry.recompute_cost as u64;
                return (**val).clone();
            }
        }

        self.metrics.para_misses += 1;
        let (resolved, cost) = sheet.resolve_paragraph_masked_with_cost(direct, table_ctx);
        self.metrics.total_recompute_cost_units += cost as u64;
        let bytes = key.estimated_key_bytes() + estimate_para_style_bytes(&resolved);
        self.insert_entry(
            key,
            CachedValue::Paragraph(Box::new(resolved.clone())),
            bytes,
            cost,
            tick,
        );
        resolved
    }

    /// Looks up or computes `ResolvedRunStyle`, updating hit/miss/cost metrics and enforcing budgets.
    pub fn get_or_resolve_run(
        &mut self,
        sheet: &StyleSheet,
        para_direct: &ParagraphProps,
        run_direct: &RunProps,
        table_ctx: Option<TableCellContext<'_>>,
    ) -> ResolvedRunStyle {
        let fp = sheet.fingerprint();
        self.sync_fingerprint(fp);
        let key = StyleCascadeCacheKey::for_run(self.epoch, fp, para_direct, run_direct, table_ctx);
        self.access_tick = self.access_tick.wrapping_add(1);
        let tick = self.access_tick;

        if let Some(entry) = self.entries.get_mut(&key) {
            if let CachedValue::Run(ref val) = entry.value {
                entry.hit_count += 1;
                entry.last_access_tick = tick;
                self.metrics.run_hits += 1;
                self.metrics.total_saved_cost_units += entry.recompute_cost as u64;
                return (**val).clone();
            }
        }

        self.metrics.run_misses += 1;
        let (resolved, cost) =
            sheet.resolve_run_masked_with_cost(para_direct, run_direct, table_ctx);
        self.metrics.total_recompute_cost_units += cost as u64;
        let bytes = key.estimated_key_bytes() + estimate_run_style_bytes(&resolved);
        self.insert_entry(
            key,
            CachedValue::Run(Box::new(resolved.clone())),
            bytes,
            cost,
            tick,
        );
        resolved
    }

    fn insert_entry(
        &mut self,
        key: StyleCascadeCacheKey,
        value: CachedValue,
        bytes: usize,
        recompute_cost: u32,
        tick: u64,
    ) {
        if self.config.max_entries == 0 || bytes > self.config.max_memory_bytes {
            return;
        }
        self.evict_until_fits(bytes, tick);
        if let Some(old) = self.entries.insert(
            key,
            CacheEntry {
                value,
                estimated_bytes: bytes,
                recompute_cost,
                hit_count: 1,
                last_access_tick: tick,
            },
        ) {
            self.metrics.estimated_bytes = self
                .metrics
                .estimated_bytes
                .saturating_sub(old.estimated_bytes);
        }
        self.metrics.estimated_bytes += bytes;
        self.metrics.entry_count = self.entries.len();
        if self.metrics.estimated_bytes > self.metrics.peak_bytes {
            self.metrics.peak_bytes = self.metrics.estimated_bytes;
        }
    }

    fn evict_until_fits(&mut self, incoming_bytes: usize, now_tick: u64) {
        while !self.entries.is_empty()
            && (self.entries.len() >= self.config.max_entries
                || self.metrics.estimated_bytes + incoming_bytes > self.config.max_memory_bytes)
        {
            let over_mem =
                self.metrics.estimated_bytes + incoming_bytes > self.config.max_memory_bytes;
            let Some(victim_key) = self.select_eviction_victim(now_tick) else {
                break;
            };
            if let Some(removed) = self.entries.remove(&victim_key) {
                self.metrics.estimated_bytes = self
                    .metrics
                    .estimated_bytes
                    .saturating_sub(removed.estimated_bytes);
                if over_mem {
                    self.metrics.evictions_memory += 1;
                } else {
                    self.metrics.evictions_capacity += 1;
                }
            }
        }
        self.metrics.entry_count = self.entries.len();
    }

    fn select_eviction_victim(&self, now_tick: u64) -> Option<StyleCascadeCacheKey> {
        let mut best_key: Option<&StyleCascadeCacheKey> = None;
        let mut lowest_score = f64::INFINITY;
        for (k, entry) in &self.entries {
            let score = entry.retention_score(now_tick, &self.config);
            if score < lowest_score {
                lowest_score = score;
                best_key = Some(k);
            }
        }
        best_key.cloned()
    }
}

/// Estimates deep heap+stack memory footprint of a `ResolvedParagraphStyle` in bytes.
pub fn estimate_para_style_bytes(p: &ResolvedParagraphStyle) -> usize {
    let mut bytes = std::mem::size_of::<ResolvedParagraphStyle>();
    if let Some(sh) = &p.shading_fill_hex {
        bytes += sh.capacity();
    }
    bytes += p.tabs.capacity() * std::mem::size_of::<docx4_model::TabStopSpec>();
    if let Some(b) = &p.borders {
        bytes += estimate_borders_bytes(b);
    }
    bytes
}

fn estimate_borders_bytes(b: &docx4_model::ParagraphBorders) -> usize {
    let edge_bytes = |e: &Option<docx4_model::ModelBorderEdge>| -> usize {
        let Some(ed) = e else { return 0 };
        ed.val.capacity()
            + ed.color_hex.as_ref().map_or(0, String::capacity)
            + ed.theme_color.as_ref().map_or(0, String::capacity)
    };
    edge_bytes(&b.top)
        + edge_bytes(&b.bottom)
        + edge_bytes(&b.left)
        + edge_bytes(&b.right)
        + edge_bytes(&b.between)
        + edge_bytes(&b.bar)
}

/// Estimates deep heap+stack memory footprint of a `ResolvedRunStyle` in bytes.
pub fn estimate_run_style_bytes(r: &ResolvedRunStyle) -> usize {
    let mut bytes = std::mem::size_of::<ResolvedRunStyle>();
    bytes += r.color_hex.capacity();
    bytes += r.underline_style.as_ref().map_or(0, String::capacity);
    bytes += r.underline_color_hex.as_ref().map_or(0, String::capacity);
    bytes += r.highlight_hex.as_ref().map_or(0, String::capacity);
    bytes += r.shading_fill_hex.as_ref().map_or(0, String::capacity);
    let f = &r.fonts;
    bytes += f.ascii.as_ref().map_or(0, String::capacity)
        + f.h_ansi.as_ref().map_or(0, String::capacity)
        + f.east_asia.as_ref().map_or(0, String::capacity)
        + f.cs.as_ref().map_or(0, String::capacity)
        + f.ascii_theme.as_ref().map_or(0, String::capacity)
        + f.h_ansi_theme.as_ref().map_or(0, String::capacity)
        + f.east_asia_theme.as_ref().map_or(0, String::capacity)
        + f.cs_theme.as_ref().map_or(0, String::capacity)
        + f.hint.as_ref().map_or(0, String::capacity);
    bytes
}

fn hash_para_props(p: &ParagraphProps) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    ParagraphPropsMask::from_para_props(p).bits().hash(&mut h);
    p.keep_next.hash(&mut h);
    p.keep_lines.hash(&mut h);
    p.page_break_before.hash(&mut h);
    p.widow_control.hash(&mut h);
    p.word_wrap.hash(&mut h);
    p.snap_to_grid.hash(&mut h);
    p.contextual_spacing.hash(&mut h);
    p.space_before.map(|x| x.0).hash(&mut h);
    p.space_after.map(|x| x.0).hash(&mut h);
    p.line_spacing_auto.map(|x| x.0).hash(&mut h);
    p.line_spacing_twip.map(|x| x.0).hash(&mut h);
    p.indent_left.map(|x| x.0).hash(&mut h);
    p.indent_right.map(|x| x.0).hash(&mut h);
    p.indent_first_line.map(|x| x.0).hash(&mut h);
    p.indent_hanging.map(|x| x.0).hash(&mut h);
    p.shading_fill_hex.hash(&mut h);
    p.tabs.len().hash(&mut h);
    for t in &p.tabs {
        t.pos.0.hash(&mut h);
    }
    p.bidi.hash(&mut h);
    p.kinsoku.hash(&mut h);
    h.finish()
}

fn hash_run_props(r: &RunProps) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    RunPropsMask::from_run_props(r).bits().hash(&mut h);
    sync_legacy_toggles_mask(r).0.hash(&mut h);
    r.size_hps.map(|x| x.0).hash(&mut h);
    r.size_cs_hps.map(|x| x.0).hash(&mut h);
    r.color_hex.hash(&mut h);
    r.theme_color.hash(&mut h);
    r.theme_tint.hash(&mut h);
    r.theme_shade.hash(&mut h);
    r.highlight.hash(&mut h);
    r.shading_fill_hex.hash(&mut h);
    r.char_spacing_twip.map(|x| x.0).hash(&mut h);
    r.char_scale_pct.hash(&mut h);
    if let Some(u) = &r.underline {
        u.val.hash(&mut h);
        u.color_hex.hash(&mut h);
        u.theme_color.hash(&mut h);
    }
    if let Some(f) = &r.fonts {
        f.ascii.hash(&mut h);
        f.h_ansi.hash(&mut h);
        f.east_asia.hash(&mut h);
        f.cs.hash(&mut h);
        f.ascii_theme.hash(&mut h);
        f.east_asia_theme.hash(&mut h);
    }
    h.finish()
}
