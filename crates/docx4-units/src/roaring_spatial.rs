// SPDX-License-Identifier: MIT OR Apache-2.0
//! Roaring-style sparse 64-bit bitset with full set algebra (`and`, `or`, `xor`, `andnot`)
//! and O(log C) hardware-popcnt `rank`/`select`, plus a dynamic/STR-packed 2D R-tree.

use crate::spatial_index::{
    aabb_contains_point, aabb_intersects, aabb_point_dist_sq, aabb_union, SpatialEntry,
};
use crate::{AabbTwip, PointTwip};

/// Sparse 64-bit chunked bitset with cached prefix popcounts for O(log C) `rank` and `select`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RoaringBitset {
    chunks: Vec<(u32, u64)>,
    prefix_pop: Vec<u32>,
    prefix_dirty: bool,
}

impl RoaringBitset {
    /// Creates an empty bitset.
    pub fn new() -> Self {
        Self::default()
    }

    /// Builds a bitset from an iterator of `u32` indices.
    pub fn from_iter_u32<I: IntoIterator<Item = u32>>(iter: I) -> Self {
        let mut s = Self::new();
        for v in iter {
            s.insert(v);
        }
        s.rebuild_prefix();
        s
    }

    /// Inserts bit `idx`, returning `true` if the bit was newly set.
    pub fn insert(&mut self, idx: u32) -> bool {
        let cid = idx >> 6;
        let bit = 1u64 << (idx & 63);
        let changed = match self.chunks.binary_search_by_key(&cid, |&(c, _)| c) {
            Ok(pos) => {
                let prev = self.chunks[pos].1;
                self.chunks[pos].1 |= bit;
                prev != self.chunks[pos].1
            }
            Err(pos) => {
                self.chunks.insert(pos, (cid, bit));
                true
            }
        };
        if changed {
            self.prefix_dirty = true;
        }
        changed
    }

    /// Removes bit `idx`, returning `true` if the bit was present.
    pub fn remove(&mut self, idx: u32) -> bool {
        let cid = idx >> 6;
        let bit = 1u64 << (idx & 63);
        let Ok(pos) = self.chunks.binary_search_by_key(&cid, |&(c, _)| c) else {
            return false;
        };
        if (self.chunks[pos].1 & bit) == 0 {
            return false;
        }
        self.chunks[pos].1 &= !bit;
        if self.chunks[pos].1 == 0 {
            self.chunks.remove(pos);
        }
        self.prefix_dirty = true;
        true
    }

    /// Tests membership of bit `idx` in O(log C).
    pub fn contains(&self, idx: u32) -> bool {
        let cid = idx >> 6;
        let bit = 1u64 << (idx & 63);
        match self.chunks.binary_search_by_key(&cid, |&(c, _)| c) {
            Ok(pos) => (self.chunks[pos].1 & bit) != 0,
            Err(_) => false,
        }
    }

    /// Total number of set bits.
    pub fn cardinality(&self) -> u32 {
        if !self.prefix_dirty {
            return self.prefix_pop.last().copied().unwrap_or(0);
        }
        self.chunks.iter().map(|&(_, w)| w.count_ones()).sum()
    }

    /// Returns `true` if no bits are set.
    pub fn is_empty(&self) -> bool {
        self.chunks.is_empty()
    }

    /// Materializes prefix popcount table so subsequent `rank`/`select` queries run in O(log C).
    pub(crate) fn rebuild_prefix(&mut self) {
        self.prefix_pop.clear();
        self.prefix_pop.reserve(self.chunks.len());
        let mut acc = 0u32;
        for &(_, w) in &self.chunks {
            acc += w.count_ones();
            self.prefix_pop.push(acc);
        }
        self.prefix_dirty = false;
    }

    /// Counts set bits strictly `<= pos` (`rank1(pos)`).
    pub fn rank(&mut self, pos: u32) -> u32 {
        if self.prefix_dirty {
            self.rebuild_prefix();
        }
        let cid = pos >> 6;
        let bit_offset = pos & 63;
        match self.chunks.binary_search_by_key(&cid, |&(c, _)| c) {
            Ok(idx) => {
                let before = if idx == 0 {
                    0
                } else {
                    self.prefix_pop[idx - 1]
                };
                let mask = if bit_offset == 63 {
                    u64::MAX
                } else {
                    (1u64 << (bit_offset + 1)) - 1
                };
                before + (self.chunks[idx].1 & mask).count_ones()
            }
            Err(ins) => {
                if ins == 0 {
                    0
                } else {
                    self.prefix_pop[ins - 1]
                }
            }
        }
    }

