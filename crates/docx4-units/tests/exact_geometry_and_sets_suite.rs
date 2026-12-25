// SPDX-License-Identifier: MIT OR Apache-2.0

use docx4_units::bezier_clip::{polygon_signed_area, CubicBezier2F, Point2F};
use docx4_units::bezier_math::{
    cubic_arc_length, intersect_cubic_cubic, intersect_cubic_segment, nearest_point_on_cubic,
    CubicArcLengthLut, QuadBezier2F,
};
use docx4_units::exact_units::{
    checked_add_emu, checked_add_twip, checked_sub_twip, convert_unit_exact, convert_unit_i64,
    div_round_i128, emu_to_twip_checked, format_emu_as_ooxml_unit, halfpt_to_eighthpt_checked,
    parse_decimal_rational, parse_exact_ooxml_value, scale_div_i128, twip_to_emu_checked, Angle60k,
    ExactOoxmlValue, Percent100k, PhysicalUnit, Rational128, RoundingMode,
};
use docx4_units::matrix3d_proj::{Mat4F, Vec3F};
use docx4_units::matrix_decomp::{
    decompose_qr_2x2, decompose_svd_2x2, invert_mat4, normal_matrix_3x3, qr_decompose_3x3,
    Affine2F, Projective2F,
};
use docx4_units::polygon_ops::{
    clip_polygon_convex, orient_ccw, polygon_boolean_op, polygon_is_convex, polygon_is_simple,
    polygon_perimeter, simplify_douglas_peucker, PolyBoolOp,
};
use docx4_units::roaring_spatial::{select_in_u64, RTree2D, RoaringBitset};
use docx4_units::spatial_index::{aabb_intersects, aabb_point_dist_sq, SpatialEntry};
use docx4_units::{AabbTwip, EighthPt, Emu, HalfPt, PointTwip, Twip};

#[test]
fn rational128_exact_arithmetic_ordering_and_zero_division_safety() {
    let a = Rational128::new(2, 6).expect("valid rational");
    let b = Rational128::new(-3, -9).expect("valid rational");
    assert_eq!(a, b);
    assert_eq!((a.num(), a.den()), (1, 3));

    let c = Rational128::new(1, 6).expect("valid rational");
    assert_eq!(a.checked_add(c), Rational128::new(1, 2));
    assert_eq!(a.checked_sub(c), Rational128::new(1, 6));
    assert_eq!(a.checked_mul(c), Rational128::new(1, 18));
    assert_eq!(a.checked_div(c), Rational128::new(2, 1));
    assert_eq!(a.checked_div(Rational128::ZERO), None);
    assert_eq!(Rational128::new(1, 0), None);
    assert!(c < a);

    let big1 = Rational128::new(i128::MAX / 4, 3).expect("big1");
    let big2 = Rational128::new(i128::MAX / 4 + 1, 3).expect("big2");
    assert!(big1 < big2);
}

#[test]
fn rounding_modes_cover_positive_negative_and_halfway_ties() {
    assert_eq!(div_round_i128(5, 2, RoundingMode::Floor), Some(2));
    assert_eq!(div_round_i128(5, 2, RoundingMode::Ceil), Some(3));
    assert_eq!(div_round_i128(5, 2, RoundingMode::Truncate), Some(2));
    assert_eq!(div_round_i128(5, 2, RoundingMode::HalfAway), Some(3));
    assert_eq!(div_round_i128(5, 2, RoundingMode::HalfEven), Some(2));
    assert_eq!(div_round_i128(7, 2, RoundingMode::HalfEven), Some(4));

    assert_eq!(div_round_i128(-5, 2, RoundingMode::Floor), Some(-3));
    assert_eq!(div_round_i128(-5, 2, RoundingMode::Ceil), Some(-2));
    assert_eq!(div_round_i128(-5, 2, RoundingMode::Truncate), Some(-2));
    assert_eq!(div_round_i128(-5, 2, RoundingMode::HalfAway), Some(-3));
    assert_eq!(div_round_i128(-5, 2, RoundingMode::HalfEven), Some(-2));
    assert_eq!(div_round_i128(-7, 2, RoundingMode::HalfEven), Some(-4));
    assert_eq!(div_round_i128(5, 0, RoundingMode::Floor), None);
    assert_eq!(scale_div_i128(100, 1, 3, RoundingMode::HalfEven), Some(33));
}

