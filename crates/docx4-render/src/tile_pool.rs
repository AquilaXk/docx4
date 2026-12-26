// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::HashMap;
use std::sync::{Arc, RwLock};
#[cfg(not(target_arch = "wasm32"))]
use std::thread;

use docx4_layout::{DrawCmd, FontMetricsProvider, PageDisplayList, TrueTypeFontRegistry};
use docx4_metafile::clip_raster::render_metafile_to_rgba;
use docx4_metafile::MetafilePicture;
use docx4_ttf::colr_cpal::{ColrV0Table, CpalTable, ResolvedColorLayer, RgbaColor8};
use docx4_ttf::TrueTypeFont;
use docx4_units::{HalfPt, PointTwip};

use crate::dirty_bitboard::DirtyTileBitboard;
use crate::{
    page_dim_twip_to_px, parse_hex_rgb, rasterize_ttf_glyph, PagePixelRenderer, PlacedMetafile,
    RgbaPixmap,
};

pub fn render_page_parallel_tiles(
    page: &PageDisplayList,
    dpi: u32,
    fonts: &TrueTypeFontRegistry,
    tile_count: usize,
) -> RgbaPixmap {
    let width_px = page_dim_twip_to_px(page.width_twip, dpi);
    let height_px = page_dim_twip_to_px(page.height_twip, dpi);
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (width_px, height_px, tile_count);
        let mut single = PagePixelRenderer::new();
        return single.render_page(page, dpi, fonts);
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let workers = tile_count.clamp(1, (height_px as usize).clamp(1, 32));
        if workers <= 1 {
            let mut single = PagePixelRenderer::new();
            return single.render_page(page, dpi, fonts);
        }

        let rows_per_band = (height_px as usize).div_ceil(workers);
        let mut bands: Vec<(u32, u32)> = Vec::with_capacity(workers);
        let mut y_cur = 0u32;
        while y_cur < height_px {
            let h = (rows_per_band as u32).min(height_px - y_cur);
            bands.push((y_cur, h));
            y_cur += h;
        }

        let shared_glyph_cache = SharedTileGlyphMap::default();
        let shared_colr_cache = SharedColrCpalMap::default();
        let cache_ref = &shared_glyph_cache;
        let colr_ref = &shared_colr_cache;
        let band_outputs: Vec<Vec<u8>> = thread::scope(|scope| {
            let mut handles = Vec::with_capacity(bands.len());
            for &(band_y0, band_h) in &bands {
                handles.push(scope.spawn(move || {
                    render_horizontal_band(
                        cache_ref,
                        colr_ref,
                        page,
                        dpi,
                        fonts,
                        width_px,
                        band_y0 as i32,
                        band_h,
                    )
                }));
            }
            let mut collected = Vec::with_capacity(handles.len());
            for h in handles {
                collected.push(h.join().unwrap_or_default());
            }
            collected
        });

        let mut pixels = Vec::with_capacity((width_px as usize) * (height_px as usize) * 4);
        for b in band_outputs {
            pixels.extend_from_slice(&b);
        }
        RgbaPixmap {
            width: width_px,
            height: height_px,
            pixels,
        }
    }
}

pub fn render_pages_parallel(
    pages: &[PageDisplayList],
    dpi: u32,
    fonts: &TrueTypeFontRegistry,
    worker_threads: usize,
) -> Vec<RgbaPixmap> {
    if pages.is_empty() {
        return Vec::new();
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = worker_threads;
        let mut local = PagePixelRenderer::new();
        return pages
            .iter()
            .map(|p| local.render_page(p, dpi, fonts))
            .collect();
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let workers = worker_threads.clamp(1, 32);
        if pages.len() == 1 {
            return vec![render_page_parallel_tiles(&pages[0], dpi, fonts, workers)];
        }

        if pages.len() < workers {
            return pages
                .iter()
                .map(|p| render_page_parallel_tiles(p, dpi, fonts, workers))
                .collect();
        }
        let chunk_sz = pages.len().div_ceil(workers);
        thread::scope(|scope| {
            let mut handles = Vec::new();
            for chunk in pages.chunks(chunk_sz.max(1)) {
                handles.push(scope.spawn(move || {
                    let mut local = PagePixelRenderer::new();
                    chunk
                        .iter()
                        .map(|p| local.render_page(p, dpi, fonts))
                        .collect::<Vec<_>>()
                }));
            }
            let mut out = Vec::with_capacity(pages.len());
            for h in handles {
                if let Ok(part) = h.join() {
                    out.extend(part);
                }
            }
            out
        })
    }
}

