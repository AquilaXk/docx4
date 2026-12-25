use docx4_units::{
    bezier_clip::{
        clip_polygon_to_aabb, clip_segment_liang_barsky, elliptical_arc_to_cubics,
        expand_polyline_stroke, flatten_cubic_adaptive, flatten_quadratic_adaptive,
        monotone_chain_convex_hull, point_in_polygon, polygon_bounds_twip, polygon_centroid,
        polygon_signed_area, polygon_winding_number, svg_endpoint_arc_to_cubics, FillRuleKind,
        Point2F, StrokeCapStyle, StrokeJoinStyle,
    },
    fixed24_8::{mul_div_round_i64, AnalyticCoverageRow, F24Dot8, FixedScanEdge},
    matrix3d_proj::{
        compute_blinn_phong_intensity, shade_rgb_by_intensity, CameraRig3D, Mat4F, Vec3F,
    },
    measure_parse::{
        degrees_to_ooxml_60000ths, format_twip_as_mm, format_twip_as_pt, hsl_to_rgb,
        lookup_named_css_vml_color, parse_angle_to_degrees, parse_color_spec,
        parse_ooxml_eighth_pt, parse_ooxml_emu_measure, parse_ooxml_hps_measure,
        parse_ooxml_line240, parse_ooxml_pct50, parse_universal_length,
        parse_universal_length_to_twip, rgb_to_hsl,
    },
    spatial_index::{
        aabb_contains_point, aabb_intersection, aabb_intersects, aabb_point_dist_sq, aabb_union,
        BvhTwipTree, IntervalIndex1D, SpanInterval, SpatialEntry,
    },
    AabbTwip, Affine2D, BitChunk64, EighthPt, Emu, FenwickIndex, HalfPt, Line240, Pct50, PointTwip,
    ScanlineIntervalSet, Twip,
};

#[test]
fn multi_column_page_layout_simulation_combines_fenwick_bvh_intervals_and_clipping() {
    let page_w = Twip(11_906);
    let page_h = Twip(16_838);
    let margin = Twip(1440);
    let printable = AabbTwip {
        min_x: margin,
        min_y: margin,
        max_x: Twip(page_w.0 - margin.0),
        max_y: Twip(page_h.0 - margin.0),
    };

    let para_heights: Vec<i64> = (0..64).map(|idx| 260 + ((idx * 17) % 5) * 40).collect();
    let mut fenwick = FenwickIndex::from_slice(&para_heights);
    let total_flow_h = fenwick.prefix_sum(64);
    assert!(total_flow_h > 16_000);

    let (split_para, consumed_before) =
        fenwick.find_bucket((printable.max_y.0 - printable.min_y.0) as i64);
    assert!(split_para > 30 && split_para < 64);
    assert!(consumed_before <= (printable.max_y.0 - printable.min_y.0) as i64);

    fenwick.set(split_para, 480);
    assert!(fenwick.prefix_sum(64) > total_flow_h - 100);

    let float_left = AabbTwip {
        min_x: Twip(1440),
        min_y: Twip(2400),
        max_x: Twip(4200),
        max_y: Twip(5200),
    };
    let float_right = AabbTwip {
        min_x: Twip(7600),
        min_y: Twip(3600),
        max_x: Twip(10_466),
        max_y: Twip(6400),
    };

    let bvh = BvhTwipTree::build(vec![
        SpatialEntry {
            bounds: float_left,
            payload: 101u32,
        },
        SpatialEntry {
            bounds: float_right,
            payload: 202u32,
        },
    ]);

    let band_probe = AabbTwip {
        min_x: printable.min_x,
        min_y: Twip(4000),
        max_x: printable.max_x,
        max_y: Twip(4280),
    };
    let mut active_floats = Vec::new();
    bvh.query_aabb(band_probe, &mut active_floats);
    assert_eq!(active_floats.len(), 2);

    let mut scan = ScanlineIntervalSet::single(printable.min_x, printable.max_x);
    let mut intervals = Vec::new();
    for f in &active_floats {
        scan.subtract(f.bounds.min_x, f.bounds.max_x);
        intervals.push(SpanInterval {
            lo: f.bounds.min_x.0,
            hi: f.bounds.max_x.0,
            value: f.payload,
        });
    }
    assert_eq!(scan.spans(), &[(Twip(4200), Twip(7600))]);

    let iv_tree = IntervalIndex1D::build(intervals);
    let free = iv_tree.compute_free_bands(printable.min_x.0, printable.max_x.0, 500);
    assert_eq!(free, vec![(4200, 7600)]);

    let callout_poly = [
        Point2F::new(1000.0, 2000.0),
        Point2F::new(5000.0, 2000.0),
        Point2F::new(5000.0, 6000.0),
        Point2F::new(1000.0, 6000.0),
    ];
    let clipped_callout = clip_polygon_to_aabb(&callout_poly, printable);
    assert_eq!(clipped_callout.len(), 4);
    assert!(point_in_polygon(
        &clipped_callout,
        Point2F::new(2500.0, 3500.0),
        FillRuleKind::NonZeroWinding
    ));
}

