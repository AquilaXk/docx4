// SPDX-License-Identifier: MIT OR Apache-2.0
//! 64-bit dirty-tile bitboard (`DirtyTileBitboard`) for O(1) tile invalidation and
//! `trailing_zeros()`/`count_ones()` bitboard traversal, plus obstacle-aware hit-probe
//! callout placement solver for `render_page_with_overlay`.

use docx4_layout::{DrawCmd, PageDisplayList};

/// Axis-aligned integer pixel rectangle `[x0, x1) x [y0, y1)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PixelRect {
    pub x0: i32,
    pub y0: i32,
    pub x1: i32,
    pub y1: i32,
}

impl PixelRect {
    /// Creates a pixel rectangle from origin `(x, y)` and size `(w, h)`.
    #[inline]
    pub const fn from_xywh(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self {
            x0: x,
            y0: y,
            x1: x + w,
            y1: y + h,
        }
    }

    /// Returns rectangle width clamped to non-negative.
    #[inline]
    pub fn width(self) -> i32 {
        (self.x1 - self.x0).max(0)
    }

    /// Returns rectangle height clamped to non-negative.
    #[inline]
    pub fn height(self) -> i32 {
        (self.y1 - self.y0).max(0)
    }

    /// Returns the intersection area in square pixels (`0` if disjoint).
    #[inline]
    pub fn overlap_area(self, other: Self) -> i64 {
        let ox = (self.x1.min(other.x1) - self.x0.max(other.x0)).max(0) as i64;
        let oy = (self.y1.min(other.y1) - self.y0.max(other.y0)).max(0) as i64;
        ox * oy
    }

    /// Returns an inflated copy expanded by `pad` pixels on all four sides.
    #[inline]
    pub const fn inflate(self, pad: i32) -> Self {
        Self {
            x0: self.x0 - pad,
            y0: self.y0 - pad,
            x1: self.x1 + pad,
            y1: self.y1 + pad,
        }
    }
}

/// 64-bit word-packed dirty-tile bitboard covering a 2D pixel surface partitioned into fixed tiles.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirtyTileBitboard {
    page_width_px: u32,
    page_height_px: u32,
    tile_size_px: u32,
    tiles_x: u32,
    tiles_y: u32,
    total_tiles: usize,
    words: Vec<u64>,
}

impl DirtyTileBitboard {
    /// Constructs a clean bitboard covering `page_width_px x page_height_px` with `tile_size_px` tiles.
    pub fn new(page_width_px: u32, page_height_px: u32, tile_size_px: u32) -> Self {
        let ts = tile_size_px.clamp(8, 512);
        let pw = page_width_px.max(1);
        let ph = page_height_px.max(1);
        let tiles_x = pw.div_ceil(ts);
        let tiles_y = ph.div_ceil(ts);
        let total_tiles = (tiles_x as usize).saturating_mul(tiles_y as usize);
        let num_words = total_tiles.div_ceil(64);
        Self {
            page_width_px: pw,
            page_height_px: ph,
            tile_size_px: ts,
            tiles_x,
            tiles_y,
            total_tiles,
            words: vec![0u64; num_words],
        }
    }

    /// Returns grid dimensions `(tiles_x, tiles_y)`.
    #[inline]
    pub const fn grid_dims(&self) -> (u32, u32) {
        (self.tiles_x, self.tiles_y)
    }

    /// Returns tile edge length in pixels.
    #[inline]
    pub const fn tile_size_px(&self) -> u32 {
        self.tile_size_px
    }

    /// Returns page dimensions `(width_px, height_px)`.
    #[inline]
    pub const fn page_dims(&self) -> (u32, u32) {
        (self.page_width_px, self.page_height_px)
    }

    /// Marks tile `(tx, ty)` dirty.
    #[inline]
    pub fn mark_tile(&mut self, tx: u32, ty: u32) {
        if tx >= self.tiles_x || ty >= self.tiles_y {
            return;
        }
        let idx = (ty as usize) * (self.tiles_x as usize) + (tx as usize);
        if let Some(w) = self.words.get_mut(idx >> 6) {
            *w |= 1u64 << (idx & 63);
        }
    }

    /// Clears the dirty bit of tile `(tx, ty)`.
    #[inline]
    pub fn clear_tile(&mut self, tx: u32, ty: u32) {
        if tx >= self.tiles_x || ty >= self.tiles_y {
            return;
        }
        let idx = (ty as usize) * (self.tiles_x as usize) + (tx as usize);
        if let Some(w) = self.words.get_mut(idx >> 6) {
            *w &= !(1u64 << (idx & 63));
        }
    }

