// SPDX-License-Identifier: MIT OR Apache-2.0
#![forbid(unsafe_code)]

use std::f32::consts::TAU;

use docx4_layout::{
    DrawCmd, FontMetricsProvider, LayoutEngine, PageDisplayList, TrueTypeFontRegistry,
};
use docx4_metafile::{
    BrushSpec, ColorRgba, MetafileCommand, MetafileFormat, MetafilePicture, PenSpec, RectF,
};
use docx4_render::{
    apply_drop_shadow, apply_inner_shadow, apply_outer_glow, apply_soft_edges,
    apply_vertical_reflection, blend_over_packed_u32, box_blur_3pass_rgba,
    collect_page_obstacle_rects, composite_pixel, composite_pixmap, gaussian_blur_rgba,
    morton_decode_2d, morton_encode_2d, pack_rgba_u32, paint_colr_glyph_layers,
    render_dirty_tiles_with_bitboard, render_page_parallel_tiles,
    render_page_parallel_tiles_with_metafiles, solve_hit_probe_callouts, unpack_rgba_u32,
    AtlasGlyphKey, AtlasLayoutMode, BlendMode, CachedGlyphMask, ColorInterpolation,
    ConicalGradient, DirtyTileBitboard, DropShadowSpec, FillRule, GradientStop, HitProbeOverlay,
    InnerShadowSpec, LineCap, LineJoin, LinearGradient, MortonGlyphAtlas, OuterGlowSpec,
    PageEditorOverlay, PagePixelRenderer, PaintShader, PatternKind, PixelRect, PlacedMetafile,
    PorterDuffOp, ProceduralPattern, RadialGradient, ReflectionSpec, RgbaPixmap, SoftEdgeSpec,
    SpreadMode, StrokeStyle, VectorPath,
};
use docx4_style::StyleSheet;
use docx4_ttf::colr_cpal::{synthesize_cpal_colr_pair, ColrV0Table, CpalTable, RgbaColor8};
use docx4_units::{HalfPt, Twip};

fn ref_blend_over(dst: [u8; 4], src: [u8; 4]) -> [u8; 4] {
    let sa = src[3] as u32;
    if sa == 255 {
        return src;
    }
    let inv = 255 - sa;
    [
        (((src[0] as u32) * sa + (dst[0] as u32) * inv + 127) / 255) as u8,
        (((src[1] as u32) * sa + (dst[1] as u32) * inv + 127) / 255) as u8,
        (((src[2] as u32) * sa + (dst[2] as u32) * inv + 127) / 255) as u8,
        (sa + (((dst[3] as u32) * inv + 127) / 255)).min(255) as u8,
    ]
}

#[test]
fn swar_blend_over_packed_u32_is_bit_exact_against_reference() {
    let sample_vals = [0u8, 1, 17, 64, 127, 128, 191, 254, 255];
    for sa in 0..=255u8 {
        for &sr in &sample_vals {
            for &dr in &sample_vals {
                let src = [sr, sr.wrapping_add(37), 255 - sr, sa];
                let dst = [dr, 255 - dr, dr.wrapping_add(73), 255 - (sa / 2)];
                let got = unpack_rgba_u32(blend_over_packed_u32(
                    pack_rgba_u32(dst),
                    pack_rgba_u32(src),
                ));
                let exp = ref_blend_over(dst, src);
                assert_eq!(got, exp, "mismatch for dst={dst:?} src={src:?}");
            }
        }
    }
}

fn empty_page(width_twip: Twip, height_twip: Twip) -> PageDisplayList {
    PageDisplayList {
        page_index: 0,
        width_twip,
        height_twip,
        commands: Vec::new(),
        placed_lines: Vec::new(),
        placed_shapes: Vec::new(),
        placed_charts: Vec::new(),
        placed_math_boxes: Vec::new(),
    }
}

