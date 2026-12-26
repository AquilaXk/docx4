// SPDX-License-Identifier: MIT OR Apache-2.0
//! Pure-Rust 1:1 pixel-accurate `PageDisplayList` rasterizer and native PNG encoder.
//! Uses 4x vertical sub-scanline + continuous analytical horizontal coverage non-zero winding
//! rasterization over `docx4-ttf` TrueType/CFF outlines, subpixel glyph alpha caching,
//! `docx4-image` resampled RGBA image blitting, and anti-aliased rounded callout rendering.

#![forbid(unsafe_code)]

mod blur_effects;
pub mod dirty_bitboard;
pub mod effects_compositor;
pub mod glyph_atlas;
mod gradients;
mod path_rasterizer;
mod render_diff;
mod svg_export;
pub mod tile_pool;

/// Typed error returned by page rasterization, metafile painting, and PNG encoding.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum RenderError {
    Raster(String),
}

impl RenderError {
    pub fn as_str(&self) -> &str {
        match self {
            Self::Raster(s) => s.as_str(),
        }
    }

    pub fn contains(&self, pat: &str) -> bool {
        self.as_str().contains(pat)
    }
}

impl std::fmt::Display for RenderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

impl std::error::Error for RenderError {}

impl From<String> for RenderError {
    fn from(s: String) -> Self {
        Self::Raster(s)
    }
}

impl From<&str> for RenderError {
    fn from(s: &str) -> Self {
        Self::Raster(s.to_string())
    }
}

impl From<docx4_opc::FlateError> for RenderError {
    fn from(e: docx4_opc::FlateError) -> Self {
        Self::Raster(e.to_string())
    }
}

impl From<RenderError> for String {
    fn from(e: RenderError) -> Self {
        e.to_string()
    }
}

pub use blur_effects::{
    apply_drop_shadow, apply_inner_shadow, apply_outer_glow, apply_soft_edges,
    apply_vertical_reflection, box_blur_3pass_alpha, box_blur_3pass_rgba, gaussian_blur_alpha,
    gaussian_blur_rgba, DropShadowSpec, InnerShadowSpec, OuterGlowSpec, ReflectionSpec,
    SoftEdgeSpec,
};
pub use dirty_bitboard::{
    collect_page_obstacle_rects, solve_hit_probe_callouts, CalloutPlacement, DirtyTileBitboard,
    PixelRect,
};
pub use effects_compositor::{
    blend_alpha_mask_scanline_swar, blend_over_packed_u32, blend_scanline_solid_rgba,
    composite_pixel, composite_pixmap, pack_rgba_u32, unpack_rgba_u32, BlendMode, PorterDuffOp,
};
pub use glyph_atlas::{
    compact1by1, morton_decode_2d, morton_encode_2d, part1by1, AtlasGlyphKey, AtlasLayoutMode,
    AtlasSlot, GlyphAtlasStats, MortonGlyphAtlas,
};
pub use gradients::{
    fill_path_with_shader, fill_rect_with_shader, ColorInterpolation, ConicalGradient,
    GradientStop, LinearGradient, PaintShader, PatternKind, ProceduralPattern, RadialGradient,
    SpreadMode,
};
pub use path_rasterizer::{
    expand_path_stroke, fill_vector_path, stroke_vector_path, FillRule, FlattenedSubpath, LineCap,
    LineJoin, PathCmd, StrokeStyle, VectorPath,
};
pub use render_diff::{compare_png_bytes, RenderDiffMetrics};
pub use svg_export::render_page_to_svg;
pub use tile_pool::{
    downsample_thumbnail, paint_colr_glyph_layers, paint_metafile_picture,
    render_dirty_tiles_with_bitboard, render_page_parallel_tiles,
    render_page_parallel_tiles_with_metafiles, render_pages_parallel,
};

use std::collections::HashMap;

use docx4_image::DecodedImage;
use docx4_layout::{DrawCmd, FontMetricsProvider, PageDisplayList, TrueTypeFontRegistry};
use docx4_metafile::MetafilePicture;
use docx4_opc::{crc32_ieee, zlib_ffi};
use docx4_ttf::colr_cpal::{ResolvedColorLayer, RgbaColor8};
use docx4_ttf::{LineSegmentF32, TrueTypeFont};
use docx4_units::{DashPatternBits, HalfPt, PointTwip, Twip};

use crate::tile_pool::{parse_colr_cpal_for_font, ColrCpalPair, ColrFontKey};

/// Converts a page canvas dimension in Twips to pixels using ceiling rounding
/// (`ceil(twip * dpi / 1440)`), matching ISO 32000 PDF rasterizer canvas bounds.
#[inline]
pub(crate) fn page_dim_twip_to_px(twip: Twip, dpi: u32) -> u32 {
    if twip.0 <= 0 {
        return 1;
    }
    ((((twip.0 as i64) * (dpi as i64) + 1439) / 1440).max(1)) as u32
}

#[derive(Debug, Clone)]
pub struct RgbaPixmap {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl RgbaPixmap {
    pub fn new_solid(width: u32, height: u32, rgba: [u8; 4]) -> Self {
        let count = (width as usize) * (height as usize);
        let mut pixels = Vec::with_capacity(count * 4);
        for _ in 0..count {
            pixels.extend_from_slice(&rgba);
        }
        Self {
            width,
            height,
            pixels,
        }
    }

    pub fn fill_rect(&mut self, x0: i32, y0: i32, w: i32, h: i32, rgba: [u8; 4]) {
        if w <= 0 || h <= 0 {
            return;
        }
        let sx = x0.max(0) as u32;
        let sy = y0.max(0) as u32;
        let ex = (x0 + w).max(0).min(self.width as i32) as u32;
        let ey = (y0 + h).max(0).min(self.height as i32) as u32;
        if sx >= ex || sy >= ey {
            return;
        }
        let span_bytes = ((ex - sx) as usize) * 4;
        for y in sy..ey {
            let row_off = ((y * self.width + sx) as usize) * 4;
            blend_scanline_solid_rgba(&mut self.pixels[row_off..row_off + span_bytes], rgba);
        }
    }