    /// Tests whether tile `(tx, ty)` is currently marked dirty.
    #[inline]
    pub fn is_dirty(&self, tx: u32, ty: u32) -> bool {
        if tx >= self.tiles_x || ty >= self.tiles_y {
            return false;
        }
        let idx = (ty as usize) * (self.tiles_x as usize) + (tx as usize);
        self.words
            .get(idx >> 6)
            .map(|&w| ((w >> (idx & 63)) & 1) != 0)
            .unwrap_or(false)
    }

    /// Marks every tile overlapping the pixel rectangle `(x0, y0, w, h)` dirty using word-level bitmasks.
    pub fn mark_dirty_rect(&mut self, x0: i32, y0: i32, w: i32, h: i32) {
        if w <= 0 || h <= 0 {
            return;
        }
        let cx0 = x0.max(0).min(self.page_width_px as i32) as u32;
        let cy0 = y0.max(0).min(self.page_height_px as i32) as u32;
        let cx1 = (x0.saturating_add(w)).max(0).min(self.page_width_px as i32) as u32;
        let cy1 = (y0.saturating_add(h))
            .max(0)
            .min(self.page_height_px as i32) as u32;
        if cx0 >= cx1 || cy0 >= cy1 {
            return;
        }
        let tx0 = cx0 / self.tile_size_px;
        let ty0 = cy0 / self.tile_size_px;
        let tx1 = (cx1 - 1) / self.tile_size_px;
        let ty1 = (cy1 - 1) / self.tile_size_px;
        for ty in ty0..=ty1.min(self.tiles_y - 1) {
            let row_base = (ty as usize) * (self.tiles_x as usize);
            self.set_bit_range(
                row_base + (tx0 as usize),
                row_base + (tx1.min(self.tiles_x - 1) as usize),
            );
        }
    }

    fn set_bit_range(&mut self, start_idx: usize, end_idx_incl: usize) {
        let mut cur = start_idx;
        while cur <= end_idx_incl {
            let word_i = cur >> 6;
            let bit_lo = cur & 63;
            let word_end = ((word_i + 1) << 6) - 1;
            let seg_end = end_idx_incl.min(word_end);
            let count = (seg_end - cur + 1) as u32;
            let mask = if count >= 64 {
                u64::MAX
            } else {
                ((1u64 << count) - 1) << bit_lo
            };
            if let Some(w) = self.words.get_mut(word_i) {
                *w |= mask;
            }
            cur = seg_end + 1;
        }
    }

    /// Marks every valid tile in the grid dirty.
    pub fn mark_all(&mut self) {
        if self.total_tiles == 0 {
            return;
        }
        self.set_bit_range(0, self.total_tiles - 1);
    }

    /// Clears all dirty bits across the entire page.
    pub fn clear_all(&mut self) {
        self.words.fill(0);
    }

    /// Returns total number of dirty tiles via hardware-accelerated `u64::count_ones()`.
    pub fn dirty_count(&self) -> u32 {
        self.words.iter().map(|w| w.count_ones()).sum()
    }

    /// Returns `true` when zero tiles are dirty.
    pub fn is_empty(&self) -> bool {
        self.words.iter().all(|&w| w == 0)
    }

    /// Finds the next dirty tile at or after flat index `from_index` using `u64::trailing_zeros()`.
    pub fn next_dirty_tile(&self, from_index: usize) -> Option<(usize, u32, u32)> {
        if from_index >= self.total_tiles {
            return None;
        }
        let mut word_i = from_index >> 6;
        let bit_skip = from_index & 63;
        while word_i < self.words.len() {
            let mut w = self.words[word_i];
            if word_i == (from_index >> 6) && bit_skip > 0 {
                w &= u64::MAX << bit_skip;
            }
            if w != 0 {
                let tz = w.trailing_zeros() as usize;
                let flat = (word_i << 6) + tz;
                if flat < self.total_tiles {
                    let tx = (flat % (self.tiles_x as usize)) as u32;
                    let ty = (flat / (self.tiles_x as usize)) as u32;
                    return Some((flat, tx, ty));
                }
            }
            word_i += 1;
        }
        None
    }

