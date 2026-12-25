// SPDX-License-Identifier: MIT OR Apache-2.0
//! Trade-off aware cost-based `DocQueryOptimizer` balancing query latency, memory budget,
//! index build amortization, mutation invalidation overhead, and relayout coupling.

use std::collections::BTreeMap;
#[cfg(not(target_arch = "wasm32"))]
use std::time::Instant;

use docx4_model::{Block, InlineNode, Paragraph, WordDocument};
use docx4_units::BlockSummaryMask;

use crate::bloom256::{Bloom256, Bloom256Table};
use crate::bm25_index::{Bm25Params, InvertedTextIndex};
use crate::range_spatial::{BBox2D, IntervalTree, SpanInterval, SpatialEntry, SpatialGrid2D};
use crate::selector_ast::{
    extract_pushdown_predicates, parse_selector, AggregationSpec, AtomicPredicate, CompareOp,
    ExtractedPushdown, NodeKindFilter, OptQuery, PredicateExpr, SelectorParseError,
};
use crate::style_cascade_cache::{
    ResolvedBlockStyle, StyleCacheDecision, StyleCacheWorkload, StyleCascadeCache,
    StyleCascadeCachePolicy,
};

/// Explicit multi-objective trade-off cost model governing physical access-path selection.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CostModel {
    /// Hard memory ceiling (bytes) for auxiliary indexes and caches.
    pub memory_budget_bytes: usize,
    /// Relative weight assigned to per-query latency (microseconds).
    pub latency_weight: f64,
    /// Relative weight assigned to incremental invalidation overhead upon edits.
    pub invalidation_weight: f64,
    /// Number of queries over which one-time index construction cost is amortized.
    pub index_build_amortization_queries: u32,
    /// Multiplier reflecting downstream relayout coupling when cached style/spatial data invalidates.
    pub relayout_cost_factor: f64,
}

impl Default for CostModel {
    fn default() -> Self {
        Self::balanced()
    }
}

impl CostModel {
    /// Balanced general-purpose desktop/server configuration (16 MiB budget, 16-query amortization).
    pub const fn balanced() -> Self {
        Self {
            memory_budget_bytes: 16 * 1024 * 1024,
            latency_weight: 1.0,
            invalidation_weight: 0.35,
            index_build_amortization_queries: 16,
            relayout_cost_factor: 1.0,
        }
    }

    /// Memory-constrained configuration forcing lighter indexes or linear scan when budgets tighten.
    pub const fn low_memory(memory_budget_bytes: usize) -> Self {
        Self {
            memory_budget_bytes,
            latency_weight: 1.0,
            invalidation_weight: 0.4,
            index_build_amortization_queries: 16,
            relayout_cost_factor: 1.0,
        }
    }

    /// Latency-optimized read-heavy configuration favoring materialized indexes.
    pub const fn low_latency() -> Self {
        Self {
            memory_budget_bytes: 64 * 1024 * 1024,
            latency_weight: 3.0,
            invalidation_weight: 0.05,
            index_build_amortization_queries: 64,
            relayout_cost_factor: 0.5,
        }
    }

    /// Write-heavy collaborative editing configuration penalizing expensive index invalidation.
    pub const fn write_heavy() -> Self {
        Self {
            memory_budget_bytes: 8 * 1024 * 1024,
            latency_weight: 0.6,
            invalidation_weight: 8.0,
            index_build_amortization_queries: 2,
            relayout_cost_factor: 3.0,
        }
    }
}

/// Physical execution operator selected by the cost-based optimizer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PhysicalPlanOp {
    LinearScan,
    Bloom256FilterScan,
    InvertedIndexPushdown,
    IntervalTreeRangeLookup,
    SpatialGridLookup,
    CachedStyleLookup,
}

impl PhysicalPlanOp {
    /// Human-readable operator name for `explain_plan`.
    pub const fn name(self) -> &'static str {
        match self {
            Self::LinearScan => "LinearScan",
            Self::Bloom256FilterScan => "Bloom256FilterScan",
            Self::InvertedIndexPushdown => "InvertedIndexPushdown",
            Self::IntervalTreeRangeLookup => "IntervalTreeRangeLookup",
            Self::SpatialGridLookup => "SpatialGridLookup",
            Self::CachedStyleLookup => "CachedStyleLookup",
        }
    }
}

/// Cost decomposition for one candidate physical access path.
#[derive(Debug, Clone, PartialEq)]
pub struct PlanCostBreakdown {
    pub estimated_rows_in: usize,
    pub estimated_rows_out: usize,
    pub selectivity: f64,
    pub estimated_latency_us: f64,
    pub estimated_build_amortized_us: f64,
    pub estimated_memory_bytes: usize,
    pub estimated_invalidation_cost: f64,
    pub total_weighted_cost: f64,
}

/// Evaluation record for a single considered physical plan (chosen or rejected).
#[derive(Debug, Clone, PartialEq)]
pub struct CandidatePlanEvaluation {
    pub op: PhysicalPlanOp,
    pub cost: PlanCostBreakdown,
    pub feasible: bool,
    pub chosen: bool,
    pub rejection_reason: Option<String>,
}

/// Structured operator tree node emitted by `explain_plan`.
#[derive(Debug, Clone, PartialEq)]
pub struct PlanTreeNode {
    pub operator: String,
    pub detail: String,
    pub est_rows: usize,
    pub est_cost: f64,
    pub children: Vec<PlanTreeNode>,
}

/// Complete structured explanation returned by `DocQueryOptimizer::explain_plan`.
#[derive(Debug, Clone, PartialEq)]
pub struct QueryPlanExplanation {
    pub chosen_op: PhysicalPlanOp,
    pub operator_tree: PlanTreeNode,
    pub chosen_metrics: PlanCostBreakdown,
    pub alternatives: Vec<CandidatePlanEvaluation>,
    pub style_cache_decision: StyleCacheDecision,
    pub actual_elapsed_us: Option<f64>,
    pub actual_candidates_examined: Option<usize>,
    pub actual_rows_matched: Option<usize>,
}

