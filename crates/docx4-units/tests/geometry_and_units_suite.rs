// SPDX-License-Identifier: MIT OR Apache-2.0

use docx4_units::{
    bezier_clip::{
        clip_polygon_to_aabb, clip_segment_liang_barsky, elliptical_arc_to_cubics,
        expand_polyline_stroke, flatten_cubic_adaptive, flatten_quadratic_adaptive,
        monotone_chain_convex_hull, point_in_polygon, polygon_bounds_twip, polygon_centroid,
        polygon_signed_area, polygon_winding_number, svg_endpoint_arc_to_cubics, CubicBezier2F,
        FillRuleKind, Point2F, StrokeCapStyle, StrokeJoinStyle,
    },
    fixed24_8::{mul_div_round_i64, AnalyticCoverageRow, F24Dot8, FixedScanEdge},
    matrix3d_proj::{
        compute_blinn_phong_intensity, shade_rgb_by_intensity, CameraRig3D, Mat4F, Vec3F,
    },
    AabbTwip, EighthPt, Emu, HalfPt, Line240, Pct50, PointTwip, Twip,
};

#[test]
fn twip_emu_halfpt_and_grid_snapping_preserve_exact_invariants() {
    let one_inch = Twip::from_pt_int(72);
    assert_eq!(one_inch, Twip(1440));
    assert_eq!(one_inch.to_emu(), Emu(914_400));
    assert_eq!(one_inch.to_px_i32(96), 96);
    assert_eq!(one_inch.to_px_i32(150), 150);
    assert_eq!(one_inch.to_px_i32(300), 300);

    let from_px = Twip::from_px_f64(96.0, 96.0);
    assert_eq!(from_px, Twip(1440));

    let pitch = Twip(360);
    assert_eq!(Twip(360).snap_up_to_grid(pitch), Twip(360));
    assert_eq!(Twip(361).snap_up_to_grid(pitch), Twip(720));
    assert_eq!(Twip(0).snap_up_to_grid(pitch), Twip(0));

    assert_eq!(HalfPt(22).0 * 10, 220);
    assert_eq!(EighthPt(8).0, 8);
    assert_eq!(Line240(240).0, 240);
    assert_eq!(Pct50(5000).0, 5000);
}

#[test]
fn point2f_vector_algebra_and_perpendicular_normalization() {
    let a = Point2F::new(3.0, 4.0);
    let b = Point2F::new(-4.0, 3.0);
    assert!((a.distance(Point2F::ZERO) - 5.0).abs() < 1e-9);
    assert!(a.dot(b).abs() < 1e-9);
    assert!((a.cross(b) - 25.0).abs() < 1e-9);

    let u = a.normalized_or_zero();
    assert!((u.x - 0.6).abs() < 1e-9);
    assert!((u.y - 0.8).abs() < 1e-9);

    let perp = u.perp_ccw();
    assert!((perp.x + 0.8).abs() < 1e-9);
    assert!((perp.y - 0.6).abs() < 1e-9);
    assert_eq!(Point2F::ZERO.normalized_or_zero(), Point2F::ZERO);

    let mid = a.lerp(b, 0.5);
    assert!((mid.x + 0.5).abs() < 1e-9);
    assert!((mid.y - 3.5).abs() < 1e-9);

    let tw = Point2F::new(143.6, -29.2).to_twip_rounded();
    assert_eq!(tw, PointTwip::new(144, -29));
    assert_eq!(Point2F::from_twip(tw), Point2F::new(144.0, -29.0));
}

