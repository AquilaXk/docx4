// SPDX-License-Identifier: MIT OR Apache-2.0
//! Cache-friendly linear & Morton Z-order (2D bit-interleaved) glyph alpha atlas
//! with shelf + Morton tile allocation, O(1) HashMap lookup, LRU eviction, and SWAR blitting.

use std::collections::HashMap;

use crate::effects_compositor::blend_over_packed_u32;
use crate::{CachedGlyphMask, RgbaPixmap};

/// Interleaves the lower 16 bits of `n` with zero bits (`x0 -> bit 0, x1 -> bit 2, ...`).
#[inline]
pub const fn part1by1(mut n: u32) -> u32 {
    n &= 0x0000_FFFF;
    n = (n | (n << 8)) & 0x00FF_00FF;
    n = (n | (n << 4)) & 0x0F0F_0F0F;
    n = (n | (n << 2)) & 0x3333_3333;
    n = (n | (n << 1)) & 0x5555_5555;
    n
}

/// Extracts every even bit of `n` back into a contiguous 16-bit integer (inverse of `part1by1`).
#[inline]
pub const fn compact1by1(mut n: u32) -> u32 {
    n &= 0x5555_5555;
    n = (n | (n >> 1)) & 0x3333_3333;
    n = (n | (n >> 2)) & 0x0F0F_0F0F;
    n = (n | (n >> 4)) & 0x00FF_00FF;
    n = (n | (n >> 8)) & 0x0000_FFFF;
    n
}

/// Encodes 2D coordinates `(x, y)` into a 32-bit Morton Z-order code (`x` in even bits, `y` in odd bits).
#[inline]
pub const fn morton_encode_2d(x: u32, y: u32) -> u32 {
    part1by1(x) | (part1by1(y) << 1)
}

/// Decodes a 32-bit Morton Z-order code back into `(x, y)`.
#[inline]
pub const fn morton_decode_2d(code: u32) -> (u32, u32) {
    (compact1by1(code), compact1by1(code >> 1))
}

/// Computes linear byte offset inside a tiled Morton Z-order texture (`tile_shift` = log2(tile_dim)).
#[inline]
pub const fn morton_tiled_offset(x: u32, y: u32, tile_shift: u32, blocks_per_row: u32) -> usize {
    let tile_mask = (1u32 << tile_shift) - 1;
    let bx = x >> tile_shift;
    let by = y >> tile_shift;
    let lx = x & tile_mask;
    let ly = y & tile_mask;
    let block_idx = (by as usize) * (blocks_per_row as usize) + (bx as usize);
    let tile_area = 1usize << (tile_shift * 2);
    block_idx * tile_area + (morton_encode_2d(lx, ly) as usize)
}

/// Backing memory layout strategy for `MortonGlyphAtlas`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AtlasLayoutMode {
    Linear,
    #[default]
    MortonZOrder,
}

/// Unique key identifying a rasterized subpixel glyph mask inside `MortonGlyphAtlas`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AtlasGlyphKey {
    pub font_addr: usize,
    pub font_upem: u16,
    pub font_num_glyphs: u16,
    pub gid: u16,
    pub size_hps: i32,
    pub dpi: u32,
    pub bold: bool,
    pub italic: bool,
    pub subpx_x_quarter: u8,
}

/// Placed glyph entry stored inside the atlas texture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AtlasSlot {
    pub atlas_x: u32,
    pub atlas_y: u32,
    pub width: u32,
    pub height: u32,
    pub offset_x: i32,
    pub offset_y: i32,
    pub last_used_tick: u64,
}

#[derive(Debug, Clone, Copy)]
struct AtlasShelf {
    y: u32,
    height: u32,
    cursor_x: u32,
}

/// Cache telemetry counters exposed by `MortonGlyphAtlas`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GlyphAtlasStats {
    pub hits: usize,
    pub misses: usize,
    pub evictions: usize,
    pub compactions: usize,
    pub used_pixels: usize,
    pub total_pixels: usize,
}

const MORTON_TILE_SHIFT: u32 = 4;
const MORTON_TILE_DIM: u32 = 1 << MORTON_TILE_SHIFT;
const MORTON_4BIT_LUT: [u8; 16] = [
    0x00, 0x01, 0x04, 0x05, 0x10, 0x11, 0x14, 0x15, 0x40, 0x41, 0x44, 0x45, 0x50, 0x51, 0x54, 0x55,
];

