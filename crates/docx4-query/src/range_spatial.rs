// SPDX-License-Identifier: MIT OR Apache-2.0
//! Augmented balanced `IntervalTree` for O(log N + K) character-offset / page / span queries
//! and `SpatialGrid2D` uniform hash grid for O(1)-cell layout bounding-box hit queries.

use std::collections::{HashMap, HashSet};

/// Half-open or closed 1D span attached to a document block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpanInterval {
    pub start: usize,
    pub end: usize,
    pub block_id: usize,
    pub tag: u16,
}

impl SpanInterval {
    /// Returns `true` if `self` overlaps `[q_start, q_end]` (closed endpoints).
    #[inline]
    pub const fn overlaps(&self, q_start: usize, q_end: usize) -> bool {
        self.start <= q_end && q_start <= self.end
    }

    /// Returns `true` if `self` contains `point`.
    #[inline]
    pub const fn contains_point(&self, point: usize) -> bool {
        self.start <= point && point <= self.end
    }
}

#[derive(Debug, Clone)]
struct IntervalNode {
    interval: SpanInterval,
    max_end: usize,
    left: Option<usize>,
    right: Option<usize>,
}

/// Static-arena balanced augmented interval tree supporting O(log N + K) point, overlap, and containment queries.
#[derive(Debug, Clone, Default)]
pub struct IntervalTree {
    nodes: Vec<IntervalNode>,
    root: Option<usize>,
}

impl IntervalTree {
    /// Builds a height-balanced augmented interval tree from arbitrary `SpanInterval` entries.
    pub fn build(mut items: Vec<SpanInterval>) -> Self {
        if items.is_empty() {
            return Self::default();
        }
        items.sort_unstable_by_key(|iv| (iv.start, iv.end, iv.block_id));
        let mut nodes = Vec::with_capacity(items.len());
        let root = build_balanced_rec(&items, &mut nodes);
        Self { nodes, root }
    }

    /// Returns the number of stored intervals.
    #[inline]
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    /// Returns `true` if empty.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// Exact heap memory usage in bytes for cost-model budget accounting.
    #[inline]
    pub(crate) fn memory_bytes(&self) -> usize {
        self.nodes.len() * std::mem::size_of::<IntervalNode>()
    }

    /// Returns all intervals containing `point`.
    pub fn query_point(&self, point: usize) -> Vec<SpanInterval> {
        self.query_overlap(point, point)
    }

    /// Returns all intervals overlapping `[start, end]`, sorted by `(start, block_id)`.
    pub fn query_overlap(&self, start: usize, end: usize) -> Vec<SpanInterval> {
        let mut out = Vec::new();
        let (lo, hi) = if start <= end {
            (start, end)
        } else {
            (end, start)
        };
        if let Some(r) = self.root {
            query_overlap_rec(&self.nodes, r, lo, hi, &mut out);
        }
        out.sort_unstable_by_key(|iv| (iv.start, iv.block_id));
        out
    }

    /// Returns all intervals completely contained within `[start, end]`.
    pub fn query_contained(&self, start: usize, end: usize) -> Vec<SpanInterval> {
        let (lo, hi) = if start <= end {
            (start, end)
        } else {
            (end, start)
        };
        self.query_overlap(lo, hi)
            .into_iter()
            .filter(|iv| iv.start >= lo && iv.end <= hi)
            .collect()
    }
}

fn build_balanced_rec(slice: &[SpanInterval], nodes: &mut Vec<IntervalNode>) -> Option<usize> {
    if slice.is_empty() {
        return None;
    }
    let mid = slice.len() / 2;
    let left = build_balanced_rec(&slice[..mid], nodes);
    let right = build_balanced_rec(&slice[mid + 1..], nodes);
    let iv = slice[mid];
    let mut max_end = iv.end;
    if let Some(l) = left {
        max_end = max_end.max(nodes[l].max_end);
    }
    if let Some(r) = right {
        max_end = max_end.max(nodes[r].max_end);
    }
    let idx = nodes.len();
    nodes.push(IntervalNode {
        interval: iv,
        max_end,
        left,
        right,
    });
    Some(idx)
}