#[test]
fn cubic_bezier_de_casteljau_split_bounds_and_adaptive_flattening() {
    let curve = CubicBezier2F {
        p0: Point2F::new(0.0, 0.0),
        p1: Point2F::new(0.0, 200.0),
        p2: Point2F::new(200.0, 200.0),
        p3: Point2F::new(200.0, 0.0),
    };
    let mid = curve.eval(0.5);
    assert!((mid.x - 100.0).abs() < 1e-9);
    assert!((mid.y - 150.0).abs() < 1e-9);

    let tan_mid = curve.derivative(0.5);
    assert!(tan_mid.x > 100.0);
    assert!(tan_mid.y.abs() < 1e-9);

    let (left, right) = curve.split_at(0.5);
    assert!((left.p3.x - mid.x).abs() < 1e-9);
    assert!((left.p3.y - mid.y).abs() < 1e-9);
    assert!((right.p0.x - mid.x).abs() < 1e-9);
    assert!((left.eval(0.5).x - curve.eval(0.25).x).abs() < 1e-9);
    assert!((right.eval(0.5).y - curve.eval(0.75).y).abs() < 1e-9);

    let (bmin, bmax) = curve.tight_bounds();
    assert!((bmin.x - 0.0).abs() < 1e-9);
    assert!((bmax.x - 200.0).abs() < 1e-9);
    assert!((bmin.y - 0.0).abs() < 1e-9);
    assert!((bmax.y - 150.0).abs() < 1e-9);

    let mut poly = Vec::new();
    flatten_cubic_adaptive(curve, 0.5, 10, &mut poly);
    assert!(poly.len() >= 9);
    assert_eq!(poly.first().copied(), Some(curve.p0));
    assert_eq!(poly.last().copied(), Some(curve.p3));
}

#[test]
fn quadratic_elevation_matches_direct_parabola_evaluation() {
    let p0 = Point2F::new(10.0, 20.0);
    let c = Point2F::new(110.0, 220.0);
    let p2 = Point2F::new(210.0, 20.0);
    let elevated = CubicBezier2F::from_quadratic(p0, c, p2);

    for step in 0..=10 {
        let t = (step as f64) / 10.0;
        let u = 1.0 - t;
        let qx = u * u * p0.x + 2.0 * u * t * c.x + t * t * p2.x;
        let qy = u * u * p0.y + 2.0 * u * t * c.y + t * t * p2.y;
        let ev = elevated.eval(t);
        assert!((ev.x - qx).abs() < 1e-9);
        assert!((ev.y - qy).abs() < 1e-9);
    }

    let mut pts = Vec::new();
    flatten_quadratic_adaptive(p0, c, p2, 0.75, &mut pts);
    assert!(pts.len() >= 7);
}

#[test]
fn elliptical_and_svg_endpoint_arcs_approximate_circle_within_subtwip_tolerance() {
    let center = Point2F::new(500.0, 500.0);
    let r = 300.0;
    let cubics = elliptical_arc_to_cubics(center, r, r, 0.0, 0.0, std::f64::consts::TAU);
    assert_eq!(cubics.len(), 4);
    for seg in &cubics {
        for sample in [0.0, 0.25, 0.5, 0.75, 1.0] {
            let p = seg.eval(sample);
            let dist = p.distance(center);
            assert!(
                (dist - r).abs() < 0.25,
                "expected radius ~300, got {}",
                dist
            );
        }
    }

    let svg_segs = svg_endpoint_arc_to_cubics(
        Point2F::new(100.0, 0.0),
        Point2F::new(0.0, 100.0),
        100.0,
        100.0,
        0.0,
        false,
        true,
    );
    assert_eq!(svg_segs.len(), 1);
    let arc_mid = svg_segs[0].eval(0.5);
    assert!((arc_mid.distance(Point2F::ZERO) - 100.0).abs() < 0.15);
}

