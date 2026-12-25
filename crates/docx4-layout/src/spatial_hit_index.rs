// SPDX-License-Identifier: MIT OR Apache-2.0
//! 2D spatial-grid + augmented Y-axis interval-tree hit-test index (`SpatialHitIndex`) and
//! cost-based query optimizer (`DocQueryOptimizer`) for `PageDisplayList`.

use docx4_units::{AabbTwip, PointTwip, Twip};

use crate::{
    HitContainerTag, LayoutCaretHit, PageDisplayList, PageHitIndex, PlacedChartHit, PlacedShapeHit,
};

/// Selectable execution strategy chosen by `DocQueryOptimizer` based on display-list complexity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitTestStrategy {
    /// Direct linear scan over placed primitives; fastest for sparse pages.
    LinearScan,
    /// Existing 64-band Y-axis bitboard CSR index.
    Band64Csr,
    /// 2D uniform spatial grid with 64-bit tile occupancy bitboard.
    SpatialGrid2D,
    /// Augmented Y-axis interval tree with subtree max-Y pruning.
    IntervalTreeY,
}

/// Complexity profile extracted from a `PageDisplayList` for query planning.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageComplexityStats {
    pub line_count: usize,
    pub shape_count: usize,
    pub chart_count: usize,
    pub math_count: usize,
    pub command_count: usize,
    pub avg_line_span_twip: i32,
}

impl PageComplexityStats {
    /// Computes complexity statistics in a single pass over a `PageDisplayList`.
    pub fn analyze(page: &PageDisplayList) -> Self {
        let line_count = page.placed_lines.len();
        let shape_count = page.placed_shapes.len();
        let chart_count = page.placed_charts.len();
        let math_count = page.placed_math_boxes.len();
        let command_count = page.commands.len();
        let total_span: i64 = page
            .placed_lines
            .iter()
            .map(|pl| pl.line.height_twip.0.max(1) as i64)
            .sum();
        let avg_line_span_twip = if line_count > 0 {
            (total_span / (line_count as i64)) as i32
        } else {
            0
        };
        Self {
            line_count,
            shape_count,
            chart_count,
            math_count,
            command_count,
            avg_line_span_twip,
        }
    }

    /// Total number of hit-testable visual entities on the page.
    #[inline]
    pub(crate) fn total_entities(&self) -> usize {
        self.line_count + self.shape_count + self.chart_count + self.math_count
    }
}

/// Cost-based hit-testing optimizer that picks the lowest-latency strategy per page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DocQueryOptimizer {
    pub linear_threshold: usize,
    pub spatial_grid_threshold: usize,
    pub interval_tree_threshold: usize,
}

impl Default for DocQueryOptimizer {
    fn default() -> Self {
        Self {
            linear_threshold: 16,
            spatial_grid_threshold: 48,
            interval_tree_threshold: 256,
        }
    }
}

impl DocQueryOptimizer {
    /// Selects the optimal hit-test strategy from page complexity statistics.
    pub fn select_strategy(&self, stats: PageComplexityStats) -> HitTestStrategy {
        let total = stats.total_entities();
        if total <= self.linear_threshold && stats.command_count <= 64 {
            return HitTestStrategy::LinearScan;
        }
        let has_2d_objects = stats.shape_count + stats.chart_count + stats.math_count >= 4;
        if total >= self.interval_tree_threshold && !has_2d_objects {
            return HitTestStrategy::IntervalTreeY;
        }
        if total >= self.spatial_grid_threshold || has_2d_objects {
            return HitTestStrategy::SpatialGrid2D;
        }
        HitTestStrategy::Band64Csr
    }

    /// Estimates relative query work units for a candidate strategy on the given page stats.
    pub fn estimate_cost(&self, strategy: HitTestStrategy, stats: PageComplexityStats) -> u64 {
        let n = stats.total_entities().max(1) as u64;
        match strategy {
            HitTestStrategy::LinearScan => n * 4,
            HitTestStrategy::Band64Csr => 8 + (n / 16).max(1) * 4,
            HitTestStrategy::SpatialGrid2D => 12 + (n / 32).max(1) * 3,
            HitTestStrategy::IntervalTreeY => 10 + (64 - n.leading_zeros() as u64) * 3,
        }
    }
}