    /// Returns an iterator over all dirty `(tx, ty)` coordinates via bitboard `w &= w - 1` traversal.
    pub fn iter_dirty_tiles(&self) -> DirtyTileIter<'_> {
        DirtyTileIter {
            board: self,
            word_idx: 0,
            cur_word: self.words.first().copied().unwrap_or(0),
        }
    }

    /// Returns the clipped pixel bounds `(x0, y0, w, h)` of tile `(tx, ty)`.
    pub fn tile_pixel_bounds(&self, tx: u32, ty: u32) -> (u32, u32, u32, u32) {
        let x0 = tx.saturating_mul(self.tile_size_px).min(self.page_width_px);
        let y0 = ty
            .saturating_mul(self.tile_size_px)
            .min(self.page_height_px);
        let x1 = x0.saturating_add(self.tile_size_px).min(self.page_width_px);
        let y1 = y0
            .saturating_add(self.tile_size_px)
            .min(self.page_height_px);
        (x0, y0, x1 - x0, y1 - y0)
    }

    /// Unions `other` into `self` with word-wise bitwise OR (`|=`).
    pub fn union_with(&mut self, other: &Self) {
        if self.words.len() == other.words.len() {
            for (dst, &src) in self.words.iter_mut().zip(other.words.iter()) {
                *dst |= src;
            }
        }
    }

    /// Intersects `self` with `other` using word-wise bitwise AND (`&=`).
    pub fn intersect_with(&mut self, other: &Self) {
        if self.words.len() == other.words.len() {
            for (dst, &src) in self.words.iter_mut().zip(other.words.iter()) {
                *dst &= src;
            }
        }
    }

    /// Coalesces contiguous dirty tile rows into merged horizontal pixel bands `(y0, height)`.
    pub fn coalesced_dirty_bands(&self) -> Vec<(u32, u32)> {
        let mut bands: Vec<(u32, u32)> = Vec::new();
        let mut open_band: Option<(u32, u32)> = None;
        for ty in 0..self.tiles_y {
            let row_has_dirty = self.row_has_any_dirty(ty);
            if row_has_dirty {
                let y0 = ty * self.tile_size_px;
                let y1 = (y0 + self.tile_size_px).min(self.page_height_px);
                match open_band {
                    Some((_, ref mut end_y)) => *end_y = y1,
                    None => open_band = Some((y0, y1)),
                }
            } else if let Some((sy, ey)) = open_band.take() {
                bands.push((sy, ey - sy));
            }
        }
        if let Some((sy, ey)) = open_band {
            bands.push((sy, ey - sy));
        }
        bands
    }

    /// Coalesces horizontally contiguous dirty tiles on each row into minimal pixel rectangles.
    pub(crate) fn coalesced_dirty_rects(&self) -> Vec<PixelRect> {
        let mut rects = Vec::new();
        for ty in 0..self.tiles_y {
            let y0 = (ty * self.tile_size_px) as i32;
            let y1 = ((ty + 1) * self.tile_size_px).min(self.page_height_px) as i32;
            let mut run_start: Option<u32> = None;
            for tx in 0..self.tiles_x {
                if self.is_dirty(tx, ty) {
                    if run_start.is_none() {
                        run_start = Some(tx);
                    }
                } else if let Some(sx) = run_start.take() {
                    let x0 = (sx * self.tile_size_px) as i32;
                    let x1 = (tx * self.tile_size_px).min(self.page_width_px) as i32;
                    rects.push(PixelRect { x0, y0, x1, y1 });
                }
            }
            if let Some(sx) = run_start {
                let x0 = (sx * self.tile_size_px) as i32;
                let x1 = self.page_width_px as i32;
                rects.push(PixelRect { x0, y0, x1, y1 });
            }
        }
        rects
    }

    fn row_has_any_dirty(&self, ty: u32) -> bool {
        let start = (ty as usize) * (self.tiles_x as usize);
        let end = start + (self.tiles_x as usize);
        match self.next_dirty_tile(start) {
            Some((flat, _, _)) => flat < end,
            None => false,
        }
    }
}

/// Zero-allocation bitboard iterator yielding dirty `(tx, ty)` tile coordinates.
pub struct DirtyTileIter<'a> {
    board: &'a DirtyTileBitboard,
    word_idx: usize,
    cur_word: u64,
}

impl<'a> Iterator for DirtyTileIter<'a> {
    type Item = (u32, u32);

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        while self.cur_word == 0 {
            self.word_idx += 1;
            if self.word_idx >= self.board.words.len() {
                return None;
            }
            self.cur_word = self.board.words[self.word_idx];
        }
        let tz = self.cur_word.trailing_zeros() as usize;
        self.cur_word &= self.cur_word - 1;
        let flat = (self.word_idx << 6) + tz;
        if flat >= self.board.total_tiles {
            return None;
        }
        let tx = (flat % (self.board.tiles_x as usize)) as u32;
        let ty = (flat / (self.board.tiles_x as usize)) as u32;
        Some((tx, ty))
    }
}