#[test]
fn exact_ooxml_physical_unit_conversions_and_dpi_awareness() {
    assert_eq!(
        convert_unit_i64(
            1,
            PhysicalUnit::Inch,
            PhysicalUnit::Emu,
            96,
            RoundingMode::HalfEven
        ),
        Some(914_400)
    );
    assert_eq!(
        convert_unit_i64(
            1,
            PhysicalUnit::Inch,
            PhysicalUnit::Twip,
            96,
            RoundingMode::HalfEven
        ),
        Some(1440)
    );
    assert_eq!(
        convert_unit_i64(
            254,
            PhysicalUnit::Mm,
            PhysicalUnit::Inch,
            96,
            RoundingMode::HalfEven
        ),
        Some(10)
    );
    assert_eq!(
        convert_unit_i64(
            1,
            PhysicalUnit::Inch,
            PhysicalUnit::Px,
            96,
            RoundingMode::HalfEven
        ),
        Some(96)
    );
    assert_eq!(
        convert_unit_i64(
            1,
            PhysicalUnit::Inch,
            PhysicalUnit::Px,
            300,
            RoundingMode::HalfEven
        ),
        Some(300)
    );
    assert_eq!(
        convert_unit_i64(
            1,
            PhysicalUnit::Inch,
            PhysicalUnit::Px,
            0,
            RoundingMode::HalfEven
        ),
        None
    );

    let eighth = convert_unit_exact(
        Rational128::from_int(2),
        PhysicalUnit::EighthPt,
        PhysicalUnit::Twip,
        96,
    );
    assert_eq!(eighth, Some(Rational128::from_int(5)));
    assert_eq!(
        emu_to_twip_checked(Emu(635), RoundingMode::Floor),
        Some(Twip(1))
    );
    assert_eq!(
        emu_to_twip_checked(Emu(952), RoundingMode::HalfAway),
        Some(Twip(1))
    );
    assert_eq!(
        emu_to_twip_checked(Emu(953), RoundingMode::HalfAway),
        Some(Twip(2))
    );
    assert_eq!(halfpt_to_eighthpt_checked(HalfPt(12)), Some(EighthPt(48)));
}

#[test]
fn checked_unit_arithmetic_overflow_guards_percent100k_and_angle60k() {
    assert_eq!(checked_add_twip(Twip(i32::MAX), Twip(1)), None);
    assert_eq!(checked_sub_twip(Twip(i32::MIN), Twip(1)), None);
    assert_eq!(checked_add_emu(Emu(i64::MAX), Emu(1)), None);
    assert_eq!(twip_to_emu_checked(Twip(1440)), Some(Emu(914_400)));

    let p = Percent100k::from_whole_percent(75).expect("75%");
    assert_eq!(
        p.apply_twip(Twip(1440), RoundingMode::HalfEven),
        Some(Twip(1080))
    );
    assert_eq!(
        p.checked_compose(Percent100k(50_000), RoundingMode::HalfEven),
        Some(Percent100k(37_500))
    );
    assert_eq!(Percent100k(12_345).format_ooxml(), "12.345%");
    assert_eq!(Percent100k::from_whole_percent(i32::MAX), None);

    let a1 = Angle60k::from_degrees_int(-90).expect("-90deg");
    assert_eq!(a1.normalized(), Angle60k(270 * 60_000));
    assert_eq!(a1.quadrant(), 3);
    let delta = Angle60k::from_degrees_int(350)
        .expect("350deg")
        .shortest_delta_to(Angle60k::from_degrees_int(15).expect("15deg"));
    assert_eq!(delta, Angle60k(25 * 60_000));
    assert_eq!(Angle60k::from_degrees_f64(f64::NAN), None);
    assert_eq!(Angle60k(i64::MAX).checked_add(Angle60k(1)), None);
}

