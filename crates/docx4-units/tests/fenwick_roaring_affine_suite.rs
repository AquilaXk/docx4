use docx4_units::{
    doc_grid_char_pitch_twip, sin_cos_ooxml_60k_q16, AabbTwip, Affine2D, BitChunk64,
    BlockSummaryMask, DashPatternBits, EighthPt, Emu, FenwickIndex, FieldDirtyMask, HalfPt, Pct50,
    PointTwip, ScanlineIntervalSet, SymbolInterner, ToggleBitset16, Twip,
};

#[test]
fn fenwick_prefix_sums_dynamic_updates_and_bucket_lookup_match_linear_scan() {
    let heights: Vec<i64> = (0..128).map(|i| 240 + ((i * 37) % 19) * 20).collect();
    let mut fw = FenwickIndex::from_slice(&heights);
    assert_eq!(fw.len(), 128);
    assert!(!fw.is_empty());

    let mut shadow = heights.clone();
    for end in [0usize, 1, 7, 31, 64, 99, 128] {
        let expected: i64 = shadow[..end].iter().sum();
        assert_eq!(fw.prefix_sum(end), expected);
    }

    for &(idx, new_h) in &[(0usize, 720i64), (15, 180), (63, 1440), (127, 360)] {
        fw.set(idx, new_h);
        shadow[idx] = new_h;
    }

    for end in 0..=128 {
        let expected: i64 = shadow[..end].iter().sum();
        assert_eq!(fw.prefix_sum(end), expected);
    }

    let total: i64 = shadow.iter().sum();
    for probe in [0i64, 240, 1500, 9800, 24_500, total - 1, total + 500] {
        let (bucket, prefix_before) = fw.find_bucket(probe);
        assert!(bucket < shadow.len());
        let exact_before: i64 = shadow[..bucket].iter().sum();
        assert_eq!(prefix_before, exact_before);
        if probe > 0 && probe < total {
            assert!(prefix_before <= probe);
            assert!(prefix_before + shadow[bucket] > probe);
        }
    }
}

#[test]
fn roaring_sparse_bitchunk64_set_algebra_preserves_cardinality_and_sorted_order() {
    let mut set_a = BitChunk64::new();
    let mut set_b = BitChunk64::new();
    assert!(set_a.is_empty());

    for i in (0u32..2000).step_by(7) {
        set_a.insert(i);
    }
    for i in (0u32..2000).step_by(11) {
        set_b.insert(i);
    }
    set_a.insert(100_000);
    set_b.insert(100_000);
    set_b.insert(250_000);

    assert!(set_a.chunk_count() >= 2);
    assert!(set_a.contains(100_000));
    assert!(!set_a.contains(100_001));

    let inter = set_a.intersect_and(&set_b);
    for v in inter.to_vec() {
        assert!(set_a.contains(v) && set_b.contains(v));
    }
    assert!(inter.contains(0));
    assert!(inter.contains(77));
    assert!(inter.contains(100_000));

    let uni = set_a.union_or(&set_b);
    assert_eq!(
        uni.cardinality(),
        set_a.cardinality() + set_b.cardinality() - inter.cardinality()
    );
    assert!(uni.contains(250_000));

    let diff = set_a.and_not(&set_b);
    assert_eq!(
        diff.cardinality(),
        set_a.cardinality() - inter.cardinality()
    );
    assert!(!diff.contains(77));
    assert!(!diff.contains(100_000));
    assert!(diff.contains(7));
}

#[test]
fn scanline_interval_subtraction_carves_wrap_exclusions_deterministically() {
    let mut line = ScanlineIntervalSet::single(Twip(1440), Twip(10_466));
    line.subtract(Twip(3000), Twip(4500));
    line.subtract(Twip(6000), Twip(7200));
    assert_eq!(
        line.spans(),
        &[
            (Twip(1440), Twip(3000)),
            (Twip(4500), Twip(6000)),
            (Twip(7200), Twip(10_466)),
        ]
    );

    let widest = line.widest_at_least(Twip(2000));
    assert_eq!(widest, Some((Twip(7200), Twip(10_466))));

    line.subtract(Twip(1000), Twip(11_000));
    assert!(line.spans().is_empty());
    assert_eq!(line.widest_at_least(Twip(100)), None);
}