impl QueryPlanExplanation {
    /// Formats a multi-line human-readable EXPLAIN plan showing operator tree and trade-off alternatives.
    pub fn to_human_readable(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!(
            "CHOSEN PLAN: {} (weighted_cost={:.2}, est_latency={:.2}us, mem={}B, inv_cost={:.2})\n",
            self.chosen_op.name(),
            self.chosen_metrics.total_weighted_cost,
            self.chosen_metrics.estimated_latency_us,
            self.chosen_metrics.estimated_memory_bytes,
            self.chosen_metrics.estimated_invalidation_cost
        ));
        if let (Some(us), Some(cand), Some(matched)) = (
            self.actual_elapsed_us,
            self.actual_candidates_examined,
            self.actual_rows_matched,
        ) {
            out.push_str(&format!(
                "ACTUALS: elapsed={us:.2}us, candidates_examined={cand}, rows_matched={matched}\n"
            ));
        }
        out.push_str("OPERATOR TREE:\n");
        format_tree_node(&self.operator_tree, 0, &mut out);
        out.push_str("CANDIDATE ALTERNATIVES:\n");
        for alt in &self.alternatives {
            let tag = if alt.chosen {
                "CHOSEN"
            } else if alt.feasible {
                "REJECTED_COST"
            } else {
                "REJECTED_INFEASIBLE"
            };
            let reason = alt
                .rejection_reason
                .as_deref()
                .unwrap_or("lowest weighted cost");
            out.push_str(&format!(
                "  - [{}] {} cost={:.2} latency={:.2}us mem={}B sel={:.4} ({})\n",
                tag,
                alt.op.name(),
                alt.cost.total_weighted_cost,
                alt.cost.estimated_latency_us,
                alt.cost.estimated_memory_bytes,
                alt.cost.selectivity,
                reason
            ));
        }
        out
    }

    /// Formats this explanation as deterministic JSON without external serializer dependencies.
    pub fn to_json(&self) -> String {
        let mut out = String::with_capacity(512);
        out.push_str("{\"chosenOp\":\"");
        out.push_str(self.chosen_op.name());
        out.push_str("\",\"chosenMetrics\":");
        push_cost_json(&self.chosen_metrics, &mut out);
        out.push_str(",\"operatorTree\":");
        push_tree_json(&self.operator_tree, &mut out);
        out.push_str(",\"alternatives\":[");
        for (i, alt) in self.alternatives.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str("{\"op\":\"");
            out.push_str(alt.op.name());
            out.push_str("\",\"feasible\":");
            out.push_str(if alt.feasible { "true" } else { "false" });
            out.push_str(",\"chosen\":");
            out.push_str(if alt.chosen { "true" } else { "false" });
            out.push_str(",\"cost\":");
            push_cost_json(&alt.cost, &mut out);
            if let Some(r) = &alt.rejection_reason {
                out.push_str(",\"rejectionReason\":\"");
                out.push_str(&escape_json(r));
                out.push('"');
            }
            out.push('}');
        }
        out.push(']');
        if let Some(us) = self.actual_elapsed_us {
            out.push_str(&format!(",\"actualElapsedUs\":{us:.3}"));
        }
        if let Some(c) = self.actual_candidates_examined {
            out.push_str(&format!(",\"actualCandidatesExamined\":{c}"));
        }
        if let Some(m) = self.actual_rows_matched {
            out.push_str(&format!(",\"actualRowsMatched\":{m}"));
        }
        out.push('}');
        out
    }
}

/// Single matched block returned by `DocQueryOptimizer::execute`.
#[derive(Debug, Clone, PartialEq)]
pub struct OptQueryHit {
    pub block_index: usize,
    pub style_id: Option<String>,
    pub text_preview: String,
    pub bm25_score: f64,
    pub char_span: (usize, usize),
}

/// Execution output from `DocQueryOptimizer::execute`.
#[derive(Debug, Clone)]
pub struct OptQueryResult {
    pub hits: Vec<OptQueryHit>,
    pub aggregations: BTreeMap<String, usize>,
    pub plan: QueryPlanExplanation,
}

/// Document-level cardinality and workload statistics used by the cost model.
#[derive(Debug, Clone)]
pub struct DocStats {
    pub block_count: usize,
    pub paragraph_count: usize,
    pub table_count: usize,
    pub avg_tokens_per_block: f64,
    pub total_char_len: usize,
    pub style_histogram: BTreeMap<String, usize>,
    pub mutation_rate: f64,
}

/// Trade-off aware cost-based document query optimizer holding optional budget-governed indexes.
#[derive(Debug, Clone)]
pub struct DocQueryOptimizer {
    cost_model: CostModel,
    stats: DocStats,
    block_texts: Vec<String>,
    block_spans: Vec<(usize, usize)>,
    block_bboxes: Vec<BBox2D>,
    bloom_table: Option<Bloom256Table>,
    inverted_index: Option<InvertedTextIndex>,
    interval_tree: Option<IntervalTree>,
    spatial_grid: Option<SpatialGrid2D>,
    style_cache: StyleCascadeCache,
    style_decision: StyleCacheDecision,
}

impl DocQueryOptimizer {
    /// Builds a new optimizer for `doc` under `cost_model`, materializing only indexes that fit
    /// within `cost_model.memory_budget_bytes`.
    pub fn build(doc: &WordDocument, cost_model: CostModel) -> Self {
        Self::build_with_bboxes(doc, cost_model, None)
    }

    /// Builds an optimizer with optional layout bounding boxes (otherwise derived synthetically per block).
    pub fn build_with_bboxes(
        doc: &WordDocument,
        cost_model: CostModel,
        explicit_bboxes: Option<Vec<BBox2D>>,
    ) -> Self {
        let (stats, block_texts, block_spans, block_bboxes) =
            collect_doc_stats(doc, explicit_bboxes);
        let style_workload = StyleCacheWorkload {
            block_count: stats.block_count,
            avg_style_chain_depth: 3.0,
            expected_queries_before_mutation: cost_model.index_build_amortization_queries as f64,
            mutation_fraction_per_edit: stats.mutation_rate,
            memory_budget_bytes: cost_model.memory_budget_bytes / 4,
            latency_weight: cost_model.latency_weight,
            invalidation_weight: cost_model.invalidation_weight,
            relayout_cost_factor: cost_model.relayout_cost_factor,
        };
        let style_decision = StyleCascadeCachePolicy::decide(&style_workload);
        let cache_cap = match &style_decision {
            StyleCacheDecision::CacheAll { .. } => stats.block_count,
            StyleCacheDecision::CacheHotBounded { max_entries, .. } => *max_entries,
            StyleCacheDecision::RecomputeOnDemand { .. } => 0,
        };
        let mut style_cache = StyleCascadeCache::new(cache_cap);
        if cache_cap > 0 {
            style_cache.warm_from_document(doc);
        }

        let mut remaining_budget = cost_model
            .memory_budget_bytes
            .saturating_sub(style_cache.memory_bytes());

        let bloom_est =
            (stats.block_count + stats.block_count.div_ceil(16)) * Bloom256::memory_bytes();
        let bloom_table = if stats.block_count > 0 && bloom_est <= remaining_budget {
            let tbl = build_bloom_table(doc, &block_texts);
            remaining_budget = remaining_budget.saturating_sub(tbl.memory_bytes());
            Some(tbl)
        } else {
            None
        };

        let interval_est = stats.block_count * 48;
        let interval_tree = if stats.block_count > 0 && interval_est <= remaining_budget {
            let spans: Vec<SpanInterval> = block_spans
                .iter()
                .enumerate()
                .map(|(i, &(s, e))| SpanInterval {
                    start: s,
                    end: e,
                    block_id: i,
                    tag: 0,
                })
                .collect();
            let tree = IntervalTree::build(spans);
            remaining_budget = remaining_budget.saturating_sub(tree.memory_bytes());
            Some(tree)
        } else {
            None
        };

        let spatial_est = stats.block_count * 64;
        let spatial_grid = if stats.block_count > 0 && spatial_est <= remaining_budget {
            let entries: Vec<SpatialEntry> = block_bboxes
                .iter()
                .enumerate()
                .map(|(i, &bbox)| SpatialEntry {
                    block_id: i,
                    page_index: (i / 35) as u32,
                    bbox,
                })
                .collect();
            let grid = SpatialGrid2D::build(entries, 0);
            remaining_budget = remaining_budget.saturating_sub(grid.memory_bytes());
            Some(grid)
        } else {
            None
        };

        let inv_est = estimate_inverted_index_bytes(&stats);
        let inverted_index = if stats.block_count > 0 && inv_est <= remaining_budget {
            Some(InvertedTextIndex::build_from_texts(
                &block_texts,
                Bm25Params::default(),
            ))
        } else {
            None
        };

        Self {
            cost_model,
            stats,
            block_texts,
            block_spans,
            block_bboxes,
            bloom_table,
            inverted_index,
            interval_tree,
            spatial_grid,
            style_cache,
            style_decision,
        }
    }