#[test]
fn vector_badge_pipeline_arcs_beziers_strokes_transforms_and_aa_scanlines() {
    let badge_arcs = elliptical_arc_to_cubics(
        Point2F::new(400.0, 400.0),
        250.0,
        180.0,
        15.0_f64.to_radians(),
        0.0,
        std::f64::consts::PI,
    );
    assert_eq!(badge_arcs.len(), 2);

    let mut contour = Vec::new();
    for seg in &badge_arcs {
        flatten_cubic_adaptive(*seg, 0.4, 9, &mut contour);
    }
    flatten_quadratic_adaptive(
        *contour.last().unwrap(),
        Point2F::new(400.0, 100.0),
        contour[0],
        0.5,
        &mut contour,
    );
    assert!(contour.len() >= 14);

    let hull = monotone_chain_convex_hull(&contour);
    assert!(hull.len() >= 6);
    assert!(polygon_signed_area(&hull).abs() > 40_000.0);
    assert!(polygon_centroid(&hull).is_some());
    assert_ne!(polygon_winding_number(&hull, Point2F::new(400.0, 380.0)), 0);

    let border_ring = expand_polyline_stroke(
        &hull,
        true,
        12.0,
        StrokeJoinStyle::Round,
        StrokeCapStyle::Round,
        4.0,
    );
    let ring_aabb = polygon_bounds_twip(&border_ring).unwrap();
    assert!(ring_aabb.max_x.0 > ring_aabb.min_x.0 + 400);

    let svg_arc = svg_endpoint_arc_to_cubics(
        Point2F::new(50.0, 150.0),
        Point2F::new(250.0, 150.0),
        120.0,
        80.0,
        25.0,
        true,
        false,
    );
    assert!(!svg_arc.is_empty());

    let xfrm = Affine2D::around_center(Twip(400), Twip(400), 30 * 60_000, false, true);
    let mapped_pt = xfrm.apply(PointTwip::new(600, 350));
    assert!(aabb_contains_point(
        AabbTwip {
            min_x: Twip(-2000),
            min_y: Twip(-2000),
            max_x: Twip(2000),
            max_y: Twip(2000),
        },
        mapped_pt
    ));

    let e0 = FixedScanEdge::from_points(
        F24Dot8::from_f32(3.5),
        F24Dot8::from_f32(1.0),
        F24Dot8::from_f32(7.5),
        F24Dot8::from_f32(9.0),
    )
    .unwrap();
    let mid_x = e0.x_at_y(F24Dot8::from_f32(5.0));
    assert!((mid_x.to_f32() - 5.5).abs() < 0.05);
    assert!((mid_x.to_f64() - 5.5).abs() < 0.05);
    assert_eq!(
        F24Dot8::from_int(200_000).saturating_mul(F24Dot8::from_int(200_000)),
        F24Dot8(i32::MAX)
    );
    assert_eq!(mul_div_round_i64(72, 1440, 0), None);

    let mut cov = AnalyticCoverageRow::with_width(24);
    cov.accumulate_scanline_segment(F24Dot8::from_f64(4.5), 0, F24Dot8::from_f64(5.5), 256, 1);
    cov.accumulate_scanline_segment(F24Dot8::from_f64(18.0), 0, F24Dot8::from_f64(19.0), 256, -1);
    let mut row_px = [0u8; 24];
    cov.resolve_alpha_scanline(false, &mut row_px);
    assert!(row_px[4] > 0 && row_px[10] == 255 && row_px[20] == 0);
}