/// Entity category stored inside `SpatialHitIndex`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpatialEntityKind {
    Line,
    Shape,
    Chart,
    MathBox,
}

/// Compact indexed entry pointing back into `PageDisplayList` arrays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpatialEntry {
    pub kind: SpatialEntityKind,
    pub index: u32,
    pub bounds: AabbTwip,
}

/// Augmented interval-tree node ordered by `min_y` with `subtree_max_y` pruning.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct IntervalTreeNode {
    min_y: i32,
    max_y: i32,
    subtree_max_y: i32,
    entry_idx: u32,
    left: u32,
    right: u32,
}

const NO_NODE: u32 = u32::MAX;

/// Uniform 2D spatial grid backed by CSR cell arrays and a multi-word 64-bit occupancy bitboard.
#[derive(Debug, Clone)]
pub struct UniformGrid2D {
    pub cols: usize,
    pub rows: usize,
    pub page_width_twip: i32,
    pub page_height_twip: i32,
    occupancy_words: Vec<u64>,
    cell_offsets: Vec<u32>,
    cell_entries: Vec<u32>,
}

impl UniformGrid2D {
    /// Builds a `cols x rows` 2D spatial grid over `entries`.
    pub fn build(
        entries: &[SpatialEntry],
        page_width_twip: i32,
        page_height_twip: i32,
        cols: usize,
        rows: usize,
    ) -> Self {
        let c = cols.clamp(1, 32);
        let r = rows.clamp(1, 64);
        let pw = page_width_twip.max(1);
        let ph = page_height_twip.max(1);
        let (occupancy_words, counts) = count_grid_cell_occupancy(entries, pw, ph, c, r);
        let cell_offsets = prefix_sum_offsets(&counts);
        let cell_entries = scatter_grid_entries(entries, &cell_offsets, pw, ph, c, r);
        Self {
            cols: c,
            rows: r,
            page_width_twip: pw,
            page_height_twip: ph,
            occupancy_words,
            cell_offsets,
            cell_entries,
        }
    }

    /// Returns the candidate entry indices mapped into the grid cell containing `(x, y)`.
    #[inline]
    pub(crate) fn cell_candidates(&self, x: Twip, y: Twip) -> &[u32] {
        let gx = coord_to_bucket(x.0, self.page_width_twip, self.cols);
        let gy = coord_to_bucket(y.0, self.page_height_twip, self.rows);
        let cid = gy * self.cols + gx;
        if (self.occupancy_words[cid / 64] & (1u64 << (cid % 64))) == 0 {
            return &[];
        }
        let s = self.cell_offsets[cid] as usize;
        let e = self.cell_offsets[cid + 1] as usize;
        &self.cell_entries[s..e]
    }

    /// Counts non-empty cells using hardware POPCNT (`count_ones`).
    #[inline]
    pub fn occupied_cell_count(&self) -> usize {
        self.occupancy_words
            .iter()
            .map(|w| w.count_ones() as usize)
            .sum()
    }

    /// Collects deduplicated candidate entry indices intersecting `query_rect`.
    pub(crate) fn query_rect_candidates(&self, query_rect: AabbTwip, out: &mut Vec<u32>) {
        out.clear();
        let (cx0, cy0, cx1, cy1) = cell_range_for_aabb(
            query_rect,
            self.page_width_twip,
            self.page_height_twip,
            self.cols,
            self.rows,
        );
        for gy in cy0..=cy1 {
            for gx in cx0..=cx1 {
                let cid = gy * self.cols + gx;
                if (self.occupancy_words[cid / 64] & (1u64 << (cid % 64))) == 0 {
                    continue;
                }
                let s = self.cell_offsets[cid] as usize;
                let e = self.cell_offsets[cid + 1] as usize;
                out.extend_from_slice(&self.cell_entries[s..e]);
            }
        }
        out.sort_unstable();
        out.dedup();
    }
}