#[test]
fn drift_free_ooxml_unit_string_parser_and_formatter_roundtrip() {
    let parsed_mm = parse_exact_ooxml_value("25.4mm", PhysicalUnit::Twip).expect("25.4mm");
    let ExactOoxmlValue::Length { value, unit } = parsed_mm else {
        panic!("expected length");
    };
    assert_eq!(unit, PhysicalUnit::Mm);
    let in_emu = convert_unit_exact(value, unit, PhysicalUnit::Emu, 96).expect("to emu");
    assert_eq!(in_emu, Rational128::from_int(914_400));

    assert_eq!(
        format_emu_as_ooxml_unit(
            Emu(914_400),
            PhysicalUnit::Mm,
            96,
            2,
            RoundingMode::HalfEven
        ),
        Some("25.4mm".to_string())
    );
    assert_eq!(
        format_emu_as_ooxml_unit(
            Emu(158_750),
            PhysicalUnit::Pt,
            96,
            2,
            RoundingMode::HalfEven
        ),
        Some("12.5pt".to_string())
    );
    assert_eq!(
        parse_exact_ooxml_value("45.5deg", PhysicalUnit::Pt),
        Some(ExactOoxmlValue::Angle(Angle60k(2_730_000)))
    );
    assert_eq!(
        parse_exact_ooxml_value("62.5%", PhysicalUnit::Pt),
        Some(ExactOoxmlValue::Percent(Percent100k(62_500)))
    );
    assert_eq!(parse_decimal_rational("1.2.3"), None);
    assert_eq!(parse_exact_ooxml_value("12foo", PhysicalUnit::Pt), None);
}

#[test]
fn affine2f_inversion_qr_and_svd_reconstruct_linear_part_accurately() {
    let aff = Affine2F::from_trs_skew(120.0, -45.0, 0.7, 2.5, 1.25, 0.35);
    let inv = aff.inverse().expect("non-singular");
    let p = Point2F::new(33.5, -18.25);
    let back = inv.apply_point(aff.apply_point(p));
    assert!(back.distance(p) < 1e-9);

    let qr = aff.qr_decompose();
    let qr_rec = qr.reconstruct();
    assert!((qr_rec[0][0] - aff.a).abs() < 1e-9);
    assert!((qr_rec[0][1] - aff.b).abs() < 1e-9);
    assert!((qr_rec[1][0] - aff.c).abs() < 1e-9);
    assert!((qr_rec[1][1] - aff.d).abs() < 1e-9);
    assert!((qr.r[1][0]).abs() < 1e-12);
    assert!((qr.shear_x() - 0.35).abs() < 1e-9);

    let svd = aff.svd_decompose();
    let svd_rec = svd.reconstruct();
    assert!((svd_rec[0][0] - aff.a).abs() < 1e-9);
    assert!((svd_rec[0][1] - aff.b).abs() < 1e-9);
    assert!((svd_rec[1][0] - aff.c).abs() < 1e-9);
    assert!((svd_rec[1][1] - aff.d).abs() < 1e-9);
    assert!(svd.s[0] >= svd.s[1] && svd.s[1] > 0.0);
    assert!(svd.condition_number().is_finite());

    let singular = Affine2F {
        a: 2.0,
        b: 4.0,
        c: 1.0,
        d: 2.0,
        tx: 5.0,
        ty: 7.0,
    };
    assert_eq!(singular.inverse(), None);
    let singular_svd = decompose_svd_2x2([[2.0, 4.0], [1.0, 2.0]]);
    assert!(singular_svd.s[1] < 1e-9);
    assert_eq!(decompose_qr_2x2([[0.0, 3.0], [0.0, 4.0]]).r[0][0], 0.0);
}

#[test]
fn projective_homography_maps_quad_corners_and_inverts_cleanly() {
    let src = [
        Point2F::new(0.0, 0.0),
        Point2F::new(100.0, 0.0),
        Point2F::new(100.0, 100.0),
        Point2F::new(0.0, 100.0),
    ];
    let dst = [
        Point2F::new(10.0, 15.0),
        Point2F::new(140.0, 5.0),
        Point2F::new(125.0, 130.0),
        Point2F::new(20.0, 110.0),
    ];
    let h = Projective2F::from_quad_to_quad(src, dst).expect("valid homography");
    let h_inv = h.inverse().expect("invertible");
    for i in 0..4 {
        let mapped = h.apply_point(src[i]).expect("finite mapped");
        assert!(mapped.distance(dst[i]) < 1e-7);
        let back = h_inv.apply_point(mapped).expect("finite back");
        assert!(back.distance(src[i]) < 1e-7);
    }
    let id = h.compose(h_inv);
    let mid = id.apply_point(Point2F::new(50.0, 50.0)).expect("mid");
    assert!(mid.distance(Point2F::new(50.0, 50.0)) < 1e-7);
}