fn query_overlap_rec(
    nodes: &[IntervalNode],
    idx: usize,
    lo: usize,
    hi: usize,
    out: &mut Vec<SpanInterval>,
) {
    let node = &nodes[idx];
    if node.max_end < lo {
        return;
    }
    if let Some(l) = node.left {
        if nodes[l].max_end >= lo {
            query_overlap_rec(nodes, l, lo, hi, out);
        }
    }
    if node.interval.overlaps(lo, hi) {
        out.push(node.interval);
    }
    if node.interval.start <= hi {
        if let Some(r) = node.right {
            query_overlap_rec(nodes, r, lo, hi, out);
        }
    }
}

/// Axis-aligned 2D bounding box in twips (or document layout coordinates).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BBox2D {
    pub x0: i32,
    pub y0: i32,
    pub x1: i32,
    pub y1: i32,
}

impl BBox2D {
    /// Creates a normalized bounding box ensuring `x0 <= x1` and `y0 <= y1`.
    #[inline]
    pub const fn new(x0: i32, y0: i32, x1: i32, y1: i32) -> Self {
        let (lx, rx) = if x0 <= x1 { (x0, x1) } else { (x1, x0) };
        let (ty, by) = if y0 <= y1 { (y0, y1) } else { (y1, y0) };
        Self {
            x0: lx,
            y0: ty,
            x1: rx,
            y1: by,
        }
    }

    /// Returns `true` if `self` intersects `other`.
    #[inline]
    pub const fn intersects(&self, other: &Self) -> bool {
        self.x0 <= other.x1 && other.x0 <= self.x1 && self.y0 <= other.y1 && other.y0 <= self.y1
    }

    /// Returns `true` if `self` contains `(x, y)`.
    #[inline]
    pub const fn contains_point(&self, x: i32, y: i32) -> bool {
        x >= self.x0 && x <= self.x1 && y >= self.y0 && y <= self.y1
    }

    /// Squared Euclidean distance from `(x, y)` to the closest point on `self` (0 if inside).
    #[inline]
    pub const fn dist_sq_to_point(&self, x: i32, y: i32) -> i64 {
        let dx = if x < self.x0 {
            (self.x0 - x) as i64
        } else if x > self.x1 {
            (x - self.x1) as i64
        } else {
            0
        };
        let dy = if y < self.y0 {
            (self.y0 - y) as i64
        } else if y > self.y1 {
            (y - self.y1) as i64
        } else {
            0
        };
        dx * dx + dy * dy
    }
}

/// Entry indexed in `SpatialGrid2D`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpatialEntry {
    pub block_id: usize,
    pub page_index: u32,
    pub bbox: BBox2D,
}

/// Uniform 2D spatial hash grid for fast rectangle intersection, point hit-testing, and nearest-K lookup.
#[derive(Debug, Clone)]
pub struct SpatialGrid2D {
    cell_size: i32,
    entries: Vec<SpatialEntry>,
    cells: HashMap<(i32, i32), Vec<usize>>,
}

impl SpatialGrid2D {
    /// Creates an empty 2D spatial grid with `cell_size` in layout units (e.g. `1440` twips = 1 inch).
    pub fn new(cell_size: i32) -> Self {
        Self {
            cell_size: cell_size.max(64),
            entries: Vec::new(),
            cells: HashMap::new(),
        }
    }

    /// Builds a `SpatialGrid2D` from entries, automatically choosing an adaptive cell size if `cell_size == 0`.
    pub fn build(entries: Vec<SpatialEntry>, cell_size: i32) -> Self {
        let eff_cell = if cell_size > 0 {
            cell_size.max(64)
        } else {
            choose_adaptive_cell_size(&entries)
        };
        let mut grid = Self::new(eff_cell);
        for entry in entries {
            grid.insert(entry);
        }
        grid
    }

    /// Returns the grid cell size.
    #[inline]
    pub fn cell_size(&self) -> i32 {
        self.cell_size
    }