    /// Finds the 0-based `k`-th set bit index (`select1(k)`), or `None` if `k >= cardinality()`.
    pub fn select(&mut self, k: u32) -> Option<u32> {
        if self.prefix_dirty {
            self.rebuild_prefix();
        }
        let target = k.checked_add(1)?;
        let pos = self.prefix_pop.partition_point(|&cum| cum < target);
        if pos >= self.chunks.len() {
            return None;
        }
        let before = if pos == 0 {
            0
        } else {
            self.prefix_pop[pos - 1]
        };
        let local_k = k - before;
        let (cid, word) = self.chunks[pos];
        let bit_idx = select_in_u64(word, local_k)?;
        Some((cid << 6) | bit_idx)
    }

    /// Bitwise intersection (`self & other`).
    pub fn bit_and(&self, other: &Self) -> Self {
        let mut out = Vec::with_capacity(self.chunks.len().min(other.chunks.len()));
        let (mut i, mut j) = (0usize, 0usize);
        while i < self.chunks.len() && j < other.chunks.len() {
            let (ca, wa) = self.chunks[i];
            let (cb, wb) = other.chunks[j];
            if ca == cb {
                if (wa & wb) != 0 {
                    out.push((ca, wa & wb));
                }
                i += 1;
                j += 1;
            } else if ca < cb {
                i += 1;
            } else {
                j += 1;
            }
        }
        Self::from_sorted_chunks(out)
    }

    /// Bitwise union (`self | other`).
    pub fn bit_or(&self, other: &Self) -> Self {
        let mut out = Vec::with_capacity(self.chunks.len() + other.chunks.len());
        let (mut i, mut j) = (0usize, 0usize);
        while i < self.chunks.len() && j < other.chunks.len() {
            let (ca, wa) = self.chunks[i];
            let (cb, wb) = other.chunks[j];
            if ca == cb {
                out.push((ca, wa | wb));
                i += 1;
                j += 1;
            } else if ca < cb {
                out.push((ca, wa));
                i += 1;
            } else {
                out.push((cb, wb));
                j += 1;
            }
        }
        out.extend_from_slice(&self.chunks[i..]);
        out.extend_from_slice(&other.chunks[j..]);
        Self::from_sorted_chunks(out)
    }

    /// Bitwise symmetric difference (`self ^ other`).
    pub fn bit_xor(&self, other: &Self) -> Self {
        let mut out = Vec::with_capacity(self.chunks.len() + other.chunks.len());
        let (mut i, mut j) = (0usize, 0usize);
        while i < self.chunks.len() && j < other.chunks.len() {
            let (ca, wa) = self.chunks[i];
            let (cb, wb) = other.chunks[j];
            if ca == cb {
                let w = wa ^ wb;
                if w != 0 {
                    out.push((ca, w));
                }
                i += 1;
                j += 1;
            } else if ca < cb {
                out.push((ca, wa));
                i += 1;
            } else {
                out.push((cb, wb));
                j += 1;
            }
        }
        out.extend_from_slice(&self.chunks[i..]);
        out.extend_from_slice(&other.chunks[j..]);
        Self::from_sorted_chunks(out)
    }

    /// Bitwise set difference (`self & !other`).
    pub fn bit_andnot(&self, other: &Self) -> Self {
        let mut out = Vec::with_capacity(self.chunks.len());
        let mut j = 0usize;
        for &(ca, wa) in &self.chunks {
            while j < other.chunks.len() && other.chunks[j].0 < ca {
                j += 1;
            }
            if j < other.chunks.len() && other.chunks[j].0 == ca {
                let w = wa & !other.chunks[j].1;
                if w != 0 {
                    out.push((ca, w));
                }
            } else {
                out.push((ca, wa));
            }
        }
        Self::from_sorted_chunks(out)
    }

    /// Collects all set bit positions in ascending order.
    pub fn to_vec(&self) -> Vec<u32> {
        let mut out = Vec::with_capacity(self.cardinality() as usize);
        for &(cid, mut w) in &self.chunks {
            let base = cid << 6;
            while w != 0 {
                out.push(base + w.trailing_zeros());
                w &= w - 1;
            }
        }
        out
    }

    fn from_sorted_chunks(chunks: Vec<(u32, u64)>) -> Self {
        let mut s = Self {
            chunks,
            prefix_pop: Vec::new(),
            prefix_dirty: true,
        };
        s.rebuild_prefix();
        s
    }
}

/// Finds the bit position (`0..64`) of the `k`-th set bit in `word`.
pub fn select_in_u64(mut word: u64, mut k: u32) -> Option<u32> {
    if k >= word.count_ones() {
        return None;
    }
    while k > 0 {
        word &= word - 1;
        k -= 1;
    }
    Some(word.trailing_zeros())
}