/// Augmented static Y-axis interval tree supporting `O(log N + K)` stabbing and range queries.
#[derive(Debug, Clone, Default)]
pub struct YIntervalTree {
    nodes: Vec<IntervalTreeNode>,
    root: u32,
}

impl YIntervalTree {
    /// Constructs a balanced augmented interval tree from `entries`.
    pub fn build(entries: &[SpatialEntry]) -> Self {
        if entries.is_empty() {
            return Self {
                nodes: Vec::new(),
                root: NO_NODE,
            };
        }
        let mut order: Vec<(i32, i32, u32)> = entries
            .iter()
            .enumerate()
            .map(|(i, e)| (e.bounds.min_y.0, e.bounds.max_y.0, i as u32))
            .collect();
        order.sort_unstable_by_key(|&(lo, hi, idx)| (lo, hi, idx));

        let mut nodes = Vec::with_capacity(order.len());
        let root = build_interval_subtree(&order, &mut nodes);
        Self { nodes, root }
    }

    /// Appends all entry indices whose Y-interval covers `[y_min, y_max]`.
    pub(crate) fn query_y_range(&self, y_min: i32, y_max: i32, out: &mut Vec<u32>) {
        out.clear();
        if self.root == NO_NODE {
            return;
        }
        let mut stack = Vec::with_capacity(32);
        stack.push(self.root);
        while let Some(nid) = stack.pop() {
            let node = self.nodes[nid as usize];
            if node.subtree_max_y < y_min {
                continue;
            }
            if node.left != NO_NODE && self.nodes[node.left as usize].subtree_max_y >= y_min {
                stack.push(node.left);
            }
            if node.min_y <= y_max && node.max_y >= y_min {
                out.push(node.entry_idx);
            }
            if node.right != NO_NODE && node.min_y <= y_max {
                stack.push(node.right);
            }
        }
    }

    /// Returns the number of nodes in the interval tree.
    #[inline]
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    /// Returns true if the tree contains no intervals.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }
}

fn build_interval_subtree(sorted: &[(i32, i32, u32)], nodes: &mut Vec<IntervalTreeNode>) -> u32 {
    if sorted.is_empty() {
        return NO_NODE;
    }
    let mid = sorted.len() / 2;
    let (min_y, max_y, entry_idx) = sorted[mid];
    let slot = nodes.len() as u32;
    nodes.push(IntervalTreeNode {
        min_y,
        max_y,
        subtree_max_y: max_y,
        entry_idx,
        left: NO_NODE,
        right: NO_NODE,
    });
    let left = build_interval_subtree(&sorted[..mid], nodes);
    let right = build_interval_subtree(&sorted[mid + 1..], nodes);
    let mut sub_max = max_y;
    if left != NO_NODE {
        sub_max = sub_max.max(nodes[left as usize].subtree_max_y);
    }
    if right != NO_NODE {
        sub_max = sub_max.max(nodes[right as usize].subtree_max_y);
    }
    nodes[slot as usize].left = left;
    nodes[slot as usize].right = right;
    nodes[slot as usize].subtree_max_y = sub_max;
    slot
}

/// Unified hit-test result spanning text lines, math boxes, vector shapes, and charts.
#[derive(Debug, Clone, PartialEq)]
pub enum SpatialHitResult {
    Caret(LayoutCaretHit),
    Shape(PlacedShapeHit),
    Chart(PlacedChartHit),
}

/// Hybrid 2D spatial-grid + interval-tree + 64-band hit-test index for a `PageDisplayList`.
#[derive(Debug, Clone)]
pub struct SpatialHitIndex {
    pub stats: PageComplexityStats,
    pub selected_strategy: HitTestStrategy,
    pub entries: Vec<SpatialEntry>,
    pub grid: UniformGrid2D,
    pub y_tree: YIntervalTree,
    pub band64: PageHitIndex,
}

impl SpatialHitIndex {
    /// Builds a `SpatialHitIndex` using the default `DocQueryOptimizer`.
    pub fn build(page: &PageDisplayList) -> Self {
        Self::build_with_optimizer(page, DocQueryOptimizer::default())
    }

