// SPDX-License-Identifier: MIT OR Apache-2.0

use docx4_image::budget::PixelBudget;
use docx4_image::DecodedImage;
use docx4_metafile::aa_rasterizer::{render_picture_antialiased, AaQuality, AaRenderConfig};
use docx4_metafile::gradient_brush::{
    apply_spread, blend_porter_duff, composite_rop3_buffer, eval_rop2_rgba, sample_gradient_stops,
    BlendMode, ConicGradientEval, GradientColorSpace, GradientSpread, GradientStop,
    HatchCompositor, LinearGradientEval, PathGradientEval, RadialGradientEval,
};
use docx4_metafile::hatch_rop::{
    eval_rop2_channel, eval_rop3_rgba, sample_gdiplus_hatch, windows_halftone_256_palette,
    GDIPLUS_HATCH_MASKS, NAMED_ROP3_OPERATIONS,
};
use docx4_metafile::path_stroke::{
    dash_pattern_for_style, eval_cubic_de_casteljau, flatten_cubic_adaptive, flatten_path_verbs,
    flatten_quadratic_adaptive, polyline_arc_length, split_cubic_de_casteljau,
    subdivide_polyline_dashes, widen_polyline, widen_stroke_path, StrokeExpandOptions,
};
use docx4_metafile::region_bool::{RegionOp, ScanRegion};
use docx4_metafile::svg_emit::{emit_picture_to_svg, serialize_verbs_d, SvgEmitOptions};
use docx4_metafile::text_metrics::{
    build_text_stroke_paths, compute_font_metrics, escapement_transform, estimate_glyph_advance,
    kerning_adjustment, layout_text_run, TextAlignH, TextAlignV,
};
use docx4_metafile::{
    ArcMode, BrushSpec, ColorRgba, FillRule, HatchKind, LineCapStyle, LineDashStyle, LineJoinStyle,
    MetafileCommand, MetafileError, MetafileFontSpec, MetafileFormat, MetafilePicture, PathVerb,
    PenSpec, PointF, RectF,
};

#[test]
fn bezier_de_casteljau_split_and_adaptive_flattening_accuracy() {
    let p0 = PointF { x: 0.0, y: 0.0 };
    let p1 = PointF { x: 0.0, y: 100.0 };
    let p2 = PointF { x: 100.0, y: 100.0 };
    let p3 = PointF { x: 100.0, y: 0.0 };
    let mid = eval_cubic_de_casteljau(p0, p1, p2, p3, 0.5);
    assert!((mid.x - 50.0).abs() < 1e-4);
    assert!((mid.y - 75.0).abs() < 1e-4);

    let (left, right) = split_cubic_de_casteljau(p0, p1, p2, p3, 0.5);
    assert_eq!(left[3], mid);
    assert_eq!(right[0], mid);
    let q_left = eval_cubic_de_casteljau(left[0], left[1], left[2], left[3], 0.5);
    let q_orig = eval_cubic_de_casteljau(p0, p1, p2, p3, 0.25);
    assert!((q_left.x - q_orig.x).abs() < 1e-3 && (q_left.y - q_orig.y).abs() < 1e-3);

    let mut fine = vec![p0];
    flatten_cubic_adaptive(p0, p1, p2, p3, 0.1, 10_000, &mut fine).unwrap();
    let mut coarse = vec![p0];
    flatten_cubic_adaptive(p0, p1, p2, p3, 5.0, 10_000, &mut coarse).unwrap();
    assert!(fine.len() > coarse.len());
    assert_eq!(*fine.last().unwrap(), p3);
}

#[test]
fn bezier_quadratic_flattening_and_fail_closed_point_limit() {
    let mut pts = vec![PointF { x: 0.0, y: 0.0 }];
    flatten_quadratic_adaptive(
        PointF { x: 0.0, y: 0.0 },
        PointF { x: 50.0, y: 100.0 },
        PointF { x: 100.0, y: 0.0 },
        0.5,
        500,
        &mut pts,
    )
    .unwrap();
    assert!(pts.len() >= 8);
    assert!(polyline_arc_length(&pts, false) > 120.0);

    let mut tiny = vec![PointF { x: 0.0, y: 0.0 }];
    let err = flatten_cubic_adaptive(
        PointF { x: 0.0, y: 0.0 },
        PointF { x: 0.0, y: 1000.0 },
        PointF {
            x: 1000.0,
            y: 1000.0,
        },
        PointF { x: 1000.0, y: 0.0 },
        0.05,
        4,
        &mut tiny,
    );
    assert!(matches!(err, Err(MetafileError::PointLimitExceeded { .. })));
}