    /// Returns the active `CostModel`.
    #[inline]
    pub const fn cost_model(&self) -> CostModel {
        self.cost_model
    }

    /// Updates the `CostModel` (e.g. switching between balanced, low-memory, or write-heavy modes).
    pub fn set_cost_model(&mut self, cost_model: CostModel) {
        self.cost_model = cost_model;
    }

    /// Returns document statistics collected during optimizer construction.
    #[inline]
    pub fn stats(&self) -> &DocStats {
        &self.stats
    }

    /// Returns total live heap bytes consumed across all currently materialized indexes.
    pub fn active_index_memory_bytes(&self) -> usize {
        self.bloom_table
            .as_ref()
            .map_or(0, Bloom256Table::memory_bytes)
            + self
                .inverted_index
                .as_ref()
                .map_or(0, InvertedTextIndex::memory_bytes)
            + self
                .interval_tree
                .as_ref()
                .map_or(0, IntervalTree::memory_bytes)
            + self
                .spatial_grid
                .as_ref()
                .map_or(0, SpatialGrid2D::memory_bytes)
            + self.style_cache.memory_bytes()
    }

    /// Plans `query` under `self.cost_model` without executing it, producing a complete `QueryPlanExplanation`.
    pub fn explain_plan(&self, query: &OptQuery) -> QueryPlanExplanation {
        let pd = extract_pushdown_predicates(query);
        let mut candidates = self.evaluate_all_candidates(query, &pd);

        let chosen_idx = if let Some(forced) = query.force_plan {
            candidates.iter().position(|c| c.op == forced).unwrap_or(0)
        } else {
            candidates
                .iter()
                .enumerate()
                .filter(|(_, c)| c.feasible)
                .min_by(|(_, a), (_, b)| {
                    a.cost
                        .total_weighted_cost
                        .total_cmp(&b.cost.total_weighted_cost)
                })
                .map(|(i, _)| i)
                .unwrap_or(0)
        };

        let chosen_op = candidates[chosen_idx].op;
        let chosen_cost = candidates[chosen_idx].cost.clone();

        for (i, c) in candidates.iter_mut().enumerate() {
            if i == chosen_idx {
                c.chosen = true;
                c.rejection_reason = None;
            } else if c.feasible && c.rejection_reason.is_none() {
                c.rejection_reason = Some(format!(
                    "higher weighted cost ({:.2}) than {} ({:.2})",
                    c.cost.total_weighted_cost,
                    chosen_op.name(),
                    chosen_cost.total_weighted_cost
                ));
            }
        }

        let operator_tree = build_operator_tree(query, &pd, chosen_op, &chosen_cost);
        QueryPlanExplanation {
            chosen_op,
            operator_tree,
            chosen_metrics: chosen_cost,
            alternatives: candidates,
            style_cache_decision: self.style_decision.clone(),
            actual_elapsed_us: None,
            actual_candidates_examined: None,
            actual_rows_matched: None,
        }
    }

    /// Plans and executes `query` against `doc`, returning hits, aggregations, and EXPLAIN ANALYZE telemetry.
    pub fn execute(&mut self, doc: &WordDocument, query: &OptQuery) -> OptQueryResult {
        let mut plan = self.explain_plan(query);
        let pd = extract_pushdown_predicates(query);
        #[cfg(not(target_arch = "wasm32"))]
        let t0 = Instant::now();

        let (candidates, mut bm25_scores) = self.fetch_candidates(plan.chosen_op, &pd, query);
        let examined = candidates.len();

        let mut hits = Vec::new();
        for b_idx in candidates {
            let Some(block) = doc.body.blocks.get(b_idx) else {
                continue;
            };
            if !self.matches_query_residual(b_idx, block, query) {
                continue;
            }
            let score = bm25_scores.remove(&(b_idx as u32)).unwrap_or(0.0);
            let style_id = match block {
                Block::Paragraph(p) => p.props.style_id.clone(),
                _ => None,
            };
            let preview = self
                .block_texts
                .get(b_idx)
                .map(|s| truncate_str(s, 96))
                .unwrap_or_default();
            let span = self.block_spans.get(b_idx).copied().unwrap_or((0, 0));
            hits.push(OptQueryHit {
                block_index: b_idx,
                style_id,
                text_preview: preview,
                bm25_score: score,
                char_span: span,
            });
            if query.bm25_terms.is_empty() && query.aggregation.is_none() {
                if let Some(lim) = query.limit {
                    if hits.len() >= lim {
                        break;
                    }
                }
            }
        }

        if !query.bm25_terms.is_empty() {
            for hit in &mut hits {
                if hit.bm25_score == 0.0 {
                    hit.bm25_score = compute_inline_bm25_fallback(
                        self.block_texts
                            .get(hit.block_index)
                            .map(String::as_str)
                            .unwrap_or(""),
                        &query.bm25_terms,
                    );
                }
            }
            hits.sort_by(|a, b| {
                b.bm25_score
                    .total_cmp(&a.bm25_score)
                    .then_with(|| a.block_index.cmp(&b.block_index))
            });
            if let Some(lim) = query.limit {
                hits.truncate(lim);
            }
        }

        let aggregations = compute_aggregations(doc, &hits, query.aggregation);
        #[cfg(not(target_arch = "wasm32"))]
        let elapsed_us = (t0.elapsed().as_nanos() as f64) / 1000.0;
        #[cfg(target_arch = "wasm32")]
        let elapsed_us = 0.0;
        plan.actual_elapsed_us = Some(elapsed_us);
        plan.actual_candidates_examined = Some(examined);
        plan.actual_rows_matched = Some(hits.len());

        OptQueryResult {
            hits,
            aggregations,
            plan,
        }
    }

    /// Parses a CSS-like or XPath-like selector string and executes it via the cost-based optimizer.
    pub fn execute_selector(
        &mut self,
        doc: &WordDocument,
        selector: &str,
    ) -> Result<OptQueryResult, SelectorParseError> {
        let query = parse_selector(selector)?;
        Ok(self.execute(doc, &query))
    }

