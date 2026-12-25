// SPDX-License-Identifier: MIT OR Apache-2.0
//! Comprehensive tests and live crossover benchmark proofs for `DocQueryOptimizer`, `CostModel`,
//! `Bloom256`, `InvertedTextIndex` (BM25), `IntervalTree`, `SpatialGrid2D`, `StyleCascadeCachePolicy`,
//! CSS/XPath selector AST parsing, and `explain_plan()` formatting.

#[cfg(not(debug_assertions))]
use std::time::Instant;

use docx4_model::{
    DocumentBuilder, Justification, ParagraphBuilder, RunBuilder, TableBuilder, WordDocument,
};
use docx4_query::{
    parse_selector, AggregationSpec, AtomicPredicate, BBox2D, Bloom256, Bloom256Table, Bm25Params,
    CompareOp, CostModel, DocQueryOptimizer, IntervalTree, InvertedTextIndex, NodeKindFilter,
    OptQuery, PhysicalPlanOp, PredicateExpr, SpanInterval, SpatialEntry, SpatialGrid2D,
    StyleCacheDecision, StyleCacheWorkload, StyleCascadeCache, StyleCascadeCachePolicy,
};
use docx4_units::Twip;

fn build_synthetic_corpus(n_blocks: usize) -> WordDocument {
    let mut b = DocumentBuilder::new();
    for i in 0..n_blocks {
        if i == 120 {
            b = b.paragraph(
                ParagraphBuilder::new()
                    .style("Heading2")
                    .outline_level(1)
                    .bookmark("1", "IndemnityCap")
                    .with_run(|r| {
                        r.text("Indemnification liability cap clause 손해배상 상한액 조항")
                            .bold(true)
                            .size_pt(14.0)
                    })
                    .inserted(
                        "77",
                        "LegalCounsel",
                        None,
                        vec![RunBuilder::with_text(" quarterly revision").build()],
                    )
                    .build(),
            );
        } else if i == 540 {
            b = b.paragraph(
                ParagraphBuilder::new()
                    .style("Quote")
                    .indent(Some(Twip(720)), None, None, None)
                    .with_run(|r| {
                        r.text("Force majeure and arbitration venue clause arbitration arbitration")
                            .italic(true)
                            .size_pt(11.0)
                    })
                    .build(),
            );
        } else if i == 880 {
            b = b.table(
                TableBuilder::new()
                    .grid_cols(&[Twip(3000), Twip(3000)])
                    .header_row(|r| r.text_cell("Jurisdiction", None).text_cell("Rate", None))
                    .row(|r| r.text_cell("Seoul", None).text_cell("3.5%", None))
                    .row(|r| r.text_cell("Tokyo", None).text_cell("2.1%", None))
                    .build(),
            );
        } else if i % 40 == 0 {
            b = b.paragraph(
                ParagraphBuilder::new()
                    .style("Heading1")
                    .outline_level(0)
                    .with_run(|r| {
                        r.text(format!("Section {i} commercial governance overview"))
                            .bold(true)
                            .size_pt(16.0)
                    })
                    .build(),
            );
        } else {
            b = b.paragraph(
                ParagraphBuilder::new()
                    .style("Normal")
                    .align(Justification::Start)
                    .text(format!(
                        "Standard boilerplate paragraph number {i} covering operational compliance and routine terms."
                    ))
                    .build(),
            );
        }
    }
    b.build()
}

#[test]
fn bloom256_has_zero_false_negatives_and_low_false_positive_rate() {
    let mut sigs = Vec::new();
    for i in 0..500 {
        let mut s = Bloom256::new();
        s.insert_text(&format!("boilerplate operational compliance item{i}"));
        s.insert_style(if i == 250 { "SpecialClause" } else { "Normal" });
        if i == 250 {
            s.insert_token("indemnification");
            s.insert_attr("author", "Counsel");
        }
        sigs.push(s);
    }
    let table = Bloom256Table::from_signatures(sigs);

    let mut q = Bloom256::new();
    q.insert_token("indemnification");
    q.insert_style("SpecialClause");
    q.insert_attr("author", "Counsel");

    let (cands, pruned) = table.filter_candidates(&q);
    assert!(cands.contains(&250));
    assert!(pruned >= 490, "expected >= 490 pruned blocks, got {pruned}");
    assert!(table.avg_fill_ratio() > 0.0 && table.avg_fill_ratio() < 0.9);
}