#[test]
fn stroke_widening_caps_flat_square_round_and_joins_miter_bevel_round() {
    let l_shape = vec![
        PointF { x: 0.0, y: 0.0 },
        PointF { x: 100.0, y: 0.0 },
        PointF { x: 100.0, y: 100.0 },
    ];
    let opts = StrokeExpandOptions::default();
    let pen_bevel = PenSpec {
        style: LineDashStyle::Solid,
        width_twip: 20.0,
        color: ColorRgba::BLACK,
        cap: LineCapStyle::Flat,
        join: LineJoinStyle::Bevel,
    };
    let pen_round = PenSpec {
        cap: LineCapStyle::Round,
        join: LineJoinStyle::Round,
        ..pen_bevel.clone()
    };
    let pen_square_miter = PenSpec {
        cap: LineCapStyle::Square,
        join: LineJoinStyle::Miter,
        ..pen_bevel.clone()
    };
    let poly_bevel = widen_polyline(&l_shape, false, &pen_bevel, opts).unwrap();
    let poly_round = widen_polyline(&l_shape, false, &pen_round, opts).unwrap();
    let poly_sq = widen_polyline(&l_shape, false, &pen_square_miter, opts).unwrap();
    assert_eq!(poly_bevel.len(), 1);
    assert!(poly_round[0].len() > poly_bevel[0].len());
    let max_x_sq = poly_sq[0]
        .iter()
        .map(|p| p.x)
        .fold(f32::NEG_INFINITY, f32::max);
    let max_x_flat = poly_bevel[0]
        .iter()
        .map(|p| p.x)
        .fold(f32::NEG_INFINITY, f32::max);
    assert!((max_x_sq - 110.0).abs() < 1.0);
    assert!((max_x_flat - 110.0).abs() < 1.0);
}

#[test]
fn stroke_miter_limit_falls_back_to_bevel_on_acute_spike() {
    let spike = vec![
        PointF { x: 0.0, y: 0.0 },
        PointF { x: 100.0, y: 0.0 },
        PointF { x: 5.0, y: 3.0 },
    ];
    let pen = PenSpec {
        style: LineDashStyle::Solid,
        width_twip: 20.0,
        color: ColorRgba::BLACK,
        cap: LineCapStyle::Flat,
        join: LineJoinStyle::Miter,
    };
    let strict_miter = StrokeExpandOptions {
        miter_limit: 2.0,
        ..StrokeExpandOptions::default()
    };
    let polys = widen_polyline(&spike, false, &pen, strict_miter).unwrap();
    let max_x = polys[0]
        .iter()
        .map(|p| p.x)
        .fold(f32::NEG_INFINITY, f32::max);
    assert!(
        max_x < 120.0,
        "miter fallback must clamp acute spike, got {}",
        max_x
    );
}

#[test]
fn dash_pattern_subdivision_and_path_widening() {
    let pat = dash_pattern_for_style(LineDashStyle::DashDot, 10.0);
    assert_eq!(pat, vec![30.0, 15.0, 10.0, 15.0]);
    let line = vec![PointF { x: 0.0, y: 0.0 }, PointF { x: 210.0, y: 0.0 }];
    let dashes = subdivide_polyline_dashes(&line, false, &pat, 0.0, 1000).unwrap();
    assert!(dashes.len() >= 5);

    let verbs = vec![
        PathVerb::MoveTo(PointF { x: 0.0, y: 0.0 }),
        PathVerb::LineTo(PointF { x: 100.0, y: 0.0 }),
        PathVerb::LineTo(PointF { x: 100.0, y: 100.0 }),
        PathVerb::Close,
    ];
    let contours = flatten_path_verbs(&verbs, 0.5, 1000).unwrap();
    assert_eq!(contours.len(), 1);
    assert!(contours[0].closed);

    let dashed_pen = PenSpec {
        style: LineDashStyle::Dash,
        width_twip: 10.0,
        ..PenSpec::default()
    };
    let widened = widen_stroke_path(&verbs, &dashed_pen, StrokeExpandOptions::default()).unwrap();
    assert!(widened.len() >= 4);
}

#[test]
fn scan_region_rect_union_intersect_diff_xor_algebra() {
    let a = ScanRegion::from_rect_i32(0, 0, 20, 20);
    let b = ScanRegion::from_rect_i32(10, 10, 30, 30);
    assert_eq!(a.area(), 400);
    assert_eq!(b.area(), 400);

    let inter = a.combine(&b, RegionOp::Intersect).unwrap();
    assert_eq!(inter.area(), 100);
    assert_eq!(inter.bounds(), Some((10, 10, 20, 20)));
    assert!(inter.contains_point(15, 15));
    assert!(!inter.contains_point(5, 5));

    let uni = a.combine(&b, RegionOp::Union).unwrap();
    assert_eq!(uni.area(), 700);
    assert_eq!(uni.bounds(), Some((0, 0, 30, 30)));

    let diff = a.combine(&b, RegionOp::Diff).unwrap();
    assert_eq!(diff.area(), 300);
    assert!(!diff.contains_point(15, 15));
    assert!(diff.contains_point(5, 5));

    let xor = a.combine(&b, RegionOp::Xor).unwrap();
    assert_eq!(xor.area(), 600);
    assert!(!xor.contains_point(15, 15));
    assert!(xor.contains_point(25, 25));
}