    /// Builds a `SpatialHitIndex` with explicit optimizer thresholds.
    pub(crate) fn build_with_optimizer(page: &PageDisplayList, opt: DocQueryOptimizer) -> Self {
        let stats = PageComplexityStats::analyze(page);
        let selected_strategy = opt.select_strategy(stats);
        let entries = collect_spatial_entries(page);
        let cols = if stats.shape_count + stats.chart_count > 8 {
            16
        } else {
            8
        };
        let rows = if stats.line_count > 64 { 32 } else { 16 };
        let grid =
            UniformGrid2D::build(&entries, page.width_twip.0, page.height_twip.0, cols, rows);
        let y_tree = YIntervalTree::build(&entries);
        let band64 = PageHitIndex::build(page);
        Self {
            stats,
            selected_strategy,
            entries,
            grid,
            y_tree,
            band64,
        }
    }

    /// Dispatches caret hit-testing using the optimizer-selected strategy.
    pub(crate) fn hit_test_caret_optimal(
        &self,
        page: &PageDisplayList,
        x_twip: Twip,
        y_twip: Twip,
    ) -> Option<LayoutCaretHit> {
        match self.selected_strategy {
            HitTestStrategy::LinearScan => hit_test_caret_linear(page, x_twip, y_twip),
            HitTestStrategy::Band64Csr => self.band64.hit_test_twip(page, x_twip, y_twip),
            HitTestStrategy::SpatialGrid2D => {
                self.hit_test_caret_spatial_grid(page, x_twip, y_twip)
            }
            HitTestStrategy::IntervalTreeY => {
                self.hit_test_caret_interval_tree(page, x_twip, y_twip)
            }
        }
    }

    /// Executes caret hit-testing via the 2D uniform spatial grid with nearest-line fallback.
    pub fn hit_test_caret_spatial_grid(
        &self,
        page: &PageDisplayList,
        x_twip: Twip,
        y_twip: Twip,
    ) -> Option<LayoutCaretHit> {
        let cands = self.grid.cell_candidates(x_twip, y_twip);
        if let Some(math_hit) = probe_math_candidates(page, &self.entries, cands, x_twip, y_twip) {
            return Some(math_hit);
        }
        if let Some(line_hit) = probe_line_candidates(page, &self.entries, cands, x_twip, y_twip) {
            return Some(line_hit);
        }
        self.band64.hit_test_twip(page, x_twip, y_twip)
    }

    /// Executes caret hit-testing via the augmented Y-axis interval tree.
    pub fn hit_test_caret_interval_tree(
        &self,
        page: &PageDisplayList,
        x_twip: Twip,
        y_twip: Twip,
    ) -> Option<LayoutCaretHit> {
        let mut cands = Vec::with_capacity(16);
        self.y_tree
            .query_y_range(y_twip.0 - 30, y_twip.0 + 30, &mut cands);
        if let Some(math_hit) = probe_math_candidates(page, &self.entries, &cands, x_twip, y_twip) {
            return Some(math_hit);
        }
        if let Some(line_hit) = probe_line_candidates(page, &self.entries, &cands, x_twip, y_twip) {
            return Some(line_hit);
        }
        self.band64.hit_test_twip(page, x_twip, y_twip)
    }

    /// Queries all entities (lines, shapes, charts, math boxes) intersecting a marquee rectangle.
    pub fn query_rect(&self, rect: AabbTwip) -> Vec<SpatialEntry> {
        let mut cands = Vec::with_capacity(32);
        self.grid.query_rect_candidates(rect, &mut cands);
        let mut hits = Vec::new();
        for idx in cands {
            let entry = self.entries[idx as usize];
            if aabb_intersects(entry.bounds, rect) {
                hits.push(entry);
            }
        }
        hits
    }

    /// Performs unified multi-layer hit-testing (chart -> shape -> math/caret) at `(x, y)`.
    pub fn hit_test_unified(
        &self,
        page: &PageDisplayList,
        x_twip: Twip,
        y_twip: Twip,
    ) -> Option<SpatialHitResult> {
        if let Some(chart_hit) = self.hit_test_chart_spatial(page, x_twip, y_twip) {
            return Some(SpatialHitResult::Chart(chart_hit));
        }
        if let Some(shape_hit) = self.hit_test_shape_spatial(page, x_twip, y_twip) {
            return Some(SpatialHitResult::Shape(shape_hit));
        }
        self.hit_test_caret_optimal(page, x_twip, y_twip)
            .map(SpatialHitResult::Caret)
    }