/// Solved non-overlapping callout box and elbow leader waypoints for a single hit-probe overlay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalloutPlacement {
    pub pill_rect: PixelRect,
    pub leader_points: Vec<(i32, i32)>,
}

/// Collects pixel-space obstacle AABBs from page display commands (text, SmartArt shapes, charts, tables).
pub fn collect_page_obstacle_rects(
    page: &PageDisplayList,
    dpi: u32,
    page_w: i32,
    page_h: i32,
) -> Vec<PixelRect> {
    let page_area = (page_w as i64).saturating_mul(page_h as i64);
    let max_obstacle_area = (page_area * 70) / 100;
    let mut rects = Vec::with_capacity(page.commands.len());

    for cmd in &page.commands {
        if let Some(r) = command_pixel_aabb(cmd, dpi) {
            let area = (r.width() as i64).saturating_mul(r.height() as i64);
            if area > 4 && area < max_obstacle_area {
                rects.push(r);
            }
        }
    }
    rects
}

fn command_pixel_aabb(cmd: &DrawCmd, dpi: u32) -> Option<PixelRect> {
    match cmd {
        DrawCmd::FillRect { x, y, w, h, .. }
        | DrawCmd::StrokeRect { x, y, w, h, .. }
        | DrawCmd::FillRoundedRect { x, y, w, h, .. }
        | DrawCmd::DrawImage { x, y, w, h, .. } => {
            let x0 = x.to_px_i32(dpi);
            let y0 = y.to_px_i32(dpi);
            let pw = (((x.0 + w.0) * (dpi as i32) + 720) / 1440 - x0).max(1);
            let ph = (((y.0 + h.0) * (dpi as i32) + 720) / 1440 - y0).max(1);
            Some(PixelRect::from_xywh(x0, y0, pw, ph))
        }
        DrawCmd::DrawGlyphCluster {
            x,
            baseline_y,
            size_hps,
            text,
            ..
        } => {
            if text.trim().is_empty() {
                return None;
            }
            let x0 = x.to_px_f64(dpi as f64).floor() as i32;
            let by = baseline_y.to_px_f64(dpi as f64).floor() as i32;
            let em_px = (((size_hps.0 as f64) * 0.5) * (dpi as f64) / 72.0).max(8.0);
            let char_cnt = text.chars().count().max(1) as f64;
            let est_w = (char_cnt * em_px * 0.58).ceil() as i32;
            let asc = (em_px * 0.85).ceil() as i32;
            let desc = (em_px * 0.25).ceil() as i32;
            Some(PixelRect {
                x0,
                y0: by - asc,
                x1: x0 + est_w.max(8),
                y1: by + desc,
            })
        }
        DrawCmd::FillPolygon { points, .. } | DrawCmd::StrokePolyline { points, .. } => {
            if points.is_empty() {
                return None;
            }
            let mut min_x = i32::MAX;
            let mut min_y = i32::MAX;
            let mut max_x = i32::MIN;
            let mut max_y = i32::MIN;
            for pt in points {
                let px = pt.x.to_px_i32(dpi);
                let py = pt.y.to_px_i32(dpi);
                min_x = min_x.min(px);
                min_y = min_y.min(py);
                max_x = max_x.max(px);
                max_y = max_y.max(py);
            }
            Some(PixelRect {
                x0: min_x,
                y0: min_y,
                x1: max_x.max(min_x + 1),
                y1: max_y.max(min_y + 1),
            })
        }
        DrawCmd::DrawLine { .. } => None,
    }
}