#[test]
fn scan_region_ellipse_rounded_rect_and_polygon_evenodd_vs_nonzero() {
    let ell = ScanRegion::from_ellipse(RectF {
        left: 0.0,
        top: 0.0,
        right: 40.0,
        bottom: 40.0,
    })
    .unwrap();
    assert!(ell.contains_point(20, 20));
    assert!(!ell.contains_point(0, 0));
    let expected_area = std::f64::consts::PI * 20.0 * 20.0;
    assert!(((ell.area() as f64) - expected_area).abs() < 60.0);

    let rr = ScanRegion::from_rounded_rect(
        RectF {
            left: 0.0,
            top: 0.0,
            right: 40.0,
            bottom: 40.0,
        },
        8.0,
        8.0,
    )
    .unwrap();
    assert!(rr.contains_point(20, 20));
    assert!(!rr.contains_point(0, 0));
    assert!(rr.area() > ell.area() && rr.area() < 1600);

    let outer = vec![
        PointF { x: 0.0, y: 0.0 },
        PointF { x: 30.0, y: 0.0 },
        PointF { x: 30.0, y: 30.0 },
        PointF { x: 0.0, y: 30.0 },
    ];
    let inner = vec![
        PointF { x: 10.0, y: 10.0 },
        PointF { x: 20.0, y: 10.0 },
        PointF { x: 20.0, y: 20.0 },
        PointF { x: 10.0, y: 20.0 },
    ];
    let eo = ScanRegion::from_polygons(&[outer.clone(), inner.clone()], FillRule::EvenOdd).unwrap();
    let nz = ScanRegion::from_polygons(&[outer, inner], FillRule::NonZeroWinding).unwrap();
    assert!(!eo.contains_point(15, 15));
    assert!(nz.contains_point(15, 15));
    assert_eq!(nz.area() - eo.area(), 100);
}

#[test]
fn scan_region_band_coalescing_translate_and_rect_intersection() {
    let top = ScanRegion::from_rect_i32(0, 0, 10, 5);
    let bot = ScanRegion::from_rect_i32(0, 5, 10, 10);
    let merged = top.combine(&bot, RegionOp::Union).unwrap();
    assert_eq!(merged.bands().len(), 1);
    assert_eq!(merged.bounds(), Some((0, 0, 10, 10)));

    let shifted = merged.translated(100, 50);
    assert!(shifted.intersects_rect(105, 55, 120, 65));
    assert!(!shifted.intersects_rect(0, 0, 10, 10));
}

#[test]
fn linear_radial_path_and_conic_gradient_evaluators() {
    let stops = vec![
        GradientStop {
            offset: 0.0,
            color: ColorRgba {
                r: 255,
                g: 0,
                b: 0,
                a: 255,
            },
        },
        GradientStop {
            offset: 0.5,
            color: ColorRgba {
                r: 0,
                g: 255,
                b: 0,
                a: 255,
            },
        },
        GradientStop {
            offset: 1.0,
            color: ColorRgba {
                r: 0,
                g: 0,
                b: 255,
                a: 255,
            },
        },
    ];
    let lg = LinearGradientEval {
        start: PointF { x: 0.0, y: 0.0 },
        end: PointF { x: 100.0, y: 0.0 },
        stops: stops.clone(),
        spread: GradientSpread::Reflect,
        space: GradientColorSpace::Srgb,
    };
    assert_eq!(lg.sample(PointF { x: 0.0, y: 0.0 }).r, 255);
    assert_eq!(lg.sample(PointF { x: 50.0, y: 0.0 }).g, 255);
    assert_eq!(lg.sample(PointF { x: 100.0, y: 0.0 }).b, 255);
    assert_eq!(lg.sample(PointF { x: 150.0, y: 0.0 }).g, 255);

    let rg = RadialGradientEval {
        focal: PointF { x: 50.0, y: 50.0 },
        focal_radius: 0.0,
        center: PointF { x: 50.0, y: 50.0 },
        outer_radius: 50.0,
        stops: stops.clone(),
        spread: GradientSpread::Pad,
        space: GradientColorSpace::LinearLight,
    };
    assert_eq!(rg.sample(PointF { x: 50.0, y: 50.0 }).r, 255);
    assert_eq!(rg.sample(PointF { x: 100.0, y: 50.0 }).b, 255);

    let pg = PathGradientEval {
        center: PointF { x: 50.0, y: 50.0 },
        center_color: ColorRgba::WHITE,
        boundary: vec![
            (
                PointF { x: 0.0, y: 0.0 },
                ColorRgba {
                    r: 255,
                    g: 0,
                    b: 0,
                    a: 255,
                },
            ),
            (
                PointF { x: 100.0, y: 0.0 },
                ColorRgba {
                    r: 0,
                    g: 255,
                    b: 0,
                    a: 255,
                },
            ),
            (
                PointF { x: 100.0, y: 100.0 },
                ColorRgba {
                    r: 0,
                    g: 0,
                    b: 255,
                    a: 255,
                },
            ),
            (PointF { x: 0.0, y: 100.0 }, ColorRgba::BLACK),
        ],
        focus_scale_x: 0.0,
        focus_scale_y: 0.0,
        space: GradientColorSpace::Srgb,
    };
    assert_eq!(pg.sample(PointF { x: 50.0, y: 50.0 }), ColorRgba::WHITE);
    let edge_sample = pg.sample(PointF { x: 100.0, y: 50.0 });
    assert!(edge_sample.g > 100 && edge_sample.b > 100);

    let cg = ConicGradientEval {
        center: PointF { x: 0.0, y: 0.0 },
        start_angle_rad: 0.0,
        stops: stops.clone(),
        spread: GradientSpread::Repeat,
        space: GradientColorSpace::Srgb,
    };
    assert_eq!(cg.sample(PointF { x: 10.0, y: 0.0 }).r, 255);
    assert_eq!(cg.sample(PointF { x: -10.0, y: 0.0 }).g, 255);
    assert!((apply_spread(1.25, GradientSpread::Repeat) - 0.25).abs() < 1e-4);
    assert_eq!(
        sample_gradient_stops(&stops, 0.5, GradientSpread::Pad, GradientColorSpace::Srgb).g,
        255
    );
}