/// Single-channel alpha glyph atlas supporting linear and Morton Z-order tiled storage,
/// shelf bin-packing, O(1) lookup, and deterministic LRU eviction.
#[derive(Debug, Clone)]
pub struct MortonGlyphAtlas {
    width: u32,
    height: u32,
    blocks_per_row: u32,
    layout: AtlasLayoutMode,
    max_entries: usize,
    tick: u64,
    alpha_tex: Vec<u8>,
    shelves: Vec<AtlasShelf>,
    next_shelf_y: u32,
    entries: HashMap<AtlasGlyphKey, AtlasSlot>,
    stats: GlyphAtlasStats,
}

impl MortonGlyphAtlas {
    /// Creates a new glyph atlas with dimensions aligned up to multiples of the 16x16 Morton tile.
    pub fn new(width: u32, height: u32, layout: AtlasLayoutMode, max_entries: usize) -> Self {
        let aligned_w = align_up_tile(width.clamp(64, 4096));
        let aligned_h = align_up_tile(height.clamp(64, 4096));
        let blocks_per_row = aligned_w >> MORTON_TILE_SHIFT;
        let total_pixels = (aligned_w as usize) * (aligned_h as usize);
        Self {
            width: aligned_w,
            height: aligned_h,
            blocks_per_row,
            layout,
            max_entries: max_entries.max(32),
            tick: 0,
            alpha_tex: vec![0u8; total_pixels],
            shelves: Vec::with_capacity(64),
            next_shelf_y: 0,
            entries: HashMap::with_capacity(max_entries.min(4096)),
            stats: GlyphAtlasStats {
                total_pixels,
                ..GlyphAtlasStats::default()
            },
        }
    }