#[test]
fn q16_affine2d_group_transforms_rotations_flips_and_composition() {
    let (s0, c0) = sin_cos_ooxml_60k_q16(0);
    assert_eq!(s0, 0);
    assert_eq!(c0, Affine2D::ONE_Q16);

    let (s90, c90) = sin_cos_ooxml_60k_q16(90 * 60_000);
    assert!((s90 - Affine2D::ONE_Q16).abs() <= 2);
    assert!(c90.abs() <= 2);

    let rot90 = Affine2D::around_center(Twip(500), Twip(500), 90 * 60_000, false, false);
    let p = rot90.apply(PointTwip::new(700, 500));
    assert!((p.x.0 - 500).abs() <= 1);
    assert!((p.y.0 - 700).abs() <= 1);

    let flip_h = Affine2D::around_center(Twip(500), Twip(500), 0, true, false);
    let pf = flip_h.apply(PointTwip::new(700, 500));
    assert_eq!(pf, PointTwip::new(300, 500));

    let grp = Affine2D::from_group_box(
        Twip(1000),
        Twip(2000),
        Twip(4000),
        Twip(2000),
        Twip(0),
        Twip(0),
        Twip(2000),
        Twip(1000),
        0,
        false,
        false,
    );
    assert_eq!(grp.apply(PointTwip::new(0, 0)), PointTwip::new(1000, 2000));
    assert_eq!(
        grp.apply(PointTwip::new(2000, 1000)),
        PointTwip::new(5000, 4000)
    );

    let shifted = Affine2D::translate(Twip(120), Twip(-80)).compose(grp);
    assert_eq!(
        shifted.apply(PointTwip::new(0, 0)),
        PointTwip::new(1120, 1920)
    );
}

#[test]
fn symbol_interner_toggle_bitsets_bloom_masks_and_occupancy_grids() {
    let mut interner = SymbolInterner::new();
    let h1 = interner.intern("Heading1");
    let body = interner.intern("BodyText");
    assert_eq!(interner.intern("Heading1"), h1);
    assert_ne!(h1, body);
    assert_eq!(interner.lookup("BodyText"), Some(body));
    assert_eq!(interner.lookup("Missing"), None);
    assert_eq!(interner.resolve(h1), "Heading1");

    let mut toggles = ToggleBitset16(0);
    toggles.set(0, Some(true));
    toggles.set(3, Some(false));
    assert_ne!(toggles.0, 0);

    let mut mask = BlockSummaryMask(0);
    mask.insert_bloom_token("Heading1");
    mask.insert_bloom_text("Quarterly Revenue Forecast 2026");
    let sig = BlockSummaryMask::bloom_signature_for_token("forecast");
    assert_ne!(sig, 0);
    assert_eq!(((mask.0 >> 32) as u32) & sig, sig);

    let mut dirty = FieldDirtyMask(0);
    dirty.insert(0b1011);
    assert_eq!(dirty.0 & 0b1011, 0b1011);

    let solid = DashPatternBits::from_ooxml_prst("solid");
    let dash = DashPatternBits::from_ooxml_prst("dash");
    assert_eq!(solid.0, 0xFFFF);
    assert_ne!(dash.0, 0xFFFF);

    let domain = AabbTwip::from_points(&[PointTwip::new(0, 0), PointTwip::new(8000, 8000)]);
    let mut sub = AabbTwip::from_points(&[PointTwip::new(100, 100), PointTwip::new(900, 900)]);
    sub.expand_point(PointTwip::new(1500, 1500));
    let occ = sub.occupancy_mask_8x8(domain);
    let bit = AabbTwip::point_bit_8x8(PointTwip::new(500, 500), domain);
    assert_ne!(occ & bit, 0);

    assert_eq!(EighthPt(12).to_twip_ceil(), Twip(30));
    assert_eq!(Pct50(2500).apply_to(Twip(4000)), Twip(2000));
    assert!(doc_grid_char_pitch_twip(HalfPt(21), 0).0 > 0);
    assert_eq!(Twip(1440).round_to_600dpi_grid_emu(), Emu(914_400));
}