    fn evaluate_all_candidates(
        &self,
        query: &OptQuery,
        pd: &ExtractedPushdown,
    ) -> Vec<CandidatePlanEvaluation> {
        vec![
            self.eval_linear_scan(query, pd),
            self.eval_bloom256(pd),
            self.eval_inverted_index(query, pd),
            self.eval_interval_tree(pd),
            self.eval_spatial_grid(pd),
            self.eval_cached_style(pd),
        ]
    }

    fn eval_linear_scan(
        &self,
        _query: &OptQuery,
        pd: &ExtractedPushdown,
    ) -> CandidatePlanEvaluation {
        let n = self.stats.block_count.max(1);
        let sel = self.estimate_overall_selectivity(pd);
        let per_block_us = 1.6 + 0.35 * (pd.total_conjuncts as f64);
        let latency_us = (n as f64) * per_block_us;
        let cost = PlanCostBreakdown {
            estimated_rows_in: n,
            estimated_rows_out: ((n as f64) * sel).ceil().max(1.0) as usize,
            selectivity: sel,
            estimated_latency_us: latency_us,
            estimated_build_amortized_us: 0.0,
            estimated_memory_bytes: 0,
            estimated_invalidation_cost: 0.0,
            total_weighted_cost: latency_us * self.cost_model.latency_weight,
        };
        CandidatePlanEvaluation {
            op: PhysicalPlanOp::LinearScan,
            cost,
            feasible: true,
            chosen: false,
            rejection_reason: None,
        }
    }

    fn eval_bloom256(&self, pd: &ExtractedPushdown) -> CandidatePlanEvaluation {
        let n = self.stats.block_count.max(1);
        let mem = self.bloom_table.as_ref().map_or(
            (n + n.div_ceil(16)) * Bloom256::memory_bytes(),
            Bloom256Table::memory_bytes,
        );
        let has_bloom_pred = !pd.required_tokens.is_empty()
            || !pd.substrings.is_empty()
            || pd.style_id.is_some()
            || pd.author.is_some();
        let amort = self.cost_model.index_build_amortization_queries.max(1) as f64;
        let build_amort_us = ((n as f64) * 0.45) / amort;
        let sel = self.estimate_overall_selectivity(pd);
        let fp_rate = self
            .bloom_table
            .as_ref()
            .map(|t| t.avg_fill_ratio().powi(4))
            .unwrap_or(0.03);
        let eff_pass = (sel + fp_rate).min(1.0);
        let scan_us = 3.5 + (n as f64) * 0.06 + (n as f64) * eff_pass * 1.4;
        let inv_cost =
            (n as f64) * self.stats.mutation_rate * 0.15 * self.cost_model.invalidation_weight;
        let total = (build_amort_us + scan_us) * self.cost_model.latency_weight + inv_cost;

        let (feasible, reason) = if !has_bloom_pred {
            (
                false,
                Some("no token/substring/style/author predicate for Bloom256".to_string()),
            )
        } else if mem > self.cost_model.memory_budget_bytes {
            (
                false,
                Some(format!(
                    "exceeds memory_budget_bytes: {} > {}",
                    mem, self.cost_model.memory_budget_bytes
                )),
            )
        } else if self.bloom_table.is_none() {
            (
                false,
                Some("Bloom256 index not materialized within budget".to_string()),
            )
        } else {
            (true, None)
        };

        CandidatePlanEvaluation {
            op: PhysicalPlanOp::Bloom256FilterScan,
            cost: PlanCostBreakdown {
                estimated_rows_in: n,
                estimated_rows_out: ((n as f64) * eff_pass).ceil().max(1.0) as usize,
                selectivity: eff_pass,
                estimated_latency_us: scan_us + build_amort_us,
                estimated_build_amortized_us: build_amort_us,
                estimated_memory_bytes: mem,
                estimated_invalidation_cost: inv_cost,
                total_weighted_cost: total,
            },
            feasible,
            chosen: false,
            rejection_reason: reason,
        }
    }

    fn eval_inverted_index(
        &self,
        query: &OptQuery,
        pd: &ExtractedPushdown,
    ) -> CandidatePlanEvaluation {
        let n = self.stats.block_count.max(1);
        let mem = self.inverted_index.as_ref().map_or(
            estimate_inverted_index_bytes(&self.stats),
            InvertedTextIndex::memory_bytes,
        );
        let has_text_pred = !pd.required_tokens.is_empty()
            || pd.substrings.iter().any(|s| s.chars().count() >= 3)
            || !query.bm25_terms.is_empty();
        let amort = self.cost_model.index_build_amortization_queries.max(1) as f64;
        let build_amort_us = ((n as f64) * 3.2) / amort;
        let sel = self
            .inverted_index
            .as_ref()
            .map(|idx| {
                if !pd.required_tokens.is_empty() {
                    idx.estimate_and_selectivity(&pd.required_tokens)
                } else {
                    0.05
                }
            })
            .unwrap_or(0.05);
        let rows_out = ((n as f64) * sel).ceil().max(1.0) as usize;
        let probe_us = 10.0 + (rows_out as f64) * 0.45;
        let inv_cost = (n as f64)
            * self.stats.mutation_rate
            * 2.2
            * self.cost_model.invalidation_weight
            * self.cost_model.relayout_cost_factor;
        let total = (build_amort_us + probe_us) * self.cost_model.latency_weight + inv_cost;

        let (feasible, reason) = if !has_text_pred {
            (
                false,
                Some("query has no token/trigram/BM25 text predicate".to_string()),
            )
        } else if mem > self.cost_model.memory_budget_bytes {
            (
                false,
                Some(format!(
                    "exceeds memory_budget_bytes: {} > {}",
                    mem, self.cost_model.memory_budget_bytes
                )),
            )
        } else if self.inverted_index.is_none() {
            (
                false,
                Some("InvertedTextIndex not materialized within memory budget".to_string()),
            )
        } else {
            (true, None)
        };

        CandidatePlanEvaluation {
            op: PhysicalPlanOp::InvertedIndexPushdown,
            cost: PlanCostBreakdown {
                estimated_rows_in: n,
                estimated_rows_out: rows_out,
                selectivity: sel,
                estimated_latency_us: probe_us + build_amort_us,
                estimated_build_amortized_us: build_amort_us,
                estimated_memory_bytes: mem,
                estimated_invalidation_cost: inv_cost,
                total_weighted_cost: total,
            },
            feasible,
            chosen: false,
            rejection_reason: reason,
        }
    }