const RTREE_MAX_ENTRIES: usize = 8;
const RTREE_MIN_ENTRIES: usize = 4;

#[derive(Debug, Clone)]
enum RTreeNode<T: Copy> {
    Leaf(Vec<SpatialEntry<T>>),
    Branch(Vec<(AabbTwip, usize)>),
}

/// Dynamic and STR bulk-loaded 2D R-tree over `AabbTwip` boxes supporting range and k-NN queries.
#[derive(Debug, Clone)]
pub struct RTree2D<T: Copy> {
    nodes: Vec<RTreeNode<T>>,
    root: Option<usize>,
    count: usize,
}

impl<T: Copy> Default for RTree2D<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: Copy> RTree2D<T> {
    /// Creates an empty R-tree.
    pub fn new() -> Self {
        Self {
            nodes: Vec::new(),
            root: None,
            count: 0,
        }
    }

    /// Number of stored spatial entries.
    pub fn len(&self) -> usize {
        self.count
    }

    /// Returns `true` if the R-tree contains no entries.
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// Bulk-loads entries using Sort-Tile-Recursive (STR) packing for tight bounding boxes.
    pub fn bulk_load_str(mut items: Vec<SpatialEntry<T>>) -> Self {
        if items.is_empty() {
            return Self::new();
        }
        let total = items.len();
        let leaf_count = total.div_ceil(RTREE_MAX_ENTRIES);
        let slices = ((leaf_count as f64).sqrt().ceil() as usize).max(1);
        items.sort_by_key(|e| (e.bounds.min_x.0 as i64) + (e.bounds.max_x.0 as i64));
        let slice_cap = slices * RTREE_MAX_ENTRIES;
        for chunk in items.chunks_mut(slice_cap) {
            chunk.sort_by_key(|e| (e.bounds.min_y.0 as i64) + (e.bounds.max_y.0 as i64));
        }
        let mut nodes = Vec::new();
        let mut level: Vec<(AabbTwip, usize)> = Vec::new();
        for chunk in items.chunks(RTREE_MAX_ENTRIES) {
            let b = union_entries(chunk);
            let idx = nodes.len();
            nodes.push(RTreeNode::Leaf(chunk.to_vec()));
            level.push((b, idx));
        }
        let root = pack_upper_levels(&mut nodes, level);
        Self {
            nodes,
            root: Some(root),
            count: total,
        }
    }

    /// Dynamically inserts a single entry with quadratic node splitting on overflow.
    pub fn insert(&mut self, entry: SpatialEntry<T>) {
        self.count += 1;
        let Some(root_idx) = self.root else {
            self.nodes.push(RTreeNode::Leaf(vec![entry]));
            self.root = Some(0);
            return;
        };
        if let Some((left_b, right_b, right_idx)) = self.insert_rec(root_idx, entry) {
            let new_root = self.nodes.len();
            self.nodes.push(RTreeNode::Branch(vec![
                (left_b, root_idx),
                (right_b, right_idx),
            ]));
            self.root = Some(new_root);
        }
    }

    fn insert_rec(
        &mut self,
        node_idx: usize,
        entry: SpatialEntry<T>,
    ) -> Option<(AabbTwip, AabbTwip, usize)> {
        let is_leaf = matches!(self.nodes[node_idx], RTreeNode::Leaf(_));
        if is_leaf {
            if let RTreeNode::Leaf(ref mut items) = self.nodes[node_idx] {
                items.push(entry);
                if items.len() <= RTREE_MAX_ENTRIES {
                    return None;
                }
            }
            return Some(self.split_leaf(node_idx));
        }
        let child_slot = self.choose_subtree(node_idx, entry.bounds);
        let child_idx = match &self.nodes[node_idx] {
            RTreeNode::Branch(children) => children[child_slot].1,
            RTreeNode::Leaf(_) => return None,
        };
        if let Some((lb, rb, r_idx)) = self.insert_rec(child_idx, entry) {
            if let RTreeNode::Branch(ref mut children) = self.nodes[node_idx] {
                children[child_slot].0 = lb;
                children.push((rb, r_idx));
                if children.len() <= RTREE_MAX_ENTRIES {
                    return None;
                }
            }
            return Some(self.split_branch(node_idx));
        }
        if let RTreeNode::Branch(ref mut children) = self.nodes[node_idx] {
            children[child_slot].0 = aabb_union(children[child_slot].0, entry.bounds);
        }
        None
    }