const SHARED_TILE_GLYPH_CACHE_CAP: usize = 8192;
type TileGlyphKey = (usize, u16, i32, u32, bool, u8);
type SharedTileGlyphMap = RwLock<HashMap<TileGlyphKey, Arc<crate::CachedGlyphMask>>>;
pub(crate) type ColrFontKey = (usize, u16, u16);
pub(crate) type ColrCpalPair = Arc<(ColrV0Table, CpalTable)>;
type SharedColrCpalMap = RwLock<HashMap<ColrFontKey, Option<ColrCpalPair>>>;

pub(crate) fn parse_colr_cpal_for_font(ttf: &TrueTypeFont) -> Option<ColrCpalPair> {
    let colr_bytes = ttf.find_sfnt_table(*b"COLR", 0)?;
    let cpal_bytes = ttf.find_sfnt_table(*b"CPAL", 0)?;
    let colr = ColrV0Table::parse(colr_bytes)?;
    let cpal = CpalTable::parse(cpal_bytes)?;
    Some(Arc::new((colr, cpal)))
}

fn lookup_or_parse_shared_colr_cpal(
    cache: &SharedColrCpalMap,
    ttf: &TrueTypeFont,
) -> Option<ColrCpalPair> {
    let key = (
        ttf as *const TrueTypeFont as usize,
        ttf.units_per_em,
        ttf.num_glyphs,
    );
    if let Ok(rd) = cache.read() {
        if let Some(hit) = rd.get(&key) {
            return hit.clone();
        }
    }
    let parsed = parse_colr_cpal_for_font(ttf);
    if let Ok(mut wr) = cache.write() {
        wr.insert(key, parsed.clone());
    }
    parsed
}

/// Renders a page in parallel horizontal tiles and composites placed WMF/EMF/PICT metafiles.
pub fn render_page_parallel_tiles_with_metafiles(
    page: &PageDisplayList,
    metafiles: &[PlacedMetafile],
    dpi: u32,
    fonts: &TrueTypeFontRegistry,
    tile_count: usize,
) -> Result<RgbaPixmap, crate::RenderError> {
    render_page_parallel_tiles_with_metafiles_inner(page, metafiles, dpi, fonts, tile_count)
        .map_err(crate::RenderError::from)
}

fn render_page_parallel_tiles_with_metafiles_inner(
    page: &PageDisplayList,
    metafiles: &[PlacedMetafile],
    dpi: u32,
    fonts: &TrueTypeFontRegistry,
    tile_count: usize,
) -> Result<RgbaPixmap, String> {
    let mut pixmap = render_page_parallel_tiles(page, dpi, fonts, tile_count);
    for mf in metafiles {
        let x0 = mf.x_twip.to_px_i32(dpi);
        let y0 = mf.y_twip.to_px_i32(dpi);
        let pw = (((mf.x_twip.0 + mf.w_twip.0) * (dpi as i32) + 720) / 1440 - x0).max(1) as u32;
        let ph = (((mf.y_twip.0 + mf.h_twip.0) * (dpi as i32) + 720) / 1440 - y0).max(1) as u32;
        paint_metafile_picture(&mut pixmap, x0, y0, pw, ph, &mf.picture)?;
    }
    Ok(pixmap)
}