#[test]
fn baseline_floor_parity_fractional_y_and_tile_zero_lsb() {
    let fonts = TrueTypeFontRegistry::load_system_word_compatible_defaults();
    let mut page = empty_page(Twip(5760), Twip(5760));
    let y_frac_hi = Twip(1928);
    let y_exact_floor = Twip(1920);
    page.commands.push(DrawCmd::DrawGlyphCluster {
        font_family: "Carlito".to_string(),
        size_hps: HalfPt(24),
        bold: false,
        italic: false,
        color_hex: "000000".to_string(),
        x: Twip(480),
        baseline_y: y_frac_hi,
        text: "H".to_string(),
    });
    page.commands.push(DrawCmd::DrawGlyphCluster {
        font_family: "Carlito".to_string(),
        size_hps: HalfPt(24),
        bold: false,
        italic: false,
        color_hex: "000000".to_string(),
        x: Twip(960),
        baseline_y: y_exact_floor,
        text: "H".to_string(),
    });

    let mut r = PagePixelRenderer::new();
    let single = r.render_page(&page, 150, &fonts);
    let par = render_page_parallel_tiles(&page, 150, &fonts, 4);
    assert_eq!(
        single.pixels, par.pixels,
        "parallel bands must match single-thread 0 LSB"
    );

    let first_ink_y = |x_start: u32, x_end: u32| -> u32 {
        for y in 0..single.height {
            for x in x_start..x_end {
                let o = ((y * single.width + x) as usize) * 4;
                if single.pixels[o] < 240 {
                    return y;
                }
            }
        }
        0
    };
    let top_hi = first_ink_y(40, 90);
    let top_lo = first_ink_y(90, 140);
    assert_eq!(
        top_hi, top_lo,
        "1928 twip (200.83px) must floor to 200px matching 1920 twip (200.0px)"
    );
}

#[test]
fn colr_cpal_color_layers_render_multi_color_and_preserve_alpha() {
    let fonts = TrueTypeFontRegistry::load_system_word_compatible_defaults();
    let ttf = fonts
        .resolve_ttf("Carlito", false, 'A')
        .expect("resolve Carlito");
    let gid_a = ttf.glyph_id('A');
    let gid_o = ttf.glyph_id('O');
    assert!(gid_a != 0 && gid_o != 0);

    let (cpal_bytes, colr_bytes) = synthesize_cpal_colr_pair(
        gid_a,
        &[
            (
                gid_o,
                RgbaColor8 {
                    r: 220,
                    g: 30,
                    b: 30,
                    a: 255,
                },
                false,
            ),
            (
                gid_a,
                RgbaColor8 {
                    r: 20,
                    g: 80,
                    b: 230,
                    a: 180,
                },
                false,
            ),
        ],
    );
    let cpal = CpalTable::parse(&cpal_bytes).expect("parse CPAL");
    let colr = ColrV0Table::parse(&colr_bytes).expect("parse COLR");
    let layers = colr
        .resolve_glyph_layers(
            gid_a,
            &cpal,
            0,
            RgbaColor8 {
                r: 0,
                g: 0,
                b: 0,
                a: 255,
            },
        )
        .expect("resolve color layers");

    let mut pix = RgbaPixmap::new_solid(120, 120, [255, 255, 255, 255]);
    paint_colr_glyph_layers(&mut pix, ttf, &layers, HalfPt(64), 150, 20, 90, [0, 0, 0]);
    let has_red = pix
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .any(|p| p[0] > 170 && p[2] < 100);
    let has_blue = pix
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .any(|p| p[2] > 160 && p[0] < 120);
    assert!(
        has_red && has_blue,
        "expected both red and blue COLR glyph layers"
    );
}

#[test]
fn metafile_pipeline_single_and_parallel_tiles_match_zero_lsb() {
    let fonts = TrueTypeFontRegistry::load_system_word_compatible_defaults();
    let page = empty_page(Twip(4320), Twip(4320));
    let pic = MetafilePicture {
        format: MetafileFormat::Emf,
        bounds_twip: RectF {
            left: 0.0,
            top: 0.0,
            right: 200.0,
            bottom: 200.0,
        },
        commands: vec![MetafileCommand::DrawRect {
            rect: RectF {
                left: 10.0,
                top: 10.0,
                right: 190.0,
                bottom: 190.0,
            },
            corner_rx: 0.0,
            corner_ry: 0.0,
            pen: Some(PenSpec {
                color: ColorRgba {
                    r: 220,
                    g: 40,
                    b: 40,
                    a: 255,
                },
                width_twip: 6.0,
                ..PenSpec::default()
            }),
            brush: Some(BrushSpec::Solid(ColorRgba {
                r: 22,
                g: 120,
                b: 200,
                a: 255,
            })),
        }],
        record_count: 1,
    };
    let metafiles = vec![PlacedMetafile {
        x_twip: Twip(720),
        y_twip: Twip(720),
        w_twip: Twip(2160),
        h_twip: Twip(2160),
        picture: pic,
    }];

    let mut r = PagePixelRenderer::new();
    let single = r
        .render_page_with_metafiles(&page, &metafiles, 150, &fonts)
        .expect("render single metafile");
    let parallel = render_page_parallel_tiles_with_metafiles(&page, &metafiles, 150, &fonts, 4)
        .expect("render parallel metafile");
    assert_eq!(single.pixels, parallel.pixels);
    let blue_count = single
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[2] > 150 && p[0] < 80)
        .count();
    assert!(
        blue_count > 5000,
        "expected metafile raster pixels, got {blue_count}"
    );
}