    fn choose_subtree(&self, node_idx: usize, bounds: AabbTwip) -> usize {
        let RTreeNode::Branch(children) = &self.nodes[node_idx] else {
            return 0;
        };
        let mut best_slot = 0usize;
        let mut best_enlarge = i128::MAX;
        let mut best_area = i128::MAX;
        for (i, &(cb, _)) in children.iter().enumerate() {
            let u = aabb_union(cb, bounds);
            let area = cb.area_i64() as i128;
            let enlarge = (u.area_i64() as i128) - area;
            if enlarge < best_enlarge || (enlarge == best_enlarge && area < best_area) {
                best_enlarge = enlarge;
                best_area = area;
                best_slot = i;
            }
        }
        best_slot
    }

    fn split_leaf(&mut self, node_idx: usize) -> (AabbTwip, AabbTwip, usize) {
        let items = match &mut self.nodes[node_idx] {
            RTreeNode::Leaf(v) => std::mem::take(v),
            RTreeNode::Branch(_) => Vec::new(),
        };
        let (left, right) = quadratic_split_items(items, |e| e.bounds);
        let lb = union_entries(&left);
        let rb = union_entries(&right);
        self.nodes[node_idx] = RTreeNode::Leaf(left);
        let right_idx = self.nodes.len();
        self.nodes.push(RTreeNode::Leaf(right));
        (lb, rb, right_idx)
    }

    fn split_branch(&mut self, node_idx: usize) -> (AabbTwip, AabbTwip, usize) {
        let children = match &mut self.nodes[node_idx] {
            RTreeNode::Branch(v) => std::mem::take(v),
            RTreeNode::Leaf(_) => Vec::new(),
        };
        let (left, right) = quadratic_split_items(children, |c| c.0);
        let lb = union_branch(&left);
        let rb = union_branch(&right);
        self.nodes[node_idx] = RTreeNode::Branch(left);
        let right_idx = self.nodes.len();
        self.nodes.push(RTreeNode::Branch(right));
        (lb, rb, right_idx)
    }

    /// Queries all entries whose bounding box intersects `probe`.
    pub fn query_box(&self, probe: AabbTwip, out: &mut Vec<SpatialEntry<T>>) {
        let Some(root) = self.root else { return };
        let mut stack = vec![root];
        while let Some(idx) = stack.pop() {
            match &self.nodes[idx] {
                RTreeNode::Leaf(items) => {
                    for &item in items {
                        if aabb_intersects(item.bounds, probe) {
                            out.push(item);
                        }
                    }
                }
                RTreeNode::Branch(children) => {
                    for &(b, cidx) in children {
                        if aabb_intersects(b, probe) {
                            stack.push(cidx);
                        }
                    }
                }
            }
        }
    }

    /// Queries all entries containing `pt`.
    pub fn query_point(&self, pt: PointTwip, out: &mut Vec<SpatialEntry<T>>) {
        let Some(root) = self.root else { return };
        let mut stack = vec![root];
        while let Some(idx) = stack.pop() {
            match &self.nodes[idx] {
                RTreeNode::Leaf(items) => {
                    for &item in items {
                        if aabb_contains_point(item.bounds, pt) {
                            out.push(item);
                        }
                    }
                }
                RTreeNode::Branch(children) => {
                    for &(b, cidx) in children {
                        if aabb_contains_point(b, pt) {
                            stack.push(cidx);
                        }
                    }
                }
            }
        }
    }

    /// Returns up to `k` nearest entries to `pt`, sorted by ascending squared Twip distance.
    pub fn query_k_nearest(&self, pt: PointTwip, k: usize) -> Vec<(SpatialEntry<T>, i64)> {
        let Some(root) = self.root else {
            return Vec::new();
        };
        if k == 0 {
            return Vec::new();
        }
        let mut best: Vec<(SpatialEntry<T>, i64)> = Vec::with_capacity(k + 1);
        let mut stack = vec![(0i64, root)];
        while let Some((node_d2, idx)) = stack.pop() {
            if best.len() == k && best.last().is_some_and(|&(_, max_d2)| node_d2 > max_d2) {
                continue;
            }
            match &self.nodes[idx] {
                RTreeNode::Leaf(items) => insert_leaf_knn(items, pt, k, &mut best),
                RTreeNode::Branch(children) => push_branch_knn(children, pt, &mut stack),
            }
        }
        best
    }
}

fn insert_leaf_knn<T: Copy>(
    items: &[SpatialEntry<T>],
    pt: PointTwip,
    k: usize,
    best: &mut Vec<(SpatialEntry<T>, i64)>,
) {
    for &item in items {
        let d2 = aabb_point_dist_sq(item.bounds, pt);
        if best.len() < k || best.last().is_none_or(|&(_, max_d2)| d2 < max_d2) {
            let pos = best.partition_point(|&(_, bd2)| bd2 <= d2);
            best.insert(pos, (item, d2));
            if best.len() > k {
                best.pop();
            }
        }
    }
}

