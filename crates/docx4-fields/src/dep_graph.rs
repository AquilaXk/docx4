// SPDX-License-Identifier: MIT OR Apache-2.0
//! Field dependency graph builder, Kahn topological planner, cycle detector, and multi-pass convergence engine.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use docx4_units::FieldDirtyMask;

use crate::{FieldEvalContext, FieldKind, ParsedField};

/// Stable numeric identifier for a field instance within a document graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FieldNodeId(pub usize);

/// Semantic reason why one field depends on another field's evaluation result.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FieldDependencyKind {
    BookmarkProducer(String),
    SequenceStream(String),
    IndexCollector,
    TocCollector,
    LayoutPagination,
    DocProperty(String),
}

/// Directed edge `producer -> consumer` indicating `producer` should evaluate before `consumer`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FieldDependencyEdge {
    pub from: FieldNodeId,
    pub to: FieldNodeId,
    pub kind: FieldDependencyKind,
}

/// Document field node registered inside a `FieldDependencyGraph`.
#[derive(Debug, Clone)]
pub struct FieldGraphNode {
    pub id: FieldNodeId,
    pub field: ParsedField,
    pub cached_display: Option<String>,
    pub page_1based: u32,
}

/// Topological evaluation schedule produced by `FieldDependencyGraph::plan_evaluation`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldGraphPlan {
    pub ordered: Vec<FieldNodeId>,
    pub cyclic_nodes: Vec<FieldNodeId>,
    pub combined_dirty_mask: FieldDirtyMask,
}

impl FieldGraphPlan {
    /// Returns `true` when the dependency graph is acyclic.
    pub fn is_acyclic(&self) -> bool {
        self.cyclic_nodes.is_empty()
    }
}

/// Summary report returned after multi-pass convergence evaluation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MultiPassEvalReport {
    pub passes_executed: usize,
    pub converged: bool,
    pub outputs: BTreeMap<FieldNodeId, String>,
    pub cyclic_nodes: Vec<FieldNodeId>,
    pub combined_dirty_mask: FieldDirtyMask,
}

/// Directed dependency graph across all fields in a document.
#[derive(Debug, Clone, Default)]
pub struct FieldDependencyGraph {
    nodes: Vec<FieldGraphNode>,
    edges: BTreeSet<FieldDependencyEdge>,
}

impl FieldDependencyGraph {
    /// Creates an empty field dependency graph.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a field instance to the graph and returns its assigned `FieldNodeId`.
    pub fn add_field(
        &mut self,
        field: ParsedField,
        cached_display: Option<String>,
        page_1based: u32,
    ) -> FieldNodeId {
        let id = FieldNodeId(self.nodes.len());
        self.nodes.push(FieldGraphNode {
            id,
            field,
            cached_display,
            page_1based,
        });
        id
    }

    /// Manually registers an explicit dependency edge `from -> to`.
    pub(crate) fn add_edge(
        &mut self,
        from: FieldNodeId,
        to: FieldNodeId,
        kind: FieldDependencyKind,
    ) {
        if from != to {
            self.edges.insert(FieldDependencyEdge { from, to, kind });
        }
    }

    /// Returns all currently registered nodes.
    pub fn nodes(&self) -> &[FieldGraphNode] {
        &self.nodes
    }

    /// Returns all inferred and explicit edges.
    pub fn edges(&self) -> &BTreeSet<FieldDependencyEdge> {
        &self.edges
    }

    /// Automatically infers producer->consumer edges (`SET`/`ASK` -> `REF`/`IF`/`=`, `XE` -> `INDEX`, `SEQ` chains).
    pub fn infer_dependencies(&mut self) {
        let mut bookmark_producers: BTreeMap<String, Vec<FieldNodeId>> = BTreeMap::new();
        let mut seq_streams: BTreeMap<String, Vec<FieldNodeId>> = BTreeMap::new();
        let mut xe_nodes: Vec<FieldNodeId> = Vec::new();
        let mut index_nodes: Vec<FieldNodeId> = Vec::new();
        for node in &self.nodes {
            collect_producers(
                node.id,
                &node.field.kind,
                &mut bookmark_producers,
                &mut seq_streams,
                &mut xe_nodes,
                &mut index_nodes,
            );
        }
        self.wire_sequence_and_index_edges(seq_streams, &xe_nodes, &index_nodes);
        self.wire_bookmark_edges(&bookmark_producers);
    }