    pub fn stroke_rect(&mut self, x0: i32, y0: i32, w: i32, h: i32, thickness: i32, rgba: [u8; 4]) {
        let t = thickness.max(1);
        self.fill_rect(x0, y0, w, t, rgba);
        self.fill_rect(x0, y0 + h - t, w, t, rgba);
        self.fill_rect(x0, y0, t, h, rgba);
        self.fill_rect(x0 + w - t, y0, t, h, rgba);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_rounded_rect(
        &mut self,
        x0: i32,
        y0: i32,
        w: i32,
        h: i32,
        radius: i32,
        fill: Option<[u8; 4]>,
        stroke: Option<([u8; 4], i32)>,
    ) {
        if w <= 0 || h <= 0 {
            return;
        }
        let r = radius.max(0).min(w / 2).min(h / 2) as f32;
        let stroke_w = stroke.map(|(_, sw)| sw.max(1) as f32).unwrap_or(0.0);
        let sx = x0.max(0);
        let sy = y0.max(0);
        let ex = (x0 + w).min(self.width as i32);
        let ey = (y0 + h).min(self.height as i32);

        for py in sy..ey {
            let ly = (py - y0) as f32 + 0.5;
            for px in sx..ex {
                let lx = (px - x0) as f32 + 0.5;
                let cx = lx.clamp(r, (w as f32) - r);
                let cy = ly.clamp(r, (h as f32) - r);
                let dist = ((lx - cx).powi(2) + (ly - cy).powi(2)).sqrt() - r;
                if dist > 0.5 {
                    continue;
                }
                let outer_cov = (0.5 - dist).clamp(0.0, 1.0);
                let idx = ((py as usize) * (self.width as usize) + (px as usize)) * 4;

                if let Some(fc) = fill {
                    let a = ((fc[3] as f32) * outer_cov).round() as u8;
                    if a > 0 {
                        blend_over(&mut self.pixels[idx..idx + 4], [fc[0], fc[1], fc[2], a]);
                    }
                }
                if let Some((sc, _)) = stroke {
                    let inner_r = (r - stroke_w).max(0.0);
                    let d_in = if r > stroke_w {
                        ((lx - cx).powi(2) + (ly - cy).powi(2)).sqrt() - inner_r
                    } else {
                        let edge_d = lx.min((w as f32) - lx).min(ly).min((h as f32) - ly);
                        stroke_w - edge_d
                    };
                    if d_in > -0.5 {
                        let in_cov = (d_in + 0.5).clamp(0.0, 1.0) * outer_cov;
                        let sa = ((sc[3] as f32) * in_cov).round() as u8;
                        if sa > 0 {
                            blend_over(&mut self.pixels[idx..idx + 4], [sc[0], sc[1], sc[2], sa]);
                        }
                    }
                }
            }
        }
    }

    pub fn blit_decoded_image(
        &mut self,
        x0: i32,
        y0: i32,
        dst_w: i32,
        dst_h: i32,
        img: &DecodedImage,
    ) {
        if dst_w <= 0 || dst_h <= 0 || img.width == 0 || img.height == 0 {
            return;
        }
        let scaled = img.resample(dst_w as u32, dst_h as u32);
        for sy in 0..scaled.height as i32 {
            let py = y0 + sy;
            if py < 0 || py >= self.height as i32 {
                continue;
            }
            let src_row = (sy as usize) * (scaled.width as usize) * 4;
            let dst_row = (py as usize) * (self.width as usize) * 4;
            for sx in 0..scaled.width as i32 {
                let px = x0 + sx;
                if px < 0 || px >= self.width as i32 {
                    continue;
                }
                let so = src_row + (sx as usize) * 4;
                let a = scaled.rgba[so + 3];
                if a == 0 {
                    continue;
                }
                let doff = dst_row + (px as usize) * 4;
                blend_over(
                    &mut self.pixels[doff..doff + 4],
                    [scaled.rgba[so], scaled.rgba[so + 1], scaled.rgba[so + 2], a],
                );
            }
        }
    }

    pub fn draw_line(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, thickness: i32, rgba: [u8; 4]) {
        let t = thickness.max(1);
        if y0 == y1 {
            let lx = x0.min(x1);
            let w = (x1 - x0).abs().max(1);
            self.fill_rect(lx, y0 - t / 2, w, t, rgba);
            return;
        }
        if x0 == x1 {
            let ty = y0.min(y1);
            let h = (y1 - y0).abs().max(1);
            self.fill_rect(x0 - t / 2, ty, t, h, rgba);
            return;
        }
        let steps = (x1 - x0).abs().max((y1 - y0).abs()).max(1);
        for s in 0..=steps {
            let px = x0 + ((x1 - x0) * s) / steps;
            let py = y0 + ((y1 - y0) * s) / steps;
            self.fill_rect(px - t / 2, py - t / 2, t, t, rgba);
        }
    }

    /// 4x vertical sub-scanline + continuous analytical horizontal coverage non-zero winding
    /// polygon rasterizer for arbitrary convex/concave DrawingML shapes, rotated arrows, surds,
    /// stretched delimiters, and custom vector geometry.
    pub fn fill_polygon_aa(&mut self, pts_px: &[(f32, f32)], rgba: [u8; 4]) {
        if pts_px.len() < 3 || rgba[3] == 0 {
            return;
        }
        let mut min_x = f32::MAX;
        let mut min_y = f32::MAX;
        let mut max_x = f32::MIN;
        let mut max_y = f32::MIN;
        let mut segs = Vec::with_capacity(pts_px.len());

        for i in 0..pts_px.len() {
            let (x0, y0) = pts_px[i];
            let (x1, y1) = pts_px[(i + 1) % pts_px.len()];
            min_x = min_x.min(x0);
            min_y = min_y.min(y0);
            max_x = max_x.max(x0);
            max_y = max_y.max(y0);
            if (y0 - y1).abs() > 1e-5 {
                segs.push(LineSegmentF32 { x0, y0, x1, y1 });
            }
        }
        if segs.is_empty() || min_x >= max_x || min_y >= max_y {
            return;
        }

        let ix0 = (min_x.floor() as i32).max(0);
        let iy0 = (min_y.floor() as i32).max(0);
        let ix1 = (max_x.ceil() as i32).min(self.width as i32);
        let iy1 = (max_y.ceil() as i32).min(self.height as i32);
        if ix0 >= ix1 || iy0 >= iy1 {
            return;
        }

        let span_w = (ix1 - ix0) as usize;
        let mut crossings: Vec<(f32, i32)> = Vec::with_capacity(16);
        let mut row_cov = vec![0.0f32; span_w];

        for py in iy0..iy1 {
            row_cov.fill(0.0);
            let py_f = py as f32;
            for sub in 0..4 {
                let sy = py_f + ((sub as f32) + 0.5) * 0.25;
                crossings.clear();
                for seg in &segs {
                    if seg.y0 <= sy && sy < seg.y1 {
                        let t = (sy - seg.y0) / (seg.y1 - seg.y0);
                        crossings.push((seg.x0 + t * (seg.x1 - seg.x0), 1));
                    } else if seg.y1 <= sy && sy < seg.y0 {
                        let t = (sy - seg.y0) / (seg.y1 - seg.y0);
                        crossings.push((seg.x0 + t * (seg.x1 - seg.x0), -1));
                    }
                }
                if crossings.len() < 2 {
                    continue;
                }
                crossings
                    .sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
                let mut winding = 0i32;
                let mut span_start = 0.0f32;
                for &(cx, dir) in &crossings {
                    if winding == 0 {
                        span_start = cx;
                    }
                    winding += dir;
                    if winding == 0 && cx > span_start {
                        let c0 = ((span_start.floor() as i32) - ix0).max(0) as usize;
                        let c1 = (((cx.ceil() as i32) - ix0).max(0) as usize).min(span_w);
                        for (col, slot) in row_cov.iter_mut().enumerate().take(c1).skip(c0) {
                            let px_l = (ix0 + col as i32) as f32;
                            let px_r = px_l + 1.0;
                            let overlap = (cx.min(px_r) - span_start.max(px_l)).max(0.0);
                            *slot += overlap * 0.25;
                        }
                    }
                }
            }

            let dst_row = (py as usize) * (self.width as usize);
            for (col, &cov_raw) in row_cov.iter().enumerate() {
                if cov_raw <= 0.002 {
                    continue;
                }
                let a = ((rgba[3] as f32) * cov_raw.clamp(0.0, 1.0)).round() as u8;
                if a > 0 {
                    let idx = (dst_row + (ix0 as usize) + col) * 4;
                    blend_over(
                        &mut self.pixels[idx..idx + 4],
                        [rgba[0], rgba[1], rgba[2], a],
                    );
                }
            }
        }
    }

    /// Sub-pixel capsule-distance anti-aliased polyline rasterizer supporting bit-packed 16-slot
    /// `DashPatternBits` (`solid`, `dash`, `dot`, `dashDot`, `lgDash`).
    pub fn stroke_polyline_aa(
        &mut self,
        pts_px: &[(f32, f32)],
        closed: bool,
        stroke_px: f32,
        dash: DashPatternBits,
        rgba: [u8; 4],
    ) {
        if pts_px.len() < 2 || rgba[3] == 0 {
            return;
        }
        let half_w = (stroke_px.max(1.0)) * 0.5;
        let period_px = ((stroke_px.max(1.5) * 9.0).round() as u32).max(16);
        let seg_count = if closed {
            pts_px.len()
        } else {
            pts_px.len() - 1
        };
        let mut arc_len = 0.0f32;

        for i in 0..seg_count {
            let (x0, y0) = pts_px[i];
            let (x1, y1) = pts_px[(i + 1) % pts_px.len()];
            let dx = x1 - x0;
            let dy = y1 - y0;
            let len_sq = dx * dx + dy * dy;
            let seg_len = len_sq.sqrt();
            let pad = half_w + 1.25;
            let sx = ((x0.min(x1) - pad).floor() as i32).max(0);
            let sy = ((y0.min(y1) - pad).floor() as i32).max(0);
            let ex = ((x0.max(x1) + pad).ceil() as i32).min(self.width as i32);
            let ey = ((y0.max(y1) + pad).ceil() as i32).min(self.height as i32);

            for py in sy..ey {
                let cy = (py as f32) + 0.5;
                let dst_row = (py as usize) * (self.width as usize);
                for px in sx..ex {
                    let cx = (px as f32) + 0.5;
                    let t = if len_sq > 1e-6 {
                        (((cx - x0) * dx + (cy - y0) * dy) / len_sq).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    if !dash.is_solid() {
                        let step = (arc_len + t * seg_len).max(0.0) as u32;
                        if !dash.bit_at_step(step, period_px) {
                            continue;
                        }
                    }
                    let proj_x = x0 + t * dx;
                    let proj_y = y0 + t * dy;
                    let dist = ((cx - proj_x).powi(2) + (cy - proj_y).powi(2)).sqrt();
                    let cov = (half_w + 0.5 - dist).clamp(0.0, 1.0);
                    if cov > 0.004 {
                        let a = ((rgba[3] as f32) * cov).round() as u8;
                        if a > 0 {
                            let idx = (dst_row + (px as usize)) * 4;
                            blend_over(
                                &mut self.pixels[idx..idx + 4],
                                [rgba[0], rgba[1], rgba[2], a],
                            );
                        }
                    }
                }
            }
            arc_len += seg_len;
        }
    }

    pub fn blit_alpha_mask(
        &mut self,
        dst_x: i32,
        dst_y: i32,
        mask_w: u32,
        mask_h: u32,
        alpha_buf: &[u8],
        rgb: [u8; 3],
    ) {
        let mx_start = (-dst_x).max(0) as u32;
        let mx_end = (self.width as i32 - dst_x).max(0).min(mask_w as i32) as u32;
        if mx_start >= mx_end {
            return;
        }
        let span = (mx_end - mx_start) as usize;
        for my in 0..mask_h as i32 {
            let py = dst_y + my;
            if py < 0 || py >= self.height as i32 {
                continue;
            }
            let mask_off = (my as usize) * (mask_w as usize) + (mx_start as usize);
            let dst_off = (((py as usize) * (self.width as usize))
                + ((dst_x + mx_start as i32) as usize))
                * 4;
            blend_alpha_mask_scanline_swar(
                &mut self.pixels[dst_off..dst_off + span * 4],
                &alpha_buf[mask_off..mask_off + span],
                rgb,
            );
        }
    }

    pub fn encode_png(&self) -> Result<Vec<u8>, crate::RenderError> {
        self.encode_png_inner().map_err(crate::RenderError::from)
    }

    fn encode_png_inner(&self) -> Result<Vec<u8>, String> {
        let row_bytes = (self.width as usize) * 4;
        let mut raw_scanlines = Vec::with_capacity((row_bytes + 1) * (self.height as usize));
        for y in 0..self.height as usize {
            raw_scanlines.push(0u8);
            let start = y * row_bytes;
            raw_scanlines.extend_from_slice(&self.pixels[start..start + row_bytes]);
        }
        let compressed_idat = zlib_ffi::deflate_zlib(&raw_scanlines, 6)?;

        let mut png = Vec::with_capacity(64 + compressed_idat.len());
        png.extend_from_slice(b"\x89PNG\r\n\x1a\n");

        let mut ihdr = Vec::with_capacity(13);
        ihdr.extend_from_slice(&self.width.to_be_bytes());
        ihdr.extend_from_slice(&self.height.to_be_bytes());
        ihdr.push(8);
        ihdr.push(6);
        ihdr.push(0);
        ihdr.push(0);
        ihdr.push(0);
        write_png_chunk(&mut png, b"IHDR", &ihdr);
        write_png_chunk(&mut png, b"IDAT", &compressed_idat);
        write_png_chunk(&mut png, b"IEND", &[]);
        Ok(png)
    }
}

fn write_png_chunk(out: &mut Vec<u8>, tag: &[u8; 4], payload: &[u8]) {
    out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    let crc_start = out.len();
    out.extend_from_slice(tag);
    out.extend_from_slice(payload);
    let crc = crc32_ieee(&out[crc_start..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

#[inline]
fn blend_over(dst: &mut [u8], src: [u8; 4]) {
    let dst_px = u32::from_le_bytes([dst[0], dst[1], dst[2], dst[3]]);
    let out = blend_over_packed_u32(dst_px, pack_rgba_u32(src)).to_le_bytes();
    dst.copy_from_slice(&out);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct GlyphCacheKey {
    font_addr: usize,
    font_upem: u16,
    font_num_glyphs: u16,
    gid: u16,
    size_hps: i32,
    dpi: u32,
    bold: bool,
    italic: bool,
    subpx_x_quarter: u8,
}

#[derive(Debug, Clone)]
pub struct CachedGlyphMask {
    pub offset_x: i32,
    pub offset_y: i32,
    pub width: u32,
    pub height: u32,
    pub alpha: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SelectionOverlayRect {
    pub x_twip: docx4_units::Twip,
    pub y_top_twip: docx4_units::Twip,
    pub width_twip: docx4_units::Twip,
    pub height_twip: docx4_units::Twip,
    pub rgba: [u8; 4],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImePreeditOverlay {
    pub x_twip: docx4_units::Twip,
    pub y_top_twip: docx4_units::Twip,
    pub width_twip: docx4_units::Twip,
    pub height_twip: docx4_units::Twip,
    pub caret_x_twip: docx4_units::Twip,
    pub active_jamo_badge: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteCursorOverlay {
    pub x_twip: docx4_units::Twip,
    pub y_top_twip: docx4_units::Twip,
    pub height_twip: docx4_units::Twip,
    pub author: String,
    pub color_hex: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HitProbeOverlay {
    pub x_twip: docx4_units::Twip,
    pub y_twip: docx4_units::Twip,
    pub label: String,
    pub color_hex: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PageEditorOverlay {
    pub selection_rects: Vec<SelectionOverlayRect>,
    pub ime_preedit: Option<ImePreeditOverlay>,
    pub primary_caret: Option<(docx4_units::Twip, docx4_units::Twip, docx4_units::Twip)>,
    pub remote_cursors: Vec<RemoteCursorOverlay>,
    pub hit_probes: Vec<HitProbeOverlay>,
}

/// A vector metafile (`WMF`/`EMF`/`EMF+`/`PICT`) positioned in page Twips for compositing.
#[derive(Debug, Clone)]
pub struct PlacedMetafile {
    pub x_twip: Twip,
    pub y_twip: Twip,
    pub w_twip: Twip,
    pub h_twip: Twip,
    pub picture: MetafilePicture,
}

pub const GLYPH_CACHE_MAX_ENTRIES: usize = 8192;

#[derive(Default)]
pub struct PagePixelRenderer {
    glyph_cache: HashMap<GlyphCacheKey, (CachedGlyphMask, u64)>,
    colr_cache: HashMap<ColrFontKey, Option<ColrCpalPair>>,
    morton_atlas: Option<MortonGlyphAtlas>,
    glyph_lru_tick: u64,
    pub glyph_cache_hits: usize,
    pub glyph_cache_misses: usize,
}

impl PagePixelRenderer {
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a renderer backed by a `MortonGlyphAtlas` (Linear or Morton Z-order tiled cache).
    pub fn with_morton_atlas(
        atlas_width: u32,
        atlas_height: u32,
        layout: AtlasLayoutMode,
        max_entries: usize,
    ) -> Self {
        Self {
            morton_atlas: Some(MortonGlyphAtlas::new(
                atlas_width,
                atlas_height,
                layout,
                max_entries,
            )),
            ..Self::default()
        }
    }

    /// Returns telemetry statistics when a `MortonGlyphAtlas` is attached to this renderer.
    pub fn morton_atlas_stats(&self) -> Option<GlyphAtlasStats> {
        self.morton_atlas.as_ref().map(|a| a.stats())
    }

    pub fn glyph_cache_len(&self) -> usize {
        self.glyph_cache.len()
    }

    fn resolve_colr_layers(
        &mut self,
        ttf: &TrueTypeFont,
        gid: u16,
        fg_rgb: [u8; 3],
    ) -> Option<Vec<ResolvedColorLayer>> {
        let key = (
            ttf as *const TrueTypeFont as usize,
            ttf.units_per_em,
            ttf.num_glyphs,
        );
        let pair_opt = self
            .colr_cache
            .entry(key)
            .or_insert_with(|| parse_colr_cpal_for_font(ttf))
            .clone()?;
        let fg = RgbaColor8 {
            r: fg_rgb[0],
            g: fg_rgb[1],
            b: fg_rgb[2],
            a: 255,
        };
        pair_opt
            .0
            .resolve_glyph_layers(gid, &pair_opt.1, 0, fg)
            .filter(|layers| !layers.is_empty())
    }

    /// Renders `page` and composites all `metafiles` via `paint_metafile_picture`.
    pub fn render_page_with_metafiles(
        &mut self,
        page: &PageDisplayList,
        metafiles: &[PlacedMetafile],
        dpi: u32,
        fonts: &TrueTypeFontRegistry,
    ) -> Result<RgbaPixmap, crate::RenderError> {
        self.render_page_with_metafiles_inner(page, metafiles, dpi, fonts)
            .map_err(crate::RenderError::from)
    }

    fn render_page_with_metafiles_inner(
        &mut self,
        page: &PageDisplayList,
        metafiles: &[PlacedMetafile],
        dpi: u32,
        fonts: &TrueTypeFontRegistry,
    ) -> Result<RgbaPixmap, String> {
        let mut pixmap = self.render_page(page, dpi, fonts);
        for mf in metafiles {
            let x0 = mf.x_twip.to_px_i32(dpi);
            let y0 = mf.y_twip.to_px_i32(dpi);
            let pw = (((mf.x_twip.0 + mf.w_twip.0) * (dpi as i32) + 720) / 1440 - x0).max(1) as u32;
            let ph = (((mf.y_twip.0 + mf.h_twip.0) * (dpi as i32) + 720) / 1440 - y0).max(1) as u32;
            paint_metafile_picture(&mut pixmap, x0, y0, pw, ph, &mf.picture)?;
        }
        Ok(pixmap)
    }

    /// Incrementally updates only the dirty tiles specified by `bitboard`.
    pub fn render_page_dirty_bitboard(
        &mut self,
        page: &PageDisplayList,
        prev_pixmap: &RgbaPixmap,
        bitboard: &DirtyTileBitboard,
        dpi: u32,
        fonts: &TrueTypeFontRegistry,
    ) -> RgbaPixmap {
        render_dirty_tiles_with_bitboard(page, prev_pixmap, bitboard, dpi, fonts, 1)
    }

    #[allow(clippy::too_many_arguments)]
    fn blit_monochrome_glyph(
        &mut self,
        pixmap: &mut RgbaPixmap,
        ttf: &TrueTypeFont,
        gid: u16,
        size_hps: HalfPt,
        dpi: u32,
        bold: bool,
        synth_italic: bool,
        sub_q: u8,
        ix: i32,
        base_y_px: i32,
        rgb: [u8; 3],
    ) {
        if let Some(atlas) = self.morton_atlas.as_mut() {
            let akey = AtlasGlyphKey {
                font_addr: ttf as *const TrueTypeFont as usize,
                font_upem: ttf.units_per_em,
                font_num_glyphs: ttf.num_glyphs,
                gid,
                size_hps: size_hps.0,
                dpi,
                bold,
                italic: synth_italic,
                subpx_x_quarter: sub_q,
            };
            let slot_opt = atlas.get(&akey).or_else(|| {
                let mask = rasterize_ttf_glyph(
                    ttf,
                    gid,
                    size_hps,
                    dpi,
                    synth_italic,
                    (sub_q as f32) * 0.25,
                );
                atlas.insert(akey, &mask)
            });
            if let Some(slot) = slot_opt {
                if slot.width > 0 && slot.height > 0 {
                    atlas.blit_slot_to_pixmap(
                        pixmap,
                        slot,
                        ix + slot.offset_x,
                        base_y_px + slot.offset_y,
                        rgb,
                    );
                }
                return;
            }
        }

        let key = GlyphCacheKey {
            font_addr: ttf as *const TrueTypeFont as usize,
            font_upem: ttf.units_per_em,
            font_num_glyphs: ttf.num_glyphs,
            gid,
            size_hps: size_hps.0,
            dpi,
            bold,
            italic: synth_italic,
            subpx_x_quarter: sub_q,
        };
        let mask_ref = self.get_or_insert_glyph_lru(key, || {
            rasterize_ttf_glyph(ttf, gid, size_hps, dpi, synth_italic, (sub_q as f32) * 0.25)
        });
        if mask_ref.width > 0 && mask_ref.height > 0 {
            pixmap.blit_alpha_mask(
                ix + mask_ref.offset_x,
                base_y_px + mask_ref.offset_y,
                mask_ref.width,
                mask_ref.height,
                &mask_ref.alpha,
                rgb,
            );
        }
    }

    fn get_or_insert_glyph_lru<F>(&mut self, key: GlyphCacheKey, build_fn: F) -> &CachedGlyphMask
    where
        F: FnOnce() -> CachedGlyphMask,
    {
        self.glyph_lru_tick = self.glyph_lru_tick.wrapping_add(1);
        let now = self.glyph_lru_tick;
        if self.glyph_cache.contains_key(&key) {
            self.glyph_cache_hits += 1;
            if let Some(entry) = self.glyph_cache.get_mut(&key) {
                entry.1 = now;
            }
        } else {
            self.glyph_cache_misses += 1;
            if self.glyph_cache.len() >= GLYPH_CACHE_MAX_ENTRIES {
                if let Some(oldest_k) = self
                    .glyph_cache
                    .iter()
                    .min_by_key(|(_, (_, t))| *t)
                    .map(|(k, _)| *k)
                {
                    self.glyph_cache.remove(&oldest_k);
                }
            }
            self.glyph_cache.insert(key, (build_fn(), now));
        }
        &self
            .glyph_cache
            .entry(key)
            .or_insert_with(|| {
                (
                    CachedGlyphMask {
                        width: 0,
                        height: 0,
                        offset_x: 0,
                        offset_y: 0,
                        alpha: Vec::new(),
                    },
                    now,
                )
            })
            .0
    }

    pub fn render_page_dirty_region(
        &mut self,
        page: &PageDisplayList,
        prev_pixmap: &RgbaPixmap,
        dirty_y0_px: i32,
        dirty_y1_px: i32,
        dpi: u32,
        fonts: &TrueTypeFontRegistry,
    ) -> RgbaPixmap {
        let width_px = page_dim_twip_to_px(page.width_twip, dpi);
        let height_px = page_dim_twip_to_px(page.height_twip, dpi);
        if prev_pixmap.width != width_px || prev_pixmap.height != height_px {
            return self.render_page(page, dpi, fonts);
        }
        let y0 = dirty_y0_px.clamp(0, height_px as i32);
        let y1 = dirty_y1_px.clamp(y0, height_px as i32);
        let mut out = prev_pixmap.clone();
        if y1 > y0 {
            let band_h = (y1 - y0) as u32;
            let band_pixels = crate::tile_pool::render_dirty_horizontal_band(
                page, dpi, fonts, width_px, y0, band_h,
            );
            let row_bytes = (width_px as usize) * 4;
            let byte_start = (y0 as usize) * row_bytes;
            let byte_end = byte_start + band_pixels.len();
            out.pixels[byte_start..byte_end].copy_from_slice(&band_pixels);
        }
        out
    }

    pub fn render_page_with_overlay(
        &mut self,
        page: &PageDisplayList,
        dpi: u32,
        fonts: &TrueTypeFontRegistry,
        overlay: &PageEditorOverlay,
    ) -> RgbaPixmap {
        let mut pixmap = self.render_page(page, dpi, fonts);

        for sel in &overlay.selection_rects {
            let x0 = sel.x_twip.to_px_i32(dpi);
            let y0 = sel.y_top_twip.to_px_i32(dpi);
            let pw = (((sel.x_twip.0 + sel.width_twip.0) * (dpi as i32) + 720) / 1440 - x0).max(2);
            let ph =
                (((sel.y_top_twip.0 + sel.height_twip.0) * (dpi as i32) + 720) / 1440 - y0).max(2);
            pixmap.fill_rect(x0, y0, pw, ph, sel.rgba);
        }

        if let Some(ime) = &overlay.ime_preedit {
            let x0 = ime.x_twip.to_px_i32(dpi);
            let y0 = ime.y_top_twip.to_px_i32(dpi);
            let pw = (((ime.x_twip.0 + ime.width_twip.0) * (dpi as i32) + 720) / 1440 - x0).max(4);
            let ph =
                (((ime.y_top_twip.0 + ime.height_twip.0) * (dpi as i32) + 720) / 1440 - y0).max(4);
            pixmap.fill_rect(x0 - 1, y0, pw + 2, ph, [254, 240, 138, 125]);
            pixmap.fill_rect(x0 - 1, y0 + ph - 2, pw + 2, 3, [29, 78, 216, 255]);

            let cx = ime.caret_x_twip.to_px_i32(dpi);
            pixmap.fill_rect(cx, y0 - 1, 2, ph + 3, [29, 78, 216, 255]);
            pixmap.fill_rect(cx - 2, y0 - 1, 6, 2, [29, 78, 216, 255]);

            if let Some(badge) = &ime.active_jamo_badge {
                self.draw_pill_label(
                    &mut pixmap,
                    x0,
                    (y0 - 24).max(4),
                    badge,
                    [29, 78, 216, 245],
                    [255, 255, 255],
                    dpi,
                    fonts,
                );
            }
        } else if let Some((cx_tw, cy_tw, ch_tw)) = overlay.primary_caret {
            let cx = cx_tw.to_px_i32(dpi);
            let cy = cy_tw.to_px_i32(dpi);
            let ch = ch_tw.to_px_i32(dpi).max(12);
            pixmap.fill_rect(cx, cy, 2, ch, [15, 23, 42, 255]);
            pixmap.fill_rect(cx - 2, cy, 6, 2, [15, 23, 42, 255]);
            pixmap.fill_rect(cx - 2, cy + ch - 2, 6, 2, [15, 23, 42, 255]);
        }

        for (rc_idx, rc) in overlay.remote_cursors.iter().enumerate() {
            let rgb = parse_hex_rgb(&rc.color_hex);
            let cx = rc.x_twip.to_px_i32(dpi);
            let cy = rc.y_top_twip.to_px_i32(dpi);
            let ch = rc.height_twip.to_px_i32(dpi).max(12);
            pixmap.fill_rect(cx, cy, 2, ch, [rgb[0], rgb[1], rgb[2], 255]);
            let pill_y = if rc_idx % 2 == 1 {
                cy + ch + 2
            } else {
                (cy - 21).max(4)
            };
            self.draw_pill_label(
                &mut pixmap,
                cx,
                pill_y,
                &rc.author,
                [rgb[0], rgb[1], rgb[2], 242],
                [255, 255, 255],
                dpi,
                fonts,
            );
        }

        let mut obstacles =
            collect_page_obstacle_rects(page, dpi, pixmap.width as i32, pixmap.height as i32);
        for sel in &overlay.selection_rects {
            let x0 = sel.x_twip.to_px_i32(dpi);
            let y0 = sel.y_top_twip.to_px_i32(dpi);
            let pw = (((sel.x_twip.0 + sel.width_twip.0) * (dpi as i32) + 720) / 1440 - x0).max(2);
            let ph =
                (((sel.y_top_twip.0 + sel.height_twip.0) * (dpi as i32) + 720) / 1440 - y0).max(2);
            obstacles.push(PixelRect::from_xywh(x0, y0, pw, ph));
        }

        let probe_specs: Vec<(i32, i32, i32, i32)> = overlay
            .hit_probes
            .iter()
            .map(|hp| {
                let (pw, ph) = measure_pill_label_px(&hp.label, dpi, fonts);
                (hp.x_twip.to_px_i32(dpi), hp.y_twip.to_px_i32(dpi), pw, ph)
            })
            .collect();
        let placements = solve_hit_probe_callouts(
            &probe_specs,
            &obstacles,
            pixmap.width as i32,
            pixmap.height as i32,
        );

        for (hp, placement) in overlay.hit_probes.iter().zip(placements.iter()) {
            let rgb = parse_hex_rgb(&hp.color_hex);
            let px = hp.x_twip.to_px_i32(dpi);
            let py = hp.y_twip.to_px_i32(dpi);
            pixmap.draw_line(px - 7, py, px + 7, py, 2, [rgb[0], rgb[1], rgb[2], 255]);
            pixmap.draw_line(px, py - 7, px, py + 7, 2, [rgb[0], rgb[1], rgb[2], 255]);
            pixmap.draw_rounded_rect(
                px - 4,
                py - 4,
                9,
                9,
                4,
                None,
                Some(([rgb[0], rgb[1], rgb[2], 255], 2)),
            );
            for seg in placement.leader_points.windows(2) {
                pixmap.draw_line(
                    seg[0].0,
                    seg[0].1,
                    seg[1].0,
                    seg[1].1,
                    1,
                    [rgb[0], rgb[1], rgb[2], 210],
                );
            }
            self.draw_pill_label(
                &mut pixmap,
                placement.pill_rect.x0,
                placement.pill_rect.y0,
                &hp.label,
                [rgb[0], rgb[1], rgb[2], 238],
                [255, 255, 255],
                dpi,
                fonts,
            );
        }

        pixmap
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_pill_label(
        &mut self,
        pixmap: &mut RgbaPixmap,
        x_px: i32,
        y_px: i32,
        label: &str,
        bg_rgba: [u8; 4],
        fg_rgb: [u8; 3],
        dpi: u32,
        fonts: &TrueTypeFontRegistry,
    ) {
        let hps = HalfPt(15);
        let mut text_w_f = 0.0f32;
        for ch in label.chars() {
            let adv = fonts.char_advance_twip("Carlito", true, ch, hps);
            text_w_f += adv.to_px_f64(dpi as f64) as f32;
        }
        let pill_w = (text_w_f.ceil() as i32 + 12).max(18);
        let pill_h = (((11 * (dpi as i32)) + 36) / 72).max(16);
        let clamped_x = x_px.clamp(2, (pixmap.width as i32 - pill_w - 2).max(2));
        pixmap.draw_rounded_rect(clamped_x, y_px, pill_w, pill_h, 5, Some(bg_rgba), None);

        let mut pen_x = (clamped_x + 6) as f32;
        let base_y = y_px + pill_h - 4;
        for ch in label.chars() {
            if let Some(ttf) = fonts.resolve_ttf("Carlito", true, ch) {
                let gid = ttf.glyph_id(ch);
                if gid != 0 {
                    let ix = pen_x.floor() as i32;
                    let sub_q = (((pen_x - (ix as f32)) * 4.0).floor() as u8).min(3);
                    let key = GlyphCacheKey {
                        font_addr: ttf as *const TrueTypeFont as usize,
                        font_upem: ttf.units_per_em,
                        font_num_glyphs: ttf.num_glyphs,
                        gid,
                        size_hps: hps.0,
                        dpi,
                        bold: true,
                        italic: false,
                        subpx_x_quarter: sub_q,
                    };
                    let mask_ref = self.get_or_insert_glyph_lru(key, || {
                        rasterize_ttf_glyph(ttf, gid, hps, dpi, false, (sub_q as f32) * 0.25)
                    });
                    if mask_ref.width > 0 && mask_ref.height > 0 {
                        pixmap.blit_alpha_mask(
                            ix + mask_ref.offset_x,
                            base_y + mask_ref.offset_y,
                            mask_ref.width,
                            mask_ref.height,
                            &mask_ref.alpha,
                            fg_rgb,
                        );
                    }
                }
            }
            let adv = fonts.char_advance_twip("Carlito", true, ch, hps);
            pen_x += adv.to_px_f64(dpi as f64) as f32;
        }
    }

    pub fn render_page(
        &mut self,
        page: &PageDisplayList,
        dpi: u32,
        fonts: &TrueTypeFontRegistry,
    ) -> RgbaPixmap {
        let width_px = page_dim_twip_to_px(page.width_twip, dpi);
        let height_px = page_dim_twip_to_px(page.height_twip, dpi);
        let mut pixmap = RgbaPixmap::new_solid(width_px, height_px, [255, 255, 255, 255]);

        for cmd in &page.commands {
            match cmd {
                DrawCmd::FillRect {
                    x,
                    y,
                    w,
                    h,
                    rgba_hex,
                } => {
                    let rgb = parse_hex_rgb(rgba_hex);
                    let x0 = x.to_px_i32(dpi);
                    let y0 = y.to_px_i32(dpi);
                    let pw = ((x.0 + w.0) * (dpi as i32) + 720) / 1440 - x0;
                    let ph = ((y.0 + h.0) * (dpi as i32) + 720) / 1440 - y0;
                    pixmap.fill_rect(x0, y0, pw.max(1), ph.max(1), [rgb[0], rgb[1], rgb[2], 255]);
                }
                DrawCmd::StrokeRect {
                    x,
                    y,
                    w,
                    h,
                    stroke_twip,
                    rgba_hex,
                } => {
                    let rgb = parse_hex_rgb(rgba_hex);
                    let x0 = x.to_px_i32(dpi);
                    let y0 = y.to_px_i32(dpi);
                    let pw = ((x.0 + w.0) * (dpi as i32) + 720) / 1440 - x0;
                    let ph = ((y.0 + h.0) * (dpi as i32) + 720) / 1440 - y0;
                    let th = stroke_twip.to_px_i32(dpi).max(1);
                    pixmap.stroke_rect(
                        x0,
                        y0,
                        pw.max(1),
                        ph.max(1),
                        th,
                        [rgb[0], rgb[1], rgb[2], 255],
                    );
                }
                DrawCmd::FillRoundedRect {
                    x,
                    y,
                    w,
                    h,
                    radius_twip,
                    fill_hex,
                    stroke_hex,
                    stroke_twip,
                } => {
                    let x0 = x.to_px_i32(dpi);
                    let y0 = y.to_px_i32(dpi);
                    let pw = (((x.0 + w.0) * (dpi as i32) + 720) / 1440 - x0).max(1);
                    let ph = (((y.0 + h.0) * (dpi as i32) + 720) / 1440 - y0).max(1);
                    let rad = radius_twip.to_px_i32(dpi).max(0);
                    let fill_rgba = fill_hex.as_deref().map(|hx| {
                        let c = parse_hex_rgb(hx);
                        [c[0], c[1], c[2], 255]
                    });
                    let stroke_opt = stroke_hex.as_deref().map(|hx| {
                        let c = parse_hex_rgb(hx);
                        ([c[0], c[1], c[2], 255], stroke_twip.to_px_i32(dpi).max(1))
                    });
                    pixmap.draw_rounded_rect(x0, y0, pw, ph, rad, fill_rgba, stroke_opt);
                }
                DrawCmd::DrawImage { x, y, w, h, image } => {
                    let x0 = x.to_px_i32(dpi);
                    let y0 = y.to_px_i32(dpi);
                    let pw = (((x.0 + w.0) * (dpi as i32) + 720) / 1440 - x0).max(1);
                    let ph = (((y.0 + h.0) * (dpi as i32) + 720) / 1440 - y0).max(1);
                    pixmap.blit_decoded_image(x0, y0, pw, ph, image);
                }
                DrawCmd::DrawLine {
                    x0,
                    y0,
                    x1,
                    y1,
                    stroke_twip,
                    rgba_hex,
                } => {
                    let rgb = parse_hex_rgb(rgba_hex);
                    let th = stroke_twip.to_px_i32(dpi).max(1);
                    pixmap.draw_line(
                        x0.to_px_i32(dpi),
                        y0.to_px_i32(dpi),
                        x1.to_px_i32(dpi),
                        y1.to_px_i32(dpi),
                        th,
                        [rgb[0], rgb[1], rgb[2], 255],
                    );
                }
                DrawCmd::DrawGlyphCluster {
                    font_family,
                    size_hps,
                    bold,
                    italic,
                    color_hex,
                    x,
                    baseline_y,
                    text,
                } => {
                    let rgb = parse_hex_rgb(color_hex);
                    let mut pen_x_f = x.to_px_f64(dpi as f64) as f32;
                    let base_y_px = baseline_y.to_px_f64(dpi as f64).floor() as i32;

                    for ch in text.chars() {
                        let (ttf_opt, synth_italic) =
                            fonts.resolve_ttf_styled(font_family, *bold, *italic, ch);
                        if let Some(ttf) = ttf_opt {
                            let gid = ttf.glyph_id(ch);
                            if gid != 0 {
                                let ix = pen_x_f.floor() as i32;
                                if let Some(layers) = self.resolve_colr_layers(ttf, gid, rgb) {
                                    paint_colr_glyph_layers(
                                        &mut pixmap,
                                        ttf,
                                        &layers,
                                        *size_hps,
                                        dpi,
                                        ix,
                                        base_y_px,
                                        rgb,
                                    );
                                } else {
                                    let sub_q =
                                        (((pen_x_f - (ix as f32)) * 4.0).floor() as u8).min(3);
                                    self.blit_monochrome_glyph(
                                        &mut pixmap,
                                        ttf,
                                        gid,
                                        *size_hps,
                                        dpi,
                                        *bold,
                                        synth_italic,
                                        sub_q,
                                        ix,
                                        base_y_px,
                                        rgb,
                                    );
                                }
                            } else {
                                draw_fallback_bullet_glyph(
                                    &mut pixmap,
                                    ch,
                                    pen_x_f,
                                    base_y_px,
                                    *size_hps,
                                    dpi,
                                    rgb,
                                );
                            }
                            let adv_twip = fonts.char_advance_styled_twip(
                                font_family,
                                *bold,
                                *italic,
                                ch,
                                *size_hps,
                            );
                            pen_x_f += adv_twip.to_px_f64(dpi as f64) as f32;
                        }
                    }
                }
                DrawCmd::FillPolygon { points, fill_hex } => {
                    let rgb = parse_hex_rgb(fill_hex);
                    let pts_px: Vec<(f32, f32)> = points
                        .iter()
                        .map(|pt: &PointTwip| {
                            (
                                pt.x.to_px_f64(dpi as f64) as f32,
                                pt.y.to_px_f64(dpi as f64) as f32,
                            )
                        })
                        .collect();
                    pixmap.fill_polygon_aa(&pts_px, [rgb[0], rgb[1], rgb[2], 255]);
                }
                DrawCmd::StrokePolyline {
                    points,
                    closed,
                    stroke_twip,
                    dash,
                    rgba_hex,
                } => {
                    let rgb = parse_hex_rgb(rgba_hex);
                    let pts_px: Vec<(f32, f32)> = points
                        .iter()
                        .map(|pt: &PointTwip| {
                            (
                                pt.x.to_px_f64(dpi as f64) as f32,
                                pt.y.to_px_f64(dpi as f64) as f32,
                            )
                        })
                        .collect();
                    let stroke_px = (stroke_twip.to_px_f64(dpi as f64) as f32).max(1.0);
                    pixmap.stroke_polyline_aa(
                        &pts_px,
                        *closed,
                        stroke_px,
                        *dash,
                        [rgb[0], rgb[1], rgb[2], 255],
                    );
                }
            }
        }

        pixmap
    }
}

pub fn rasterize_ttf_glyph(
    ttf: &TrueTypeFont,
    gid: u16,
    size_hps: HalfPt,
    dpi: u32,
    italic: bool,
    subpx_x: f32,
) -> CachedGlyphMask {
    let outline = match ttf.glyph_outline(gid) {
        Some(o) if !o.segments.is_empty() => o,
        _ => {
            return CachedGlyphMask {
                offset_x: 0,
                offset_y: 0,
                width: 0,
                height: 0,
                alpha: Vec::new(),
            }
        }
    };

    let size_pt = (size_hps.0 as f32) * 0.5;
    let scale = (size_pt * (dpi as f32) / 72.0) / (ttf.units_per_em.max(1) as f32);
    let shear = if italic { 0.18f32 } else { 0.0f32 };

    let mut scaled_segs = Vec::with_capacity(outline.segments.len());
    let mut min_x = f32::MAX;
    let mut min_y = f32::MAX;
    let mut max_x = f32::MIN;
    let mut max_y = f32::MIN;

    for seg in &outline.segments {
        let sx0 = subpx_x + (seg.x0 + shear * seg.y0) * scale;
        let sy0 = -seg.y0 * scale;
        let sx1 = subpx_x + (seg.x1 + shear * seg.y1) * scale;
        let sy1 = -seg.y1 * scale;
        min_x = min_x.min(sx0).min(sx1);
        min_y = min_y.min(sy0).min(sy1);
        max_x = max_x.max(sx0).max(sx1);
        max_y = max_y.max(sy0).max(sy1);
        if (sy0 - sy1).abs() > 1e-5 {
            scaled_segs.push(LineSegmentF32 {
                x0: sx0,
                y0: sy0,
                x1: sx1,
                y1: sy1,
            });
        }
    }

    if scaled_segs.is_empty() || min_x >= max_x || min_y >= max_y {
        return CachedGlyphMask {
            offset_x: 0,
            offset_y: 0,
            width: 0,
            height: 0,
            alpha: Vec::new(),
        };
    }

    let ix0 = min_x.floor() as i32;
    let iy0 = min_y.floor() as i32;
    let ix1 = max_x.ceil() as i32;
    let iy1 = max_y.ceil() as i32;
    let w = (ix1 - ix0).max(1) as usize;
    let h = (iy1 - iy0).max(1) as usize;
    if w > 1024 || h > 1024 {
        return CachedGlyphMask {
            offset_x: 0,
            offset_y: 0,
            width: 0,
            height: 0,
            alpha: Vec::new(),
        };
    }

    let mut alpha = vec![0u8; w * h];
    let mut crossings: Vec<(f32, i32)> = Vec::with_capacity(32);
    let mut row_cov = vec![0.0f32; w];

    for row in 0..h {
        row_cov.fill(0.0);
        let py = (iy0 + row as i32) as f32;
        for sub in 0..4 {
            let sy = py + ((sub as f32) + 0.5) * 0.25;
            crossings.clear();
            for seg in &scaled_segs {
                if seg.y0 <= sy && sy < seg.y1 {
                    let t = (sy - seg.y0) / (seg.y1 - seg.y0);
                    crossings.push((seg.x0 + t * (seg.x1 - seg.x0), 1));
                } else if seg.y1 <= sy && sy < seg.y0 {
                    let t = (sy - seg.y0) / (seg.y1 - seg.y0);
                    crossings.push((seg.x0 + t * (seg.x1 - seg.x0), -1));
                }
            }
            if crossings.len() < 2 {
                continue;
            }
            crossings.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));

            let mut winding = 0i32;
            let mut span_start = 0.0f32;
            for &(cx, dir) in &crossings {
                if winding == 0 {
                    span_start = cx;
                }
                winding += dir;
                if winding == 0 {
                    let span_end = cx;
                    if span_end > span_start {
                        let col_start = ((span_start.floor() as i32) - ix0).max(0) as usize;
                        let col_end = (((span_end.ceil() as i32) - ix0).max(0) as usize).min(w);
                        for (col, slot) in
                            row_cov.iter_mut().enumerate().take(col_end).skip(col_start)
                        {
                            let px_left = (ix0 + col as i32) as f32;
                            let px_right = px_left + 1.0;
                            let overlap =
                                (span_end.min(px_right) - span_start.max(px_left)).max(0.0);
                            *slot += overlap * 0.25;
                        }
                    }
                }
            }
        }
        let out_row = row * w;
        for col in 0..w {
            let cov = row_cov[col].clamp(0.0, 1.0);
            alpha[out_row + col] = (cov * 255.0).round() as u8;
        }
    }

    CachedGlyphMask {
        offset_x: ix0,
        offset_y: iy0,
        width: w as u32,
        height: h as u32,
        alpha,
    }
}

pub(crate) fn draw_fallback_bullet_glyph(
    pixmap: &mut RgbaPixmap,
    ch: char,
    pen_x_f: f32,
    base_y_px: i32,
    size_hps: HalfPt,
    dpi: u32,
    rgb: [u8; 3],
) {
    let rgba = [rgb[0], rgb[1], rgb[2], 255];
    let em_px = ((size_hps.0 as f32) * 0.5 * (dpi as f32) / 72.0).max(6.0);
    let x0 = pen_x_f;
    let cy = (base_y_px as f32) - em_px * 0.34;
    match ch {
        '\u{27A2}' => {
            let pts = [
                (x0 + em_px * 0.05, cy - em_px * 0.32),
                (x0 + em_px * 0.72, cy),
                (x0 + em_px * 0.05, cy + em_px * 0.32),
                (x0 + em_px * 0.24, cy),
            ];
            pixmap.fill_polygon_aa(&pts, rgba);
        }
        '\u{2713}' | '\u{2714}' => {
            let pts = [
                (x0 + em_px * 0.06, cy + em_px * 0.04),
                (x0 + em_px * 0.28, cy + em_px * 0.28),
                (x0 + em_px * 0.72, cy - em_px * 0.30),
                (x0 + em_px * 0.62, cy - em_px * 0.36),
                (x0 + em_px * 0.28, cy + em_px * 0.12),
                (x0 + em_px * 0.14, cy - em_px * 0.04),
            ];
            pixmap.fill_polygon_aa(&pts, rgba);
        }
        '\u{2756}' => {
            let r = em_px * 0.14;
            let d = em_px * 0.17;
            let cx = x0 + em_px * 0.36;
            for (dx, dy) in [(0.0, -d), (d, 0.0), (0.0, d), (-d, 0.0)] {
                let pts = [
                    (cx + dx, cy + dy - r),
                    (cx + dx + r, cy + dy),
                    (cx + dx, cy + dy + r),
                    (cx + dx - r, cy + dy),
                ];
                pixmap.fill_polygon_aa(&pts, rgba);
            }
        }
        '\u{25C6}' => {
            let r = em_px * 0.24;
            let cx = x0 + em_px * 0.34;
            let pts = [(cx, cy - r), (cx + r, cy), (cx, cy + r), (cx - r, cy)];
            pixmap.fill_polygon_aa(&pts, rgba);
        }
        '\u{25AA}' | '\u{25A0}' => {
            let s = (em_px * 0.32).round().max(2.0) as i32;
            let ix = (x0 + em_px * 0.18).round() as i32;
            let iy = (cy - (s as f32) * 0.5).round() as i32;
            pixmap.fill_rect(ix, iy, s, s, rgba);
        }
        '\u{2022}' | '\u{25E6}' => {
            let r = em_px * 0.16;
            let cx = x0 + em_px * 0.26;
            let mut pts = Vec::with_capacity(12);
            for i in 0..12 {
                let a = (i as f32) * std::f32::consts::TAU / 12.0;
                pts.push((cx + r * a.cos(), cy + r * a.sin()));
            }
            pixmap.fill_polygon_aa(&pts, rgba);
        }
        _ => {}
    }
}

fn parse_hex_rgb(hex: &str) -> [u8; 3] {
    let h = hex.trim_start_matches('#');
    if h.len() >= 6 {
        let r = u8::from_str_radix(&h[0..2], 16).unwrap_or(0);
        let g = u8::from_str_radix(&h[2..4], 16).unwrap_or(0);
        let b = u8::from_str_radix(&h[4..6], 16).unwrap_or(0);
        [r, g, b]
    } else {
        [0, 0, 0]
    }
}

impl RgbaPixmap {
    pub fn apply_grayscale_filter(&mut self) {
        crate::effects_compositor::apply_grayscale_in_place(self);
    }

    pub fn crop_region(&self, x: u32, y: u32, w: u32, h: u32) -> RgbaPixmap {
        crate::effects_compositor::crop_pixmap_rect(self, x, y, w, h)
    }

    /// Fills a vector path using analytical 4x coverage (`NonZero` or `EvenOdd`).
    pub fn fill_path_aa(&mut self, path: &VectorPath, fill_rule: FillRule, rgba: [u8; 4]) {
        fill_vector_path(self, path, fill_rule, rgba);
    }

    /// Strokes a vector path with line caps, joins, and dash-offset cycling.
    pub fn stroke_path_aa(&mut self, path: &VectorPath, style: &StrokeStyle, rgba: [u8; 4]) {
        stroke_vector_path(self, path, style, rgba);
    }

    /// Fills a rectangle using a gradient or procedural pattern shader.
    pub fn fill_rect_shader(&mut self, x0: i32, y0: i32, w: i32, h: i32, shader: &PaintShader) {
        fill_rect_with_shader(self, x0, y0, w, h, shader);
    }

    /// Fills a vector path using analytical 4x coverage shaded by `shader`.
    pub fn fill_path_shader(
        &mut self,
        path: &VectorPath,
        fill_rule: FillRule,
        shader: &PaintShader,
    ) {
        fill_path_with_shader(self, path, fill_rule, shader);
    }

    /// Composites `src` over `self` at `(dst_x, dst_y)` with `opacity`, Porter-Duff `op`, and `blend_mode`.
    pub fn composite_from(
        &mut self,
        src: &RgbaPixmap,
        dst_x: i32,
        dst_y: i32,
        opacity: f32,
        op: PorterDuffOp,
        blend_mode: BlendMode,
    ) {
        composite_pixmap(self, src, dst_x, dst_y, opacity, op, blend_mode);
    }
}

fn measure_pill_label_px(label: &str, dpi: u32, fonts: &TrueTypeFontRegistry) -> (i32, i32) {
    let hps = HalfPt(15);
    let mut text_w_f = 0.0f32;
    for ch in label.chars() {
        let adv = fonts.char_advance_twip("Carlito", true, ch, hps);
        text_w_f += adv.to_px_f64(dpi as f64) as f32;
    }
    let pill_w = (text_w_f.ceil() as i32 + 12).max(18);
    let pill_h = (((11 * (dpi as i32)) + 36) / 72).max(16);
    (pill_w, pill_h)
}

#[cfg(test)]
mod tests {
    use super::*;
    use docx4_layout::LayoutEngine;
    use docx4_style::StyleSheet;

    #[test]
    fn renders_a4_page_at_150_dpi_to_exact_1241x1754_valid_png() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>
  <w:p><w:r><w:t>docx4 Pixel Parity Test 한글 렌더링</w:t></w:r></w:p>
  <w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:bottom="1440" w:left="1440" w:right="1440"/></w:sectPr>
</w:body></w:document>"#
            .as_bytes();
        let doc = docx4_model::parse_document_xml(xml, &Default::default()).unwrap();
        let fonts = TrueTypeFontRegistry::load_system_word_compatible_defaults();
        let mut layout = LayoutEngine::default();
        let pages = layout.layout_document(&doc, &StyleSheet::default(), &fonts);

        let mut renderer = PagePixelRenderer::new();
        let pix = renderer.render_page(&pages[0], 150, &fonts);
        assert_eq!(pix.width, 1241);
        assert_eq!(pix.height, 1754);
        assert_eq!(page_dim_twip_to_px(Twip(12240), 150), 1275);
        assert_eq!(page_dim_twip_to_px(Twip(15840), 150), 1650);
        let non_white = pix
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[0] < 250 || px[1] < 250 || px[2] < 250)
            .count();
        assert!(non_white > 300, "expected rasterized glyph ink pixels");

        let png_bytes = pix.encode_png().unwrap();
        assert!(png_bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
    }

    #[test]
    fn rasterizes_4x_aa_polygons_and_dashed_polylines() {
        let mut pix = RgbaPixmap::new_solid(120, 80, [255, 255, 255, 255]);
        let arrow = [
            (10.0, 28.0),
            (72.0, 28.0),
            (72.0, 14.0),
            (108.0, 40.0),
            (72.0, 66.0),
            (72.0, 52.0),
            (10.0, 52.0),
        ];
        pix.fill_polygon_aa(&arrow, [31, 78, 121, 255]);
        pix.stroke_polyline_aa(
            &[(10.0, 72.0), (110.0, 72.0)],
            false,
            2.5,
            DashPatternBits::DASH,
            [198, 40, 40, 255],
        );

        let blue_ink = pix
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| (p[2] as u16) > (p[0] as u16) + 30 && p[0] < 120)
            .count();
        let red_dash_ink = pix
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| (p[0] as u16) > (p[2] as u16) + 60 && p[1] < 120)
            .count();
        assert!(
            blue_ink > 1200,
            "expected filled vector arrow pixels, got {blue_ink}"
        );
        assert!(
            red_dash_ink > 60 && red_dash_ink < 320,
            "expected dashed stroke gaps, got {red_dash_ink}"
        );
    }
}