#[test]
fn bm25_inverted_index_ranks_higher_tf_and_rarer_terms_first() {
    let docs = vec![
        "alpha beta gamma delta epsilon zeta",
        "alpha rareterm rareterm rareterm",
        "alpha rareterm beta gamma delta epsilon zeta eta theta iota",
        "unrelated filler text only",
    ];
    let idx = InvertedTextIndex::build_from_texts(&docs, Bm25Params::default());
    let ranked = idx.search_bm25(&["alpha".to_string(), "rareterm".to_string()], true, 10);
    assert_eq!(ranked.len(), 2);
    assert_eq!(ranked[0].0, 1);
    assert!(ranked[0].1 > ranked[1].1);

    let tri_hits = idx.intersect_substring_trigrams("rareter").unwrap();
    assert_eq!(tri_hits, vec![1, 2]);
}

#[test]
fn bm25_inverted_index_incremental_invalidation_and_reindexing() {
    let docs = vec!["initial alpha term", "second beta term"];
    let mut idx = InvertedTextIndex::build_from_texts(&docs, Bm25Params::default());
    assert_eq!(idx.intersect_all_terms(&["alpha".to_string()]), vec![0]);

    idx.reindex_block(0, "updated gamma term");
    assert_eq!(idx.invalidation_count(), 1);
    assert!(idx.intersect_all_terms(&["alpha".to_string()]).is_empty());
    assert_eq!(idx.intersect_all_terms(&["gamma".to_string()]), vec![0]);
}

#[test]
fn interval_tree_matches_brute_force_oracle_across_500_spans() {
    let mut intervals = Vec::new();
    for i in 0..500usize {
        let start = i * 40 + (i % 7) * 3;
        let end = start + 25 + (i % 19) * 5;
        intervals.push(SpanInterval {
            start,
            end,
            block_id: i,
            tag: (i % 4) as u16,
        });
    }
    let tree = IntervalTree::build(intervals.clone());
    assert_eq!(tree.len(), 500);

    for &(qs, qe) in &[(0, 100), (2400, 2600), (10_000, 10_050), (19_900, 25_000)] {
        let got: Vec<usize> = tree
            .query_overlap(qs, qe)
            .into_iter()
            .map(|v| v.block_id)
            .collect();
        let mut expected: Vec<usize> = intervals
            .iter()
            .filter(|iv| iv.overlaps(qs, qe))
            .map(|iv| iv.block_id)
            .collect();
        expected.sort_unstable();
        let mut got_sorted = got.clone();
        got_sorted.sort_unstable();
        assert_eq!(got_sorted, expected);
    }

    let pt = tree.query_point(4050);
    let exp_pt: Vec<usize> = intervals
        .iter()
        .filter(|iv| iv.contains_point(4050))
        .map(|iv| iv.block_id)
        .collect();
    assert_eq!(pt.len(), exp_pt.len());

    let contained = tree.query_contained(2000, 2500);
    assert!(contained
        .iter()
        .all(|iv| iv.start >= 2000 && iv.end <= 2500));
}