    fn wire_sequence_and_index_edges(
        &mut self,
        seq_streams: BTreeMap<String, Vec<FieldNodeId>>,
        xe_nodes: &[FieldNodeId],
        index_nodes: &[FieldNodeId],
    ) {
        for (seq_id, list) in seq_streams {
            for pair in list.windows(2) {
                self.add_edge(
                    pair[0],
                    pair[1],
                    FieldDependencyKind::SequenceStream(seq_id.clone()),
                );
            }
        }
        for &idx_id in index_nodes {
            for &xe_id in xe_nodes {
                self.add_edge(xe_id, idx_id, FieldDependencyKind::IndexCollector);
            }
        }
    }

    fn wire_bookmark_edges(&mut self, bookmark_producers: &BTreeMap<String, Vec<FieldNodeId>>) {
        let mut inferred = Vec::new();
        for node in &self.nodes {
            for bm in extract_referenced_bookmarks(&node.field) {
                if let Some(producers) = bookmark_producers.get(&bm) {
                    for &prod in producers {
                        if prod != node.id {
                            inferred.push(FieldDependencyEdge {
                                from: prod,
                                to: node.id,
                                kind: FieldDependencyKind::BookmarkProducer(bm.clone()),
                            });
                        }
                    }
                }
            }
        }
        for edge in inferred {
            self.edges.insert(edge);
        }
    }

    /// Plans deterministic topological evaluation order via Kahn's algorithm and isolates any cyclic nodes.
    pub fn plan_evaluation(&self) -> FieldGraphPlan {
        let n = self.nodes.len();
        let (mut indegree, adj, combined_dirty_mask) = self.build_kahn_tables();
        let mut queue: VecDeque<usize> = indegree
            .iter()
            .enumerate()
            .filter_map(|(i, &deg)| if deg == 0 { Some(i) } else { None })
            .collect();
        let mut ordered = Vec::with_capacity(n);
        while let Some(u) = queue.pop_front() {
            ordered.push(FieldNodeId(u));
            for &v in &adj[u] {
                indegree[v] = indegree[v].saturating_sub(1);
                if indegree[v] == 0 {
                    queue.push_back(v);
                }
            }
        }
        let placed: BTreeSet<usize> = ordered.iter().map(|id| id.0).collect();
        let cyclic_nodes = (0..n)
            .filter(|i| !placed.contains(i))
            .map(FieldNodeId)
            .collect();
        FieldGraphPlan {
            ordered,
            cyclic_nodes,
            combined_dirty_mask,
        }
    }

    fn build_kahn_tables(&self) -> (Vec<usize>, Vec<Vec<usize>>, FieldDirtyMask) {
        let n = self.nodes.len();
        let mut indegree = vec![0usize; n];
        let mut adj = vec![Vec::new(); n];
        let mut mask = FieldDirtyMask::empty();
        for node in &self.nodes {
            mask = mask.union(node.field.dirty_mask);
        }
        for edge in &self.edges {
            if edge.from.0 < n && edge.to.0 < n {
                adj[edge.from.0].push(edge.to.0);
                indegree[edge.to.0] += 1;
            }
        }
        (indegree, adj, mask)
    }

    /// Runs iterative topological multi-pass evaluation until fixed-point convergence or `max_passes`.
    pub fn evaluate_multi_pass(
        &mut self,
        ctx: &mut FieldEvalContext,
        max_passes: usize,
    ) -> MultiPassEvalReport {
        self.infer_dependencies();
        let plan = self.plan_evaluation();
        let cap = max_passes.max(1);
        let mut outputs: BTreeMap<FieldNodeId, String> = BTreeMap::new();
        let mut converged = false;
        let mut passes_executed = 0usize;
        let mut eval_order = plan.ordered.clone();
        eval_order.extend(plan.cyclic_nodes.iter().copied());

        for pass in 1..=cap {
            passes_executed = pass;
            let changed = self.run_single_eval_pass(ctx, &eval_order, &mut outputs);
            if !changed
                || (pass == 1
                    && !plan.combined_dirty_mask.requires_second_layout_pass()
                    && plan.cyclic_nodes.is_empty()
                    && cap == 1)
            {
                converged = true;
                break;
            }
        }
        MultiPassEvalReport {
            passes_executed,
            converged,
            outputs,
            cyclic_nodes: plan.cyclic_nodes,
            combined_dirty_mask: plan.combined_dirty_mask,
        }
    }