#[test]
fn mat4_inversion_3x3_qr_and_normal_matrix_preserve_3d_identities() {
    let m = Mat4F::translation(15.0, -25.0, 40.0)
        .mul(&Mat4F::rotation_axis_angle(Vec3F::new(1.0, 2.0, 3.0), 0.85))
        .mul(&Mat4F::scaling(2.0, 3.0, 0.5));
    let inv = invert_mat4(&m).expect("invertible 4x4");
    let prod = m.mul(&inv);
    for (r, row) in prod.m.iter().enumerate() {
        for (c, &val) in row.iter().enumerate() {
            let expected = if r == c { 1.0 } else { 0.0 };
            assert!((val - expected).abs() < 1e-9);
        }
    }

    let qr = qr_decompose_3x3(&m);
    let rec = qr.reconstruct();
    for (r, rec_row) in rec.iter().enumerate() {
        for (c, &val) in rec_row.iter().enumerate() {
            assert!((val - m.m[r][c]).abs() < 1e-9);
        }
    }
    assert!(normal_matrix_3x3(&m).is_some());

    let singular = Mat4F::scaling(1.0, 0.0, 1.0);
    assert_eq!(invert_mat4(&singular), None);
    assert_eq!(normal_matrix_3x3(&singular), None);
}

#[test]
fn quadratic_bezier_exact_extrema_and_closed_form_arc_length() {
    let q = QuadBezier2F {
        p0: Point2F::new(0.0, 0.0),
        p1: Point2F::new(50.0, 100.0),
        p2: Point2F::new(100.0, 0.0),
    };
    let (bmin, bmax) = q.tight_bounds();
    assert!((bmin.x - 0.0).abs() < 1e-9);
    assert!((bmax.x - 100.0).abs() < 1e-9);
    assert!((bmin.y - 0.0).abs() < 1e-9);
    assert!((bmax.y - 50.0).abs() < 1e-9);

    let exact_len = q.arc_length_exact();
    let numeric_len = cubic_arc_length(q.to_cubic(), 1e-8);
    assert!((exact_len - numeric_len).abs() < 1e-5);

    let line = QuadBezier2F {
        p0: Point2F::new(0.0, 0.0),
        p1: Point2F::new(30.0, 40.0),
        p2: Point2F::new(60.0, 80.0),
    };
    assert!((line.arc_length_exact() - 100.0).abs() < 1e-7);
}

#[test]
fn cubic_bezier_arc_length_lut_produces_uniform_speed_samples() {
    let c = CubicBezier2F {
        p0: Point2F::new(0.0, 0.0),
        p1: Point2F::new(10.0, 180.0),
        p2: Point2F::new(190.0, -60.0),
        p3: Point2F::new(200.0, 100.0),
    };
    let total = cubic_arc_length(c, 1e-7);
    let lut = CubicArcLengthLut::build(c, 64);
    assert!((lut.total_length() - total).abs() < 1e-4);

    let samples = lut.sample_uniform(11);
    assert_eq!(samples.len(), 11);
    assert!(samples[0].distance(c.p0) < 1e-9);
    assert!(samples[10].distance(c.p3) < 1e-9);

    let target_step = total / 10.0;
    for i in 0..10 {
        let chord = samples[i].distance(samples[i + 1]);
        assert!(chord > target_step * 0.85 && chord <= target_step + 1e-3);
    }
}

#[test]
fn cubic_curve_curve_and_curve_segment_intersections_and_projection() {
    let curve_a = CubicBezier2F {
        p0: Point2F::new(0.0, 0.0),
        p1: Point2F::new(40.0, 120.0),
        p2: Point2F::new(80.0, -20.0),
        p3: Point2F::new(120.0, 100.0),
    };
    let curve_b = CubicBezier2F {
        p0: Point2F::new(0.0, 100.0),
        p1: Point2F::new(40.0, 0.0),
        p2: Point2F::new(80.0, 100.0),
        p3: Point2F::new(120.0, 0.0),
    };
    let hits = intersect_cubic_cubic(curve_a, curve_b, 1e-4);
    assert!(!hits.is_empty());
    for h in &hits {
        let pa = curve_a.eval(h.t_a);
        let pb = curve_b.eval(h.t_b);
        assert!(pa.distance(pb) < 1e-2);
    }

    let seg_hits = intersect_cubic_segment(
        curve_a,
        Point2F::new(0.0, 50.0),
        Point2F::new(120.0, 50.0),
        1e-4,
    );
    assert!(!seg_hits.is_empty());
    for h in &seg_hits {
        assert!((h.point.y - 50.0).abs() < 1e-2);
    }

    let target = curve_a.eval(0.37);
    let (t_near, pt_near, d2) = nearest_point_on_cubic(curve_a, target);
    assert!((t_near - 0.37).abs() < 1e-3);
    assert!(pt_near.distance(target) < 1e-2);
    assert!(d2 < 1e-4);
}