/// Incrementally re-renders only tiles marked dirty in `bitboard`, preserving clean tiles from `prev_pixmap`.
pub fn render_dirty_tiles_with_bitboard(
    page: &PageDisplayList,
    prev_pixmap: &RgbaPixmap,
    bitboard: &DirtyTileBitboard,
    dpi: u32,
    fonts: &TrueTypeFontRegistry,
    worker_threads: usize,
) -> RgbaPixmap {
    let width_px = page_dim_twip_to_px(page.width_twip, dpi);
    let height_px = page_dim_twip_to_px(page.height_twip, dpi);
    if prev_pixmap.width != width_px || prev_pixmap.height != height_px {
        return render_page_parallel_tiles(page, dpi, fonts, worker_threads);
    }
    if bitboard.is_empty() {
        return prev_pixmap.clone();
    }

    let bands = bitboard.coalesced_dirty_bands();
    let shared_glyph_cache = SharedTileGlyphMap::default();
    let shared_colr_cache = SharedColrCpalMap::default();
    let g_ref = &shared_glyph_cache;
    let c_ref = &shared_colr_cache;

    let rendered_bands: Vec<(u32, u32, Vec<u8>)> = {
        #[cfg(target_arch = "wasm32")]
        {
            let _ = worker_threads;
            bands
                .iter()
                .map(|&(y0, bh)| {
                    let buf = render_horizontal_band(
                        g_ref, c_ref, page, dpi, fonts, width_px, y0 as i32, bh,
                    );
                    (y0, bh, buf)
                })
                .collect()
        }
        #[cfg(not(target_arch = "wasm32"))]
        if bands.len() <= 1 || worker_threads <= 1 {
            bands
                .iter()
                .map(|&(y0, bh)| {
                    let buf = render_horizontal_band(
                        g_ref, c_ref, page, dpi, fonts, width_px, y0 as i32, bh,
                    );
                    (y0, bh, buf)
                })
                .collect()
        } else {
            thread::scope(|scope| {
                let mut handles = Vec::with_capacity(bands.len());
                for &(y0, bh) in &bands {
                    handles.push(scope.spawn(move || {
                        let buf = render_horizontal_band(
                            g_ref, c_ref, page, dpi, fonts, width_px, y0 as i32, bh,
                        );
                        (y0, bh, buf)
                    }));
                }
                handles.into_iter().filter_map(|h| h.join().ok()).collect()
            })
        }
    };

    let mut out = prev_pixmap.clone();
    let dirty_rects = bitboard.coalesced_dirty_rects();
    for (band_y0, band_h, band_pixels) in rendered_bands {
        let band_y1 = band_y0 + band_h;
        for rect in &dirty_rects {
            let ry0 = (rect.y0.max(0) as u32).max(band_y0);
            let ry1 = (rect.y1.max(0) as u32).min(band_y1);
            if ry0 >= ry1 {
                continue;
            }
            let rx0 = rect.x0.max(0) as u32;
            let rx1 = (rect.x1.max(0) as u32).min(width_px);
            if rx0 >= rx1 {
                continue;
            }
            let span_bytes = ((rx1 - rx0) as usize) * 4;
            for py in ry0..ry1 {
                let src_off = ((((py - band_y0) * width_px) + rx0) as usize) * 4;
                let dst_off = (((py * width_px) + rx0) as usize) * 4;
                out.pixels[dst_off..dst_off + span_bytes]
                    .copy_from_slice(&band_pixels[src_off..src_off + span_bytes]);
            }
        }
    }
    out
}

fn lookup_or_rasterize_shared_tile_glyph(
    cache: &SharedTileGlyphMap,
    key: TileGlyphKey,
    ttf: &TrueTypeFont,
) -> Arc<crate::CachedGlyphMask> {
    if let Ok(rd) = cache.read() {
        if let Some(hit) = rd.get(&key) {
            return Arc::clone(hit);
        }
    }
    let (_, gid, size_hps_raw, dpi, synth_italic, sub_q) = key;
    let built = Arc::new(rasterize_ttf_glyph(
        ttf,
        gid,
        HalfPt(size_hps_raw),
        dpi,
        synth_italic,
        (sub_q as f32) * 0.25,
    ));
    if let Ok(mut wr) = cache.write() {
        if wr.len() >= SHARED_TILE_GLYPH_CACHE_CAP {
            if let Some(k0) = wr.keys().next().copied() {
                wr.remove(&k0);
            }
        }
        wr.insert(key, Arc::clone(&built));
    }
    built
}

pub(crate) fn render_dirty_horizontal_band(
    page: &PageDisplayList,
    dpi: u32,
    fonts: &TrueTypeFontRegistry,
    width_px: u32,
    band_y0: i32,
    band_h: u32,
) -> Vec<u8> {
    let local_cache = SharedTileGlyphMap::default();
    let local_colr = SharedColrCpalMap::default();
    render_horizontal_band(
        &local_cache,
        &local_colr,
        page,
        dpi,
        fonts,
        width_px,
        band_y0,
        band_h,
    )
}