/// Solves non-overlapping callout pill positions and clean orthogonal elbow leaders
/// for `probes` (`(px, py, pill_w, pill_h)`) avoiding `obstacles` and each other.
pub fn solve_hit_probe_callouts(
    probes: &[(i32, i32, i32, i32)],
    obstacles: &[PixelRect],
    page_w: i32,
    page_h: i32,
) -> Vec<CalloutPlacement> {
    let mut placed_pills: Vec<PixelRect> = Vec::with_capacity(probes.len());
    let probe_targets: Vec<PixelRect> = probes
        .iter()
        .map(|&(px, py, _, _)| PixelRect::from_xywh(px - 10, py - 10, 20, 20))
        .collect();

    let mut placements = Vec::with_capacity(probes.len());
    for &(px, py, pill_w, pill_h) in probes {
        let candidates = generate_callout_candidates(px, py, pill_w, pill_h, page_w, page_h);
        let mut best_rect = candidates[0];
        let mut best_cost = i64::MAX;

        for cand in candidates {
            let cost =
                score_callout_candidate(cand, px, py, obstacles, &probe_targets, &placed_pills);
            if cost < best_cost {
                best_cost = cost;
                best_rect = cand;
            }
        }
        placed_pills.push(best_rect);
        let leader_points = build_elbow_leader(px, py, best_rect);
        placements.push(CalloutPlacement {
            pill_rect: best_rect,
            leader_points,
        });
    }
    placements
}

fn generate_callout_candidates(
    px: i32,
    py: i32,
    pill_w: i32,
    pill_h: i32,
    page_w: i32,
    page_h: i32,
) -> Vec<PixelRect> {
    let max_x = (page_w - pill_w - 6).max(6);
    let max_y = (page_h - pill_h - 6).max(6);
    let clamp_rect =
        |x: i32, y: i32| PixelRect::from_xywh(x.clamp(6, max_x), y.clamp(6, max_y), pill_w, pill_h);

    let mut cands = Vec::with_capacity(48);
    let y_shifts = [0, -28, 28, -56, 56, -88, 88, -124, 124];
    for &dy in &y_shifts {
        cands.push(clamp_rect(max_x, py - pill_h / 2 + dy));
        cands.push(clamp_rect(6, py - pill_h / 2 + dy));
    }
    for &dy in &[-40, 26, -70, 56, -104, 90] {
        cands.push(clamp_rect(px - pill_w / 2, py + dy));
        cands.push(clamp_rect(px + 20, py + dy));
        cands.push(clamp_rect(px - pill_w - 20, py + dy));
    }
    for &tx in &[8, (page_w - pill_w) / 2, max_x] {
        cands.push(clamp_rect(tx, 10));
        cands.push(clamp_rect(tx, max_y));
    }
    cands
}

fn score_callout_candidate(
    cand: PixelRect,
    px: i32,
    py: i32,
    obstacles: &[PixelRect],
    probe_targets: &[PixelRect],
    placed_pills: &[PixelRect],
) -> i64 {
    let padded = cand.inflate(4);
    let mut cost = 0i64;
    for &p in placed_pills {
        let ov = padded.overlap_area(p);
        if ov > 0 {
            cost = cost.saturating_add(50_000_000 + ov * 1000);
        }
    }
    for &t in probe_targets {
        let ov = padded.overlap_area(t);
        if ov > 0 {
            cost = cost.saturating_add(5_000_000 + ov * 500);
        }
    }
    for &ob in obstacles {
        let ov = cand.inflate(2).overlap_area(ob);
        if ov > 0 {
            cost = cost.saturating_add(100_000 + ov * 80);
        }
    }
    let cx = (cand.x0 + cand.x1) / 2;
    let cy = (cand.y0 + cand.y1) / 2;
    let dist = ((cx - px).abs() as i64) + (((cy - py).abs() as i64) * 3) / 2;
    cost.saturating_add(dist)
}

fn build_elbow_leader(px: i32, py: i32, pill: PixelRect) -> Vec<(i32, i32)> {
    let pill_cy = (pill.y0 + pill.y1) / 2;
    if pill.x0 >= px + 10 {
        let attach_x = pill.x0;
        let jog_x = (px + 12).min(attach_x - 8).max(px + 6);
        vec![
            (px + 6, py),
            (jog_x, py),
            (jog_x, pill_cy),
            (attach_x, pill_cy),
        ]
    } else if pill.x1 <= px - 10 {
        let attach_x = pill.x1;
        let jog_x = (px - 12).max(attach_x + 8).min(px - 6);
        vec![
            (px - 6, py),
            (jog_x, py),
            (jog_x, pill_cy),
            (attach_x, pill_cy),
        ]
    } else {
        let pill_cx = ((pill.x0 + pill.x1) / 2).clamp(pill.x0 + 8, pill.x1 - 8);
        let attach_y = if pill.y1 <= py { pill.y1 } else { pill.y0 };
        let start_y = if pill.y1 <= py { py - 6 } else { py + 6 };
        let mid_y = (start_y + attach_y) / 2;
        vec![
            (px, start_y),
            (px, mid_y),
            (pill_cx, mid_y),
            (pill_cx, attach_y),
        ]
    }
}