    /// Returns atlas pixel dimensions `(width, height)`.
    #[inline]
    pub const fn dims(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Returns the active storage layout (`Linear` or `MortonZOrder`).
    #[inline]
    pub const fn layout_mode(&self) -> AtlasLayoutMode {
        self.layout
    }

    /// Returns current number of cached glyph slots.
    #[inline]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns whether the atlas holds zero glyphs.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Returns a snapshot of hit/miss/eviction/occupancy statistics.
    #[inline]
    pub fn stats(&self) -> GlyphAtlasStats {
        self.stats
    }

    /// Looks up `key` in O(1), refreshing its LRU timestamp on hit.
    pub fn get(&mut self, key: &AtlasGlyphKey) -> Option<AtlasSlot> {
        self.tick = self.tick.wrapping_add(1);
        if let Some(slot) = self.entries.get_mut(key) {
            slot.last_used_tick = self.tick;
            self.stats.hits += 1;
            Some(*slot)
        } else {
            self.stats.misses += 1;
            None
        }
    }

    /// Inserts a rasterized `CachedGlyphMask` into the atlas, evicting LRU slots or resetting shelves if full.
    pub fn insert(&mut self, key: AtlasGlyphKey, mask: &CachedGlyphMask) -> Option<AtlasSlot> {
        self.tick = self.tick.wrapping_add(1);
        if let Some(existing) = self.entries.get_mut(&key) {
            existing.last_used_tick = self.tick;
            return Some(*existing);
        }
        if mask.width == 0 || mask.height == 0 {
            let empty_slot = AtlasSlot {
                atlas_x: 0,
                atlas_y: 0,
                width: 0,
                height: 0,
                offset_x: mask.offset_x,
                offset_y: mask.offset_y,
                last_used_tick: self.tick,
            };
            self.entries.insert(key, empty_slot);
            return Some(empty_slot);
        }
        if mask.width + 2 > self.width || mask.height + 2 > self.height {
            return None;
        }
        if self.entries.len() >= self.max_entries {
            self.evict_oldest_quarter();
        }
        let alloc = self
            .allocate_shelf_rect(mask.width + 1, mask.height + 1)
            .or_else(|| {
                self.reset_storage_for_compaction();
                self.allocate_shelf_rect(mask.width + 1, mask.height + 1)
            })?;

        self.write_mask_pixels(alloc.0, alloc.1, mask.width, mask.height, &mask.alpha);
        let slot = AtlasSlot {
            atlas_x: alloc.0,
            atlas_y: alloc.1,
            width: mask.width,
            height: mask.height,
            offset_x: mask.offset_x,
            offset_y: mask.offset_y,
            last_used_tick: self.tick,
        };
        self.stats.used_pixels += (mask.width as usize) * (mask.height as usize);
        self.entries.insert(key, slot);
        Some(slot)
    }

    /// Reads a single alpha texel from `(x, y)` respecting the active Linear / Morton Z-order layout.
    #[inline]
    pub(crate) fn read_alpha_texel(&self, x: u32, y: u32) -> u8 {
        if x >= self.width || y >= self.height {
            return 0;
        }
        let idx = self.texel_index(x, y);
        self.alpha_tex.get(idx).copied().unwrap_or(0)
    }

    /// Extracts an unpacked row-major alpha buffer for `slot` (useful for verification and fallback).
    pub fn extract_slot_alpha(&self, slot: AtlasSlot) -> Vec<u8> {
        let mut out = vec![0u8; (slot.width as usize) * (slot.height as usize)];
        for dy in 0..slot.height {
            let row = (dy as usize) * (slot.width as usize);
            for dx in 0..slot.width {
                out[row + (dx as usize)] =
                    self.read_alpha_texel(slot.atlas_x + dx, slot.atlas_y + dy);
            }
        }
        out
    }

    /// Blits a cached atlas `slot` directly onto `pixmap` at `(dst_x, dst_y)` using SWAR `u32` blending.
    pub(crate) fn blit_slot_to_pixmap(
        &self,
        pixmap: &mut RgbaPixmap,
        slot: AtlasSlot,
        dst_x: i32,
        dst_y: i32,
        rgb: [u8; 3],
    ) {
        if slot.width == 0 || slot.height == 0 {
            return;
        }
        let pix_w = pixmap.width as i32;
        let pix_h = pixmap.height as i32;
        let base_rgb = (rgb[0] as u32) | ((rgb[1] as u32) << 8) | ((rgb[2] as u32) << 16);

        for sy in 0..slot.height as i32 {
            let py = dst_y + sy;
            if py < 0 || py >= pix_h {
                continue;
            }
            let ay = slot.atlas_y + (sy as u32);
            let dst_row = (py as usize) * (pixmap.width as usize);
            for sx in 0..slot.width as i32 {
                let px = dst_x + sx;
                if px < 0 || px >= pix_w {
                    continue;
                }
                let alpha = self.read_alpha_texel(slot.atlas_x + (sx as u32), ay);
                if alpha == 0 {
                    continue;
                }
                let off = (dst_row + (px as usize)) * 4;
                let dst_px = u32::from_le_bytes([
                    pixmap.pixels[off],
                    pixmap.pixels[off + 1],
                    pixmap.pixels[off + 2],
                    pixmap.pixels[off + 3],
                ]);
                let src_px = base_rgb | ((alpha as u32) << 24);
                let out_px = blend_over_packed_u32(dst_px, src_px).to_le_bytes();
                pixmap.pixels[off..off + 4].copy_from_slice(&out_px);
            }
        }
    }

    #[inline]
    fn texel_index(&self, x: u32, y: u32) -> usize {
        match self.layout {
            AtlasLayoutMode::Linear => (y as usize) * (self.width as usize) + (x as usize),
            AtlasLayoutMode::MortonZOrder => {
                let bx = (x >> MORTON_TILE_SHIFT) as usize;
                let by = (y >> MORTON_TILE_SHIFT) as usize;
                let lx = MORTON_4BIT_LUT[(x & 15) as usize] as usize;
                let ly = (MORTON_4BIT_LUT[(y & 15) as usize] as usize) << 1;
                ((by * (self.blocks_per_row as usize) + bx) << 8) | lx | ly
            }
        }
    }

    fn write_mask_pixels(&mut self, ax: u32, ay: u32, w: u32, h: u32, alpha: &[u8]) {
        let max_w = (w as usize).min((self.width as usize).saturating_sub(ax as usize));
        let max_h = (h as usize).min((self.height as usize).saturating_sub(ay as usize));
        if max_w == 0 || max_h == 0 {
            return;
        }
        let src_stride = w as usize;
        match self.layout {
            AtlasLayoutMode::Linear => {
                let dst_stride = self.width as usize;
                for dy in 0..max_h {
                    let src_start = dy * src_stride;
                    let src_end = (src_start + max_w).min(alpha.len());
                    if src_start >= src_end {
                        break;
                    }
                    let copy_len = src_end - src_start;
                    let dst_start = ((ay as usize) + dy) * dst_stride + (ax as usize);
                    if let Some(dst_row) = self.alpha_tex.get_mut(dst_start..dst_start + copy_len) {
                        dst_row.copy_from_slice(&alpha[src_start..src_end]);
                    }
                }
            }
            AtlasLayoutMode::MortonZOrder => {
                let blocks_per_row = self.blocks_per_row as usize;
                let ax_u = ax as usize;
                let mut x_tile_offsets = [0usize; 64];
                let use_stack_x = max_w <= x_tile_offsets.len();
                if use_stack_x {
                    for (dx, slot) in x_tile_offsets.iter_mut().take(max_w).enumerate() {
                        let x = ax_u + dx;
                        *slot =
                            ((x >> MORTON_TILE_SHIFT) << 8) | (MORTON_4BIT_LUT[x & 15] as usize);
                    }
                }
                for dy in 0..max_h {
                    let src_start = dy * src_stride;
                    let src_end = (src_start + max_w).min(alpha.len());
                    if src_start >= src_end {
                        break;
                    }
                    let y = (ay as usize) + dy;
                    let row_base = ((y >> MORTON_TILE_SHIFT) * blocks_per_row) << 8;
                    let ly = (MORTON_4BIT_LUT[y & 15] as usize) << 1;
                    let y_off = row_base | ly;
                    let src_row = &alpha[src_start..src_end];
                    if use_stack_x {
                        for (&a, &x_off) in src_row.iter().zip(x_tile_offsets.iter()) {
                            let idx = y_off + x_off;
                            if let Some(cell) = self.alpha_tex.get_mut(idx) {
                                *cell = a;
                            }
                        }
                    } else {
                        for (dx, &a) in src_row.iter().enumerate() {
                            let x = ax_u + dx;
                            let idx = y_off
                                + (((x >> MORTON_TILE_SHIFT) << 8)
                                    | (MORTON_4BIT_LUT[x & 15] as usize));
                            if let Some(cell) = self.alpha_tex.get_mut(idx) {
                                *cell = a;
                            }
                        }
                    }
                }
            }
        }
    }

    fn allocate_shelf_rect(&mut self, req_w: u32, req_h: u32) -> Option<(u32, u32)> {
        let mut best_idx: Option<usize> = None;
        let mut best_waste = u32::MAX;
        for (i, shelf) in self.shelves.iter().enumerate() {
            if shelf.height >= req_h && shelf.cursor_x + req_w <= self.width {
                let waste = shelf.height - req_h;
                if waste <= (req_h / 2).max(8) && waste < best_waste {
                    best_waste = waste;
                    best_idx = Some(i);
                }
            }
        }
        if let Some(idx) = best_idx {
            let shelf = &mut self.shelves[idx];
            let x = shelf.cursor_x;
            let y = shelf.y;
            shelf.cursor_x += req_w;
            return Some((x, y));
        }

        let shelf_h = if self.layout == AtlasLayoutMode::MortonZOrder {
            req_h.div_ceil(4) * 4
        } else {
            req_h
        };
        if self.next_shelf_y + shelf_h > self.height {
            return None;
        }
        let y = self.next_shelf_y;
        self.next_shelf_y += shelf_h;
        self.shelves.push(AtlasShelf {
            y,
            height: shelf_h,
            cursor_x: req_w,
        });
        Some((0, y))
    }

    fn evict_oldest_quarter(&mut self) {
        let target_evict = (self.entries.len() / 4).max(1);
        let mut by_age: Vec<(u64, AtlasGlyphKey)> = self
            .entries
            .iter()
            .map(|(&k, s)| (s.last_used_tick, k))
            .collect();
        by_age.sort_unstable_by_key(|&(t, _)| t);
        for &(_, key) in by_age.iter().take(target_evict) {
            if let Some(removed) = self.entries.remove(&key) {
                let area = (removed.width as usize) * (removed.height as usize);
                self.stats.used_pixels = self.stats.used_pixels.saturating_sub(area);
                self.stats.evictions += 1;
            }
        }
    }

    fn reset_storage_for_compaction(&mut self) {
        let evicted = self.entries.len();
        self.entries.clear();
        self.shelves.clear();
        self.next_shelf_y = 0;
        self.alpha_tex.fill(0);
        self.stats.used_pixels = 0;
        self.stats.evictions += evicted;
        self.stats.compactions += 1;
    }
}

#[inline]
const fn align_up_tile(v: u32) -> u32 {
    (v + MORTON_TILE_DIM - 1) & !(MORTON_TILE_DIM - 1)
}