    /// Spatial-grid accelerated shape hit-testing.
    pub(crate) fn hit_test_shape_spatial(
        &self,
        page: &PageDisplayList,
        x_twip: Twip,
        y_twip: Twip,
    ) -> Option<PlacedShapeHit> {
        let cands = self.grid.cell_candidates(x_twip, y_twip);
        let pt = PointTwip {
            x: x_twip,
            y: y_twip,
        };
        for &e_idx in cands.iter().rev() {
            let entry = self.entries[e_idx as usize];
            if entry.kind != SpatialEntityKind::Shape {
                continue;
            }
            let ps = &page.placed_shapes[entry.index as usize];
            if !ps.page_bounds.inflate(Twip(60)).contains(pt) {
                continue;
            }
            let local_pt = PointTwip {
                x: x_twip - ps.origin_x,
                y: y_twip - ps.origin_y,
            };
            if let Some(hit) = ps.scene.hit_test_local(local_pt) {
                return Some(PlacedShapeHit {
                    block_index: ps.block_index,
                    shape_id: hit.shape_id,
                    shape_name: hit.shape_name,
                    group_depth: hit.group_depth,
                    in_textbox_area: hit.in_textbox_area,
                    distance_twip: hit.distance_twip,
                });
            }
        }
        None
    }

    /// Spatial-grid accelerated chart hit-testing.
    pub(crate) fn hit_test_chart_spatial(
        &self,
        page: &PageDisplayList,
        x_twip: Twip,
        y_twip: Twip,
    ) -> Option<PlacedChartHit> {
        let cands = self.grid.cell_candidates(x_twip, y_twip);
        let pt = PointTwip {
            x: x_twip,
            y: y_twip,
        };
        for &e_idx in cands.iter().rev() {
            let entry = self.entries[e_idx as usize];
            if entry.kind != SpatialEntityKind::Chart {
                continue;
            }
            let pc = &page.placed_charts[entry.index as usize];
            if !pc.page_bounds.inflate(Twip(36)).contains(pt) {
                continue;
            }
            let local_pt = PointTwip {
                x: x_twip - pc.origin_x,
                y: y_twip - pc.origin_y,
            };
            if let Some(hit) = pc.chart.hit_test_local(local_pt) {
                return Some(PlacedChartHit {
                    block_index: pc.block_index,
                    series_index: hit.series_index,
                    point_index: hit.point_index,
                    series_name: hit.series_name,
                    label: hit.label,
                    x_value: hit.x_value,
                    y_value: hit.y_value,
                    page_bounds: AabbTwip {
                        min_x: pc.origin_x + hit.bounds.min_x,
                        min_y: pc.origin_y + hit.bounds.min_y,
                        max_x: pc.origin_x + hit.bounds.max_x,
                        max_y: pc.origin_y + hit.bounds.max_y,
                    },
                });
            }
        }
        None
    }

    /// Finds the nearest placed line to `(x_twip, y_twip)` by Euclidean distance to line AABB.
    pub fn nearest_line_index(
        &self,
        page: &PageDisplayList,
        x_twip: Twip,
        y_twip: Twip,
    ) -> Option<usize> {
        if page.placed_lines.is_empty() {
            return None;
        }
        let mut best_idx = 0usize;
        let mut best_dist = i64::MAX;
        for (idx, pl) in page.placed_lines.iter().enumerate() {
            let min_x = pl.origin_x.0 + pl.line.x_twip.0;
            let max_x = min_x + pl.line.width_twip.0.max(1);
            let min_y = pl.y_top.0;
            let max_y = min_y + pl.line.height_twip.0.max(1);
            let dx = if x_twip.0 < min_x {
                (min_x - x_twip.0) as i64
            } else if x_twip.0 > max_x {
                (x_twip.0 - max_x) as i64
            } else {
                0
            };
            let dy = if y_twip.0 < min_y {
                (min_y - y_twip.0) as i64
            } else if y_twip.0 > max_y {
                (y_twip.0 - max_y) as i64
            } else {
                0
            };
            let d2 = dx * dx + dy * dy;
            if d2 < best_dist {
                best_dist = d2;
                best_idx = idx;
                if d2 == 0 {
                    break;
                }
            }
        }
        Some(best_idx)
    }
}