#[test]
fn hit_probe_overlay_callouts_never_overlap_smartart_or_each_other() {
    let fonts = TrueTypeFontRegistry::load_system_word_compatible_defaults();
    let mut page = empty_page(Twip(11906), Twip(16838));
    for i in 0..3 {
        page.commands.push(DrawCmd::FillRoundedRect {
            x: Twip(1800 + i * 2800),
            y: Twip(2400),
            w: Twip(2400),
            h: Twip(1400),
            radius_twip: Twip(140),
            fill_hex: Some("DBEAFE".to_string()),
            stroke_hex: Some("1D4ED8".to_string()),
            stroke_twip: Twip(20),
        });
    }
    let obstacles = collect_page_obstacle_rects(&page, 150, 1240, 1754);
    let probes = vec![
        (780, 320, 210, 23),
        (810, 328, 200, 23),
        (840, 336, 190, 23),
        (520, 320, 220, 23),
    ];
    let placements = solve_hit_probe_callouts(&probes, &obstacles, 1240, 1754);
    assert_eq!(placements.len(), 4);

    for (i, placement) in placements.iter().enumerate() {
        let a = placement.pill_rect;
        assert!(a.x0 >= 0 && a.x1 <= 1240 && a.y0 >= 0 && a.y1 <= 1754);
        assert!(placement.leader_points.len() >= 2);
        for (j, other) in placements.iter().enumerate().skip(i + 1) {
            assert_eq!(
                a.overlap_area(other.pill_rect),
                0,
                "callout pills {i} and {j} must not overlap"
            );
        }
        for &ob in &obstacles {
            assert_eq!(
                a.overlap_area(ob),
                0,
                "callout pill {i} must not overlap SmartArt obstacle {ob:?}"
            );
        }
    }

    let mut overlay = PageEditorOverlay::default();
    overlay.hit_probes.push(HitProbeOverlay {
        x_twip: Twip(7800),
        y_twip: Twip(3100),
        label: "SmartArt(id=703)->off=4".to_string(),
        color_hex: "047857".to_string(),
    });
    overlay.hit_probes.push(HitProbeOverlay {
        x_twip: Twip(7900),
        y_twip: Twip(3180),
        label: "ChartML(s0,pt2=84)".to_string(),
        color_hex: "1D4ED8".to_string(),
    });
    let mut renderer = PagePixelRenderer::new();
    let pix = renderer.render_page_with_overlay(&page, 150, &fonts, &overlay);
    assert!(pix
        .encode_png()
        .expect("encode overlay PNG")
        .starts_with(b"\x89PNG\r\n\x1a\n"));
}

#[test]
fn dirty_tile_bitboard_operations_and_multiword_iteration() {
    let mut bb = DirtyTileBitboard::new(1240, 1754, 64);
    assert_eq!(bb.grid_dims(), (20, 28));
    assert!(bb.is_empty());

    bb.mark_dirty_rect(100, 100, 180, 90);
    assert!(bb.is_dirty(1, 1) && bb.is_dirty(4, 2));
    assert!(!bb.is_dirty(0, 0));
    let expected_count = bb.dirty_count();
    let iter_tiles: Vec<(u32, u32)> = bb.iter_dirty_tiles().collect();
    assert_eq!(iter_tiles.len() as u32, expected_count);

    bb.mark_tile(19, 27);
    let mut cursor = 0usize;
    let mut visited = Vec::new();
    while let Some((flat, tx, ty)) = bb.next_dirty_tile(cursor) {
        visited.push((tx, ty));
        cursor = flat + 1;
    }
    assert_eq!(visited.last().copied(), Some((19, 27)));
    assert_eq!(visited.len() as u32, bb.dirty_count());

    let mut other = DirtyTileBitboard::new(1240, 1754, 64);
    other.mark_tile(19, 27);
    other.mark_tile(0, 0);
    bb.intersect_with(&other);
    assert_eq!(bb.dirty_count(), 1);
    assert!(bb.is_dirty(19, 27));

    bb.union_with(&other);
    assert_eq!(bb.dirty_count(), 2);
    bb.clear_tile(19, 27);
    assert_eq!(bb.dirty_count(), 1);
    let bands = bb.coalesced_dirty_bands();
    assert_eq!(bands, vec![(0, 64)]);
}