    fn eval_interval_tree(&self, pd: &ExtractedPushdown) -> CandidatePlanEvaluation {
        let n = self.stats.block_count.max(1);
        let mem = self
            .interval_tree
            .as_ref()
            .map_or(n * 48, IntervalTree::memory_bytes);
        let has_range = !pd.offset_ranges.is_empty();
        let sel = if let Some(&(s, e)) = pd.offset_ranges.first() {
            let span = e.saturating_sub(s).max(1) as f64;
            (span / (self.stats.total_char_len.max(1) as f64)).clamp(1.0 / (n as f64), 1.0)
        } else {
            1.0
        };
        let rows_out = ((n as f64) * sel).ceil().max(1.0) as usize;
        let amort = self.cost_model.index_build_amortization_queries.max(1) as f64;
        let build_amort_us = ((n as f64) * 0.9) / amort;
        let probe_us = (n as f64).log2().max(1.0) * 0.35 + (rows_out as f64) * 0.3;
        let inv_cost =
            (n as f64) * self.stats.mutation_rate * 0.8 * self.cost_model.invalidation_weight;
        let total = (build_amort_us + probe_us) * self.cost_model.latency_weight + inv_cost;

        let (feasible, reason) = if !has_range {
            (
                false,
                Some("query has no character offset range predicate".to_string()),
            )
        } else if mem > self.cost_model.memory_budget_bytes {
            (
                false,
                Some(format!(
                    "exceeds memory_budget_bytes: {} > {}",
                    mem, self.cost_model.memory_budget_bytes
                )),
            )
        } else if self.interval_tree.is_none() {
            (
                false,
                Some("IntervalTree not materialized within memory budget".to_string()),
            )
        } else {
            (true, None)
        };

        CandidatePlanEvaluation {
            op: PhysicalPlanOp::IntervalTreeRangeLookup,
            cost: PlanCostBreakdown {
                estimated_rows_in: n,
                estimated_rows_out: rows_out,
                selectivity: sel,
                estimated_latency_us: probe_us + build_amort_us,
                estimated_build_amortized_us: build_amort_us,
                estimated_memory_bytes: mem,
                estimated_invalidation_cost: inv_cost,
                total_weighted_cost: total,
            },
            feasible,
            chosen: false,
            rejection_reason: reason,
        }
    }

    fn eval_spatial_grid(&self, pd: &ExtractedPushdown) -> CandidatePlanEvaluation {
        let n = self.stats.block_count.max(1);
        let mem = self
            .spatial_grid
            .as_ref()
            .map_or(n * 64, SpatialGrid2D::memory_bytes);
        let has_spatial = !pd.spatial_boxes.is_empty() || !pd.spatial_points.is_empty();
        let sel = if !pd.spatial_points.is_empty() {
            (2.0 / (n as f64)).min(1.0)
        } else if !pd.spatial_boxes.is_empty() {
            0.08
        } else {
            1.0
        };
        let rows_out = ((n as f64) * sel).ceil().max(1.0) as usize;
        let amort = self.cost_model.index_build_amortization_queries.max(1) as f64;
        let build_amort_us = ((n as f64) * 1.1) / amort;
        let probe_us = 1.5 + (rows_out as f64) * 0.35;
        let inv_cost = (n as f64)
            * self.stats.mutation_rate
            * 1.4
            * self.cost_model.invalidation_weight
            * self.cost_model.relayout_cost_factor;
        let total = (build_amort_us + probe_us) * self.cost_model.latency_weight + inv_cost;

        let (feasible, reason) = if !has_spatial {
            (
                false,
                Some("query has no spatial bounding-box or point predicate".to_string()),
            )
        } else if mem > self.cost_model.memory_budget_bytes {
            (
                false,
                Some(format!(
                    "exceeds memory_budget_bytes: {} > {}",
                    mem, self.cost_model.memory_budget_bytes
                )),
            )
        } else if self.spatial_grid.is_none() {
            (
                false,
                Some("SpatialGrid2D not materialized within memory budget".to_string()),
            )
        } else {
            (true, None)
        };

        CandidatePlanEvaluation {
            op: PhysicalPlanOp::SpatialGridLookup,
            cost: PlanCostBreakdown {
                estimated_rows_in: n,
                estimated_rows_out: rows_out,
                selectivity: sel,
                estimated_latency_us: probe_us + build_amort_us,
                estimated_build_amortized_us: build_amort_us,
                estimated_memory_bytes: mem,
                estimated_invalidation_cost: inv_cost,
                total_weighted_cost: total,
            },
            feasible,
            chosen: false,
            rejection_reason: reason,
        }
    }

    fn eval_cached_style(&self, pd: &ExtractedPushdown) -> CandidatePlanEvaluation {
        let n = self.stats.block_count.max(1);
        let mem = self.style_cache.memory_bytes();
        let sel = if let Some(sid) = &pd.style_id {
            let cnt = self
                .stats
                .style_histogram
                .get(&sid.to_ascii_lowercase())
                .copied()
                .unwrap_or(1);
            (cnt as f64) / (n as f64)
        } else {
            0.2
        };
        let rows_out = ((n as f64) * sel).ceil().max(1.0) as usize;
        let probe_us = (n as f64) * 0.12 + (rows_out as f64) * 0.35;
        let inv_cost = (n as f64)
            * self.stats.mutation_rate
            * 0.6
            * self.cost_model.invalidation_weight
            * self.cost_model.relayout_cost_factor;
        let total = probe_us * self.cost_model.latency_weight + inv_cost;

        let (feasible, reason) = if !pd.needs_style_cascade {
            (
                false,
                Some("query has no style/formatting predicate".to_string()),
            )
        } else if self.style_cache.is_empty() {
            (
                false,
                Some("StyleCascadeCachePolicy selected RecomputeOnDemand".to_string()),
            )
        } else if mem > self.cost_model.memory_budget_bytes {
            (
                false,
                Some(format!(
                    "exceeds memory_budget_bytes: {} > {}",
                    mem, self.cost_model.memory_budget_bytes
                )),
            )
        } else {
            (true, None)
        };

        CandidatePlanEvaluation {
            op: PhysicalPlanOp::CachedStyleLookup,
            cost: PlanCostBreakdown {
                estimated_rows_in: n,
                estimated_rows_out: rows_out,
                selectivity: sel,
                estimated_latency_us: probe_us,
                estimated_build_amortized_us: 0.0,
                estimated_memory_bytes: mem,
                estimated_invalidation_cost: inv_cost,
                total_weighted_cost: total,
            },
            feasible,
            chosen: false,
            rejection_reason: reason,
        }
    }

    fn estimate_overall_selectivity(&self, pd: &ExtractedPushdown) -> f64 {
        let n = self.stats.block_count.max(1) as f64;
        let mut sel = 1.0f64;
        if let Some(sid) = &pd.style_id {
            let cnt = self
                .stats
                .style_histogram
                .get(&sid.to_ascii_lowercase())
                .copied()
                .unwrap_or(1) as f64;
            sel *= (cnt / n).clamp(1.0 / n, 1.0);
        }
        if !pd.required_tokens.is_empty() {
            if let Some(idx) = &self.inverted_index {
                sel *= idx
                    .estimate_and_selectivity(&pd.required_tokens)
                    .max(1.0 / n);
            } else {
                sel *= 0.05f64.powi(pd.required_tokens.len().min(3) as i32);
            }
        }
        if !pd.substrings.is_empty() {
            sel *= 0.04;
        }
        if !pd.offset_ranges.is_empty() {
            sel *= 0.05;
        }
        if !pd.spatial_boxes.is_empty() || !pd.spatial_points.is_empty() {
            sel *= 0.05;
        }
        sel.clamp(1.0 / n, 1.0)
    }

