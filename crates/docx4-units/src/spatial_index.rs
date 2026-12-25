// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::{AabbTwip, PointTwip, Twip};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpatialEntry<T: Copy> {
    pub bounds: AabbTwip,
    pub payload: T,
}

#[derive(Debug, Clone)]
enum BvhNode<T: Copy> {
    Leaf {
        bounds: AabbTwip,
        start: usize,
        len: usize,
    },
    Internal {
        bounds: AabbTwip,
        left: usize,
        right: usize,
    },
    Marker(std::marker::PhantomData<T>),
}

#[derive(Debug, Clone)]
pub struct BvhTwipTree<T: Copy> {
    entries: Vec<SpatialEntry<T>>,
    nodes: Vec<BvhNode<T>>,
    root: Option<usize>,
}

impl<T: Copy> Default for BvhTwipTree<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: Copy> BvhTwipTree<T> {
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
            nodes: Vec::new(),
            root: None,
        }
    }

    pub fn build(mut items: Vec<SpatialEntry<T>>) -> Self {
        if items.is_empty() {
            return Self::new();
        }
        let cap = items.len() * 2;
        let mut nodes = Vec::with_capacity(cap);
        let total = items.len();
        let root_idx = build_bvh_recursive(&mut items, 0, total, &mut nodes);
        let _ = BvhNode::<T>::Marker(std::marker::PhantomData);
        Self {
            entries: items,
            nodes,
            root: Some(root_idx),
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn root_bounds(&self) -> Option<AabbTwip> {
        let idx = self.root?;
        node_bounds(&self.nodes[idx])
    }

    pub fn query_point(&self, pt: PointTwip, out: &mut Vec<SpatialEntry<T>>) {
        let root = match self.root {
            Some(r) => r,
            None => return,
        };
        let mut stack = vec![root];
        while let Some(idx) = stack.pop() {
            match &self.nodes[idx] {
                BvhNode::Leaf { bounds, start, len } => {
                    if aabb_contains_point(*bounds, pt) {
                        for item in &self.entries[*start..(*start + *len)] {
                            if aabb_contains_point(item.bounds, pt) {
                                out.push(*item);
                            }
                        }
                    }
                }
                BvhNode::Internal {
                    bounds,
                    left,
                    right,
                } => {
                    if aabb_contains_point(*bounds, pt) {
                        stack.push(*right);
                        stack.push(*left);
                    }
                }
                BvhNode::Marker(_) => {}
            }
        }
    }

    pub fn query_aabb(&self, probe: AabbTwip, out: &mut Vec<SpatialEntry<T>>) {
        let root = match self.root {
            Some(r) => r,
            None => return,
        };
        let mut stack = vec![root];
        while let Some(idx) = stack.pop() {
            match &self.nodes[idx] {
                BvhNode::Leaf { bounds, start, len } => {
                    if aabb_intersects(*bounds, probe) {
                        for item in &self.entries[*start..(*start + *len)] {
                            if aabb_intersects(item.bounds, probe) {
                                out.push(*item);
                            }
                        }
                    }
                }
                BvhNode::Internal {
                    bounds,
                    left,
                    right,
                } => {
                    if aabb_intersects(*bounds, probe) {
                        stack.push(*right);
                        stack.push(*left);
                    }
                }
                BvhNode::Marker(_) => {}
            }
        }
    }

    pub fn nearest_to_point(&self, pt: PointTwip) -> Option<(SpatialEntry<T>, i64)> {
        let root = self.root?;
        let mut best: Option<(SpatialEntry<T>, i64)> = None;
        let mut stack = vec![root];
        while let Some(idx) = stack.pop() {
            match &self.nodes[idx] {
                BvhNode::Leaf { bounds, start, len } => {
                    let box_d2 = aabb_point_dist_sq(*bounds, pt);
                    if best.is_some_and(|(_, b_d2)| box_d2 > b_d2) {
                        continue;
                    }
                    for item in &self.entries[*start..(*start + *len)] {
                        let d2 = aabb_point_dist_sq(item.bounds, pt);
                        if best.is_none_or(|(_, b_d2)| d2 < b_d2) {
                            best = Some((*item, d2));
                        }
                    }
                }
                BvhNode::Internal {
                    bounds,
                    left,
                    right,
                } => {
                    let box_d2 = aabb_point_dist_sq(*bounds, pt);
                    if best.is_some_and(|(_, b_d2)| box_d2 > b_d2) {
                        continue;
                    }
                    let ld = node_bounds(&self.nodes[*left])
                        .map(|b| aabb_point_dist_sq(b, pt))
                        .unwrap_or(i64::MAX);
                    let rd = node_bounds(&self.nodes[*right])
                        .map(|b| aabb_point_dist_sq(b, pt))
                        .unwrap_or(i64::MAX);
                    if ld <= rd {
                        stack.push(*right);
                        stack.push(*left);
                    } else {
                        stack.push(*left);
                        stack.push(*right);
                    }
                }
                BvhNode::Marker(_) => {}
            }
        }
        best
    }
}

fn node_bounds<T: Copy>(node: &BvhNode<T>) -> Option<AabbTwip> {
    match node {
        BvhNode::Leaf { bounds, .. } | BvhNode::Internal { bounds, .. } => Some(*bounds),
        BvhNode::Marker(_) => None,
    }
}

fn build_bvh_recursive<T: Copy>(
    items: &mut [SpatialEntry<T>],
    start: usize,
    end: usize,
    nodes: &mut Vec<BvhNode<T>>,
) -> usize {
    let slice = &items[start..end];
    let bounds = union_slice_bounds(slice);
    let len = end - start;
    if len <= 4 {
        let idx = nodes.len();
        nodes.push(BvhNode::Leaf { bounds, start, len });
        return idx;
    }

    let extent_x = (bounds.max_x.0 as i64) - (bounds.min_x.0 as i64);
    let extent_y = (bounds.max_y.0 as i64) - (bounds.min_y.0 as i64);
    if extent_x >= extent_y {
        items[start..end].sort_by_key(|e| (e.bounds.min_x.0 as i64) + (e.bounds.max_x.0 as i64));
    } else {
        items[start..end].sort_by_key(|e| (e.bounds.min_y.0 as i64) + (e.bounds.max_y.0 as i64));
    }
    let mid = start + len / 2;
    let left = build_bvh_recursive(items, start, mid, nodes);
    let right = build_bvh_recursive(items, mid, end, nodes);
    let idx = nodes.len();
    nodes.push(BvhNode::Internal {
        bounds,
        left,
        right,
    });
    idx
}

fn union_slice_bounds<T: Copy>(slice: &[SpatialEntry<T>]) -> AabbTwip {
    let mut b = slice[0].bounds;
    for item in &slice[1..] {
        b = aabb_union(b, item.bounds);
    }
    b
}

#[inline]
pub fn aabb_union(a: AabbTwip, b: AabbTwip) -> AabbTwip {
    AabbTwip {
        min_x: Twip(a.min_x.0.min(b.min_x.0)),
        min_y: Twip(a.min_y.0.min(b.min_y.0)),
        max_x: Twip(a.max_x.0.max(b.max_x.0)),
        max_y: Twip(a.max_y.0.max(b.max_y.0)),
    }
}

#[inline]
pub fn aabb_intersects(a: AabbTwip, b: AabbTwip) -> bool {
    a.min_x.0 <= b.max_x.0
        && a.max_x.0 >= b.min_x.0
        && a.min_y.0 <= b.max_y.0
        && a.max_y.0 >= b.min_y.0
}

#[inline]
pub fn aabb_intersection(a: AabbTwip, b: AabbTwip) -> Option<AabbTwip> {
    let min_x = a.min_x.0.max(b.min_x.0);
    let min_y = a.min_y.0.max(b.min_y.0);
    let max_x = a.max_x.0.min(b.max_x.0);
    let max_y = a.max_y.0.min(b.max_y.0);
    if min_x <= max_x && min_y <= max_y {
        Some(AabbTwip {
            min_x: Twip(min_x),
            min_y: Twip(min_y),
            max_x: Twip(max_x),
            max_y: Twip(max_y),
        })
    } else {
        None
    }
}

#[inline]
pub fn aabb_contains_point(b: AabbTwip, p: PointTwip) -> bool {
    p.x.0 >= b.min_x.0 && p.x.0 <= b.max_x.0 && p.y.0 >= b.min_y.0 && p.y.0 <= b.max_y.0
}

#[inline]
pub fn aabb_point_dist_sq(b: AabbTwip, p: PointTwip) -> i64 {
    let dx = if p.x.0 < b.min_x.0 {
        (b.min_x.0 as i64) - (p.x.0 as i64)
    } else if p.x.0 > b.max_x.0 {
        (p.x.0 as i64) - (b.max_x.0 as i64)
    } else {
        0
    };
    let dy = if p.y.0 < b.min_y.0 {
        (b.min_y.0 as i64) - (p.y.0 as i64)
    } else if p.y.0 > b.max_y.0 {
        (p.y.0 as i64) - (b.max_y.0 as i64)
    } else {
        0
    };
    dx * dx + dy * dy
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpanInterval<T: Copy> {
    pub lo: i32,
    pub hi: i32,
    pub value: T,
}

#[derive(Debug, Clone)]
struct IntervalNode<T: Copy> {
    item: SpanInterval<T>,
    max_hi: i32,
    left: Option<usize>,
    right: Option<usize>,
}

#[derive(Debug, Clone)]
pub struct IntervalIndex1D<T: Copy> {
    nodes: Vec<IntervalNode<T>>,
    root: Option<usize>,
}

impl<T: Copy> Default for IntervalIndex1D<T> {
    fn default() -> Self {
        Self {
            nodes: Vec::new(),
            root: None,
        }
    }
}

impl<T: Copy> IntervalIndex1D<T> {
    pub fn build(mut spans: Vec<SpanInterval<T>>) -> Self {
        if spans.is_empty() {
            return Self::default();
        }
        spans.sort_by_key(|s| (s.lo, s.hi));
        let mut nodes = Vec::with_capacity(spans.len());
        let root = build_interval_tree(&spans, &mut nodes);
        Self { nodes, root }
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    pub fn query_stab(&self, pos: i32, out: &mut Vec<SpanInterval<T>>) {
        self.query_overlap(pos, pos, out);
    }

    pub fn query_overlap(&self, lo: i32, hi: i32, out: &mut Vec<SpanInterval<T>>) {
        let root = match self.root {
            Some(r) => r,
            None => return,
        };
        let mut stack = vec![root];
        while let Some(idx) = stack.pop() {
            let n = &self.nodes[idx];
            if n.max_hi < lo {
                continue;
            }
            if let Some(r) = n.right {
                if n.item.lo <= hi {
                    stack.push(r);
                }
            }
            if n.item.lo <= hi && n.item.hi >= lo {
                out.push(n.item);
            }
            if let Some(l) = n.left {
                stack.push(l);
            }
        }
    }

    pub fn compute_free_bands(
        &self,
        band_lo: i32,
        band_hi: i32,
        min_width: i32,
    ) -> Vec<(i32, i32)> {
        if band_hi <= band_lo {
            return Vec::new();
        }
        let mut hits = Vec::new();
        self.query_overlap(band_lo, band_hi, &mut hits);
        if hits.is_empty() {
            return if band_hi - band_lo >= min_width {
                vec![(band_lo, band_hi)]
            } else {
                Vec::new()
            };
        }
        hits.sort_by_key(|s| (s.lo, s.hi));
        let mut free = Vec::new();
        let mut cursor = band_lo;
        for h in hits {
            let h_lo = h.lo.max(band_lo);
            let h_hi = h.hi.min(band_hi);
            if h_lo > cursor && h_lo - cursor >= min_width {
                free.push((cursor, h_lo));
            }
            if h_hi > cursor {
                cursor = h_hi;
            }
        }
        if band_hi > cursor && band_hi - cursor >= min_width {
            free.push((cursor, band_hi));
        }
        free
    }
}

fn build_interval_tree<T: Copy>(
    spans: &[SpanInterval<T>],
    nodes: &mut Vec<IntervalNode<T>>,
) -> Option<usize> {
    if spans.is_empty() {
        return None;
    }
    let mid = spans.len() / 2;
    let left = build_interval_tree(&spans[..mid], nodes);
    let right = build_interval_tree(&spans[mid + 1..], nodes);
    let mut max_hi = spans[mid].hi;
    if let Some(l) = left {
        max_hi = max_hi.max(nodes[l].max_hi);
    }
    if let Some(r) = right {
        max_hi = max_hi.max(nodes[r].max_hi);
    }
    let idx = nodes.len();
    nodes.push(IntervalNode {
        item: spans[mid],
        max_hi,
        left,
        right,
    });
    Some(idx)
}