    /// Returns total number of indexed spatial entries.
    #[inline]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns `true` if empty.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Computes approximate heap memory usage in bytes for cost-model budget enforcement.
    pub(crate) fn memory_bytes(&self) -> usize {
        let entries_b = self.entries.len() * std::mem::size_of::<SpatialEntry>();
        let cells_b: usize = self
            .cells
            .values()
            .map(|v| 40 + v.len() * std::mem::size_of::<usize>())
            .sum();
        entries_b + cells_b
    }

    /// Inserts one `SpatialEntry` into all overlapped grid cells.
    pub fn insert(&mut self, entry: SpatialEntry) {
        let idx = self.entries.len();
        self.entries.push(entry);
        let (cx0, cy0, cx1, cy1) = self.cell_bounds(&entry.bbox);
        for cx in cx0..=cx1 {
            for cy in cy0..=cy1 {
                self.cells.entry((cx, cy)).or_default().push(idx);
            }
        }
    }

    /// Returns all entries whose bounding box intersects `query_rect`, deduplicated and sorted by `block_id`.
    pub fn query_rect(&self, query_rect: BBox2D) -> Vec<SpatialEntry> {
        let (cx0, cy0, cx1, cy1) = self.cell_bounds(&query_rect);
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for cx in cx0..=cx1 {
            for cy in cy0..=cy1 {
                if let Some(bucket) = self.cells.get(&(cx, cy)) {
                    for &e_idx in bucket {
                        if seen.insert(e_idx) {
                            let entry = self.entries[e_idx];
                            if entry.bbox.intersects(&query_rect) {
                                out.push(entry);
                            }
                        }
                    }
                }
            }
        }
        out.sort_unstable_by_key(|e| e.block_id);
        out
    }

    /// Returns all entries containing point `(x, y)`.
    pub fn query_point(&self, x: i32, y: i32) -> Vec<SpatialEntry> {
        let cx = x.div_euclid(self.cell_size);
        let cy = y.div_euclid(self.cell_size);
        let mut out = Vec::new();
        if let Some(bucket) = self.cells.get(&(cx, cy)) {
            for &e_idx in bucket {
                let entry = self.entries[e_idx];
                if entry.bbox.contains_point(x, y) {
                    out.push(entry);
                }
            }
        }
        out.sort_unstable_by_key(|e| e.block_id);
        out
    }

    /// Returns the `k` nearest spatial entries to `(x, y)` ordered by `(dist_sq, block_id)`.
    pub fn nearest_k(&self, x: i32, y: i32, k: usize) -> Vec<(SpatialEntry, i64)> {
        if k == 0 || self.entries.is_empty() {
            return Vec::new();
        }
        let mut scored: Vec<(SpatialEntry, i64)> = self
            .entries
            .iter()
            .map(|&e| (e, e.bbox.dist_sq_to_point(x, y)))
            .collect();
        scored.sort_unstable_by_key(|(e, d)| (*d, e.block_id));
        scored.truncate(k);
        scored
    }

    fn cell_bounds(&self, bbox: &BBox2D) -> (i32, i32, i32, i32) {
        let cx0 = bbox.x0.div_euclid(self.cell_size);
        let cy0 = bbox.y0.div_euclid(self.cell_size);
        let cx1 = bbox.x1.div_euclid(self.cell_size);
        let cy1 = bbox.y1.div_euclid(self.cell_size);
        (cx0, cy0, cx1, cy1)
    }
}

fn choose_adaptive_cell_size(entries: &[SpatialEntry]) -> i32 {
    if entries.is_empty() {
        return 1440;
    }
    let mut sum_dim: i64 = 0;
    for e in entries {
        let w = (e.bbox.x1 - e.bbox.x0).abs().max(1) as i64;
        let h = (e.bbox.y1 - e.bbox.y0).abs().max(1) as i64;
        sum_dim += (w + h) / 2;
    }
    let avg = (sum_dim / (entries.len() as i64)).clamp(120, 4320) as i32;
    (avg * 2).max(240)
}