/// Linear scan caret hit-test baseline used both for tiny pages and differential verification.
pub fn hit_test_caret_linear(
    page: &PageDisplayList,
    x_twip: Twip,
    y_twip: Twip,
) -> Option<LayoutCaretHit> {
    if let Some(mhit) = hit_test_math_linear(page, x_twip, y_twip) {
        return Some(mhit);
    }
    if page.placed_lines.is_empty() {
        return None;
    }
    let best_line = page
        .placed_lines
        .iter()
        .enumerate()
        .min_by_key(|(_, pl)| vertical_dist_to_line(pl, y_twip))
        .map(|(i, _)| i);
    best_line.map(|idx| resolve_caret_in_placed_line(&page.placed_lines[idx], x_twip))
}

fn hit_test_math_linear(
    page: &PageDisplayList,
    x_twip: Twip,
    y_twip: Twip,
) -> Option<LayoutCaretHit> {
    let pt = PointTwip {
        x: x_twip,
        y: y_twip,
    };
    for mb in page.placed_math_boxes.iter().rev() {
        if let Some(hit) = probe_single_math_box(mb, pt) {
            return Some(hit);
        }
    }
    None
}

fn vertical_dist_to_line(pl: &crate::PlacedLineRef, y_twip: Twip) -> i32 {
    let top = pl.y_top.0;
    let bot = top + pl.line.height_twip.0.max(1);
    if y_twip.0 < top {
        top - y_twip.0
    } else if y_twip.0 > bot {
        y_twip.0 - bot
    } else {
        0
    }
}

fn probe_single_math_box(mb: &crate::PlacedMathBoxRef, pt: PointTwip) -> Option<LayoutCaretHit> {
    if !mb.page_bounds.inflate(Twip(24)).contains(pt) {
        return None;
    }
    let local_pt = PointTwip {
        x: pt.x - mb.origin_x,
        y: pt.y - mb.top_y(),
    };
    let sub = mb.math.hit_test_local_fast(local_pt)?;
    Some(LayoutCaretHit {
        block_index: mb.block_index,
        line_index: mb.math_expr_index as usize,
        container: HitContainerTag::omath_atom(mb.math_expr_index, sub.atom_id, sub.role),
        utf8_offset: sub.utf8_offset,
        affinity: crate::CaretAffinity::Downstream,
        caret_x_twip: mb.origin_x + sub.caret_local_x,
        line_y_top_twip: mb.top_y() + sub.atom_bounds.min_y,
        line_height_twip: Twip((sub.atom_bounds.max_y.0 - sub.atom_bounds.min_y.0).max(120)),
    })
}

fn collect_spatial_entries(page: &PageDisplayList) -> Vec<SpatialEntry> {
    let cap = page.placed_lines.len()
        + page.placed_shapes.len()
        + page.placed_charts.len()
        + page.placed_math_boxes.len();
    let mut entries = Vec::with_capacity(cap);
    push_line_entries(page, &mut entries);
    push_overlay_entries(page, &mut entries);
    entries
}

fn push_line_entries(page: &PageDisplayList, entries: &mut Vec<SpatialEntry>) {
    for (i, pl) in page.placed_lines.iter().enumerate() {
        let min_x = pl.origin_x + pl.line.x_twip;
        let max_x = Twip(min_x.0 + pl.line.width_twip.0.max(1));
        let min_y = pl.y_top;
        let max_y = Twip(min_y.0 + pl.line.height_twip.0.max(1));
        entries.push(SpatialEntry {
            kind: SpatialEntityKind::Line,
            index: i as u32,
            bounds: AabbTwip {
                min_x,
                min_y,
                max_x,
                max_y,
            },
        });
    }
}