#[test]
fn sutherland_hodgman_polygon_clipping_and_liang_barsky_segment_clipping() {
    let diamond = [
        Point2F::new(50.0, -50.0),
        Point2F::new(150.0, 50.0),
        Point2F::new(50.0, 150.0),
        Point2F::new(-50.0, 50.0),
    ];
    let clip_box = AabbTwip {
        min_x: Twip(0),
        min_y: Twip(0),
        max_x: Twip(100),
        max_y: Twip(100),
    };
    let clipped = clip_box.clip_polygon(&diamond);
    assert_eq!(clipped.len(), 4);
    let area = polygon_signed_area(&clipped).abs();
    assert!((area - 10_000.0).abs() < 1e-6);

    let big_triangle = [
        Point2F::new(-100.0, -20.0),
        Point2F::new(200.0, 50.0),
        Point2F::new(40.0, 220.0),
    ];
    let tri_clipped = clip_polygon_to_aabb(&big_triangle, clip_box);
    assert!(tri_clipped.len() >= 4);
    for pt in &tri_clipped {
        assert!(pt.x >= -1e-9 && pt.x <= 100.0 + 1e-9);
        assert!(pt.y >= -1e-9 && pt.y <= 100.0 + 1e-9);
    }

    let seg_hit = clip_segment_liang_barsky(
        Point2F::new(-50.0, 50.0),
        Point2F::new(150.0, 50.0),
        clip_box,
    )
    .expect("horizontal crossing segment");
    assert!((seg_hit.0.x - 0.0).abs() < 1e-9);
    assert!((seg_hit.1.x - 100.0).abs() < 1e-9);

    let seg_miss = clip_segment_liang_barsky(
        Point2F::new(-50.0, 150.0),
        Point2F::new(150.0, 150.0),
        clip_box,
    );
    assert!(seg_miss.is_none());
}

#[test]
fn nonzero_winding_vs_evenodd_fill_rules_and_convex_hull() {
    let outer_ccw = [
        Point2F::new(0.0, 0.0),
        Point2F::new(100.0, 0.0),
        Point2F::new(100.0, 100.0),
        Point2F::new(0.0, 100.0),
    ];
    assert_eq!(
        polygon_winding_number(&outer_ccw, Point2F::new(50.0, 50.0)),
        1
    );
    assert_eq!(polygon_centroid(&outer_ccw), Some(Point2F::new(50.0, 50.0)));

    let self_loop_same_dir = [
        Point2F::new(0.0, 0.0),
        Point2F::new(100.0, 0.0),
        Point2F::new(100.0, 100.0),
        Point2F::new(0.0, 100.0),
        Point2F::new(0.0, 25.0),
        Point2F::new(75.0, 25.0),
        Point2F::new(75.0, 75.0),
        Point2F::new(25.0, 75.0),
        Point2F::new(25.0, 25.0),
        Point2F::new(0.0, 25.0),
    ];
    let inner_probe = Point2F::new(50.0, 50.0);
    assert!(point_in_polygon(
        &self_loop_same_dir,
        inner_probe,
        FillRuleKind::NonZeroWinding
    ));
    assert!(!point_in_polygon(
        &self_loop_same_dir,
        inner_probe,
        FillRuleKind::EvenOdd
    ));

    let cloud = [
        Point2F::new(0.0, 0.0),
        Point2F::new(50.0, 40.0),
        Point2F::new(100.0, 0.0),
        Point2F::new(100.0, 100.0),
        Point2F::new(30.0, 20.0),
        Point2F::new(0.0, 100.0),
    ];
    let hull = monotone_chain_convex_hull(&cloud);
    assert_eq!(hull.len(), 4);
    assert!((polygon_signed_area(&hull).abs() - 10_000.0).abs() < 1e-6);
}

#[test]
fn polyline_stroke_expansion_supports_miter_round_bevel_and_caps() {
    let l_path = [
        Point2F::new(0.0, 0.0),
        Point2F::new(100.0, 0.0),
        Point2F::new(100.0, 100.0),
    ];
    for join in [
        StrokeJoinStyle::Miter,
        StrokeJoinStyle::Bevel,
        StrokeJoinStyle::Round,
    ] {
        for cap in [
            StrokeCapStyle::Butt,
            StrokeCapStyle::Square,
            StrokeCapStyle::Round,
        ] {
            let poly = expand_polyline_stroke(&l_path, false, 10.0, join, cap, 4.0);
            assert!(poly.len() >= 6);
            let b = polygon_bounds_twip(&poly).expect("non-empty stroke bounds");
            assert!(b.min_x.0 <= 0 && b.max_x.0 >= 110);
            assert!(b.min_y.0 <= -10 && b.max_y.0 >= 100);
        }
    }
}