#[test]
fn incremental_dirty_bitboard_rendering_matches_full_page_zero_lsb() {
    let xml = b"<?xml version=\"1.0\" encoding=\"UTF-8\"?><w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:body><w:p><w:r><w:t>Dirty Bitboard Parity Test</w:t></w:r></w:p><w:sectPr><w:pgSz w:w=\"5760\" w:h=\"5760\"/><w:pgMar w:top=\"720\" w:bottom=\"720\" w:left=\"720\" w:right=\"720\"/></w:sectPr></w:body></w:document>";
    let doc = docx4_model::parse_document_xml(xml, &Default::default()).expect("parse doc");
    let fonts = TrueTypeFontRegistry::load_system_word_compatible_defaults();
    let mut layout = LayoutEngine::default();
    let mut pages = layout.layout_document(&doc, &StyleSheet::default(), &fonts);

    let mut renderer = PagePixelRenderer::new();
    let prev = renderer.render_page(&pages[0], 150, &fonts);

    pages[0].commands.push(DrawCmd::FillRect {
        x: Twip(1440),
        y: Twip(2160),
        w: Twip(1440),
        h: Twip(720),
        rgba_hex: "059669".to_string(),
    });
    let mut bb = DirtyTileBitboard::new(prev.width, prev.height, 64);
    bb.mark_dirty_rect(145, 220, 160, 85);

    let incremental = render_dirty_tiles_with_bitboard(&pages[0], &prev, &bb, 150, &fonts, 2);
    let full = renderer.render_page(&pages[0], 150, &fonts);
    assert_eq!(
        incremental.pixels, full.pixels,
        "incremental dirty bitboard render must match full page 0 LSB"
    );
}

#[test]
fn morton_z_order_bijection_and_atlas_lru_eviction() {
    for y in 0..64u32 {
        for x in 0..64u32 {
            assert_eq!(morton_decode_2d(morton_encode_2d(x, y)), (x, y));
        }
    }
    assert_eq!(
        morton_decode_2d(morton_encode_2d(65535, 43210)),
        (65535, 43210)
    );

    for mode in [AtlasLayoutMode::Linear, AtlasLayoutMode::MortonZOrder] {
        let mut atlas = MortonGlyphAtlas::new(128, 128, mode, 32);
        let mut masks = Vec::new();
        for gid in 1..=48u16 {
            let alpha: Vec<u8> = (0..12 * 14)
                .map(|i| ((i * 13 + gid as usize * 7) % 256) as u8)
                .collect();
            let mask = CachedGlyphMask {
                offset_x: 1,
                offset_y: -10,
                width: 12,
                height: 14,
                alpha: alpha.clone(),
            };
            let key = AtlasGlyphKey {
                font_addr: 1,
                font_upem: 2048,
                font_num_glyphs: 500,
                gid,
                size_hps: 22,
                dpi: 150,
                bold: false,
                italic: false,
                subpx_x_quarter: 0,
            };
            let slot = atlas.insert(key, &mask).expect("insert glyph");
            assert_eq!(
                atlas.extract_slot_alpha(slot),
                alpha,
                "roundtrip mismatch for {mode:?}"
            );
            masks.push((key, alpha));
        }
        assert!(
            atlas.stats().evictions > 0,
            "expected LRU eviction when exceeding max_entries"
        );
        let last_key = masks.last().expect("last key").0;
        assert!(
            atlas.get(&last_key).is_some(),
            "most recent glyph must survive LRU eviction"
        );
    }
}