fn push_overlay_entries(page: &PageDisplayList, entries: &mut Vec<SpatialEntry>) {
    for (i, sh) in page.placed_shapes.iter().enumerate() {
        entries.push(SpatialEntry {
            kind: SpatialEntityKind::Shape,
            index: i as u32,
            bounds: sh.page_bounds.inflate(Twip(60)),
        });
    }
    for (i, ch) in page.placed_charts.iter().enumerate() {
        entries.push(SpatialEntry {
            kind: SpatialEntityKind::Chart,
            index: i as u32,
            bounds: ch.page_bounds.inflate(Twip(36)),
        });
    }
    for (i, mb) in page.placed_math_boxes.iter().enumerate() {
        entries.push(SpatialEntry {
            kind: SpatialEntityKind::MathBox,
            index: i as u32,
            bounds: mb.page_bounds.inflate(Twip(24)),
        });
    }
}

fn probe_math_candidates(
    page: &PageDisplayList,
    entries: &[SpatialEntry],
    cands: &[u32],
    x_twip: Twip,
    y_twip: Twip,
) -> Option<LayoutCaretHit> {
    let pt = PointTwip {
        x: x_twip,
        y: y_twip,
    };
    for &e_idx in cands.iter().rev() {
        let entry = entries[e_idx as usize];
        if entry.kind == SpatialEntityKind::MathBox {
            if let Some(hit) =
                probe_single_math_box(&page.placed_math_boxes[entry.index as usize], pt)
            {
                return Some(hit);
            }
        }
    }
    None
}

fn count_grid_cell_occupancy(
    entries: &[SpatialEntry],
    pw: i32,
    ph: i32,
    c: usize,
    r: usize,
) -> (Vec<u64>, Vec<u32>) {
    let total_cells = c * r;
    let mut occupancy_words = vec![0u64; total_cells.div_ceil(64)];
    let mut counts = vec![0u32; total_cells];
    for entry in entries {
        let (cx0, cy0, cx1, cy1) = cell_range_for_aabb(entry.bounds, pw, ph, c, r);
        for gy in cy0..=cy1 {
            for gx in cx0..=cx1 {
                let cid = gy * c + gx;
                counts[cid] += 1;
                occupancy_words[cid / 64] |= 1u64 << (cid % 64);
            }
        }
    }
    (occupancy_words, counts)
}

fn prefix_sum_offsets(counts: &[u32]) -> Vec<u32> {
    let mut offsets = vec![0u32; counts.len() + 1];
    let mut acc = 0u32;
    for (cid, &cnt) in counts.iter().enumerate() {
        offsets[cid] = acc;
        acc += cnt;
    }
    offsets[counts.len()] = acc;
    offsets
}

fn scatter_grid_entries(
    entries: &[SpatialEntry],
    cell_offsets: &[u32],
    pw: i32,
    ph: i32,
    c: usize,
    r: usize,
) -> Vec<u32> {
    let total_cells = c * r;
    let total_refs = *cell_offsets.last().unwrap_or(&0) as usize;
    let mut cursor = cell_offsets[..total_cells].to_vec();
    let mut cell_entries = vec![0u32; total_refs];
    for (e_idx, entry) in entries.iter().enumerate() {
        let (cx0, cy0, cx1, cy1) = cell_range_for_aabb(entry.bounds, pw, ph, c, r);
        for gy in cy0..=cy1 {
            for gx in cx0..=cx1 {
                let cid = gy * c + gx;
                let dst = cursor[cid] as usize;
                cell_entries[dst] = e_idx as u32;
                cursor[cid] += 1;
            }
        }
    }
    cell_entries
}