#[test]
fn sutherland_hodgman_convex_polygon_clipping_matches_expected_area() {
    let square = [
        Point2F::new(0.0, 0.0),
        Point2F::new(100.0, 0.0),
        Point2F::new(100.0, 100.0),
        Point2F::new(0.0, 100.0),
    ];
    let diamond_cw = [
        Point2F::new(50.0, 0.0),
        Point2F::new(0.0, 50.0),
        Point2F::new(50.0, 100.0),
        Point2F::new(100.0, 50.0),
    ];
    assert!(polygon_is_convex(&square));
    assert!(polygon_is_simple(&square));
    assert!((polygon_perimeter(&square) - 400.0).abs() < 1e-9);

    let clipped = clip_polygon_convex(&square, &diamond_cw);
    assert_eq!(clipped.len(), 4);
    assert!((polygon_signed_area(&orient_ccw(&clipped)) - 5000.0).abs() < 1e-6);

    let bowtie = [
        Point2F::new(0.0, 0.0),
        Point2F::new(10.0, 10.0),
        Point2F::new(10.0, 0.0),
        Point2F::new(0.0, 10.0),
    ];
    assert!(!polygon_is_simple(&bowtie));
}

#[test]
fn greiner_hormann_polygon_boolean_intersection_union_and_difference() {
    let rect_a = [
        Point2F::new(0.0, 0.0),
        Point2F::new(100.0, 0.0),
        Point2F::new(100.0, 100.0),
        Point2F::new(0.0, 100.0),
    ];
    let rect_b = [
        Point2F::new(50.0, 20.0),
        Point2F::new(150.0, 20.0),
        Point2F::new(150.0, 80.0),
        Point2F::new(50.0, 80.0),
    ];

    let inter = polygon_boolean_op(&rect_a, &rect_b, PolyBoolOp::Intersection);
    assert_eq!(inter.len(), 1);
    let inter_area: f64 = inter.iter().map(|r| polygon_signed_area(r).abs()).sum();
    assert!((inter_area - 3000.0).abs() < 1e-5);

    let uni = polygon_boolean_op(&rect_a, &rect_b, PolyBoolOp::Union);
    assert_eq!(uni.len(), 1);
    let uni_area: f64 = uni.iter().map(|r| polygon_signed_area(r).abs()).sum();
    assert!((uni_area - (10_000.0 + 6_000.0 - 3_000.0)).abs() < 1e-5);

    let diff = polygon_boolean_op(&rect_a, &rect_b, PolyBoolOp::Difference);
    assert_eq!(diff.len(), 1);
    let diff_area: f64 = diff.iter().map(|r| polygon_signed_area(r).abs()).sum();
    assert!((diff_area - 7000.0).abs() < 1e-5);
}

#[test]
fn douglas_peucker_polyline_simplification_preserves_corners() {
    let pts = [
        Point2F::new(0.0, 0.0),
        Point2F::new(25.0, 0.2),
        Point2F::new(50.0, -0.1),
        Point2F::new(100.0, 0.0),
        Point2F::new(100.1, 50.0),
        Point2F::new(100.0, 100.0),
    ];
    let simplified = simplify_douglas_peucker(&pts, 1.0);
    assert_eq!(simplified.len(), 3);
    assert_eq!(simplified[0], pts[0]);
    assert_eq!(simplified[1], pts[3]);
    assert_eq!(simplified[2], pts[5]);
}