    fn fetch_candidates(
        &mut self,
        op: PhysicalPlanOp,
        pd: &ExtractedPushdown,
        query: &OptQuery,
    ) -> (Vec<usize>, BTreeMap<u32, f64>) {
        let mut scores = BTreeMap::new();
        match op {
            PhysicalPlanOp::LinearScan | PhysicalPlanOp::CachedStyleLookup => {
                ((0..self.stats.block_count).collect(), scores)
            }
            PhysicalPlanOp::Bloom256FilterScan => {
                if let Some(tbl) = &self.bloom_table {
                    let qsig = build_query_bloom256(pd);
                    let (cands, _) = tbl.filter_candidates(&qsig);
                    (cands, scores)
                } else {
                    ((0..self.stats.block_count).collect(), scores)
                }
            }
            PhysicalPlanOp::InvertedIndexPushdown => {
                if let Some(idx) = &self.inverted_index {
                    if !query.bm25_terms.is_empty() {
                        let ranked =
                            idx.search_bm25(&query.bm25_terms, query.require_all_bm25_terms, 0);
                        let mut cands = Vec::with_capacity(ranked.len());
                        for (bid, sc) in ranked {
                            scores.insert(bid, sc);
                            cands.push(bid as usize);
                        }
                        return (cands, scores);
                    }
                    if !pd.required_tokens.is_empty() {
                        let ids = idx.intersect_all_terms(&pd.required_tokens);
                        return (ids.into_iter().map(|i| i as usize).collect(), scores);
                    }
                    if let Some(sub) = pd.substrings.first() {
                        if let Some(ids) = idx.intersect_substring_trigrams(sub) {
                            return (ids.into_iter().map(|i| i as usize).collect(), scores);
                        }
                    }
                }
                ((0..self.stats.block_count).collect(), scores)
            }
            PhysicalPlanOp::IntervalTreeRangeLookup => {
                if let (Some(tree), Some(&(s, e))) = (&self.interval_tree, pd.offset_ranges.first())
                {
                    let ids = tree
                        .query_overlap(s, e)
                        .into_iter()
                        .map(|iv| iv.block_id)
                        .collect();
                    return (ids, scores);
                }
                ((0..self.stats.block_count).collect(), scores)
            }
            PhysicalPlanOp::SpatialGridLookup => {
                if let Some(grid) = &self.spatial_grid {
                    if let Some(&(x, y)) = pd.spatial_points.first() {
                        let ids = grid
                            .query_point(x, y)
                            .into_iter()
                            .map(|e| e.block_id)
                            .collect();
                        return (ids, scores);
                    }
                    if let Some(&bbox) = pd.spatial_boxes.first() {
                        let ids = grid
                            .query_rect(bbox)
                            .into_iter()
                            .map(|e| e.block_id)
                            .collect();
                        return (ids, scores);
                    }
                }
                ((0..self.stats.block_count).collect(), scores)
            }
        }
    }

    fn matches_query_residual(&mut self, b_idx: usize, block: &Block, query: &OptQuery) -> bool {
        if !matches_node_kind(block, query.node_kind) {
            return false;
        }
        if !query.bm25_terms.is_empty() {
            let txt = self
                .block_texts
                .get(b_idx)
                .map(String::as_str)
                .unwrap_or("")
                .to_lowercase();
            let ok = if query.require_all_bm25_terms {
                query.bm25_terms.iter().all(|t| txt.contains(t))
            } else {
                query.bm25_terms.iter().any(|t| txt.contains(t))
            };
            if !ok {
                return false;
            }
        }
        match &query.predicate {
            Some(expr) => self.eval_predicate_expr(b_idx, block, expr),
            None => true,
        }
    }

    fn eval_predicate_expr(&mut self, b_idx: usize, block: &Block, expr: &PredicateExpr) -> bool {
        match expr {
            PredicateExpr::And(items) => items
                .iter()
                .all(|e| self.eval_predicate_expr(b_idx, block, e)),
            PredicateExpr::Or(items) => items
                .iter()
                .any(|e| self.eval_predicate_expr(b_idx, block, e)),
            PredicateExpr::Not(inner) => !self.eval_predicate_expr(b_idx, block, inner),
            PredicateExpr::Atom(atom) => self.eval_atom(b_idx, block, atom),
        }
    }

    fn eval_atom(&mut self, b_idx: usize, block: &Block, atom: &AtomicPredicate) -> bool {
        match atom {
            AtomicPredicate::StyleEquals(s) => {
                let resolved = self.resolve_block_style(b_idx, block);
                resolved
                    .map(|r| r.style_id.eq_ignore_ascii_case(s))
                    .unwrap_or(false)
            }
            AtomicPredicate::Bold(want) => self
                .resolve_block_style(b_idx, block)
                .map(|r| r.bold == *want)
                .unwrap_or(false),
            AtomicPredicate::Italic(want) => self
                .resolve_block_style(b_idx, block)
                .map(|r| r.italic == *want)
                .unwrap_or(false),
            AtomicPredicate::FontSizePt { op, value } => self
                .resolve_block_style(b_idx, block)
                .map(|r| compare_f32((r.font_size_hps.0 as f32) * 0.5, *op, *value))
                .unwrap_or(false),
            AtomicPredicate::IndentLeftTwip { op, value } => self
                .resolve_block_style(b_idx, block)
                .map(|r| compare_i64(r.indent_left.0 as i64, *op, *value as i64))
                .unwrap_or(false),
            AtomicPredicate::OutlineLevel { op, value } => self
                .resolve_block_style(b_idx, block)
                .and_then(|r| r.outline_lvl)
                .map(|lvl| compare_i64(lvl as i64, *op, *value as i64))
                .unwrap_or(false),
            AtomicPredicate::HasText(sub) => self
                .block_texts
                .get(b_idx)
                .map(|t| t.to_lowercase().contains(&sub.to_lowercase()))
                .unwrap_or(false),
            AtomicPredicate::HasToken(tok) => {
                let low = tok.to_ascii_lowercase();
                self.block_texts
                    .get(b_idx)
                    .map(|t| {
                        crate::bm25_index::tokenize_bm25_terms(t)
                            .iter()
                            .any(|w| w == &low)
                    })
                    .unwrap_or(false)
            }
            AtomicPredicate::AuthorEquals(a) => block_has_author(block, a),
            AtomicPredicate::HasMath => block
                .summary_mask()
                .may_match(BlockSummaryMask::HAS_OMATH, 0),
            AtomicPredicate::HasTable => matches!(block, Block::Table(_)),
            AtomicPredicate::HasInsertions => {
                block.summary_mask().may_match(BlockSummaryMask::HAS_INS, 0)
            }
            AtomicPredicate::HasDeletions => {
                block.summary_mask().may_match(BlockSummaryMask::HAS_DEL, 0)
            }
            AtomicPredicate::HasComments => block
                .summary_mask()
                .may_match(BlockSummaryMask::HAS_COMMENT, 0),
            AtomicPredicate::HasBookmark(name_opt) => match block {
                Block::Paragraph(p) => p.inlines.iter().any(|n| match n {
                    InlineNode::BookmarkStart { name, .. } => {
                        name_opt.as_deref().is_none_or(|req| req == name)
                    }
                    _ => false,
                }),
                _ => false,
            },
            AtomicPredicate::TableRows { op, value } => match block {
                Block::Table(t) => compare_i64(t.rows.len() as i64, *op, *value as i64),
                _ => false,
            },
            AtomicPredicate::TableCols { op, value } => match block {
                Block::Table(t) => {
                    let cols = t.rows.first().map(|r| r.cells.len()).unwrap_or(0);
                    compare_i64(cols as i64, *op, *value as i64)
                }
                _ => false,
            },
            AtomicPredicate::OffsetRange { start, end } => self
                .block_spans
                .get(b_idx)
                .map(|&(s, e)| s <= *end && *start <= e)
                .unwrap_or(false),
            AtomicPredicate::SpatialBox(qbox) => self
                .block_bboxes
                .get(b_idx)
                .map(|b| b.intersects(qbox))
                .unwrap_or(false),
            AtomicPredicate::SpatialPoint { x, y } => self
                .block_bboxes
                .get(b_idx)
                .map(|b| b.contains_point(*x, *y))
                .unwrap_or(false),
        }
    }