#[test]
fn hatch_patterns_all_53_and_rop2_rop3_porter_duff_compositing() {
    assert_eq!(GDIPLUS_HATCH_MASKS.len(), 53);
    assert_eq!(NAMED_ROP3_OPERATIONS.len(), 15);
    assert_eq!(windows_halftone_256_palette().len(), 256);

    for id in 0..53u8 {
        let mut lit = 0usize;
        for y in 0..8 {
            for x in 0..8 {
                if sample_gdiplus_hatch(id, x, y) {
                    lit += 1;
                }
            }
        }
        assert!(lit > 0 && lit < 64, "hatch {} must be non-degenerate", id);
    }

    let hc = HatchCompositor::from_gdi_kind(
        HatchKind::Horizontal,
        ColorRgba {
            r: 255,
            g: 0,
            b: 0,
            a: 255,
        },
        None,
    );
    assert_eq!(
        hc.sample(0, 0),
        Some(ColorRgba {
            r: 255,
            g: 0,
            b: 0,
            a: 255
        })
    );
    assert_eq!(hc.sample(0, 1), None);

    assert_eq!(eval_rop2_channel(1, 0xAA, 0x55), 0x00);
    assert_eq!(eval_rop2_channel(7, 0xAA, 0x55), 0xFF);
    assert_eq!(eval_rop2_channel(13, 0xAA, 0x55), 0x55);
    assert_eq!(eval_rop2_channel(16, 0xAA, 0x55), 0xFF);
    let r2 = eval_rop2_rgba(
        7,
        ColorRgba {
            r: 0xF0,
            g: 0x0F,
            b: 0xAA,
            a: 255,
        },
        ColorRgba {
            r: 0x0F,
            g: 0x0F,
            b: 0x55,
            a: 255,
        },
    );
    assert_eq!((r2.r, r2.g, r2.b), (0xFF, 0x00, 0xFF));

    let dst = ColorRgba {
        r: 0xAA,
        g: 0x10,
        b: 0xFF,
        a: 255,
    };
    let src = ColorRgba {
        r: 0x55,
        g: 0x20,
        b: 0x0F,
        a: 255,
    };
    let pat = ColorRgba {
        r: 0xF0,
        g: 0xF0,
        b: 0xF0,
        a: 255,
    };
    assert_eq!(eval_rop3_rgba(0x00CC_0020, dst, src, pat), src);
    assert_eq!(eval_rop3_rgba(0x00F0_0021, dst, src, pat), pat);
    assert_eq!(eval_rop3_rgba(0x0000_0042, dst, src, pat), ColorRgba::BLACK);
    assert_eq!(eval_rop3_rgba(0x00FF_0062, dst, src, pat), ColorRgba::WHITE);

    let mut dst_buf = vec![0xAA, 0x00, 0x00, 255];
    let src_buf = vec![0x55, 0xFF, 0x00, 255];
    let pat_buf = vec![0x00, 0x00, 0x00, 255];
    composite_rop3_buffer(0x0066_0046, &mut dst_buf, &src_buf, &pat_buf).unwrap();
    assert_eq!(dst_buf, vec![0xFF, 0xFF, 0x00, 255]);

    let over = blend_porter_duff(
        ColorRgba {
            r: 255,
            g: 0,
            b: 0,
            a: 128,
        },
        ColorRgba {
            r: 0,
            g: 0,
            b: 255,
            a: 255,
        },
        BlendMode::SrcOver,
    );
    assert!(over.r > 120 && over.b > 120 && over.a == 255);
    assert_eq!(
        blend_porter_duff(src, dst, BlendMode::Clear),
        ColorRgba::TRANSPARENT
    );
}

#[test]
fn text_metrics_kerning_escapement_rotation_and_vector_strokes() {
    let mut font = MetafileFontSpec {
        family: "Arial".to_string(),
        size_twip: 240.0,
        bold: true,
        italic: false,
        underline: true,
        strikeout: true,
        escapement_tenths_deg: 900,
    };
    let m = compute_font_metrics(&font);
    assert!(!m.is_monospace);
    assert!(m.ascent > 180.0 && m.descent > 30.0);
    assert!(estimate_glyph_advance('W', &font, &m) > estimate_glyph_advance('i', &font, &m));
    assert!(estimate_glyph_advance('한', &font, &m) >= 240.0);
    assert_eq!(estimate_glyph_advance('\u{0301}', &font, &m), 0.0);
    assert!(kerning_adjustment('A', 'V', &font) < 0.0);

    let xf = escapement_transform(PointF { x: 100.0, y: 100.0 }, 900);
    let (rx, ry) = xf.apply(100.0, 0.0);
    assert!((rx - 100.0).abs() < 1e-2 && (ry - 0.0).abs() < 1e-2);

    let run = layout_text_run(
        PointF { x: 500.0, y: 500.0 },
        "AV12",
        &font,
        TextAlignH::Center,
        TextAlignV::Baseline,
        None,
    );
    assert_eq!(run.glyphs.len(), 4);
    assert!(run.world_aabb.height() > run.world_aabb.width());

    let strokes = build_text_stroke_paths(&run, &font);
    assert!(strokes.len() >= 20);

    font.family = "Courier New".to_string();
    assert!(compute_font_metrics(&font).is_monospace);
    let dx_run = layout_text_run(
        PointF { x: 0.0, y: 0.0 },
        "AB",
        &font,
        TextAlignH::Left,
        TextAlignV::Top,
        Some(&[100.0, 200.0]),
    );
    assert!((dx_run.total_advance - 300.0).abs() < 1e-3);
}