#[test]
fn morton_atlas_renderer_matches_default_renderer_zero_lsb() {
    let xml = b"<?xml version=\"1.0\" encoding=\"UTF-8\"?><w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:body><w:p><w:r><w:t>Morton Z-Order Atlas 0-LSB Parity \xED\x95\x9C\xEA\xB8\x80</w:t></w:r></w:p><w:sectPr><w:pgSz w:w=\"7200\" w:h=\"4320\"/><w:pgMar w:top=\"720\" w:bottom=\"720\" w:left=\"720\" w:right=\"720\"/></w:sectPr></w:body></w:document>";
    let doc = docx4_model::parse_document_xml(xml, &Default::default()).expect("parse doc");
    let fonts = TrueTypeFontRegistry::load_system_word_compatible_defaults();
    let mut layout = LayoutEngine::default();
    let pages = layout.layout_document(&doc, &StyleSheet::default(), &fonts);

    let mut default_r = PagePixelRenderer::new();
    let mut atlas_r =
        PagePixelRenderer::with_morton_atlas(512, 512, AtlasLayoutMode::MortonZOrder, 2048);
    let p_default = default_r.render_page(&pages[0], 150, &fonts);
    let p_atlas = atlas_r.render_page(&pages[0], 150, &fonts);
    assert_eq!(
        p_default.pixels, p_atlas.pixels,
        "Morton atlas render must match default cache 0 LSB"
    );
    let stats = atlas_r.morton_atlas_stats().expect("atlas stats");
    assert!(stats.misses > 0 && stats.used_pixels > 0);
}

#[test]
fn vector_path_bezier_flattening_and_evenodd_vs_nonzero_fill() {
    let mut nested = VectorPath::rect(10.0, 10.0, 80.0, 80.0);
    nested
        .move_to(30.0, 30.0)
        .line_to(70.0, 30.0)
        .line_to(70.0, 70.0)
        .line_to(30.0, 70.0)
        .close();

    let mut pix_eo = RgbaPixmap::new_solid(100, 100, [255, 255, 255, 255]);
    let mut pix_nz = RgbaPixmap::new_solid(100, 100, [255, 255, 255, 255]);
    pix_eo.fill_path_aa(&nested, FillRule::EvenOdd, [20, 40, 200, 255]);
    pix_nz.fill_path_aa(&nested, FillRule::NonZero, [20, 40, 200, 255]);

    let center_off = (50 * 100 + 50) * 4;
    assert_eq!(
        &pix_eo.pixels[center_off..center_off + 3],
        &[255, 255, 255],
        "EvenOdd must carve center hole"
    );
    assert_eq!(
        &pix_nz.pixels[center_off..center_off + 3],
        &[20, 40, 200],
        "NonZero must fill same-winding interior"
    );

    let ellipse = VectorPath::ellipse(50.0, 50.0, 35.0, 22.0);
    let mut pix_el = RgbaPixmap::new_solid(100, 100, [255, 255, 255, 255]);
    pix_el.fill_path_aa(&ellipse, FillRule::NonZero, [15, 118, 110, 255]);
    let area = pix_el
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[0] < 200)
        .count() as f32;
    let exact_area = std::f32::consts::PI * 35.0 * 22.0;
    assert!(
        (area - exact_area).abs() < 80.0,
        "ellipse area {area} should closely match pi*a*b ({exact_area})"
    );
}

#[test]
fn stroke_expansion_caps_joins_miter_limit_and_dash_offset() {
    let line = VectorPath::from_points(&[(20.0, 30.0), (80.0, 30.0)], false);
    let mut pix_butt = RgbaPixmap::new_solid(100, 60, [255, 255, 255, 255]);
    let mut pix_sq = RgbaPixmap::new_solid(100, 60, [255, 255, 255, 255]);
    let mut pix_rnd = RgbaPixmap::new_solid(100, 60, [255, 255, 255, 255]);
    pix_butt.stroke_path_aa(
        &line,
        &StrokeStyle {
            width: 10.0,
            cap: LineCap::Butt,
            ..StrokeStyle::default()
        },
        [0, 0, 0, 255],
    );
    pix_sq.stroke_path_aa(
        &line,
        &StrokeStyle {
            width: 10.0,
            cap: LineCap::Square,
            ..StrokeStyle::default()
        },
        [0, 0, 0, 255],
    );
    pix_rnd.stroke_path_aa(
        &line,
        &StrokeStyle {
            width: 10.0,
            cap: LineCap::Round,
            ..StrokeStyle::default()
        },
        [0, 0, 0, 255],
    );

    let count_ink = |p: &RgbaPixmap| {
        p.pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|c| c[0] < 128)
            .count()
    };
    assert!(count_ink(&pix_sq) > count_ink(&pix_rnd));
    assert!(count_ink(&pix_rnd) > count_ink(&pix_butt));

    let sharp = VectorPath::from_points(&[(20.0, 20.0), (70.0, 40.0), (20.0, 44.0)], false);
    let mut pix_miter = RgbaPixmap::new_solid(120, 80, [255, 255, 255, 255]);
    pix_miter.stroke_path_aa(
        &sharp,
        &StrokeStyle {
            width: 8.0,
            cap: LineCap::Butt,
            join: LineJoin::Miter { limit: 2.0 },
            ..StrokeStyle::default()
        },
        [20, 20, 20, 255],
    );
    let spike_px = pix_miter.pixels[(40 * 120 + 100) * 4];
    assert_eq!(
        spike_px, 255,
        "miter limit must clamp sharp-angle spike via bevel fallback"
    );

    let mut pix_dash = RgbaPixmap::new_solid(120, 40, [255, 255, 255, 255]);
    pix_dash.stroke_path_aa(
        &VectorPath::from_points(&[(10.0, 20.0), (110.0, 20.0)], false),
        &StrokeStyle {
            width: 4.0,
            dash_array: vec![10.0, 10.0],
            dash_offset: 5.0,
            ..StrokeStyle::default()
        },
        [180, 20, 20, 255],
    );
    let dash_ink = pix_dash
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|c| c[1] < 128)
        .count();
    assert!(
        dash_ink > 140 && dash_ink < 280,
        "expected ~50% duty-cycle dashed ink, got {dash_ink}"
    );
}