#[test]
fn spatial_grid_2d_matches_brute_force_oracle_for_rect_point_and_nearest() {
    let mut entries = Vec::new();
    for i in 0..400usize {
        let x0 = ((i % 20) as i32) * 500;
        let y0 = ((i / 20) as i32) * 400;
        entries.push(SpatialEntry {
            block_id: i,
            page_index: (i / 100) as u32,
            bbox: BBox2D::new(x0, y0, x0 + 420, y0 + 320),
        });
    }
    let grid = SpatialGrid2D::build(entries.clone(), 0);
    assert_eq!(grid.len(), 400);

    let qrect = BBox2D::new(1200, 1000, 2600, 2200);
    let got_ids: Vec<usize> = grid
        .query_rect(qrect)
        .into_iter()
        .map(|e| e.block_id)
        .collect();
    let exp_ids: Vec<usize> = entries
        .iter()
        .filter(|e| e.bbox.intersects(&qrect))
        .map(|e| e.block_id)
        .collect();
    assert_eq!(got_ids, exp_ids);

    let pt_hits = grid.query_point(1600, 1300);
    assert_eq!(pt_hits.len(), 1);
    assert!(pt_hits[0].bbox.contains_point(1600, 1300));

    let nearest = grid.nearest_k(1600, 1300, 3);
    assert_eq!(nearest.len(), 3);
    assert_eq!(nearest[0].1, 0);
}

#[test]
fn style_cascade_cache_policy_switches_across_memory_and_invalidation_regimes() {
    let full = StyleCascadeCachePolicy::decide(&StyleCacheWorkload {
        block_count: 500,
        avg_style_chain_depth: 4.0,
        expected_queries_before_mutation: 32.0,
        mutation_fraction_per_edit: 0.02,
        memory_budget_bytes: 2 * 1024 * 1024,
        latency_weight: 1.5,
        invalidation_weight: 0.2,
        relayout_cost_factor: 1.0,
    });
    assert!(matches!(full, StyleCacheDecision::CacheAll { .. }));

    let bounded = StyleCascadeCachePolicy::decide(&StyleCacheWorkload {
        block_count: 500,
        avg_style_chain_depth: 4.0,
        expected_queries_before_mutation: 32.0,
        mutation_fraction_per_edit: 0.02,
        memory_budget_bytes: 8 * 1024,
        latency_weight: 1.5,
        invalidation_weight: 0.2,
        relayout_cost_factor: 1.0,
    });
    assert!(matches!(
        bounded,
        StyleCacheDecision::CacheHotBounded { .. }
    ));

    let recompute_mem = StyleCascadeCachePolicy::decide(&StyleCacheWorkload {
        block_count: 500,
        avg_style_chain_depth: 4.0,
        expected_queries_before_mutation: 32.0,
        mutation_fraction_per_edit: 0.02,
        memory_budget_bytes: 128,
        latency_weight: 1.5,
        invalidation_weight: 0.2,
        relayout_cost_factor: 1.0,
    });
    assert!(matches!(
        recompute_mem,
        StyleCacheDecision::RecomputeOnDemand { .. }
    ));

    let recompute_write = StyleCascadeCachePolicy::decide(&StyleCacheWorkload {
        block_count: 500,
        avg_style_chain_depth: 3.0,
        expected_queries_before_mutation: 1.0,
        mutation_fraction_per_edit: 0.9,
        memory_budget_bytes: 1024 * 1024,
        latency_weight: 0.5,
        invalidation_weight: 10.0,
        relayout_cost_factor: 4.0,
    });
    assert!(matches!(
        recompute_write,
        StyleCacheDecision::RecomputeOnDemand { .. }
    ));
}

#[test]
fn style_cascade_cache_tracks_hits_misses_evictions_and_epoch_invalidation() {
    let doc = build_synthetic_corpus(20);
    let mut cache = StyleCascadeCache::new(4);
    for (i, blk) in doc.body.blocks.iter().enumerate().take(6) {
        if let docx4_model::Block::Paragraph(p) = blk {
            let _ = cache.get_or_resolve(i, p);
        }
    }
    assert_eq!(cache.len(), 4);
    assert!(cache.stats().evictions >= 2);
    if let docx4_model::Block::Paragraph(p) = &doc.body.blocks[5] {
        let _ = cache.get_or_resolve(5, p);
    }
    assert_eq!(cache.stats().hits, 1);
    cache.invalidate_all();
    assert!(cache.is_empty());
}