#[test]
fn aa_rasterizer_renders_gradients_clips_strokes_fill_rules_and_text() {
    let pic = MetafilePicture {
        format: MetafileFormat::Emf,
        bounds_twip: RectF {
            left: 0.0,
            top: 0.0,
            right: 100.0,
            bottom: 100.0,
        },
        commands: vec![
            MetafileCommand::SaveClip,
            MetafileCommand::IntersectClip(RectF {
                left: 10.0,
                top: 10.0,
                right: 90.0,
                bottom: 90.0,
            }),
            MetafileCommand::DrawRect {
                rect: RectF {
                    left: 0.0,
                    top: 0.0,
                    right: 100.0,
                    bottom: 100.0,
                },
                corner_rx: 0.0,
                corner_ry: 0.0,
                pen: None,
                brush: Some(BrushSpec::LinearGradient {
                    start: PointF { x: 0.0, y: 0.0 },
                    end: PointF { x: 100.0, y: 0.0 },
                    c0: ColorRgba {
                        r: 255,
                        g: 0,
                        b: 0,
                        a: 255,
                    },
                    c1: ColorRgba {
                        r: 0,
                        g: 0,
                        b: 255,
                        a: 255,
                    },
                }),
            },
            MetafileCommand::RestoreClip,
            MetafileCommand::DrawArcPieChord {
                rect: RectF {
                    left: 20.0,
                    top: 20.0,
                    right: 80.0,
                    bottom: 80.0,
                },
                start_deg: 0.0,
                sweep_deg: 180.0,
                mode: ArcMode::Pie,
                pen: Some(PenSpec {
                    style: LineDashStyle::Solid,
                    width_twip: 2.0,
                    color: ColorRgba::BLACK,
                    cap: LineCapStyle::Round,
                    join: LineJoinStyle::Round,
                }),
                brush: Some(BrushSpec::Hatch {
                    kind: HatchKind::Cross,
                    fg: ColorRgba {
                        r: 0,
                        g: 200,
                        b: 0,
                        a: 255,
                    },
                    bg: None,
                }),
            },
            MetafileCommand::DrawText {
                origin: PointF { x: 15.0, y: 60.0 },
                text: "HI".to_string(),
                font: MetafileFontSpec {
                    size_twip: 24.0,
                    ..MetafileFontSpec::default()
                },
                color: ColorRgba::BLACK,
                bg: None,
            },
        ],
        record_count: 6,
    };
    let cfg = AaRenderConfig {
        width: 100,
        height: 100,
        quality: AaQuality::Msaa4,
        background: ColorRgba::WHITE,
        flatness_tolerance: 0.25,
    };
    let img = pic
        .render_antialiased(cfg, &PixelBudget::default())
        .unwrap();
    assert_eq!((img.width, img.height), (100, 100));
    let corner = &img.rgba[0..4];
    assert_eq!(
        corner,
        &[255, 255, 255, 255],
        "outside clip must stay background white"
    );
    let left_inside = &img.rgba[(20 * 100 + 15) * 4..(20 * 100 + 15) * 4 + 4];
    let right_inside = &img.rgba[(20 * 100 + 85) * 4..(20 * 100 + 85) * 4 + 4];
    assert!(left_inside[0] > left_inside[2]);
    assert!(right_inside[2] > right_inside[0]);

    let tiny = PixelBudget {
        max_decoded_bytes: 64,
        max_raster_pixels: 16,
        max_dimension: 4,
        max_metafile_nesting: 1,
    };
    assert!(render_picture_antialiased(&pic, cfg, &tiny).is_err());
}