#[test]
fn linear_gradient_spread_modes_and_srgb_vs_linear_interp() {
    let stops = vec![
        GradientStop {
            offset: 0.0,
            rgba: [0, 0, 0, 255],
        },
        GradientStop {
            offset: 1.0,
            rgba: [255, 255, 255, 255],
        },
    ];
    let g_srgb = LinearGradient {
        x0: 0.0,
        y0: 0.0,
        x1: 100.0,
        y1: 0.0,
        spread: SpreadMode::Pad,
        interp: ColorInterpolation::Srgb,
        stops: stops.clone(),
    };
    let g_lin = LinearGradient {
        interp: ColorInterpolation::LinearRgb,
        ..g_srgb.clone()
    };
    let mid_srgb = g_srgb.sample(50.0, 0.0)[0];
    let mid_lin = g_lin.sample(50.0, 0.0)[0];
    assert!((mid_srgb as i32 - 128).abs() <= 2);
    assert!(
        mid_lin > 180 && mid_lin < 195,
        "linear-light 0.5 encodes to ~188 in sRGB, got {mid_lin}"
    );

    let g_reflect = LinearGradient {
        spread: SpreadMode::Reflect,
        ..g_srgb.clone()
    };
    let g_repeat = LinearGradient {
        spread: SpreadMode::Repeat,
        ..g_srgb
    };
    assert!((g_reflect.sample(150.0, 0.0)[0] as i32 - 128).abs() <= 2);
    assert!(g_reflect.sample(200.0, 0.0)[0] < 5);
    assert!(g_repeat.sample(105.0, 0.0)[0] < 20);
}

#[test]
fn radial_two_circle_focal_and_conical_gradients() {
    let stops = vec![
        GradientStop {
            offset: 0.0,
            rgba: [255, 0, 0, 255],
        },
        GradientStop {
            offset: 1.0,
            rgba: [0, 0, 255, 255],
        },
    ];
    let focal = RadialGradient {
        cx0: 35.0,
        cy0: 50.0,
        r0: 2.0,
        cx1: 50.0,
        cy1: 50.0,
        r1: 40.0,
        spread: SpreadMode::Pad,
        interp: ColorInterpolation::Srgb,
        stops: stops.clone(),
    };
    assert!(
        focal.sample(35.0, 50.0)[0] > 240,
        "focal center must be red"
    );
    assert!(focal.sample(89.0, 50.0)[2] > 240, "outer rim must be blue");

    let cone = ConicalGradient {
        cx: 50.0,
        cy: 50.0,
        start_angle_rad: 0.0,
        sweep_angle_rad: TAU,
        spread: SpreadMode::Repeat,
        interp: ColorInterpolation::Srgb,
        stops,
    };
    let mut pix = RgbaPixmap::new_solid(100, 100, [255, 255, 255, 255]);
    pix.fill_path_shader(
        &VectorPath::ellipse(50.0, 50.0, 40.0, 40.0),
        FillRule::NonZero,
        &PaintShader::Conical(cone),
    );
    let right_px = &pix.pixels[(50 * 100 + 80) * 4..][..3];
    let top_px = &pix.pixels[(20 * 100 + 50) * 4..][..3];
    assert!(
        right_px[0] > 230 && top_px[2] > 160,
        "conical sweep must rotate colors around center"
    );
}