fn probe_line_candidates(
    page: &PageDisplayList,
    entries: &[SpatialEntry],
    cands: &[u32],
    x_twip: Twip,
    y_twip: Twip,
) -> Option<LayoutCaretHit> {
    let mut best_line: Option<usize> = None;
    let mut best_score = i64::MAX;
    for &e_idx in cands {
        let entry = entries[e_idx as usize];
        if entry.kind != SpatialEntityKind::Line {
            continue;
        }
        let idx = entry.index as usize;
        let pl = &page.placed_lines[idx];
        let top = pl.y_top.0;
        let bot = top + pl.line.height_twip.0.max(1);
        let dy = if y_twip.0 < top {
            top - y_twip.0
        } else if y_twip.0 > bot {
            y_twip.0 - bot
        } else {
            0
        };
        let lx0 = pl.origin_x.0 + pl.line.x_twip.0;
        let lx1 = lx0 + pl.line.width_twip.0.max(1);
        let dx = if x_twip.0 < lx0 {
            lx0 - x_twip.0
        } else if x_twip.0 > lx1 {
            x_twip.0 - lx1
        } else {
            0
        };
        let score = (dy as i64) * 10_000 + (dx as i64);
        if score < best_score {
            best_score = score;
            best_line = Some(idx);
        }
    }
    best_line.map(|idx| resolve_caret_in_placed_line(&page.placed_lines[idx], x_twip))
}

fn resolve_caret_in_placed_line(pl: &crate::PlacedLineRef, x_twip: Twip) -> LayoutCaretHit {
    let local_x = x_twip.0 - pl.origin_x.0 - pl.line.x_twip.0;
    let clusters = &pl.line.clusters;
    if clusters.is_empty() {
        return LayoutCaretHit {
            block_index: pl.block_index,
            line_index: pl.line_index,
            container: pl.container,
            utf8_offset: pl.line.utf8_start,
            affinity: crate::CaretAffinity::Downstream,
            caret_x_twip: pl.origin_x + pl.line.x_twip,
            line_y_top_twip: pl.y_top,
            line_height_twip: pl.line.height_twip,
        };
    }
    let pos = clusters.partition_point(|c| c.x_twip.0 + c.advance_twip.0 / 2 < local_x);
    if pos < clusters.len() {
        let c = &clusters[pos];
        LayoutCaretHit {
            block_index: pl.block_index,
            line_index: pl.line_index,
            container: pl.container,
            utf8_offset: c.utf8_start,
            affinity: crate::CaretAffinity::Downstream,
            caret_x_twip: pl.origin_x + pl.line.x_twip + c.x_twip,
            line_y_top_twip: pl.y_top,
            line_height_twip: pl.line.height_twip,
        }
    } else {
        let last = &clusters[clusters.len() - 1];
        LayoutCaretHit {
            block_index: pl.block_index,
            line_index: pl.line_index,
            container: pl.container,
            utf8_offset: last.utf8_end,
            affinity: crate::CaretAffinity::Upstream,
            caret_x_twip: pl.origin_x + pl.line.x_twip + last.x_twip + last.advance_twip,
            line_y_top_twip: pl.y_top,
            line_height_twip: pl.line.height_twip,
        }
    }
}

#[inline]
fn coord_to_bucket(val: i32, span: i32, buckets: usize) -> usize {
    let clamped = val.clamp(0, span.max(1) - 1) as i64;
    ((clamped * (buckets as i64)) / (span.max(1) as i64)).clamp(0, (buckets as i64) - 1) as usize
}

#[inline]
fn cell_range_for_aabb(
    aabb: AabbTwip,
    pw: i32,
    ph: i32,
    cols: usize,
    rows: usize,
) -> (usize, usize, usize, usize) {
    let x0 = coord_to_bucket(aabb.min_x.0, pw, cols);
    let x1 = coord_to_bucket(aabb.max_x.0.max(aabb.min_x.0), pw, cols);
    let y0 = coord_to_bucket(aabb.min_y.0, ph, rows);
    let y1 = coord_to_bucket(aabb.max_y.0.max(aabb.min_y.0), ph, rows);
    (x0, y0, x1, y1)
}

#[inline]
fn aabb_intersects(a: AabbTwip, b: AabbTwip) -> bool {
    a.min_x.0 <= b.max_x.0
        && a.max_x.0 >= b.min_x.0
        && a.min_y.0 <= b.max_y.0
        && a.max_y.0 >= b.min_y.0
}
