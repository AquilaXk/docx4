// SPDX-License-Identifier: MIT OR Apache-2.0

use docx4_units::{
    measure_parse::{
        degrees_to_ooxml_60000ths, format_twip_as_mm, format_twip_as_pt, hsl_to_rgb,
        parse_angle_to_degrees, parse_color_spec, parse_ooxml_eighth_pt, parse_ooxml_emu_measure,
        parse_ooxml_hps_measure, parse_ooxml_line240, parse_ooxml_pct50, parse_universal_length,
        parse_universal_length_to_twip, rgb_to_hsl, ParsedLength, RgbaColor8,
    },
    spatial_index::{
        aabb_contains_point, aabb_intersection, aabb_intersects, aabb_point_dist_sq, aabb_union,
        BvhTwipTree, IntervalIndex1D, SpanInterval, SpatialEntry,
    },
    AabbTwip, EighthPt, Emu, HalfPt, Line240, Pct50, PointTwip, Twip,
};

fn make_box(x0: i32, y0: i32, x1: i32, y1: i32) -> AabbTwip {
    AabbTwip {
        min_x: Twip(x0),
        min_y: Twip(y0),
        max_x: Twip(x1),
        max_y: Twip(y1),
    }
}

#[test]
fn bvh_twip_tree_point_box_and_nearest_queries_match_brute_force() {
    let mut entries = Vec::new();
    for row in 0..12 {
        for col in 0..8 {
            let x0 = col * 900 + 120;
            let y0 = row * 480 + 100;
            entries.push(SpatialEntry {
                bounds: make_box(x0, y0, x0 + 750, y0 + 360),
                payload: (row * 8 + col) as u32,
            });
        }
    }
    let tree = BvhTwipTree::build(entries.clone());
    assert_eq!(tree.len(), 96);
    assert!(!tree.is_empty());
    let rb = tree.root_bounds().expect("root bounds");
    assert_eq!(rb.min_x, Twip(120));
    assert_eq!(rb.min_y, Twip(100));

    for probe in [
        PointTwip::new(300, 200),
        PointTwip::new(2950, 2150),
        PointTwip::new(50, 50),
        PointTwip::new(6600, 5500),
    ] {
        let mut hits = Vec::new();
        tree.query_point(probe, &mut hits);
        let mut hit_ids: Vec<u32> = hits.iter().map(|h| h.payload).collect();
        hit_ids.sort();

        let mut expected: Vec<u32> = entries
            .iter()
            .filter(|e| aabb_contains_point(e.bounds, probe))
            .map(|e| e.payload)
            .collect();
        expected.sort();
        assert_eq!(hit_ids, expected);

        let (nearest, dist2) = tree.nearest_to_point(probe).expect("nearest entry");
        let min_brute = entries
            .iter()
            .map(|e| aabb_point_dist_sq(e.bounds, probe))
            .min()
            .unwrap();
        assert_eq!(dist2, min_brute);
        assert_eq!(aabb_point_dist_sq(nearest.bounds, probe), min_brute);
    }

    let region = make_box(1000, 800, 3200, 2600);
    let mut region_hits = Vec::new();
    tree.query_aabb(region, &mut region_hits);
    let mut got_ids: Vec<u32> = region_hits.iter().map(|h| h.payload).collect();
    got_ids.sort();

    let mut want_ids: Vec<u32> = entries
        .iter()
        .filter(|e| aabb_intersects(e.bounds, region))
        .map(|e| e.payload)
        .collect();
    want_ids.sort();
    assert_eq!(got_ids, want_ids);
}

#[test]
fn aabb_algebra_and_interval_index_free_band_computation() {
    let a = make_box(0, 0, 100, 100);
    let b = make_box(60, 40, 180, 140);
    let u = aabb_union(a, b);
    assert_eq!(u, make_box(0, 0, 180, 140));
    assert_eq!(aabb_intersection(a, b), Some(make_box(60, 40, 100, 100)));
    assert!(a.intersects_box(b));
    assert_eq!(aabb_intersection(a, make_box(101, 0, 200, 50)), None);

    let spans = vec![
        SpanInterval {
            lo: 1440,
            hi: 2880,
            value: 1u16,
        },
        SpanInterval {
            lo: 2600,
            hi: 3400,
            value: 2u16,
        },
        SpanInterval {
            lo: 5000,
            hi: 6200,
            value: 3u16,
        },
    ];
    let idx = IntervalIndex1D::build(spans);
    assert_eq!(idx.len(), 3);

    let mut stabbed = Vec::new();
    idx.query_stab(2700, &mut stabbed);
    assert_eq!(stabbed.len(), 2);

    let free_bands = idx.compute_free_bands(1000, 8000, 300);
    assert_eq!(free_bands, vec![(1000, 1440), (3400, 5000), (6200, 8000)]);
}