#[test]
fn procedural_patterns_hatch_checkerboard_polka_dots() {
    for kind in [
        PatternKind::HatchHorizontal,
        PatternKind::HatchVertical,
        PatternKind::HatchDiag45,
        PatternKind::HatchDiag135,
        PatternKind::CrossHatch,
        PatternKind::DiagCrossHatch,
        PatternKind::Checkerboard,
        PatternKind::PolkaDots,
    ] {
        let pat = ProceduralPattern {
            kind,
            fg_rgba: [20, 40, 180, 255],
            bg_rgba: [255, 255, 255, 255],
            spacing_px: 10.0,
            stroke_px: 2.5,
        };
        let mut pix = RgbaPixmap::new_solid(60, 60, [255, 255, 255, 255]);
        pix.fill_rect_shader(0, 0, 60, 60, &PaintShader::Pattern(pat));
        let fg_cnt = pix
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[0] < 120)
            .count();
        let bg_cnt = pix
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[0] > 200)
            .count();
        assert!(
            fg_cnt >= 120 && bg_cnt > 300,
            "pattern {kind:?} expected balanced fg={fg_cnt} bg={bg_cnt}"
        );
    }
}

#[test]
fn porter_duff_compositing_and_pdf_blend_modes() {
    let dst = [200, 100, 50, 255];
    let src = [100, 200, 50, 128];
    assert_eq!(
        composite_pixel(dst, src, PorterDuffOp::Clear, BlendMode::Normal),
        [0, 0, 0, 0]
    );
    assert_eq!(
        composite_pixel(dst, src, PorterDuffOp::Src, BlendMode::Normal),
        src
    );
    assert_eq!(
        composite_pixel(dst, src, PorterDuffOp::Dst, BlendMode::Normal),
        dst
    );
    let src_out = composite_pixel([0, 0, 0, 0], src, PorterDuffOp::SrcOut, BlendMode::Normal);
    assert_eq!(src_out, src);
    let xor_opaque = composite_pixel(
        [255, 0, 0, 255],
        [0, 255, 0, 255],
        PorterDuffOp::Xor,
        BlendMode::Normal,
    );
    assert_eq!(
        xor_opaque[3], 0,
        "Xor of two opaque pixels must yield transparent"
    );

    let c = [140, 90, 210, 255];
    assert_eq!(
        composite_pixel(
            c,
            [255, 255, 255, 255],
            PorterDuffOp::SrcOver,
            BlendMode::Multiply
        ),
        c
    );
    assert_eq!(
        composite_pixel(c, [0, 0, 0, 255], PorterDuffOp::SrcOver, BlendMode::Screen),
        c
    );
    assert_eq!(
        composite_pixel(c, c, PorterDuffOp::SrcOver, BlendMode::Difference),
        [0, 0, 0, 255]
    );
    let dark = composite_pixel(
        [200, 50, 100, 255],
        [100, 180, 100, 255],
        PorterDuffOp::SrcOver,
        BlendMode::Darken,
    );
    let light = composite_pixel(
        [200, 50, 100, 255],
        [100, 180, 100, 255],
        PorterDuffOp::SrcOver,
        BlendMode::Lighten,
    );
    assert_eq!(dark, [100, 50, 100, 255]);
    assert_eq!(light, [200, 180, 100, 255]);

    for mode in [
        BlendMode::Overlay,
        BlendMode::ColorDodge,
        BlendMode::ColorBurn,
        BlendMode::HardLight,
        BlendMode::SoftLight,
        BlendMode::Exclusion,
    ] {
        let out = composite_pixel(dst, [120, 160, 80, 255], PorterDuffOp::SrcOver, mode);
        assert_eq!(out[3], 255);
    }
}