    fn resolve_block_style(&mut self, b_idx: usize, block: &Block) -> Option<ResolvedBlockStyle> {
        match block {
            Block::Paragraph(p) => Some(self.style_cache.get_or_resolve(b_idx, p)),
            _ => None,
        }
    }
}

type CollectedDocStats = (DocStats, Vec<String>, Vec<(usize, usize)>, Vec<BBox2D>);

fn collect_doc_stats(
    doc: &WordDocument,
    explicit_bboxes: Option<Vec<BBox2D>>,
) -> CollectedDocStats {
    let mut texts = Vec::with_capacity(doc.body.blocks.len());
    let mut spans = Vec::with_capacity(doc.body.blocks.len());
    let mut bboxes = Vec::with_capacity(doc.body.blocks.len());
    let mut style_hist: BTreeMap<String, usize> = BTreeMap::new();
    let mut p_cnt = 0usize;
    let mut t_cnt = 0usize;
    let mut total_tokens = 0usize;
    let mut cursor = 0usize;

    for (i, blk) in doc.body.blocks.iter().enumerate() {
        let txt = extract_block_plain_text(blk);
        let tok_n = crate::bm25_index::tokenize_bm25_terms(&txt).len();
        total_tokens += tok_n;
        let start = cursor;
        let end = start + txt.len();
        cursor = end + 1;
        spans.push((start, end));

        match blk {
            Block::Paragraph(p) => {
                p_cnt += 1;
                let sid = p
                    .props
                    .style_id
                    .as_deref()
                    .unwrap_or("Normal")
                    .to_ascii_lowercase();
                *style_hist.entry(sid).or_insert(0) += 1;
            }
            Block::Table(_) => t_cnt += 1,
            Block::Sdt(_) => {}
            Block::Opaque(_) => {}
        }

        let bbox = explicit_bboxes
            .as_ref()
            .and_then(|v| v.get(i).copied())
            .unwrap_or_else(|| {
                let y0 = (i as i32) * 320;
                BBox2D::new(0, y0, 9026, y0 + 280)
            });
        bboxes.push(bbox);
        texts.push(txt);
    }

    let n = doc.body.blocks.len();
    let stats = DocStats {
        block_count: n,
        paragraph_count: p_cnt,
        table_count: t_cnt,
        avg_tokens_per_block: if n == 0 {
            0.0
        } else {
            (total_tokens as f64) / (n as f64)
        },
        total_char_len: cursor,
        style_histogram: style_hist,
        mutation_rate: 0.05,
    };
    (stats, texts, spans, bboxes)
}

fn build_bloom_table(doc: &WordDocument, texts: &[String]) -> Bloom256Table {
    let mut sigs = Vec::with_capacity(doc.body.blocks.len());
    for (i, blk) in doc.body.blocks.iter().enumerate() {
        let mut sig = Bloom256::new();
        if let Some(txt) = texts.get(i) {
            sig.insert_text(txt);
        }
        if let Block::Paragraph(p) = blk {
            if let Some(sid) = &p.props.style_id {
                sig.insert_style(sid);
            }
            for n in &p.inlines {
                match n {
                    InlineNode::Inserted { meta, .. }
                    | InlineNode::Deleted { meta, .. }
                    | InlineNode::MovedFrom { meta, .. }
                    | InlineNode::MovedTo { meta, .. } => {
                        sig.insert_attr("author", &meta.author);
                    }
                    _ => {}
                }
            }
        }
        sigs.push(sig);
    }
    Bloom256Table::from_signatures(sigs)
}

fn build_query_bloom256(pd: &ExtractedPushdown) -> Bloom256 {
    let mut sig = Bloom256::new();
    for tok in &pd.required_tokens {
        sig.insert_token(tok);
    }
    for sub in &pd.substrings {
        for word in crate::bloom256::extract_bloom_tokens(sub) {
            if word.chars().count() >= 3 {
                sig.insert_trigrams(&word);
            }
        }
    }
    if let Some(sid) = &pd.style_id {
        sig.insert_style(sid);
    }
    if let Some(a) = &pd.author {
        sig.insert_attr("author", a);
    }
    sig
}

fn estimate_inverted_index_bytes(stats: &DocStats) -> usize {
    let avg_toks = stats.avg_tokens_per_block.max(6.0);
    ((stats.block_count as f64) * avg_toks * 56.0) as usize
}

fn build_operator_tree(
    query: &OptQuery,
    pd: &ExtractedPushdown,
    chosen: PhysicalPlanOp,
    cost: &PlanCostBreakdown,
) -> PlanTreeNode {
    let mut node = PlanTreeNode {
        operator: chosen.name().to_string(),
        detail: format!(
            "sel={:.4}, mem={}B, inv={:.2}",
            cost.selectivity, cost.estimated_memory_bytes, cost.estimated_invalidation_cost
        ),
        est_rows: cost.estimated_rows_out,
        est_cost: cost.total_weighted_cost,
        children: Vec::new(),
    };
    if pd.has_residual_predicates || query.node_kind != NodeKindFilter::Any {
        node = PlanTreeNode {
            operator: "ResidualFilter".to_string(),
            detail: format!(
                "kind={:?}, conjuncts={}",
                query.node_kind, pd.total_conjuncts
            ),
            est_rows: cost.estimated_rows_out,
            est_cost: cost.total_weighted_cost,
            children: vec![node],
        };
    }
    if !query.bm25_terms.is_empty() {
        node = PlanTreeNode {
            operator: "Bm25RankSort".to_string(),
            detail: format!("terms={:?}", query.bm25_terms),
            est_rows: query
                .limit
                .unwrap_or(cost.estimated_rows_out)
                .min(cost.estimated_rows_out),
            est_cost: cost.total_weighted_cost,
            children: vec![node],
        };
    }
    if let Some(agg) = query.aggregation {
        node = PlanTreeNode {
            operator: "Aggregation".to_string(),
            detail: format!("{agg:?}"),
            est_rows: 1,
            est_cost: cost.total_weighted_cost,
            children: vec![node],
        };
    }
    node
}