#[allow(clippy::too_many_arguments)]
fn render_horizontal_band(
    shared_glyph_cache: &SharedTileGlyphMap,
    shared_colr_cache: &SharedColrCpalMap,
    page: &PageDisplayList,
    dpi: u32,
    fonts: &TrueTypeFontRegistry,
    width_px: u32,
    band_y0: i32,
    band_h: u32,
) -> Vec<u8> {
    let band_y1 = band_y0 + (band_h as i32);
    let mut pixmap = RgbaPixmap::new_solid(width_px, band_h, [255, 255, 255, 255]);

    for cmd in &page.commands {
        match cmd {
            DrawCmd::FillRect {
                x,
                y,
                w,
                h,
                rgba_hex,
            } => {
                let x0 = x.to_px_i32(dpi);
                let y0 = y.to_px_i32(dpi);
                let pw = (((x.0 + w.0) * (dpi as i32) + 720) / 1440 - x0).max(1);
                let ph = (((y.0 + h.0) * (dpi as i32) + 720) / 1440 - y0).max(1);
                if y0 + ph <= band_y0 || y0 >= band_y1 {
                    continue;
                }
                let rgb = parse_hex_rgb(rgba_hex);
                pixmap.fill_rect(x0, y0 - band_y0, pw, ph, [rgb[0], rgb[1], rgb[2], 255]);
            }
            DrawCmd::StrokeRect {
                x,
                y,
                w,
                h,
                stroke_twip,
                rgba_hex,
            } => {
                let x0 = x.to_px_i32(dpi);
                let y0 = y.to_px_i32(dpi);
                let pw = (((x.0 + w.0) * (dpi as i32) + 720) / 1440 - x0).max(1);
                let ph = (((y.0 + h.0) * (dpi as i32) + 720) / 1440 - y0).max(1);
                let th = stroke_twip.to_px_i32(dpi).max(1);
                if y0 + ph + th <= band_y0 || y0 - th >= band_y1 {
                    continue;
                }
                let rgb = parse_hex_rgb(rgba_hex);
                pixmap.stroke_rect(x0, y0 - band_y0, pw, ph, th, [rgb[0], rgb[1], rgb[2], 255]);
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
                if y0 + ph <= band_y0 || y0 >= band_y1 {
                    continue;
                }
                let rad = radius_twip.to_px_i32(dpi).max(0);
                let fill_rgba = fill_hex.as_deref().map(|hx| {
                    let c = parse_hex_rgb(hx);
                    [c[0], c[1], c[2], 255]
                });
                let stroke_opt = stroke_hex.as_deref().map(|hx| {
                    let c = parse_hex_rgb(hx);
                    ([c[0], c[1], c[2], 255], stroke_twip.to_px_i32(dpi).max(1))
                });
                pixmap.draw_rounded_rect(x0, y0 - band_y0, pw, ph, rad, fill_rgba, stroke_opt);
            }
            DrawCmd::DrawImage { x, y, w, h, image } => {
                let x0 = x.to_px_i32(dpi);
                let y0 = y.to_px_i32(dpi);
                let pw = (((x.0 + w.0) * (dpi as i32) + 720) / 1440 - x0).max(1);
                let ph = (((y.0 + h.0) * (dpi as i32) + 720) / 1440 - y0).max(1);
                if y0 + ph <= band_y0 || y0 >= band_y1 {
                    continue;
                }
                pixmap.blit_decoded_image(x0, y0 - band_y0, pw, ph, image);
            }
            DrawCmd::DrawLine {
                x0,
                y0,
                x1,
                y1,
                stroke_twip,
                rgba_hex,
            } => {
                let px0 = x0.to_px_i32(dpi);
                let py0 = y0.to_px_i32(dpi);
                let px1 = x1.to_px_i32(dpi);
                let py1 = y1.to_px_i32(dpi);
                let th = stroke_twip.to_px_i32(dpi).max(1);
                let min_y = py0.min(py1) - th - 2;
                let max_y = py0.max(py1) + th + 2;
                if max_y < band_y0 || min_y >= band_y1 {
                    continue;
                }
                let rgb = parse_hex_rgb(rgba_hex);
                pixmap.draw_line(
                    px0,
                    py0 - band_y0,
                    px1,
                    py1 - band_y0,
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
                let base_y_px = baseline_y.to_px_f64(dpi as f64).floor() as i32;
                let approx_em = ((size_hps.0 * (dpi as i32)) / 144).max(16) + 24;
                if base_y_px + approx_em < band_y0 || base_y_px - approx_em * 2 >= band_y1 {
                    continue;
                }
                let rgb = parse_hex_rgb(color_hex);
                let fg_color = RgbaColor8 {
                    r: rgb[0],
                    g: rgb[1],
                    b: rgb[2],
                    a: 255,
                };
                let mut pen_x_f = x.to_px_f64(dpi as f64) as f32;

                for ch in text.chars() {
                    let (ttf_opt, synth_italic) =
                        fonts.resolve_ttf_styled(font_family, *bold, *italic, ch);
                    if let Some(ttf) = ttf_opt {
                        let gid = ttf.glyph_id(ch);
                        if gid != 0 {
                            let ix = pen_x_f.floor() as i32;
                            let painted_colr =
                                lookup_or_parse_shared_colr_cpal(shared_colr_cache, ttf)
                                    .and_then(|pair| {
                                        pair.0.resolve_glyph_layers(gid, &pair.1, 0, fg_color)
                                    })
                                    .filter(|layers| !layers.is_empty())
                                    .map(|layers| {
                                        paint_colr_glyph_layers(
                                            &mut pixmap,
                                            ttf,
                                            &layers,
                                            *size_hps,
                                            dpi,
                                            ix,
                                            base_y_px - band_y0,
                                            rgb,
                                        );
                                    })
                                    .is_some();

                            if !painted_colr {
                                let sub_q = (((pen_x_f - (ix as f32)) * 4.0).floor() as u8).min(3);
                                let gkey = (
                                    ttf as *const _ as usize,
                                    gid,
                                    size_hps.0,
                                    dpi,
                                    synth_italic,
                                    sub_q,
                                );
                                let mask = lookup_or_rasterize_shared_tile_glyph(
                                    shared_glyph_cache,
                                    gkey,
                                    ttf,
                                );
                                if mask.width > 0 && mask.height > 0 {
                                    pixmap.blit_alpha_mask(
                                        ix + mask.offset_x,
                                        base_y_px + mask.offset_y - band_y0,
                                        mask.width,
                                        mask.height,
                                        &mask.alpha,
                                        rgb,
                                    );
                                }
                            }
                        } else {
                            crate::draw_fallback_bullet_glyph(
                                &mut pixmap,
                                ch,
                                pen_x_f,
                                base_y_px - band_y0,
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
                let mut min_y = f32::INFINITY;
                let mut max_y = f32::NEG_INFINITY;
                let y_shift = band_y0 as f32;
                let pts_px: Vec<(f32, f32)> = points
                    .iter()
                    .map(|pt: &PointTwip| {
                        let px = pt.x.to_px_f64(dpi as f64) as f32;
                        let py = pt.y.to_px_f64(dpi as f64) as f32;
                        min_y = min_y.min(py);
                        max_y = max_y.max(py);
                        (px, py - y_shift)
                    })
                    .collect();
                if (max_y.ceil() as i32) < band_y0 || (min_y.floor() as i32) >= band_y1 {
                    continue;
                }
                let rgb = parse_hex_rgb(fill_hex);
                pixmap.fill_polygon_aa(&pts_px, [rgb[0], rgb[1], rgb[2], 255]);
            }
            DrawCmd::StrokePolyline {
                points,
                closed,
                stroke_twip,
                dash,
                rgba_hex,
            } => {
                let stroke_px = (stroke_twip.to_px_f64(dpi as f64) as f32).max(1.0);
                let mut min_y = f32::INFINITY;
                let mut max_y = f32::NEG_INFINITY;
                let y_shift = band_y0 as f32;
                let pts_px: Vec<(f32, f32)> = points
                    .iter()
                    .map(|pt: &PointTwip| {
                        let px = pt.x.to_px_f64(dpi as f64) as f32;
                        let py = pt.y.to_px_f64(dpi as f64) as f32;
                        min_y = min_y.min(py);
                        max_y = max_y.max(py);
                        (px, py - y_shift)
                    })
                    .collect();
                let pad = (stroke_px.ceil() as i32) + 2;
                if (max_y.ceil() as i32) + pad < band_y0 || (min_y.floor() as i32) - pad >= band_y1
                {
                    continue;
                }
                let rgb = parse_hex_rgb(rgba_hex);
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

    pixmap.pixels
}

pub fn downsample_thumbnail(src: &RgbaPixmap, max_width: u32, max_height: u32) -> RgbaPixmap {
    if src.width == 0 || src.height == 0 || max_width == 0 || max_height == 0 {
        return RgbaPixmap::new_solid(1, 1, [255, 255, 255, 255]);
    }
    let scale = ((max_width as f64) / (src.width as f64))
        .min((max_height as f64) / (src.height as f64))
        .min(1.0);
    let dst_w = (((src.width as f64) * scale).round() as u32).max(1);
    let dst_h = (((src.height as f64) * scale).round() as u32).max(1);
    let mut out = RgbaPixmap::new_solid(dst_w, dst_h, [255, 255, 255, 255]);

    for dy in 0..dst_h {
        let sy0 = ((dy as u64) * (src.height as u64) / (dst_h as u64)) as u32;
        let sy1 = ((((dy + 1) as u64) * (src.height as u64) / (dst_h as u64)) as u32)
            .max(sy0 + 1)
            .min(src.height);
        for dx in 0..dst_w {
            let sx0 = ((dx as u64) * (src.width as u64) / (dst_w as u64)) as u32;
            let sx1 = ((((dx + 1) as u64) * (src.width as u64) / (dst_w as u64)) as u32)
                .max(sx0 + 1)
                .min(src.width);
            let mut acc = [0u64; 4];
            let mut cnt = 0u64;
            for sy in sy0..sy1 {
                for sx in sx0..sx1 {
                    let off = (((sy * src.width) + sx) as usize) * 4;
                    acc[0] += src.pixels[off] as u64;
                    acc[1] += src.pixels[off + 1] as u64;
                    acc[2] += src.pixels[off + 2] as u64;
                    acc[3] += src.pixels[off + 3] as u64;
                    cnt += 1;
                }
            }
            let doff = (((dy * dst_w) + dx) as usize) * 4;
            for (slot, &sum) in out.pixels[doff..doff + 4].iter_mut().zip(&acc) {
                if let Some(avg) = sum.checked_div(cnt) {
                    *slot = avg as u8;
                }
            }
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
pub fn paint_colr_glyph_layers(
    pixmap: &mut RgbaPixmap,
    ttf: &TrueTypeFont,
    layers: &[ResolvedColorLayer],
    size_hps: HalfPt,
    dpi: u32,
    pen_x_px: i32,
    baseline_y_px: i32,
    fg_rgb: [u8; 3],
) {
    for layer in layers {
        let mask = rasterize_ttf_glyph(ttf, layer.layer_glyph_id, size_hps, dpi, false, 0.0);
        if mask.width > 0 && mask.height > 0 {
            let (rgb, layer_alpha) = if layer.uses_foreground_text_color {
                (fg_rgb, 255u8)
            } else {
                ([layer.color.r, layer.color.g, layer.color.b], layer.color.a)
            };
            if layer_alpha == 255 {
                pixmap.blit_alpha_mask(
                    pen_x_px + mask.offset_x,
                    baseline_y_px + mask.offset_y,
                    mask.width,
                    mask.height,
                    &mask.alpha,
                    rgb,
                );
            } else if layer_alpha > 0 {
                let scaled: Vec<u8> = mask
                    .alpha
                    .iter()
                    .map(|&a| (((a as u32) * (layer_alpha as u32) + 127) / 255) as u8)
                    .collect();
                pixmap.blit_alpha_mask(
                    pen_x_px + mask.offset_x,
                    baseline_y_px + mask.offset_y,
                    mask.width,
                    mask.height,
                    &scaled,
                    rgb,
                );
            }
        }
    }
}

pub fn paint_metafile_picture(
    pixmap: &mut RgbaPixmap,
    dst_x: i32,
    dst_y: i32,
    dst_w: u32,
    dst_h: u32,
    pic: &MetafilePicture,
) -> Result<(), crate::RenderError> {
    paint_metafile_picture_inner(pixmap, dst_x, dst_y, dst_w, dst_h, pic)
        .map_err(crate::RenderError::from)
}

fn paint_metafile_picture_inner(
    pixmap: &mut RgbaPixmap,
    dst_x: i32,
    dst_y: i32,
    dst_w: u32,
    dst_h: u32,
    pic: &MetafilePicture,
) -> Result<(), String> {
    let img = render_metafile_to_rgba(pic, dst_w.max(1), dst_h.max(1))
        .map_err(|e| format!("metafile raster error: {:?}", e))?;
    pixmap.blit_decoded_image(dst_x, dst_y, dst_w as i32, dst_h as i32, &img);
    Ok(())
}