#[test]
fn gaussian_blur_vs_3pass_box_blur_energy_and_agreement() {
    let mut src = RgbaPixmap::new_solid(64, 64, [0, 0, 0, 0]);
    src.fill_rect(22, 22, 20, 20, [240, 120, 40, 255]);

    let exact = gaussian_blur_rgba(&src, 3.0);
    let approx = box_blur_3pass_rgba(&src, 3.0);

    let sum_alpha = |p: &RgbaPixmap| -> u64 {
        p.pixels
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| c[3] as u64)
            .sum()
    };
    let e_src = sum_alpha(&src) as f64;
    let e_exact = sum_alpha(&exact) as f64;
    let e_approx = sum_alpha(&approx) as f64;
    assert!(
        (e_exact - e_src).abs() / e_src < 0.02,
        "Gaussian blur must conserve alpha mass"
    );
    assert!(
        (e_approx - e_src).abs() / e_src < 0.02,
        "3-pass box blur must conserve alpha mass"
    );

    let mut diff_sq = 0.0f64;
    for (pa, pb) in exact
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .zip(approx.pixels.as_chunks::<4>().0)
    {
        let pm_a = docx4_render::effects_compositor::premultiply_rgba([pa[0], pa[1], pa[2], pa[3]]);
        let pm_b = docx4_render::effects_compositor::premultiply_rgba([pb[0], pb[1], pb[2], pb[3]]);
        for c in 0..4 {
            let d = (pm_a[c] as f64) - (pm_b[c] as f64);
            diff_sq += d * d;
        }
    }
    let rms = (diff_sq / (exact.pixels.len() as f64)).sqrt();
    assert!(rms < 3.0, "3-pass box blur should closely approximate exact Gaussian in premultiplied space (rms={rms:.2})");
}

#[test]
fn drawingml_visual_effects_shadow_glow_soft_edge_reflection() {
    let mut badge = RgbaPixmap::new_solid(40, 40, [0, 0, 0, 0]);
    badge.fill_rect(8, 8, 24, 24, [30, 100, 220, 255]);

    let drop = apply_drop_shadow(
        &badge,
        DropShadowSpec {
            offset_x: 6,
            offset_y: 6,
            blur_sigma: 2.5,
            spread_px: 1,
            color: [0, 0, 0, 160],
        },
    );
    assert!(drop.width > badge.width && drop.height > badge.height);

    let inner = apply_inner_shadow(
        &badge,
        InnerShadowSpec {
            offset_x: 3,
            offset_y: 3,
            blur_sigma: 2.0,
            color: [0, 0, 0, 180],
        },
    );
    let corner_out_a = inner.pixels[3];
    assert_eq!(
        corner_out_a, 0,
        "inner shadow must stay clipped inside badge alpha"
    );
    let top_in_b = inner.pixels[(9 * 40 + 20) * 4 + 2];
    let center_b = inner.pixels[(20 * 40 + 20) * 4 + 2];
    assert!(
        top_in_b < center_b,
        "inner shadow must darken upper interior perimeter"
    );

    let glow = apply_outer_glow(
        &badge,
        OuterGlowSpec {
            radius_px: 2,
            blur_sigma: 2.5,
            color: [255, 200, 0, 200],
        },
    );
    let yellow_halo = glow
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[0] > 200 && p[1] > 150 && p[2] < 80 && p[3] > 20)
        .count();
    assert!(
        yellow_halo > 100,
        "outer glow must emit yellow halo around badge"
    );

    let soft = apply_soft_edges(
        &badge,
        SoftEdgeSpec {
            radius_px: 2,
            blur_sigma: 2.0,
        },
    );
    assert!(
        soft.pixels[(20 * 40 + 20) * 4 + 3] > 200,
        "center remains opaque"
    );
    assert!(
        soft.pixels[(8 * 40 + 8) * 4 + 3] < 120,
        "corner alpha feathered by soft edges"
    );

    let refl = apply_vertical_reflection(
        &badge,
        ReflectionSpec {
            distance_px: 4,
            start_alpha: 0.65,
            end_alpha: 0.0,
            fade_fraction: 0.5,
            blur_sigma: 1.0,
        },
    );
    assert_eq!(refl.height, 40 + 4 + 20);
    let refl_top_a = refl.pixels[(52 * 40 + 20) * 4 + 3];
    let refl_bot_a = refl.pixels[(63 * 40 + 20) * 4 + 3];
    assert!(
        refl_top_a > refl_bot_a,
        "reflection alpha must fade downward"
    );

    let mut dst = RgbaPixmap::new_solid(80, 80, [255, 255, 255, 255]);
    composite_pixmap(
        &mut dst,
        &badge,
        10,
        10,
        0.5,
        PorterDuffOp::SrcOver,
        BlendMode::Normal,
    );
    assert!(dst.pixels[(20 * 80 + 20) * 4 + 2] > 220);
}

#[test]
fn pixel_rect_overlap_and_inflate_invariants() {
    let a = PixelRect::from_xywh(10, 10, 30, 20);
    let b = PixelRect::from_xywh(25, 20, 30, 20);
    assert_eq!(a.overlap_area(b), 15 * 10);
    assert_eq!(
        a.inflate(5),
        PixelRect {
            x0: 5,
            y0: 5,
            x1: 45,
            y1: 35
        }
    );
}