#[test]
fn roaring_bitset_boolean_algebra_and_rank_select_invariants() {
    let mut a = RoaringBitset::from_iter_u32([0, 3, 63, 64, 130, 500, 10_000]);
    let b = RoaringBitset::from_iter_u32([3, 64, 131, 500, 20_000]);

    assert_eq!(a.bit_and(&b).to_vec(), vec![3, 64, 500]);
    assert_eq!(
        a.bit_or(&b).to_vec(),
        vec![0, 3, 63, 64, 130, 131, 500, 10_000, 20_000]
    );
    assert_eq!(
        a.bit_xor(&b).to_vec(),
        vec![0, 63, 130, 131, 10_000, 20_000]
    );
    assert_eq!(a.bit_andnot(&b).to_vec(), vec![0, 63, 130, 10_000]);

    let elems = a.to_vec();
    for (k, &val) in elems.iter().enumerate() {
        assert_eq!(a.select(k as u32), Some(val));
        assert_eq!(a.rank(val), (k as u32) + 1);
    }
    assert_eq!(a.rank(62), 2);
    assert_eq!(a.rank(9_999), 6);
    assert_eq!(a.select(elems.len() as u32), None);

    assert!(a.remove(64));
    assert!(!a.contains(64));
    assert_eq!(a.cardinality(), 6);
    assert_eq!(a.select(3), Some(130));
    assert_eq!(select_in_u64(0b10110, 0), Some(1));
    assert_eq!(select_in_u64(0b10110, 2), Some(4));
    assert_eq!(select_in_u64(0b10110, 3), None);
}

#[test]
fn rtree2d_dynamic_insert_and_str_bulk_load_match_brute_force_queries() {
    let mut entries = Vec::new();
    for i in 0..80i32 {
        let x = (i % 10) * 120 + (i / 10) * 15;
        let y = (i / 10) * 140 + (i % 5) * 10;
        entries.push(SpatialEntry {
            bounds: AabbTwip::from_xywh(Twip(x), Twip(y), Twip(80), Twip(90)),
            payload: i as u32,
        });
    }

    let mut dyn_tree = RTree2D::new();
    for &e in &entries {
        dyn_tree.insert(e);
    }
    let str_tree = RTree2D::bulk_load_str(entries.clone());
    assert_eq!(dyn_tree.len(), entries.len());
    assert_eq!(str_tree.len(), entries.len());

    let probe_box = AabbTwip::from_xywh(Twip(200), Twip(200), Twip(420), Twip(360));
    let mut expected: Vec<u32> = entries
        .iter()
        .filter(|e| aabb_intersects(e.bounds, probe_box))
        .map(|e| e.payload)
        .collect();
    expected.sort();

    let mut dyn_hits = Vec::new();
    dyn_tree.query_box(probe_box, &mut dyn_hits);
    let mut dyn_ids: Vec<u32> = dyn_hits.iter().map(|e| e.payload).collect();
    dyn_ids.sort();
    assert_eq!(dyn_ids, expected);

    let mut str_hits = Vec::new();
    str_tree.query_box(probe_box, &mut str_hits);
    let mut str_ids: Vec<u32> = str_hits.iter().map(|e| e.payload).collect();
    str_ids.sort();
    assert_eq!(str_ids, expected);

    let pt = PointTwip::new(415, 465);
    let knn = str_tree.query_k_nearest(pt, 5);
    assert_eq!(knn.len(), 5);
    let mut brute: Vec<i64> = entries
        .iter()
        .map(|e| aabb_point_dist_sq(e.bounds, pt))
        .collect();
    brute.sort();
    let knn_dists: Vec<i64> = knn.iter().map(|&(_, d)| d).collect();
    assert_eq!(knn_dists, brute[..5]);
}

#[test]
fn polygon_boolean_handles_containment_and_disjoint_cases() {
    let outer = [
        Point2F::new(0.0, 0.0),
        Point2F::new(100.0, 0.0),
        Point2F::new(100.0, 100.0),
        Point2F::new(0.0, 100.0),
    ];
    let inner = [
        Point2F::new(20.0, 20.0),
        Point2F::new(80.0, 20.0),
        Point2F::new(80.0, 80.0),
        Point2F::new(20.0, 80.0),
    ];
    let far = [
        Point2F::new(200.0, 200.0),
        Point2F::new(250.0, 200.0),
        Point2F::new(250.0, 250.0),
        Point2F::new(200.0, 250.0),
    ];

    let inter_contained = polygon_boolean_op(&outer, &inner, PolyBoolOp::Intersection);
    assert_eq!(inter_contained.len(), 1);
    assert!((polygon_signed_area(&inter_contained[0]) - 3600.0).abs() < 1e-6);

    let union_disjoint = polygon_boolean_op(&outer, &far, PolyBoolOp::Union);
    assert_eq!(union_disjoint.len(), 2);

    let diff_hole = polygon_boolean_op(&outer, &inner, PolyBoolOp::Difference);
    assert_eq!(diff_hole.len(), 2);
    assert!(polygon_signed_area(&diff_hole[0]) > 0.0);
    assert!(polygon_signed_area(&diff_hole[1]) < 0.0);
}