#[test]
fn fixed24_8_arithmetic_edges_and_analytic_aa_coverage_row() {
    let a = F24Dot8::from_f64(12.5);
    let b = F24Dot8::from_f64(4.0);
    assert_eq!(a.checked_mul(b), Some(F24Dot8::from_int(50)));
    assert_eq!(a.checked_div(b), Some(F24Dot8::from_f64(3.125)));
    assert_eq!(a.floor_int(), 12);
    assert_eq!(a.ceil_int(), 13);
    assert_eq!(a.round_int(), 13);
    assert_eq!(a.fract_u8(), 128);
    assert_eq!(
        mul_div_round_i64(1_000_000_000, 914_400, 1440),
        Some(635_000_000_000)
    );

    let edge = FixedScanEdge::from_points(
        F24Dot8::from_int(10),
        F24Dot8::from_int(0),
        F24Dot8::from_int(30),
        F24Dot8::from_int(20),
    )
    .expect("non-horizontal edge");
    assert_eq!(edge.x_at_y(F24Dot8::from_int(10)).round_int(), 20);

    let mut row = AnalyticCoverageRow::with_width(16);
    row.accumulate_scanline_segment(F24Dot8::from_int(4), 0, F24Dot8::from_int(4), 256, 1);
    row.accumulate_scanline_segment(F24Dot8::from_int(10), 0, F24Dot8::from_int(10), 256, -1);
    let mut alphas = [0u8; 16];
    row.resolve_alpha_scanline(false, &mut alphas);
    assert_eq!(alphas[3], 0);
    for &alpha in &alphas[4..10] {
        assert_eq!(alpha, 255);
    }
    assert_eq!(alphas[10], 0);
}

#[test]
fn matrix3d_camera_projection_and_blinn_phong_lighting() {
    let rig = CameraRig3D::from_ooxml_preset("isometricTopUp");
    let (proj, depth) = rig.project_to_viewport(
        Vec3F::new(100.0, 50.0, 25.0),
        Point2F::new(500.0, 500.0),
        1.0,
        2000.0,
    );
    assert!(proj.x > 500.0);
    assert!(depth.is_finite());

    let persp = CameraRig3D::from_ooxml_preset("perspectiveFront");
    let (near_p, _) =
        persp.project_to_viewport(Vec3F::new(100.0, 0.0, 500.0), Point2F::ZERO, 1.0, 1000.0);
    let (far_p, _) =
        persp.project_to_viewport(Vec3F::new(100.0, 0.0, -500.0), Point2F::ZERO, 1.0, 1000.0);
    assert!(near_p.x > far_p.x);

    let rot = Mat4F::rotation_axis_angle(Vec3F::UNIT_Z, std::f64::consts::FRAC_PI_2);
    let (rp, _) = rot.transform_point(Vec3F::UNIT_X);
    assert!(rp.x.abs() < 1e-9 && (rp.y - 1.0).abs() < 1e-9);
    assert!((rot.determinant_3x3() - 1.0).abs() < 1e-9);

    let lit = compute_blinn_phong_intensity(
        Vec3F::UNIT_Z,
        Vec3F::new(0.0, 0.0, 1.0),
        Vec3F::UNIT_Z,
        0.2,
        0.7,
        0.3,
        16.0,
    );
    assert!(lit > 1.0);
    let shaded = shade_rgb_by_intensity((100, 150, 200), lit);
    assert!(shaded.0 > 100 && shaded.1 > 150 && shaded.2 > 200);
}