    fn run_single_eval_pass(
        &self,
        ctx: &mut FieldEvalContext,
        order: &[FieldNodeId],
        outputs: &mut BTreeMap<FieldNodeId, String>,
    ) -> bool {
        ctx.reset_sequences();
        let mut changed = false;
        for &id in order {
            if let Some(node) = self.nodes.get(id.0) {
                ctx.current_page_1based = node.page_1based.max(1);
                let val = ctx.evaluate(&node.field, node.cached_display.as_deref());
                if outputs.get(&id).map(String::as_str) != Some(val.as_str()) {
                    outputs.insert(id, val);
                    changed = true;
                }
            }
        }
        changed
    }
}

fn collect_producers(
    id: FieldNodeId,
    kind: &FieldKind,
    bookmark_producers: &mut BTreeMap<String, Vec<FieldNodeId>>,
    seq_streams: &mut BTreeMap<String, Vec<FieldNodeId>>,
    xe_nodes: &mut Vec<FieldNodeId>,
    index_nodes: &mut Vec<FieldNodeId>,
) {
    match kind {
        FieldKind::Set { bookmark, .. } | FieldKind::Ask { bookmark, .. } => {
            if !bookmark.is_empty() {
                bookmark_producers
                    .entry(bookmark.clone())
                    .or_default()
                    .push(id);
            }
        }
        FieldKind::Seq { identifier, .. } => {
            seq_streams.entry(identifier.clone()).or_default().push(id);
        }
        FieldKind::Xe { .. } => xe_nodes.push(id),
        FieldKind::Index { .. } => index_nodes.push(id),
        _ => {}
    }
}

fn extract_referenced_bookmarks(field: &ParsedField) -> Vec<String> {
    let mut out = Vec::new();
    match &field.kind {
        FieldKind::Ref { bookmark } | FieldKind::PageRef { bookmark } => {
            if !bookmark.is_empty() {
                out.push(bookmark.clone());
            }
        }
        FieldKind::If { left, right, .. }
        | FieldKind::NextIf { left, right, .. }
        | FieldKind::SkipIf { left, right, .. } => {
            collect_ident_candidate(left, &mut out);
            collect_ident_candidate(right, &mut out);
        }
        FieldKind::Formula { expression, .. } => {
            extract_formula_idents(expression, &mut out);
        }
        _ => {}
    }
    if let Some(ast) = &field.ast {
        for nested in ast.nested_children() {
            let sub = ParsedField::from_ast(nested.clone());
            out.extend(extract_referenced_bookmarks(&sub));
        }
    }
    out
}

fn collect_ident_candidate(raw: &str, out: &mut Vec<String>) {
    let t = raw.trim();
    if !t.is_empty()
        && t.chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && t.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        out.push(t.to_string());
    }
}

fn extract_formula_idents(expr: &str, out: &mut Vec<String>) {
    let mut cur = String::new();
    for ch in expr.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            cur.push(ch);
        } else {
            flush_formula_ident(&mut cur, out);
        }
    }
    flush_formula_ident(&mut cur, out);
}

fn flush_formula_ident(cur: &mut String, out: &mut Vec<String>) {
    if cur.is_empty() {
        return;
    }
    let tok = std::mem::take(cur);
    let upper = tok.to_ascii_uppercase();
    let is_keyword = matches!(
        upper.as_str(),
        "SUM"
            | "AVERAGE"
            | "COUNT"
            | "MIN"
            | "MAX"
            | "PRODUCT"
            | "ABS"
            | "ROUND"
            | "INT"
            | "MOD"
            | "SIGN"
            | "DEFINED"
            | "AND"
            | "OR"
            | "NOT"
            | "IF"
            | "TRUE"
            | "FALSE"
            | "ABOVE"
            | "BELOW"
            | "LEFT"
            | "RIGHT"
    );
    if !is_keyword
        && tok
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
    {
        out.push(tok);
    }
}
