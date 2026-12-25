use docx4_units::{
    bezier_clip::{
        clip_polygon_to_aabb, clip_segment_liang_barsky, elliptical_arc_to_cubics,
        expand_polyline_stroke, flatten_cubic_adaptive, monotone_chain_convex_hull,
        point_in_polygon, polygon_bounds_twip, polygon_centroid, polygon_signed_area,
        CubicBezier2F, FillRuleKind, Point2F, StrokeCapStyle, StrokeJoinStyle,
    },
    fixed24_8::{AnalyticCoverageRow, F24Dot8, FixedScanEdge},
    matrix3d_proj::{CameraRig3D, Mat4F, Vec3F},
    measure_parse::{
        hsl_to_rgb, parse_angle_to_degrees, parse_color_spec, parse_universal_length_to_twip,
        rgb_to_hsl, RgbaColor8,
    },
    AabbTwip, PointTwip, Twip,
};

#[test]
fn closed_polygon_stroke_expansion_and_nested_clip_preserve_positive_ring_area() {
    let hex: Vec<Point2F> = (0..6)
        .map(|k| {
            let ang = (k as f64) * std::f64::consts::PI / 3.0;
            Point2F::new(500.0 + 300.0 * ang.cos(), 500.0 + 300.0 * ang.sin())
        })
        .collect();
    assert!(polygon_signed_area(&hex) > 200_000.0);
    let c = polygon_centroid(&hex).unwrap();
    assert!((c.x - 500.0).abs() < 1e-6 && (c.y - 500.0).abs() < 1e-6);

    for join in [
        StrokeJoinStyle::Miter,
        StrokeJoinStyle::Round,
        StrokeJoinStyle::Bevel,
    ] {
        let stroked = expand_polyline_stroke(&hex, true, 16.0, join, StrokeCapStyle::Butt, 4.0);
        assert!(stroked.len() >= 12);
        let bounds = polygon_bounds_twip(&stroked).unwrap();
        assert!(bounds.min_x.0 <= 187 && bounds.max_x.0 >= 813);

        let window = AabbTwip {
            min_x: Twip(250),
            min_y: Twip(250),
            max_x: Twip(750),
            max_y: Twip(750),
        };
        let clipped = clip_polygon_to_aabb(&hex, window);
        assert!(clipped.len() >= 6);
        for p in &clipped {
            assert!(p.x >= 250.0 - 1e-9 && p.x <= 750.0 + 1e-9);
            assert!(p.y >= 250.0 - 1e-9 && p.y <= 750.0 + 1e-9);
        }
    }
}

#[test]
fn degenerate_collinear_and_zero_length_inputs_never_panic_or_produce_nan() {
    let empty: &[Point2F] = &[];
    assert_eq!(polygon_signed_area(empty), 0.0);
    assert_eq!(polygon_centroid(empty), None);
    assert_eq!(polygon_bounds_twip(empty), None);
    assert!(monotone_chain_convex_hull(empty).is_empty());
    assert!(!point_in_polygon(
        empty,
        Point2F::ZERO,
        FillRuleKind::NonZeroWinding
    ));

    let dup_pts = [
        Point2F::new(42.0, 42.0),
        Point2F::new(42.0, 42.0),
        Point2F::new(42.0, 42.0),
    ];
    assert!(expand_polyline_stroke(
        &dup_pts,
        false,
        8.0,
        StrokeJoinStyle::Round,
        StrokeCapStyle::Round,
        4.0
    )
    .is_empty());
    assert_eq!(monotone_chain_convex_hull(&dup_pts).len(), 1);

    let zero_arc = elliptical_arc_to_cubics(Point2F::ZERO, 0.0, 100.0, 0.0, 0.0, 1.0);
    assert!(zero_arc.is_empty());

    let flat_line = CubicBezier2F {
        p0: Point2F::new(0.0, 10.0),
        p1: Point2F::new(50.0, 10.0),
        p2: Point2F::new(100.0, 10.0),
        p3: Point2F::new(150.0, 10.0),
    };
    assert!(flat_line.flatness_error_sq() < 1e-12);
    let mut flat_out = Vec::new();
    flatten_cubic_adaptive(flat_line, 0.5, 8, &mut flat_out);
    assert_eq!(flat_out.len(), 2);

    assert!(FixedScanEdge::from_points(
        F24Dot8::from_int(0),
        F24Dot8::from_int(5),
        F24Dot8::from_int(10),
        F24Dot8::from_int(5)
    )
    .is_none());

    let clip_box = AabbTwip {
        min_x: Twip(0),
        min_y: Twip(0),
        max_x: Twip(100),
        max_y: Twip(100),
    };
    let diag = clip_segment_liang_barsky(
        Point2F::new(-50.0, -50.0),
        Point2F::new(150.0, 150.0),
        clip_box,
    )
    .unwrap();
    assert!((diag.0.x - 0.0).abs() < 1e-9 && (diag.0.y - 0.0).abs() < 1e-9);
    assert!((diag.1.x - 100.0).abs() < 1e-9 && (diag.1.y - 100.0).abs() < 1e-9);
}