#[test]
fn selector_ast_parses_css_and_xpath_and_rejects_malformed() {
    let css = parse_selector(
        r#"p.Heading2[bold=true][size_pt>=12]:contains("liability"):offset(100..9000):limit(5)"#,
    )
    .unwrap();
    assert_eq!(css.node_kind, NodeKindFilter::Paragraph);
    assert_eq!(css.limit, Some(5));
    assert!(css.predicate.is_some());

    let xpath =
        parse_selector(r#"//p[@style="Quote" and (contains(., "arbitration") or @italic=true)]"#)
            .unwrap();
    assert_eq!(xpath.node_kind, NodeKindFilter::Paragraph);
    assert!(xpath.predicate.is_some());

    let spatial = parse_selector("p:bbox(0,0,10000,5000)").unwrap();
    assert!(spatial.predicate.is_some());

    assert!(parse_selector("").is_err());
    assert!(parse_selector("p[unknown_attr=\"x\"]").is_err());
    assert!(parse_selector("p:contains(\"unterminated)").is_err());
}

#[test]
fn optimizer_selects_linear_scan_for_tiny_doc_and_index_for_large_doc() {
    let tiny = build_synthetic_corpus(4);
    let tiny_opt = DocQueryOptimizer::build(&tiny, CostModel::balanced());
    let q = OptQuery::new().filter(PredicateExpr::Atom(AtomicPredicate::HasToken(
        "operational".to_string(),
    )));
    let tiny_plan = tiny_opt.explain_plan(&q);
    assert_eq!(tiny_plan.chosen_op, PhysicalPlanOp::LinearScan);

    let large = build_synthetic_corpus(1000);
    let large_opt = DocQueryOptimizer::build(&large, CostModel::balanced());
    let q_rare = OptQuery::new().filter(PredicateExpr::Atom(AtomicPredicate::HasToken(
        "indemnification".to_string(),
    )));
    let large_plan = large_opt.explain_plan(&q_rare);
    assert_eq!(large_plan.chosen_op, PhysicalPlanOp::InvertedIndexPushdown);
}

#[test]
fn optimizer_switches_plan_when_memory_budget_or_invalidation_weight_changes() {
    let doc = build_synthetic_corpus(800);
    let q = OptQuery::new().filter(PredicateExpr::Atom(AtomicPredicate::HasToken(
        "indemnification".to_string(),
    )));

    let generous = DocQueryOptimizer::build(&doc, CostModel::low_latency());
    assert_eq!(
        generous.explain_plan(&q).chosen_op,
        PhysicalPlanOp::InvertedIndexPushdown
    );

    let tight_bloom_budget = 64 * 1024;
    let tight = DocQueryOptimizer::build(&doc, CostModel::low_memory(tight_bloom_budget));
    let tight_plan = tight.explain_plan(&q);
    assert!(
        matches!(
            tight_plan.chosen_op,
            PhysicalPlanOp::Bloom256FilterScan | PhysicalPlanOp::LinearScan
        ),
        "tight memory budget must reject InvertedIndexPushdown; got {:?}",
        tight_plan.chosen_op
    );
    let inv_alt = tight_plan
        .alternatives
        .iter()
        .find(|a| a.op == PhysicalPlanOp::InvertedIndexPushdown)
        .unwrap();
    assert!(!inv_alt.feasible);
    assert!(inv_alt.rejection_reason.is_some());

    let zero_mem = DocQueryOptimizer::build(&doc, CostModel::low_memory(0));
    assert_eq!(
        zero_mem.explain_plan(&q).chosen_op,
        PhysicalPlanOp::LinearScan
    );

    let write_heavy = DocQueryOptimizer::build(&doc, CostModel::write_heavy());
    let wh_plan = write_heavy.explain_plan(&q);
    assert_ne!(wh_plan.chosen_op, PhysicalPlanOp::InvertedIndexPushdown);
}

#[test]
fn optimizer_selects_interval_tree_spatial_grid_and_cached_style_lookup() {
    let doc = build_synthetic_corpus(600);
    let mut opt = DocQueryOptimizer::build(&doc, CostModel::balanced());

    let q_range = OptQuery::new().filter(PredicateExpr::Atom(AtomicPredicate::OffsetRange {
        start: 5000,
        end: 5600,
    }));
    let r_range = opt.execute(&doc, &q_range);
    assert_eq!(
        r_range.plan.chosen_op,
        PhysicalPlanOp::IntervalTreeRangeLookup
    );
    assert!(!r_range.hits.is_empty());

    let q_spatial = OptQuery::new().filter(PredicateExpr::Atom(AtomicPredicate::SpatialBox(
        BBox2D::new(0, 38_400, 9026, 39_000),
    )));
    let r_spatial = opt.execute(&doc, &q_spatial);
    assert_eq!(r_spatial.plan.chosen_op, PhysicalPlanOp::SpatialGridLookup);
    assert!(r_spatial.hits.iter().any(|h| h.block_index == 120));

    let q_style = OptQuery::new().filter(PredicateExpr::Atom(AtomicPredicate::FontSizePt {
        op: CompareOp::Ge,
        value: 14.0,
    }));
    let r_style = opt.execute(&doc, &q_style);
    assert_eq!(r_style.plan.chosen_op, PhysicalPlanOp::CachedStyleLookup);
    assert!(r_style.hits.iter().any(|h| h.block_index == 120));
}

#[test]
fn optimizer_executes_css_xpath_selectors_and_aggregations() {
    let doc = build_synthetic_corpus(1000);
    let mut opt = DocQueryOptimizer::build(&doc, CostModel::balanced());

    let r1 = opt
        .execute_selector(
            &doc,
            r#"//p[@style="Heading2" and contains(., "손해배상")]"#,
        )
        .unwrap();
    assert_eq!(r1.hits.len(), 1);
    assert_eq!(r1.hits[0].block_index, 120);

    let r2 = opt
        .execute_selector(&doc, r#"tbl[rows>=3][cols=2]"#)
        .unwrap();
    assert_eq!(r2.hits.len(), 1);
    assert_eq!(r2.hits[0].block_index, 880);

    let q_agg = OptQuery::new()
        .of_kind(NodeKindFilter::Paragraph)
        .filter(PredicateExpr::Atom(AtomicPredicate::Bold(true)))
        .aggregate(AggregationSpec::GroupByStyle);
    let r_agg = opt.execute(&doc, &q_agg);
    assert!(r_agg.aggregations.get("Heading1").copied().unwrap_or(0) >= 20);
    assert_eq!(r_agg.aggregations.get("Heading2").copied(), Some(1));
}

#[test]
fn explain_plan_emits_structured_human_and_json_with_chosen_and_rejected_alternatives() {
    let doc = build_synthetic_corpus(500);
    let mut opt = DocQueryOptimizer::build(&doc, CostModel::balanced());
    let q = OptQuery::new()
        .bm25(&["indemnification", "liability"], true)
        .limit(5);
    let res = opt.execute(&doc, &q);
    assert_eq!(res.hits.len(), 1);
    assert_eq!(res.hits[0].block_index, 120);
    assert!(res.hits[0].bm25_score > 0.0);

    let human = res.plan.to_human_readable();
    assert!(human.contains("CHOSEN PLAN: InvertedIndexPushdown"));
    assert!(human.contains("OPERATOR TREE:"));
    assert!(human.contains("CANDIDATE ALTERNATIVES:"));
    assert!(human.contains("ACTUALS:"));

    let json = res.plan.to_json();
    assert!(json.starts_with('{') && json.ends_with('}'));
    assert!(json.contains("\"chosenOp\":\"InvertedIndexPushdown\""));
    assert!(json.contains("\"alternatives\":["));
    assert!(json.contains("\"actualElapsedUs\":"));
}

#[test]
fn live_crossover_benchmark_proves_inverted_bloom_and_interval_speedup_over_linear_scan() {
    let doc = build_synthetic_corpus(1500);
    let mut opt = DocQueryOptimizer::build(&doc, CostModel::low_latency());

    let q_base = OptQuery::new()
        .filter(PredicateExpr::Atom(AtomicPredicate::HasToken(
            "indemnification".to_string(),
        )))
        .filter(PredicateExpr::Atom(AtomicPredicate::HasToken(
            "상한액".to_string(),
        )));

    let q_linear = q_base.clone().with_forced_plan(PhysicalPlanOp::LinearScan);
    let q_bloom = q_base
        .clone()
        .with_forced_plan(PhysicalPlanOp::Bloom256FilterScan);
    let q_inv = q_base
        .clone()
        .with_forced_plan(PhysicalPlanOp::InvertedIndexPushdown);

    let r_auto_text = opt.execute(&doc, &q_base);
    assert_eq!(
        r_auto_text.plan.chosen_op,
        PhysicalPlanOp::InvertedIndexPushdown
    );

    let r_lin = opt.execute(&doc, &q_linear);
    let r_bloom = opt.execute(&doc, &q_bloom);
    let r_inv = opt.execute(&doc, &q_inv);

    let lin_ids: Vec<usize> = r_lin.hits.iter().map(|h| h.block_index).collect();
    let bloom_ids: Vec<usize> = r_bloom.hits.iter().map(|h| h.block_index).collect();
    let inv_ids: Vec<usize> = r_inv.hits.iter().map(|h| h.block_index).collect();

    assert_eq!(lin_ids, vec![120]);
    assert_eq!(bloom_ids, lin_ids);
    assert_eq!(inv_ids, lin_ids);

    let lin_cand = r_lin.plan.actual_candidates_examined.unwrap_or(usize::MAX);
    let bloom_cand = r_bloom
        .plan
        .actual_candidates_examined
        .unwrap_or(usize::MAX);
    let inv_cand = r_inv.plan.actual_candidates_examined.unwrap_or(usize::MAX);
    assert!(
        inv_cand < lin_cand,
        "InvertedIndexPushdown candidates ({inv_cand}) must be far fewer than LinearScan ({lin_cand})"
    );
    assert!(
        bloom_cand < lin_cand,
        "Bloom256FilterScan candidates ({bloom_cand}) must be far fewer than LinearScan ({lin_cand})"
    );

    let q_iv_base = OptQuery::new().filter(PredicateExpr::Atom(AtomicPredicate::OffsetRange {
        start: 11_000,
        end: 11_400,
    }));
    let r_auto_iv = opt.execute(&doc, &q_iv_base);
    assert_eq!(
        r_auto_iv.plan.chosen_op,
        PhysicalPlanOp::IntervalTreeRangeLookup
    );

    let q_iv_lin = q_iv_base
        .clone()
        .with_forced_plan(PhysicalPlanOp::LinearScan);
    let q_iv_tree = q_iv_base.with_forced_plan(PhysicalPlanOp::IntervalTreeRangeLookup);

    let r_iv_lin = opt.execute(&doc, &q_iv_lin);
    let r_iv_tree = opt.execute(&doc, &q_iv_tree);
    let iv_lin_hits: Vec<usize> = r_iv_lin.hits.iter().map(|h| h.block_index).collect();
    let iv_tree_hits: Vec<usize> = r_iv_tree.hits.iter().map(|h| h.block_index).collect();

    assert_eq!(iv_tree_hits, iv_lin_hits);
    assert!(!iv_tree_hits.is_empty());

    let iv_lin_cand = r_iv_lin
        .plan
        .actual_candidates_examined
        .unwrap_or(usize::MAX);
    let iv_tree_cand = r_iv_tree
        .plan
        .actual_candidates_examined
        .unwrap_or(usize::MAX);
    assert!(
        iv_tree_cand < iv_lin_cand,
        "IntervalTreeRangeLookup candidates ({iv_tree_cand}) must be far fewer than LinearScan ({iv_lin_cand})"
    );

    #[cfg(not(debug_assertions))]
    {
        let measure_median_ns = |opt: &mut DocQueryOptimizer, q: &OptQuery| -> u128 {
            let mut samples = Vec::with_capacity(5);
            for _ in 0..5 {
                let t0 = Instant::now();
                for _ in 0..25 {
                    let r = opt.execute(&doc, q);
                    std::hint::black_box(r.hits.len());
                }
                samples.push(t0.elapsed().as_nanos());
            }
            samples.sort_unstable();
            samples[samples.len() / 2]
        };

        let linear_ns = measure_median_ns(&mut opt, &q_linear);
        let bloom_ns = measure_median_ns(&mut opt, &q_bloom);
        let inv_ns = measure_median_ns(&mut opt, &q_inv);
        assert!(
            inv_ns < linear_ns,
            "InvertedIndexPushdown ({inv_ns}ns) must beat LinearScan ({linear_ns}ns) on 1500-block doc"
        );
        assert!(
            bloom_ns < linear_ns,
            "Bloom256FilterScan ({bloom_ns}ns) must beat LinearScan ({linear_ns}ns) on 1500-block doc"
        );

        let iv_lin_ns = measure_median_ns(&mut opt, &q_iv_lin);
        let iv_tree_ns = measure_median_ns(&mut opt, &q_iv_tree);
        assert!(
            iv_tree_ns < iv_lin_ns,
            "IntervalTreeRangeLookup ({iv_tree_ns}ns) must beat LinearScan ({iv_lin_ns}ns)"
        );
    }
}

#[test]
fn optimizer_boolean_not_and_or_predicates_evaluate_accurately() {
    let doc = build_synthetic_corpus(200);
    let mut opt = DocQueryOptimizer::build(&doc, CostModel::balanced());
    let q = OptQuery::new().filter(
        PredicateExpr::Atom(AtomicPredicate::StyleEquals("Heading2".to_string()))
            .or(PredicateExpr::Atom(AtomicPredicate::HasBookmark(Some(
                "IndemnityCap".to_string(),
            ))))
            .and(PredicateExpr::Not(Box::new(PredicateExpr::Atom(
                AtomicPredicate::StyleEquals("Normal".to_string()),
            )))),
    );
    let res = opt.execute(&doc, &q);
    assert_eq!(res.hits.len(), 1);
    assert_eq!(res.hits[0].block_index, 120);
}

#[test]
fn optimizer_spatial_point_lookup_matches_linear_scan_with_explicit_bboxes() {
    let doc = build_synthetic_corpus(150);
    let bboxes: Vec<BBox2D> = (0..150)
        .map(|i| BBox2D::new(100, i * 200, 5000, i * 200 + 180))
        .collect();
    let mut opt = DocQueryOptimizer::build_with_bboxes(&doc, CostModel::balanced(), Some(bboxes));
    let q = OptQuery::new().filter(PredicateExpr::Atom(AtomicPredicate::SpatialPoint {
        x: 1000,
        y: 8050,
    }));
    let r_grid = opt.execute(&doc, &q);
    assert_eq!(r_grid.plan.chosen_op, PhysicalPlanOp::SpatialGridLookup);
    let r_lin = opt.execute(&doc, &q.with_forced_plan(PhysicalPlanOp::LinearScan));
    assert_eq!(
        r_grid
            .hits
            .iter()
            .map(|h| h.block_index)
            .collect::<Vec<_>>(),
        r_lin.hits.iter().map(|h| h.block_index).collect::<Vec<_>>()
    );
    assert_eq!(r_grid.hits.len(), 1);
    assert_eq!(r_grid.hits[0].block_index, 40);
}

#[test]
fn optimizer_group_by_node_kind_and_count_aggregations() {
    let doc = build_synthetic_corpus(900);
    let mut opt = DocQueryOptimizer::build(&doc, CostModel::balanced());
    let r_kind = opt.execute(
        &doc,
        &OptQuery::new().aggregate(AggregationSpec::GroupByNodeKind),
    );
    assert_eq!(r_kind.aggregations.get("Table").copied(), Some(1));
    assert_eq!(r_kind.aggregations.get("Paragraph").copied(), Some(899));

    let r_cnt = opt.execute(
        &doc,
        &OptQuery::new()
            .filter(PredicateExpr::Atom(AtomicPredicate::AuthorEquals(
                "LegalCounsel".to_string(),
            )))
            .aggregate(AggregationSpec::Count),
    );
    assert_eq!(r_cnt.aggregations.get("count").copied(), Some(1));
}

#[test]
fn bloom256_table_update_block_refreshes_zone_signature() {
    let mut sigs = vec![Bloom256::new(); 32];
    sigs[5].insert_token("initial");
    let mut table = Bloom256Table::from_signatures(sigs);
    let mut q_new = Bloom256::new();
    q_new.insert_token("refreshed");
    assert!(table.filter_candidates(&q_new).0.is_empty());

    let mut updated = Bloom256::new();
    updated.insert_token("refreshed");
    table.update_block(5, updated);
    assert_eq!(table.filter_candidates(&q_new).0, vec![5]);
}

#[test]
fn optimizer_active_index_memory_respects_cost_model_budget() {
    let doc = build_synthetic_corpus(600);
    let budget = 40_000usize;
    let opt = DocQueryOptimizer::build(&doc, CostModel::low_memory(budget));
    assert!(
        opt.active_index_memory_bytes() <= budget,
        "active index memory {} exceeded budget {}",
        opt.active_index_memory_bytes(),
        budget
    );
}

#[test]
fn selector_ast_supports_has_pseudo_and_not_and_xpath_author() {
    let doc = build_synthetic_corpus(600);
    let mut opt = DocQueryOptimizer::build(&doc, CostModel::balanced());
    let r_ins = opt.execute_selector(&doc, "p:has(ins)").unwrap();
    assert_eq!(r_ins.hits.len(), 1);
    assert_eq!(r_ins.hits[0].block_index, 120);

    let r_author = opt
        .execute_selector(
            &doc,
            r#"//p[@author="LegalCounsel" and not(@style="Normal")]"#,
        )
        .unwrap();
    assert_eq!(r_author.hits.len(), 1);
    assert_eq!(r_author.hits[0].block_index, 120);
}

#[test]
fn bm25_disjunctive_search_and_limit_truncation() {
    let doc = build_synthetic_corpus(600);
    let mut opt = DocQueryOptimizer::build(&doc, CostModel::low_latency());
    let q = OptQuery::new()
        .bm25(&["indemnification", "arbitration"], false)
        .limit(2);
    let res = opt.execute(&doc, &q);
    assert_eq!(res.hits.len(), 2);
    assert!(res.hits[0].bm25_score >= res.hits[1].bm25_score);
}

#[test]
fn optimizer_set_cost_model_dynamically_changes_planned_access_path() {
    let doc = build_synthetic_corpus(800);
    let mut opt = DocQueryOptimizer::build(&doc, CostModel::low_latency());
    let q = OptQuery::new().filter(PredicateExpr::Atom(AtomicPredicate::HasToken(
        "indemnification".to_string(),
    )));
    assert_eq!(
        opt.explain_plan(&q).chosen_op,
        PhysicalPlanOp::InvertedIndexPushdown
    );
    opt.set_cost_model(CostModel::low_memory(1024));
    assert_eq!(opt.explain_plan(&q).chosen_op, PhysicalPlanOp::LinearScan);
}