#[test]
fn svg_emitter_emits_defs_for_gradient_hatch_clip_text_and_bitmap() {
    let bmp = DecodedImage {
        width: 2,
        height: 2,
        rgba: vec![
            255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255,
        ],
    };
    let pic = MetafilePicture {
        format: MetafileFormat::Emf,
        bounds_twip: RectF {
            left: 0.0,
            top: 0.0,
            right: 2000.0,
            bottom: 1000.0,
        },
        commands: vec![
            MetafileCommand::SaveClip,
            MetafileCommand::IntersectClip(RectF {
                left: 20.0,
                top: 20.0,
                right: 1800.0,
                bottom: 900.0,
            }),
            MetafileCommand::DrawRect {
                rect: RectF {
                    left: 40.0,
                    top: 40.0,
                    right: 600.0,
                    bottom: 400.0,
                },
                corner_rx: 20.0,
                corner_ry: 20.0,
                pen: Some(PenSpec {
                    style: LineDashStyle::Dash,
                    width_twip: 20.0,
                    color: ColorRgba::BLACK,
                    cap: LineCapStyle::Round,
                    join: LineJoinStyle::Bevel,
                }),
                brush: Some(BrushSpec::LinearGradient {
                    start: PointF { x: 40.0, y: 40.0 },
                    end: PointF { x: 600.0, y: 40.0 },
                    c0: ColorRgba::BLACK,
                    c1: ColorRgba::WHITE,
                }),
            },
            MetafileCommand::DrawEllipse {
                rect: RectF {
                    left: 700.0,
                    top: 40.0,
                    right: 1100.0,
                    bottom: 440.0,
                },
                pen: None,
                brush: Some(BrushSpec::Hatch {
                    kind: HatchKind::DiagCross,
                    fg: ColorRgba {
                        r: 10,
                        g: 20,
                        b: 30,
                        a: 255,
                    },
                    bg: Some(ColorRgba::WHITE),
                }),
            },
            MetafileCommand::DrawText {
                origin: PointF { x: 100.0, y: 600.0 },
                text: "A < B & C".to_string(),
                font: MetafileFontSpec {
                    escapement_tenths_deg: 450,
                    bold: true,
                    ..MetafileFontSpec::default()
                },
                color: ColorRgba::BLACK,
                bg: None,
            },
            MetafileCommand::DrawBitmap {
                dest: RectF {
                    left: 1200.0,
                    top: 40.0,
                    right: 1500.0,
                    bottom: 340.0,
                },
                image: bmp,
            },
            MetafileCommand::RestoreClip,
        ],
        record_count: 7,
    };
    let svg = emit_picture_to_svg(&pic, SvgEmitOptions::default()).unwrap();
    assert!(svg.contains("<defs>"));
    assert!(svg.contains("<clipPath id=\"cp"));
    assert!(svg.contains("<linearGradient id=\"lg"));
    assert!(svg.contains("<pattern id=\"ht"));
    assert!(svg.contains("stroke-dasharray="));
    assert!(svg.contains("transform=\"rotate(-45.00"));
    assert!(svg.contains("A &lt; B &amp; C"));
    assert!(svg.contains("data:image/png;base64,"));

    let tiny_opts = SvgEmitOptions {
        max_output_bytes: 32,
        ..SvgEmitOptions::default()
    };
    assert!(emit_picture_to_svg(&pic, tiny_opts).is_err());

    let d = serialize_verbs_d(
        &[
            PathVerb::MoveTo(PointF { x: 20.0, y: 40.0 }),
            PathVerb::LineTo(PointF { x: 60.0, y: 80.0 }),
            PathVerb::Close,
        ],
        0.5,
    );
    assert_eq!(d, "M 10.00 20.00 L 30.00 40.00 Z");
}

#[test]
fn aa_rasterizer_evenodd_vs_nonzero_polypolygon_hole() {
    let outer = vec![
        PointF { x: 10.0, y: 10.0 },
        PointF { x: 70.0, y: 10.0 },
        PointF { x: 70.0, y: 70.0 },
        PointF { x: 10.0, y: 70.0 },
    ];
    let inner = vec![
        PointF { x: 25.0, y: 25.0 },
        PointF { x: 55.0, y: 25.0 },
        PointF { x: 55.0, y: 55.0 },
        PointF { x: 25.0, y: 55.0 },
    ];
    let mk_pic = |fill_rule| MetafilePicture {
        format: MetafileFormat::Emf,
        bounds_twip: RectF {
            left: 0.0,
            top: 0.0,
            right: 80.0,
            bottom: 80.0,
        },
        commands: vec![MetafileCommand::DrawPolyPolygon {
            rings: vec![outer.clone(), inner.clone()],
            pen: None,
            brush: Some(BrushSpec::Solid(ColorRgba {
                r: 220,
                g: 30,
                b: 30,
                a: 255,
            })),
            fill_rule,
        }],
        record_count: 1,
    };
    let cfg = AaRenderConfig::msaa4(80, 80);
    let eo = mk_pic(FillRule::EvenOdd)
        .render_antialiased(cfg, &PixelBudget::default())
        .unwrap();
    let nz = mk_pic(FillRule::NonZeroWinding)
        .render_antialiased(cfg, &PixelBudget::default())
        .unwrap();
    let center = (40 * 80 + 40) * 4;
    let ring = (15 * 80 + 40) * 4;
    assert_eq!(&eo.rgba[center..center + 3], &[255, 255, 255]);
    assert_eq!(&eo.rgba[ring..ring + 3], &[220, 30, 30]);
    assert_eq!(&nz.rgba[center..center + 3], &[220, 30, 30]);
}

#[test]
fn aa_rasterizer_analytical8_supersampling_partial_edge_coverage() {
    let pic = MetafilePicture {
        format: MetafileFormat::Emf,
        bounds_twip: RectF {
            left: 0.0,
            top: 0.0,
            right: 40.0,
            bottom: 40.0,
        },
        commands: vec![MetafileCommand::DrawPolygon {
            points: vec![
                PointF { x: 5.0, y: 5.0 },
                PointF { x: 35.0, y: 15.0 },
                PointF { x: 15.0, y: 35.0 },
            ],
            closed: true,
            pen: None,
            brush: Some(BrushSpec::Solid(ColorRgba::BLACK)),
            fill_rule: FillRule::EvenOdd,
        }],
        record_count: 1,
    };
    let cfg = AaRenderConfig {
        width: 40,
        height: 40,
        quality: AaQuality::Analytical8,
        background: ColorRgba::WHITE,
        flatness_tolerance: 0.2,
    };
    let img = render_picture_antialiased(&pic, cfg, &PixelBudget::default()).unwrap();
    let gray_edge_pixels = img
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|px| px[0] > 10 && px[0] < 245)
        .count();
    assert!(
        gray_edge_pixels >= 10,
        "diagonal edge must exhibit antialiased intermediate grays"
    );
}