fn matches_node_kind(block: &Block, kind: NodeKindFilter) -> bool {
    match kind {
        NodeKindFilter::Any => true,
        NodeKindFilter::Paragraph => matches!(block, Block::Paragraph(_)),
        NodeKindFilter::Table | NodeKindFilter::TableRow | NodeKindFilter::TableCell => {
            matches!(block, Block::Table(_))
        }
        NodeKindFilter::Math => block
            .summary_mask()
            .may_match(BlockSummaryMask::HAS_OMATH, 0),
        NodeKindFilter::Drawing => block
            .summary_mask()
            .may_match(BlockSummaryMask::HAS_DRAWING, 0),
    }
}

fn block_has_author(block: &Block, author: &str) -> bool {
    match block {
        Block::Paragraph(p) => para_has_author(p, author),
        Block::Table(t) => t.rows.iter().any(|r| {
            r.cells.iter().any(|c| {
                c.blocks
                    .iter()
                    .any(|b| matches!(b, Block::Paragraph(p) if para_has_author(p, author)))
            })
        }),
        Block::Sdt(s) => s.blocks.iter().any(|b| block_has_author(b, author)),
        Block::Opaque(_) => false,
    }
}

fn para_has_author(p: &Paragraph, author: &str) -> bool {
    p.inlines.iter().any(|n| match n {
        InlineNode::Inserted { meta, .. }
        | InlineNode::Deleted { meta, .. }
        | InlineNode::MovedFrom { meta, .. }
        | InlineNode::MovedTo { meta, .. } => meta.author.eq_ignore_ascii_case(author),
        _ => false,
    })
}

fn extract_block_plain_text(block: &Block) -> String {
    match block {
        Block::Paragraph(p) => p.plain_text(),
        Block::Table(t) => {
            let mut out = String::new();
            for row in &t.rows {
                for cell in &row.cells {
                    for cb in &cell.blocks {
                        let s = extract_block_plain_text(cb);
                        if !s.is_empty() {
                            if !out.is_empty() {
                                out.push(' ');
                            }
                            out.push_str(&s);
                        }
                    }
                }
            }
            out
        }
        Block::Sdt(s) => s.plain_text(),
        Block::Opaque(el) => el.deep_text_concat(),
    }
}

fn compute_inline_bm25_fallback(text: &str, terms: &[String]) -> f64 {
    let toks = crate::bm25_index::tokenize_bm25_terms(text);
    let mut score = 0.0;
    for t in terms {
        let tf = toks.iter().filter(|w| *w == t).count() as f64;
        if tf > 0.0 {
            score += (tf * 2.2) / (tf + 1.2);
        }
    }
    score
}

fn compute_aggregations(
    doc: &WordDocument,
    hits: &[OptQueryHit],
    spec: Option<AggregationSpec>,
) -> BTreeMap<String, usize> {
    let mut map = BTreeMap::new();
    match spec {
        None => {}
        Some(AggregationSpec::Count) => {
            map.insert("count".to_string(), hits.len());
        }
        Some(AggregationSpec::GroupByStyle) => {
            for h in hits {
                let k = h.style_id.clone().unwrap_or_else(|| "Normal".to_string());
                *map.entry(k).or_insert(0) += 1;
            }
        }
        Some(AggregationSpec::GroupByNodeKind) => {
            for h in hits {
                let k = match doc.body.blocks.get(h.block_index) {
                    Some(Block::Paragraph(_)) => "Paragraph",
                    Some(Block::Table(_)) => "Table",
                    _ => "Opaque",
                };
                *map.entry(k.to_string()).or_insert(0) += 1;
            }
        }
    }
    map
}

#[inline]
fn compare_f32(lhs: f32, op: CompareOp, rhs: f32) -> bool {
    match op {
        CompareOp::Eq => (lhs - rhs).abs() < 1e-4,
        CompareOp::Ne => (lhs - rhs).abs() >= 1e-4,
        CompareOp::Lt => lhs < rhs,
        CompareOp::Le => lhs <= rhs,
        CompareOp::Gt => lhs > rhs,
        CompareOp::Ge => lhs >= rhs,
        _ => false,
    }
}

#[inline]
fn compare_i64(lhs: i64, op: CompareOp, rhs: i64) -> bool {
    match op {
        CompareOp::Eq => lhs == rhs,
        CompareOp::Ne => lhs != rhs,
        CompareOp::Lt => lhs < rhs,
        CompareOp::Le => lhs <= rhs,
        CompareOp::Gt => lhs > rhs,
        CompareOp::Ge => lhs >= rhs,
        _ => false,
    }
}

fn truncate_str(s: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i >= max_chars {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out
}

fn format_tree_node(node: &PlanTreeNode, depth: usize, out: &mut String) {
    for _ in 0..depth {
        out.push_str("  ");
    }
    out.push_str(&format!(
        "-> {} ({}) [est_rows={}, est_cost={:.2}]\n",
        node.operator, node.detail, node.est_rows, node.est_cost
    ));
    for c in &node.children {
        format_tree_node(c, depth + 1, out);
    }
}

fn push_cost_json(c: &PlanCostBreakdown, out: &mut String) {
    out.push_str(&format!(
        "{{\"rowsIn\":{},\"rowsOut\":{},\"selectivity\":{:.6},\"latencyUs\":{:.3},\"buildAmortizedUs\":{:.3},\"memoryBytes\":{},\"invalidationCost\":{:.3},\"totalWeightedCost\":{:.3}}}",
        c.estimated_rows_in,
        c.estimated_rows_out,
        c.selectivity,
        c.estimated_latency_us,
        c.estimated_build_amortized_us,
        c.estimated_memory_bytes,
        c.estimated_invalidation_cost,
        c.total_weighted_cost
    ));
}

fn push_tree_json(n: &PlanTreeNode, out: &mut String) {
    out.push_str(&format!(
        "{{\"operator\":\"{}\",\"detail\":\"{}\",\"estRows\":{},\"estCost\":{:.3},\"children\":[",
        escape_json(&n.operator),
        escape_json(&n.detail),
        n.est_rows,
        n.est_cost
    ));
    for (i, ch) in n.children.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        push_tree_json(ch, out);
    }
    out.push_str("]}");
}

fn escape_json(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out
}