#[test]
fn comprehensive_named_colors_unit_formatting_3d_normals_and_sparse_sets() {
    for name in [
        "black",
        "white",
        "red",
        "green",
        "lime",
        "blue",
        "navy",
        "teal",
        "aqua",
        "cyan",
        "yellow",
        "olive",
        "maroon",
        "purple",
        "fuchsia",
        "magenta",
        "silver",
        "gray",
        "darkgray",
        "orange",
        "darkred",
        "darkblue",
        "darkgreen",
        "gold",
        "brown",
    ] {
        let c = lookup_named_css_vml_color(name).expect(name);
        assert_eq!(c.a, 255);
        let hex = format!("#{}", c.to_hex6());
        assert_eq!(parse_color_spec(&hex), Some(c));
    }
    assert_eq!(lookup_named_css_vml_color("chartreuse_unknown"), None);
    let alpha_hex = parse_color_spec("1F4E7980").unwrap();
    assert_eq!(alpha_hex.a, 0x80);
    assert!(alpha_hex.to_css_rgba().starts_with("rgba("));

    let pct_rgb = parse_color_spec("rgb(100%, 50%, 0%)").unwrap();
    assert_eq!(pct_rgb.r, 255);
    assert!((pct_rgb.g as i32 - 128).abs() <= 1);
    assert_eq!(pct_rgb.b, 0);

    let (h, s, l) = rgb_to_hsl(200, 200, 200);
    assert_eq!(s, 0.0);
    assert_eq!(hsl_to_rgb(h, s, l), (200, 200, 200));

    assert_eq!(parse_universal_length("", true), None);
    assert_eq!(parse_universal_length("12badunit", true), None);
    assert_eq!(
        parse_universal_length_to_twip("2in", false, Twip(200)),
        Some(Twip(2880))
    );
    assert_eq!(parse_ooxml_emu_measure("2in"), Some(Emu(1_828_800)));
    assert_eq!(parse_ooxml_hps_measure("18pt"), Some(HalfPt(36)));
    assert_eq!(parse_ooxml_eighth_pt("3pt"), Some(EighthPt(24)));
    assert_eq!(parse_ooxml_pct50("50%"), Some(Pct50(2500)));
    assert_eq!(parse_ooxml_line240("200%"), Some(Line240(480)));
    assert_eq!(degrees_to_ooxml_60000ths(45.0), 2_700_000);
    assert_eq!(parse_angle_to_degrees("2700000", true), Some(45.0));
    assert_eq!(format_twip_as_pt(Twip(360)), "18pt");
    assert_eq!(format_twip_as_mm(Twip(720)), "12.70mm");

    let t = Mat4F::translation(10.0, 20.0, 30.0);
    let rx = Mat4F::rotation_x(0.4);
    let ry = Mat4F::rotation_y(-0.3);
    let rz = Mat4F::rotation_z(0.7);
    let sc = Mat4F::scaling(2.0, 2.0, 2.0);
    let combined = t.mul(&rx).mul(&ry).mul(&rz).mul(&sc);
    let dir = combined.transform_direction(Vec3F::UNIT_X);
    assert!((dir.length() - 2.0).abs() < 1e-9);

    let rig = CameraRig3D::default();
    let (vp, _) = rig.project_to_viewport(Vec3F::new(10.0, 20.0, 0.0), Point2F::ZERO, 2.0, 500.0);
    assert_eq!(vp, Point2F::new(20.0, -40.0));

    let intensity = compute_blinn_phong_intensity(
        Vec3F::new(0.0, 1.0, 1.0),
        Vec3F::new(0.0, 0.0, 1.0),
        Vec3F::new(0.0, 0.0, 1.0),
        0.15,
        0.65,
        0.25,
        32.0,
    );
    let dark = shade_rgb_by_intensity((80, 120, 160), 0.5);
    assert_eq!(dark, (40, 60, 80));
    assert!(intensity > 0.5);

    let b1 = AabbTwip {
        min_x: Twip(0),
        min_y: Twip(0),
        max_x: Twip(50),
        max_y: Twip(50),
    };
    let b2 = AabbTwip {
        min_x: Twip(25),
        min_y: Twip(25),
        max_x: Twip(75),
        max_y: Twip(75),
    };
    assert!(aabb_intersects(b1, b2));
    assert_eq!(
        aabb_union(b1, b2),
        AabbTwip {
            min_x: Twip(0),
            min_y: Twip(0),
            max_x: Twip(75),
            max_y: Twip(75),
        }
    );
    assert_eq!(
        aabb_intersection(b1, b2),
        Some(AabbTwip {
            min_x: Twip(25),
            min_y: Twip(25),
            max_x: Twip(50),
            max_y: Twip(50),
        })
    );
    assert_eq!(aabb_point_dist_sq(b1, PointTwip::new(53, 54)), 25);
    assert!(
        clip_segment_liang_barsky(Point2F::new(10.0, 10.0), Point2F::new(40.0, 40.0), b1).is_some()
    );

    let mut bits = BitChunk64::new();
    for k in [1u32, 64, 65, 4096, 65535] {
        bits.insert(k);
    }
    assert_eq!(bits.cardinality(), 5);
}