#[test]
fn aa_rasterizer_rounded_rect_corners_stay_background() {
    let pic = MetafilePicture {
        format: MetafileFormat::Emf,
        bounds_twip: RectF {
            left: 0.0,
            top: 0.0,
            right: 60.0,
            bottom: 60.0,
        },
        commands: vec![MetafileCommand::DrawRect {
            rect: RectF {
                left: 5.0,
                top: 5.0,
                right: 55.0,
                bottom: 55.0,
            },
            corner_rx: 15.0,
            corner_ry: 15.0,
            pen: None,
            brush: Some(BrushSpec::Solid(ColorRgba {
                r: 0,
                g: 120,
                b: 255,
                a: 255,
            })),
        }],
        record_count: 1,
    };
    let img = pic
        .render_antialiased(AaRenderConfig::msaa4(60, 60), &PixelBudget::default())
        .unwrap();
    let corner_px = (6 * 60 + 6) * 4;
    let center_px = (30 * 60 + 30) * 4;
    assert_eq!(&img.rgba[corner_px..corner_px + 3], &[255, 255, 255]);
    assert_eq!(&img.rgba[center_px..center_px + 3], &[0, 120, 255]);
}

#[test]
fn aa_rasterizer_bitmap_blit_respects_clip_region() {
    let red_img = DecodedImage {
        width: 4,
        height: 4,
        rgba: [255, 0, 0, 255].repeat(16),
    };
    let pic = MetafilePicture {
        format: MetafileFormat::Emf,
        bounds_twip: RectF {
            left: 0.0,
            top: 0.0,
            right: 40.0,
            bottom: 40.0,
        },
        commands: vec![
            MetafileCommand::IntersectClip(RectF {
                left: 10.0,
                top: 10.0,
                right: 20.0,
                bottom: 20.0,
            }),
            MetafileCommand::DrawBitmap {
                dest: RectF {
                    left: 0.0,
                    top: 0.0,
                    right: 40.0,
                    bottom: 40.0,
                },
                image: red_img,
            },
        ],
        record_count: 2,
    };
    let out = pic
        .render_antialiased(AaRenderConfig::msaa4(40, 40), &PixelBudget::default())
        .unwrap();
    assert_eq!(
        &out.rgba[(5 * 40 + 5) * 4..(5 * 40 + 5) * 4 + 3],
        &[255, 255, 255]
    );
    assert_eq!(
        &out.rgba[(15 * 40 + 15) * 4..(15 * 40 + 15) * 4 + 3],
        &[255, 0, 0]
    );
}

#[test]
fn gradient_radial_two_circle_off_center_focal_point() {
    let rg = RadialGradientEval {
        focal: PointF { x: 30.0, y: 50.0 },
        focal_radius: 5.0,
        center: PointF { x: 50.0, y: 50.0 },
        outer_radius: 50.0,
        stops: vec![
            GradientStop {
                offset: 0.0,
                color: ColorRgba {
                    r: 255,
                    g: 255,
                    b: 255,
                    a: 255,
                },
            },
            GradientStop {
                offset: 1.0,
                color: ColorRgba {
                    r: 0,
                    g: 0,
                    b: 0,
                    a: 255,
                },
            },
        ],
        spread: GradientSpread::Pad,
        space: GradientColorSpace::Srgb,
    };
    let near_focal = rg.sample(PointF { x: 30.0, y: 50.0 });
    let near_edge = rg.sample(PointF { x: 98.0, y: 50.0 });
    assert!(near_focal.r > 240);
    assert!(near_edge.r < 25);
}

#[test]
fn gradient_linear_srgb_vs_linear_light_midpoint() {
    let stops = vec![
        GradientStop {
            offset: 0.0,
            color: ColorRgba::BLACK,
        },
        GradientStop {
            offset: 1.0,
            color: ColorRgba::WHITE,
        },
    ];
    let srgb_mid =
        sample_gradient_stops(&stops, 0.5, GradientSpread::Pad, GradientColorSpace::Srgb);
    let lin_mid = sample_gradient_stops(
        &stops,
        0.5,
        GradientSpread::Pad,
        GradientColorSpace::LinearLight,
    );
    assert!((srgb_mid.r as i32 - 128).abs() <= 1);
    assert!(lin_mid.r > 180 && lin_mid.r < 192);
}

#[test]
fn gradient_path_focus_scale_plateau() {
    let pg = PathGradientEval {
        center: PointF { x: 50.0, y: 50.0 },
        center_color: ColorRgba {
            r: 255,
            g: 0,
            b: 0,
            a: 255,
        },
        boundary: vec![
            (
                PointF { x: 0.0, y: 0.0 },
                ColorRgba {
                    r: 0,
                    g: 0,
                    b: 255,
                    a: 255,
                },
            ),
            (
                PointF { x: 100.0, y: 0.0 },
                ColorRgba {
                    r: 0,
                    g: 0,
                    b: 255,
                    a: 255,
                },
            ),
            (
                PointF { x: 100.0, y: 100.0 },
                ColorRgba {
                    r: 0,
                    g: 0,
                    b: 255,
                    a: 255,
                },
            ),
            (
                PointF { x: 0.0, y: 100.0 },
                ColorRgba {
                    r: 0,
                    g: 0,
                    b: 255,
                    a: 255,
                },
            ),
        ],
        focus_scale_x: 0.5,
        focus_scale_y: 0.5,
        space: GradientColorSpace::Srgb,
    };
    let inside_focus = pg.sample(PointF { x: 65.0, y: 50.0 });
    assert_eq!(inside_focus.r, 255);
    assert_eq!(inside_focus.b, 0);
}