fn push_branch_knn(children: &[(AabbTwip, usize)], pt: PointTwip, stack: &mut Vec<(i64, usize)>) {
    let mut ranked: Vec<(i64, usize)> = children
        .iter()
        .map(|&(b, cidx)| (aabb_point_dist_sq(b, pt), cidx))
        .collect();
    ranked.sort_by_key(|&(d, _)| std::cmp::Reverse(d));
    stack.extend(ranked);
}

fn pack_upper_levels<T: Copy>(
    nodes: &mut Vec<RTreeNode<T>>,
    mut level: Vec<(AabbTwip, usize)>,
) -> usize {
    while level.len() > 1 {
        let mut next_level = Vec::new();
        for chunk in level.chunks(RTREE_MAX_ENTRIES) {
            let b = union_branch(chunk);
            let idx = nodes.len();
            nodes.push(RTreeNode::Branch(chunk.to_vec()));
            next_level.push((b, idx));
        }
        level = next_level;
    }
    level[0].1
}

fn union_entries<T: Copy>(items: &[SpatialEntry<T>]) -> AabbTwip {
    let mut b = items[0].bounds;
    for item in &items[1..] {
        b = aabb_union(b, item.bounds);
    }
    b
}

fn union_branch(items: &[(AabbTwip, usize)]) -> AabbTwip {
    let mut b = items[0].0;
    for &(ib, _) in &items[1..] {
        b = aabb_union(b, ib);
    }
    b
}

fn quadratic_split_items<I, F>(mut items: Vec<I>, box_of: F) -> (Vec<I>, Vec<I>)
where
    F: Fn(&I) -> AabbTwip,
{
    let (s1, s2) = pick_quadratic_seeds(&items, &box_of);
    let second = items.remove(s2.max(s1));
    let first = items.remove(s1.min(s2));
    let mut g1 = vec![first];
    let mut g2 = vec![second];
    let mut b1 = box_of(&g1[0]);
    let mut b2 = box_of(&g2[0]);
    while !items.is_empty() {
        let rem = items.len();
        if g1.len() + rem == RTREE_MIN_ENTRIES {
            g1.append(&mut items);
            break;
        }
        if g2.len() + rem == RTREE_MIN_ENTRIES {
            g2.append(&mut items);
            break;
        }
        let pick_idx = pick_next_entry(&items, b1, b2, &box_of);
        let item = items.remove(pick_idx);
        let ib = box_of(&item);
        let e1 = (aabb_union(b1, ib).area_i64() as i128) - (b1.area_i64() as i128);
        let e2 = (aabb_union(b2, ib).area_i64() as i128) - (b2.area_i64() as i128);
        if e1 < e2 || (e1 == e2 && g1.len() <= g2.len()) {
            b1 = aabb_union(b1, ib);
            g1.push(item);
        } else {
            b2 = aabb_union(b2, ib);
            g2.push(item);
        }
    }
    (g1, g2)
}

fn pick_quadratic_seeds<I, F>(items: &[I], box_of: &F) -> (usize, usize)
where
    F: Fn(&I) -> AabbTwip,
{
    let mut best = (0usize, 1usize);
    let mut worst_waste = i128::MIN;
    for (i, item_i) in items.iter().enumerate() {
        let bi = box_of(item_i);
        for (j, item_j) in items.iter().enumerate().skip(i + 1) {
            let bj = box_of(item_j);
            let waste = (aabb_union(bi, bj).area_i64() as i128)
                - (bi.area_i64() as i128)
                - (bj.area_i64() as i128);
            if waste > worst_waste {
                worst_waste = waste;
                best = (i, j);
            }
        }
    }
    best
}

fn pick_next_entry<I, F>(items: &[I], b1: AabbTwip, b2: AabbTwip, box_of: &F) -> usize
where
    F: Fn(&I) -> AabbTwip,
{
    let mut best_idx = 0usize;
    let mut max_diff = -1i128;
    for (idx, item) in items.iter().enumerate() {
        let ib = box_of(item);
        let d1 = (aabb_union(b1, ib).area_i64() as i128) - (b1.area_i64() as i128);
        let d2 = (aabb_union(b2, ib).area_i64() as i128) - (b2.area_i64() as i128);
        let diff = (d1 - d2).abs();
        if diff > max_diff {
            max_diff = diff;
            best_idx = idx;
        }
    }
    best_idx
}