#[test]
fn universal_length_and_ooxml_measure_parsers_cover_all_physical_and_relative_units() {
    assert_eq!(Twip::parse_css_or_ooxml("1440"), Some(Twip(1440)));
    assert_eq!(Twip::parse_css_or_ooxml("72pt"), Some(Twip(1440)));
    assert_eq!(Twip::parse_css_or_ooxml("1in"), Some(Twip(1440)));
    assert_eq!(Twip::parse_css_or_ooxml("2.54cm"), Some(Twip(1440)));
    assert_eq!(Twip::parse_css_or_ooxml("25.4mm"), Some(Twip(1440)));
    assert_eq!(Twip::parse_css_or_ooxml("6pc"), Some(Twip(1440)));
    assert_eq!(Twip::parse_css_or_ooxml("96px"), Some(Twip(1440)));
    assert_eq!(Twip::parse_css_or_ooxml("144hps"), Some(Twip(1440)));
    assert_eq!(Twip::parse_css_or_ooxml("914400emu"), Some(Twip(1440)));

    assert_eq!(
        parse_universal_length_to_twip("1.5em", false, Twip(240)),
        Some(Twip(360))
    );
    assert_eq!(
        parse_universal_length("auto", true),
        Some(ParsedLength::Auto)
    );
    assert_eq!(
        parse_universal_length("75.5%", true),
        Some(ParsedLength::Percent(75.5))
    );

    assert_eq!(parse_ooxml_emu_measure("914400"), Some(Emu(914_400)));
    assert_eq!(parse_ooxml_emu_measure("1in"), Some(Emu(914_400)));
    assert_eq!(parse_ooxml_hps_measure("24"), Some(HalfPt(24)));
    assert_eq!(parse_ooxml_hps_measure("12pt"), Some(HalfPt(24)));
    assert_eq!(parse_ooxml_eighth_pt("12"), Some(EighthPt(12)));
    assert_eq!(parse_ooxml_eighth_pt("1.5pt"), Some(EighthPt(12)));
    assert_eq!(parse_ooxml_pct50("100%"), Some(Pct50(5000)));
    assert_eq!(parse_ooxml_pct50("2500"), Some(Pct50(2500)));
    assert_eq!(parse_ooxml_line240("150%"), Some(Line240(360)));
    assert_eq!(parse_ooxml_line240("276"), Some(Line240(276)));

    assert_eq!(format_twip_as_pt(Twip(240)), "12pt");
    assert_eq!(format_twip_as_pt(Twip(230)), "11.50pt");
    assert_eq!(format_twip_as_mm(Twip(1440)), "25.40mm");
}

#[test]
fn angle_and_color_parsers_and_hsl_tint_shade_luminance_transforms() {
    assert_eq!(parse_angle_to_degrees("5400000", true), Some(90.0));
    assert_eq!(degrees_to_ooxml_60000ths(90.0), 5_400_000);
    assert_eq!(parse_angle_to_degrees("180deg", true), Some(180.0));
    assert_eq!(parse_angle_to_degrees("200grad", true), Some(180.0));
    assert_eq!(parse_angle_to_degrees("0.25turn", true), Some(90.0));
    assert!((parse_angle_to_degrees("3.141592653589793rad", true).unwrap() - 180.0).abs() < 1e-7);
    assert_eq!(parse_angle_to_degrees("2949120f", true), Some(45.0));

    let c1 = parse_color_spec("#1F4E79").unwrap();
    assert_eq!(c1, RgbaColor8::rgb(0x1F, 0x4E, 0x79));
    assert_eq!(c1.to_hex6(), "1F4E79");
    assert_eq!(c1.to_css_rgba(), "#1f4e79");

    assert_eq!(parse_color_spec("#f80"), Some(RgbaColor8::rgb(255, 136, 0)));
    assert_eq!(
        parse_color_spec("rgb(31, 78, 121)"),
        Some(RgbaColor8::rgb(31, 78, 121))
    );
    let semi = parse_color_spec("rgba(255, 0, 128, 0.5)").unwrap();
    assert_eq!(semi.r, 255);
    assert_eq!(semi.b, 128);
    assert!((semi.a as i32 - 128).abs() <= 1);
    assert_eq!(parse_color_spec("navy"), Some(RgbaColor8::rgb(0, 0, 128)));
    assert_eq!(parse_color_spec("auto"), None);

    let (h, s, l) = rgb_to_hsl(68, 114, 196);
    let (rr, gg, bb) = hsl_to_rgb(h, s, l);
    assert!((rr as i32 - 68).abs() <= 1);
    assert!((gg as i32 - 114).abs() <= 1);
    assert!((bb as i32 - 196).abs() <= 1);

    let tinted = c1.apply_tint_pct(50_000);
    assert!(tinted.r > c1.r && tinted.g > c1.g && tinted.b > c1.b);
    let shaded = c1.apply_shade_pct(50_000);
    assert!(shaded.r < c1.r && shaded.g < c1.g && shaded.b < c1.b);
    let lum_lighter = c1.apply_lum_mod_off(Some(40_000), Some(60_000));
    assert!(lum_lighter.b > c1.b);
}