#[test]
fn rop2_all_16_truth_table_identities() {
    let d = 0b1100_1010u8;
    let p = 0b1010_0110u8;
    let expected = [
        0u8,
        !(d | p),
        d & !p,
        !p,
        p & !d,
        !d,
        d ^ p,
        !(d & p),
        d & p,
        !(d ^ p),
        d,
        d | !p,
        p,
        p | !d,
        d | p,
        255u8,
    ];
    for (idx, &exp) in expected.iter().enumerate() {
        assert_eq!(eval_rop2_channel((idx + 1) as u16, d, p), exp);
    }
}

#[test]
fn rop3_all_15_named_operations_boolean_identities() {
    let dst = ColorRgba {
        r: 0xF0,
        g: 0xAA,
        b: 0x33,
        a: 255,
    };
    let src = ColorRgba {
        r: 0xCC,
        g: 0x55,
        b: 0x0F,
        a: 255,
    };
    let pat = ColorRgba {
        r: 0xAA,
        g: 0xF0,
        b: 0xFF,
        a: 255,
    };
    assert_eq!(eval_rop3_rgba(0x0088_00C6, dst, src, pat).r, dst.r & src.r);
    assert_eq!(eval_rop3_rgba(0x00EE_0086, dst, src, pat).r, dst.r | src.r);
    assert_eq!(eval_rop3_rgba(0x0055_0009, dst, src, pat).r, !dst.r);
    assert_eq!(eval_rop3_rgba(0x0033_0008, dst, src, pat).r, !src.r);
    assert_eq!(eval_rop3_rgba(0x005A_0049, dst, src, pat).r, dst.r ^ pat.r);
    assert_eq!(eval_rop3_rgba(0x00C0_00CA, dst, src, pat).r, src.r & pat.r);
    assert!(composite_rop3_buffer(0x00CC_0020, &mut [0u8; 3], &[0u8; 3], &[0u8; 3]).is_err());
}

#[test]
fn porter_duff_src_in_dst_over_src_atop_xor_copy() {
    let src = ColorRgba {
        r: 255,
        g: 0,
        b: 0,
        a: 255,
    };
    let dst_half = ColorRgba {
        r: 0,
        g: 0,
        b: 255,
        a: 128,
    };
    let dst_zero = ColorRgba::TRANSPARENT;
    assert_eq!(
        blend_porter_duff(src, dst_zero, BlendMode::SrcIn),
        ColorRgba::TRANSPARENT
    );
    let si = blend_porter_duff(src, dst_half, BlendMode::SrcIn);
    assert_eq!((si.r, si.a), (255, 128));
    let dover = blend_porter_duff(src, dst_half, BlendMode::DstOver);
    assert!(dover.r > 100 && dover.b > 100 && dover.a == 255);
    assert_eq!(
        blend_porter_duff(src, src, BlendMode::Xor),
        ColorRgba::TRANSPARENT
    );
    assert_eq!(blend_porter_duff(src, dst_half, BlendMode::Copy), src);
    let atop = blend_porter_duff(src, dst_half, BlendMode::SrcAtop);
    assert_eq!((atop.r, atop.a), (255, 128));
}

#[test]
fn stroke_closed_ring_produces_outer_and_inner_contours() {
    let square = vec![
        PointF { x: 0.0, y: 0.0 },
        PointF { x: 100.0, y: 0.0 },
        PointF { x: 100.0, y: 100.0 },
        PointF { x: 0.0, y: 100.0 },
    ];
    let pen = PenSpec {
        style: LineDashStyle::Solid,
        width_twip: 20.0,
        color: ColorRgba::BLACK,
        cap: LineCapStyle::Flat,
        join: LineJoinStyle::Miter,
    };
    let rings = widen_polyline(&square, true, &pen, StrokeExpandOptions::default()).unwrap();
    assert_eq!(
        rings.len(),
        2,
        "closed stroke must emit outer + inner contour rings"
    );
    assert!(rings[0].len() >= 4 && rings[1].len() >= 4);
}

#[test]
fn svg_emit_arc_pie_chord_and_polypolygon_fill_rules() {
    let pic = MetafilePicture {
        format: MetafileFormat::Emf,
        bounds_twip: RectF {
            left: 0.0,
            top: 0.0,
            right: 400.0,
            bottom: 400.0,
        },
        commands: vec![
            MetafileCommand::DrawArcPieChord {
                rect: RectF {
                    left: 20.0,
                    top: 20.0,
                    right: 200.0,
                    bottom: 200.0,
                },
                start_deg: 0.0,
                sweep_deg: 210.0,
                mode: ArcMode::Pie,
                pen: Some(PenSpec::default()),
                brush: Some(BrushSpec::Solid(ColorRgba {
                    r: 255,
                    g: 128,
                    b: 0,
                    a: 200,
                })),
            },
            MetafileCommand::DrawPolyPolygon {
                rings: vec![vec![
                    PointF { x: 220.0, y: 20.0 },
                    PointF { x: 380.0, y: 20.0 },
                    PointF { x: 380.0, y: 180.0 },
                ]],
                pen: None,
                brush: Some(BrushSpec::Solid(ColorRgba::BLACK)),
                fill_rule: FillRule::NonZeroWinding,
            },
        ],
        record_count: 2,
    };
    let svg = emit_picture_to_svg(&pic, SvgEmitOptions::default()).unwrap();
    assert!(svg.contains(" A "));
    assert!(svg.contains("fill-opacity="));
    assert!(svg.contains("fill-rule=\"nonzero\""));
}