#[test]
fn subpixel_slanted_edge_aa_coverage_and_3d_camera_presets_behave_monotonically() {
    let mut row = AnalyticCoverageRow::with_width(8);
    row.accumulate_scanline_segment(F24Dot8::from_f64(2.25), 0, F24Dot8::from_f64(2.75), 256, 1);
    row.accumulate_scanline_segment(F24Dot8::from_int(6), 0, F24Dot8::from_int(6), 256, -1);
    let mut alpha = [0u8; 8];
    row.resolve_alpha_scanline(false, &mut alpha);
    assert_eq!(alpha[1], 0);
    assert!(alpha[2] > 60 && alpha[2] < 200);
    assert_eq!(alpha[3], 255);
    assert_eq!(alpha[5], 255);
    assert_eq!(alpha[6], 0);

    row.clear();
    let mut cleared = [255u8; 8];
    row.resolve_alpha_scanline(true, &mut cleared);
    assert_eq!(cleared, [0u8; 8]);

    for preset in [
        "isometricTopUp",
        "isometricRightUp",
        "perspectiveFront",
        "perspectiveHeroicExtremeLeft",
        "obliqueTopRight",
    ] {
        let rig = CameraRig3D::from_ooxml_preset(preset);
        let (pt, z) = rig.project_to_viewport(
            Vec3F::new(120.0, -80.0, 40.0),
            Point2F::new(300.0, 300.0),
            1.5,
            1500.0,
        );
        assert!(pt.x.is_finite() && pt.y.is_finite() && z.is_finite());
    }

    let look = Mat4F::look_at_rh(Vec3F::new(0.0, 0.0, 500.0), Vec3F::ZERO, Vec3F::UNIT_Y);
    let persp = Mat4F::perspective_fov_rh(45.0_f64.to_radians(), 1.333, 10.0, 5000.0);
    let mvp = persp.mul(&look);
    let (ndc, w) = mvp.transform_point(Vec3F::ZERO);
    assert!(w > 0.0 && ndc.x.abs() < 1e-9 && ndc.y.abs() < 1e-9);

    let ortho = Mat4F::orthographic_rh(-100.0, 100.0, -100.0, 100.0, 1.0, 1000.0);
    let (op, _) = ortho.transform_point(Vec3F::new(50.0, -50.0, -10.0));
    assert!((op.x - 0.5).abs() < 1e-9 && (op.y + 0.5).abs() < 1e-9);

    let iso = PointTwip::new(720, 360).project_isometric(180);
    assert!(iso.x.is_finite() && iso.y.is_finite());
    let (fx, fy) = PointTwip::new(12, -5).to_fixed24_8();
    assert_eq!(fx.floor_int(), 12);
    assert_eq!(fy.floor_int(), -5);

    for &(r, g, b) in &[
        (255u8, 0, 0),
        (0, 255, 0),
        (0, 0, 255),
        (128, 128, 128),
        (19, 88, 211),
    ] {
        let (h, s, l) = rgb_to_hsl(r, g, b);
        let (r2, g2, b2) = hsl_to_rgb(h, s, l);
        assert!((r as i32 - r2 as i32).abs() <= 1);
        assert!((g as i32 - g2 as i32).abs() <= 1);
        assert!((b as i32 - b2 as i32).abs() <= 1);
    }
    assert_eq!(
        parse_color_spec("transparent"),
        Some(RgbaColor8::TRANSPARENT)
    );
    assert_eq!(parse_angle_to_degrees("-90deg", false), Some(-90.0));
    assert_eq!(
        parse_universal_length_to_twip("-18pt", true, Twip(240)),
        Some(Twip(-360))
    );
}
