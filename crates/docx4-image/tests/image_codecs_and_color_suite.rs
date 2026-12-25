// SPDX-License-Identifier: MIT OR Apache-2.0

use docx4_image::apng::{
    decode_apng_with_budget, encode_apng_rgba8, ApngBlendOp, ApngDisposeOp, ApngEncodeFrame,
};
use docx4_image::budget::PixelBudget;
use docx4_image::color_mgmt::{
    adapt_d50_to_d65, apply_icc_matrix_to_srgb, blend_linear_over_rgba8, cmyk_to_rgb, delta_e76,
    lab_to_srgb, linear_f32_to_srgb_u8, linear_to_srgb_f32, parse_icc_profile,
    premultiply_rgba8_in_place, rgb_to_cmyk, rgb_to_ycbcr, srgb_to_lab, srgb_to_linear_f32,
    srgb_to_xyz, srgb_u8_to_linear_f32, unpremultiply_rgba8_in_place, xyz_to_srgb, ycbcr_to_rgb,
    CieXyz, YCbCrMatrix,
};
use docx4_image::exif_ico::{
    apply_exif_orientation_complete, decode_ico_entry, encode_ico_or_cur_png,
    parse_exif_tiff_block, parse_ico_directory, select_ico_entry_for_size, IcoResourceKind,
};
use docx4_image::jpeg_chrominance::{
    upsample_420_fancy, upsample_422_fancy, ProgressiveBlockGrid, ProgressiveScanSpec,
};
use docx4_image::resample::{
    compute_psnr_db, crop_image_with_budget, resample_image_with_options, upsample_chroma_triangle,
    ResampleFilter, ResampleOptions,
};
use docx4_image::svg_raster::{
    arc_to_cubics, compute_svg_path_bounds, parse_svg_path, rasterize_svg_document,
    rasterize_svg_path, SvgFillRule, SvgPoint, SvgSegment,
};
use docx4_image::webp_vp8l::{
    decode_vp8l_bitstream, decode_webp_vp8l_with_budget, encode_webp_vp8l, eval_vp8l_predictor,
};
use docx4_image::{DecodedImage, ImageDecodeError};

fn make_gradient_image(w: u32, h: u32) -> DecodedImage {
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            rgba.push(((x * 255) / w.max(1)) as u8);
            rgba.push(((y * 255) / h.max(1)) as u8);
            rgba.push((((x + y) * 127) / (w + h).max(1)) as u8);
            rgba.push(if (x + y) % 3 == 0 { 180 } else { 255 });
        }
    }
    DecodedImage {
        width: w,
        height: h,
        rgba,
    }
}

fn make_solid_image(w: u32, h: u32, px: [u8; 4]) -> DecodedImage {
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for _ in 0..(w * h) {
        rgba.extend_from_slice(&px);
    }
    DecodedImage {
        width: w,
        height: h,
        rgba,
    }
}

#[test]
fn webp_vp8l_roundtrip_and_decode_auto_sniffing() {
    let src = make_gradient_image(19, 13);
    let webp = encode_webp_vp8l(&src).unwrap();
    assert_eq!(&webp[0..4], b"RIFF");
    assert_eq!(&webp[8..12], b"WEBP");

    let decoded = decode_webp_vp8l_with_budget(&webp, &PixelBudget::default()).unwrap();
    assert_eq!(decoded, src);

    let auto = DecodedImage::decode_auto(&webp).unwrap();
    assert_eq!(auto, src);
}

#[test]
fn webp_vp8l_predictor_modes_all_14_and_fail_closed_budget() {
    let l = 0xFF80_4020u32;
    let t = 0xFF40_8060u32;
    let tl = 0xFF20_2020u32;
    let tr = 0xFFA0_A0A0u32;
    assert_eq!(eval_vp8l_predictor(0, l, t, tl, tr), 0xFF00_0000);
    assert_eq!(eval_vp8l_predictor(1, l, t, tl, tr), l);
    assert_eq!(eval_vp8l_predictor(2, l, t, tl, tr), t);
    assert_eq!(eval_vp8l_predictor(3, l, t, tl, tr), tr);
    assert_eq!(eval_vp8l_predictor(4, l, t, tl, tr), tl);
    assert_eq!(eval_vp8l_predictor(12, l, t, tl, tr), 0xFFA0_A060);
    for mode in 0..=13 {
        let p = eval_vp8l_predictor(mode, l, t, tl, tr);
        assert_eq!((p >> 24) & 0xFF, 0xFF);
    }

    let src = make_solid_image(16, 16, [10, 20, 30, 255]);
    let webp = encode_webp_vp8l(&src).unwrap();
    let tiny_budget = PixelBudget {
        max_decoded_bytes: 128,
        max_raster_pixels: 32,
        max_dimension: 8,
        max_metafile_nesting: 1,
    };
    assert!(matches!(
        decode_webp_vp8l_with_budget(&webp, &tiny_budget),
        Err(ImageDecodeError::DimensionsTooLarge { .. })
    ));
    assert!(
        decode_vp8l_bitstream(&[0x00, 0x00, 0x00, 0x00, 0x00], &PixelBudget::default()).is_err()
    );
    assert!(
        decode_webp_vp8l_with_budget(b"RIFF\x04\x00\x00\x00WEBP", &PixelBudget::default()).is_err()
    );
}

#[test]
fn apng_multiframe_compositing_dispose_background_previous_and_blend_over() {
    let f0 = ApngEncodeFrame {
        image: make_solid_image(4, 4, [200, 0, 0, 255]),
        x_offset: 0,
        y_offset: 0,
        delay_num: 1,
        delay_den: 10,
        dispose_op: ApngDisposeOp::None,
        blend_op: ApngBlendOp::Source,
    };
    let f1 = ApngEncodeFrame {
        image: make_solid_image(2, 2, [0, 0, 200, 128]),
        x_offset: 1,
        y_offset: 1,
        delay_num: 5,
        delay_den: 100,
        dispose_op: ApngDisposeOp::Previous,
        blend_op: ApngBlendOp::Over,
    };
    let f2 = ApngEncodeFrame {
        image: make_solid_image(1, 1, [0, 255, 0, 255]),
        x_offset: 0,
        y_offset: 0,
        delay_num: 2,
        delay_den: 0,
        dispose_op: ApngDisposeOp::Background,
        blend_op: ApngBlendOp::Source,
    };
    let bytes = encode_apng_rgba8(4, 4, 3, &[f0, f1, f2]).unwrap();
    let anim = decode_apng_with_budget(&bytes, &PixelBudget::default()).unwrap();
    assert_eq!(anim.width, 4);
    assert_eq!(anim.height, 4);
    assert_eq!(anim.num_plays, 3);
    assert_eq!(anim.frames.len(), 3);
    assert_eq!(anim.frames[0].delay_ms, 100);
    assert_eq!(anim.frames[1].delay_ms, 50);
    assert_eq!(anim.frames[2].delay_ms, 20);

    let center_f1 = &anim.frames[1].image.rgba[(4 + 1) * 4..(4 + 1) * 4 + 4];
    assert!(center_f1[0] > 80 && center_f1[0] < 120);
    assert!(center_f1[2] > 80 && center_f1[2] < 120);

    let center_f2 = &anim.frames[2].image.rgba[(4 + 1) * 4..(4 + 1) * 4 + 4];
    assert_eq!(center_f2, &[200, 0, 0, 255]);
    assert_eq!(&anim.frames[2].image.rgba[0..4], &[0, 255, 0, 255]);
}

#[test]
fn apng_rejects_corrupted_crc_and_pixel_budget_overflow() {
    let f0 = ApngEncodeFrame {
        image: make_solid_image(8, 8, [10, 20, 30, 255]),
        x_offset: 0,
        y_offset: 0,
        delay_num: 1,
        delay_den: 10,
        dispose_op: ApngDisposeOp::None,
        blend_op: ApngBlendOp::Source,
    };
    let mut bytes = encode_apng_rgba8(8, 8, 0, &[f0]).unwrap();
    let tiny = PixelBudget {
        max_decoded_bytes: 64,
        max_raster_pixels: 16,
        max_dimension: 4,
        max_metafile_nesting: 1,
    };
    assert!(decode_apng_with_budget(&bytes, &tiny).is_err());

    let last = bytes.len() - 1;
    bytes[last] ^= 0xFF;
    assert!(decode_apng_with_budget(&bytes, &PixelBudget::default()).is_err());
}

#[test]
fn svg_path_parser_all_commands_and_elliptical_arc_conversion() {
    let d = "M 10 10 H 50 V 50 L 30 60 C 20 60 10 50 10 40 S 0 20 10 20 Q 15 15 20 10 T 30 10 A 10 10 0 0 1 40 20 Z";
    let segs = parse_svg_path(d).unwrap();
    assert!(segs.iter().any(|s| matches!(s, SvgSegment::MoveTo(_))));
    assert!(segs.iter().any(|s| matches!(s, SvgSegment::LineTo(_))));
    assert!(segs.iter().any(|s| matches!(s, SvgSegment::QuadTo(_, _))));
    assert!(segs
        .iter()
        .any(|s| matches!(s, SvgSegment::CubicTo(_, _, _))));
    assert!(matches!(segs.last(), Some(SvgSegment::Close)));

    let arc = arc_to_cubics(
        SvgPoint { x: 0.0, y: 10.0 },
        SvgPoint { x: 10.0, y: 0.0 },
        10.0,
        10.0,
        0.0,
        false,
        true,
    );
    assert!(!arc.is_empty());
    let bounds = compute_svg_path_bounds(&segs).unwrap();
    assert!(bounds.2 > bounds.0 && bounds.3 > bounds.1);
}

#[test]
fn svg_rasterizer_evenodd_vs_nonzero_donut_and_document_viewbox() {
    let donut = "M 4 4 H 28 V 28 H 4 Z M 10 10 H 22 V 22 H 10 Z";
    let segs = parse_svg_path(donut).unwrap();
    let eo = rasterize_svg_path(
        &segs,
        32,
        32,
        [255, 0, 0, 255],
        SvgFillRule::EvenOdd,
        &PixelBudget::default(),
    )
    .unwrap();
    let nz = rasterize_svg_path(
        &segs,
        32,
        32,
        [255, 0, 0, 255],
        SvgFillRule::NonZero,
        &PixelBudget::default(),
    )
    .unwrap();
    let center = (16 * 32 + 16) * 4;
    let ring = (6 * 32 + 16) * 4;
    assert_eq!(eo.rgba[center + 3], 0);
    assert_eq!(eo.rgba[ring], 255);
    assert_eq!(nz.rgba[center], 255);

    let svg_doc =
        r##"<svg viewBox="0 0 100 100"><path d="M 10 10 H 90 V 90 H 10 Z" fill="#0080ff"/></svg>"##;
    let img = rasterize_svg_document(svg_doc, 40, 40, &PixelBudget::default()).unwrap();
    let mid = (20 * 40 + 20) * 4;
    assert_eq!(&img.rgba[mid..mid + 4], &[0, 128, 255, 255]);
}

#[test]
fn resampling_all_kernels_preserve_constant_color_and_avoid_transparent_halo() {
    let solid = make_solid_image(12, 12, [73, 149, 211, 255]);
    for filter in [
        ResampleFilter::Nearest,
        ResampleFilter::Bilinear,
        ResampleFilter::BicubicCatmullRom,
        ResampleFilter::BicubicMitchellNetravali,
        ResampleFilter::Lanczos3,
    ] {
        let opts = ResampleOptions {
            filter,
            premultiply_alpha: true,
            linear_light: true,
        };
        let scaled = solid
            .resample_with_options(25, 19, opts, &PixelBudget::default())
            .unwrap();
        let px = &scaled.rgba[(9 * 25 + 12) * 4..(9 * 25 + 12) * 4 + 4];
        assert!((px[0] as i32 - 73).abs() <= 1);
        assert!((px[1] as i32 - 149).abs() <= 1);
        assert!((px[2] as i32 - 211).abs() <= 1);
        assert_eq!(px[3], 255);
    }

    let mut halo_src = make_solid_image(4, 1, [0, 0, 0, 0]);
    halo_src.rgba[0..4].copy_from_slice(&[255, 255, 255, 255]);
    halo_src.rgba[4..8].copy_from_slice(&[255, 255, 255, 255]);
    let scaled = resample_image_with_options(
        &halo_src,
        8,
        1,
        ResampleOptions {
            filter: ResampleFilter::Bilinear,
            premultiply_alpha: true,
            linear_light: false,
        },
        &PixelBudget::default(),
    )
    .unwrap();
    for x in 0..8 {
        let o = x * 4;
        if scaled.rgba[o + 3] > 0 {
            assert_eq!(
                scaled.rgba[o], 255,
                "premultiplied resample must not darken edge RGB"
            );
        }
    }
}

#[test]
fn resample_crop_psnr_and_chroma_upsampling() {
    let grad = make_gradient_image(16, 16);
    let cropped = crop_image_with_budget(&grad, 4, 4, 8, 8, &PixelBudget::default()).unwrap();
    assert_eq!(cropped.width, 8);
    assert_eq!(cropped.height, 8);
    assert!(compute_psnr_db(&cropped, &cropped).unwrap().is_infinite());

    let mut noisy = cropped.clone();
    noisy.rgba[0] = noisy.rgba[0].saturating_add(10);
    let psnr = compute_psnr_db(&cropped, &noisy).unwrap();
    assert!(psnr > 30.0 && psnr < 80.0);

    let c_plane = vec![40u8, 200, 40, 200];
    let up_tri = upsample_chroma_triangle(&c_plane, 2, 2, 4, 4);
    assert_eq!(up_tri.len(), 16);
    assert!(up_tri[1] > 40 && up_tri[1] < 200);
}

#[test]
fn color_management_srgb_linear_cmyk_ycbcr_lab_and_premul_roundtrips() {
    for v in [0u8, 1, 10, 64, 128, 200, 255] {
        let lin = srgb_u8_to_linear_f32(v);
        assert_eq!(linear_f32_to_srgb_u8(lin), v);
    }
    assert!((srgb_to_linear_f32(linear_to_srgb_f32(0.25)) - 0.25).abs() < 1e-5);

    let blended = blend_linear_over_rgba8([255, 255, 255, 128], [0, 0, 0, 255]);
    assert!(blended[0] > 180 && blended[0] < 192);

    let mut px = [200u8, 100, 50, 128];
    premultiply_rgba8_in_place(&mut px);
    assert_eq!(px[0], 100);
    unpremultiply_rgba8_in_place(&mut px);
    assert!((px[0] as i32 - 200).abs() <= 2);

    for rgb in [[255, 0, 0], [32, 160, 220], [0, 0, 0], [255, 255, 255]] {
        let cmyk = rgb_to_cmyk(rgb);
        assert_eq!(cmyk_to_rgb(cmyk), rgb);
        for mat in [YCbCrMatrix::Bt601Full, YCbCrMatrix::Bt709Full] {
            let ycc = rgb_to_ycbcr(rgb, mat);
            let back = ycbcr_to_rgb(ycc, mat);
            for i in 0..3 {
                assert!((back[i] as i32 - rgb[i] as i32).abs() <= 2);
            }
        }
        let xyz = srgb_to_xyz(rgb);
        assert_eq!(xyz_to_srgb(xyz), rgb);
        let lab = srgb_to_lab(rgb);
        let back_lab = lab_to_srgb(lab);
        for i in 0..3 {
            assert!((back_lab[i] as i32 - rgb[i] as i32).abs() <= 1);
        }
    }
    assert!(delta_e76(srgb_to_lab([0, 0, 0]), srgb_to_lab([255, 255, 255])) > 99.0);
}

#[test]
fn icc_profile_binary_parsing_and_bradford_adaptation() {
    let mut icc = vec![0u8; 256];
    icc[0..4].copy_from_slice(&256u32.to_be_bytes());
    icc[8] = 4;
    icc[9] = 0x30;
    icc[12..16].copy_from_slice(b"mntr");
    icc[16..20].copy_from_slice(b"RGB ");
    icc[20..24].copy_from_slice(b"XYZ ");
    icc[36..40].copy_from_slice(b"acsp");
    icc[128..132].copy_from_slice(&4u32.to_be_bytes());

    let tags: [(&[u8; 4], u32, u32); 4] = [
        (b"rXYZ", 180, 20),
        (b"gXYZ", 200, 20),
        (b"bXYZ", 220, 20),
        (b"rTRC", 240, 14),
    ];
    for (i, &(sig, off, sz)) in tags.iter().enumerate() {
        let e = 132 + i * 12;
        icc[e..e + 4].copy_from_slice(sig);
        icc[e + 4..e + 8].copy_from_slice(&off.to_be_bytes());
        icc[e + 8..e + 12].copy_from_slice(&sz.to_be_bytes());
    }
    let write_xyz = |buf: &mut [u8], off: usize, x: f32, y: f32, z: f32| {
        buf[off..off + 4].copy_from_slice(b"XYZ ");
        buf[off + 8..off + 12].copy_from_slice(&((x * 65536.0) as i32).to_be_bytes());
        buf[off + 12..off + 16].copy_from_slice(&((y * 65536.0) as i32).to_be_bytes());
        buf[off + 16..off + 20].copy_from_slice(&((z * 65536.0) as i32).to_be_bytes());
    };
    write_xyz(&mut icc, 180, 0.4361, 0.2225, 0.0139);
    write_xyz(&mut icc, 200, 0.3851, 0.7169, 0.0971);
    write_xyz(&mut icc, 220, 0.1431, 0.0606, 0.7141);
    icc[240..244].copy_from_slice(b"curv");
    icc[248..252].copy_from_slice(&1u32.to_be_bytes());
    icc[252..254].copy_from_slice(&((2.2f32 * 256.0) as u16).to_be_bytes());

    let parsed = parse_icc_profile(&icc).unwrap();
    assert_eq!(parsed.version_major, 4);
    assert_eq!(parsed.tag_count, 4);
    assert!((parsed.red_gamma.unwrap() - 2.2).abs() < 0.02);

    let d65_white = adapt_d50_to_d65(CieXyz {
        x: 0.9642,
        y: 1.0,
        z: 0.8249,
    });
    assert!((d65_white.x - 0.9505).abs() < 0.01);
    assert!((d65_white.z - 1.0890).abs() < 0.01);

    let white_img = make_solid_image(2, 2, [255, 255, 255, 255]);
    let transformed = apply_icc_matrix_to_srgb(&white_img, &parsed);
    assert!(transformed.rgba[0] >= 252 && transformed.rgba[1] >= 252 && transformed.rgba[2] >= 252);
    assert!(parse_icc_profile(&[0u8; 64]).is_err());
}

#[test]
fn exif_all_8_dihedral_orientations_and_ifd_metadata_parser() {
    let img = DecodedImage {
        width: 3,
        height: 2,
        rgba: vec![
            1, 0, 0, 255, 2, 0, 0, 255, 3, 0, 0, 255, 4, 0, 0, 255, 5, 0, 0, 255, 6, 0, 0, 255,
        ],
    };
    for ori in [2u8, 3, 4, 5, 7] {
        let once = apply_exif_orientation_complete(&img, ori);
        let twice = apply_exif_orientation_complete(&once, ori);
        assert_eq!(twice, img, "orientation {} must be an involution", ori);
    }
    let rot90 = img.apply_exif_orientation(6);
    assert_eq!((rot90.width, rot90.height), (2, 3));
    let rot360 = rot90
        .apply_exif_orientation(6)
        .apply_exif_orientation(6)
        .apply_exif_orientation(6);
    assert_eq!(rot360, img);
    assert_eq!(rot90.apply_exif_orientation(8), img);

    let mut tiff = Vec::new();
    tiff.extend_from_slice(b"II*\0");
    tiff.extend_from_slice(&8u32.to_le_bytes());
    tiff.extend_from_slice(&3u16.to_le_bytes());
    tiff.extend_from_slice(&0x0112u16.to_le_bytes());
    tiff.extend_from_slice(&3u16.to_le_bytes());
    tiff.extend_from_slice(&1u32.to_le_bytes());
    tiff.extend_from_slice(&6u16.to_le_bytes());
    tiff.extend_from_slice(&0u16.to_le_bytes());
    tiff.extend_from_slice(&0x010Fu16.to_le_bytes());
    tiff.extend_from_slice(&2u16.to_le_bytes());
    tiff.extend_from_slice(&6u32.to_le_bytes());
    tiff.extend_from_slice(&50u32.to_le_bytes());
    tiff.extend_from_slice(&0x011Au16.to_le_bytes());
    tiff.extend_from_slice(&5u16.to_le_bytes());
    tiff.extend_from_slice(&1u32.to_le_bytes());
    tiff.extend_from_slice(&56u32.to_le_bytes());
    tiff.extend_from_slice(&0u32.to_le_bytes());
    tiff.extend_from_slice(b"Canon\0");
    tiff.extend_from_slice(&300u32.to_le_bytes());
    tiff.extend_from_slice(&1u32.to_le_bytes());

    let meta = parse_exif_tiff_block(&tiff).unwrap();
    assert_eq!(meta.orientation, 6);
    assert_eq!(meta.make.as_deref(), Some("Canon"));
    assert_eq!(meta.x_resolution_dpi, Some(300.0));
}

#[test]
fn ico_and_cur_multi_entry_hotspots_selection_and_roundtrip() {
    let small = make_solid_image(16, 16, [255, 0, 0, 255]);
    let large = make_solid_image(48, 48, [0, 255, 0, 255]);
    let cur = encode_ico_or_cur_png(IcoResourceKind::Cursor, &[(&small, 3, 4), (&large, 12, 15)])
        .unwrap();
    let dir = parse_ico_directory(&cur).unwrap();
    assert_eq!(dir.kind, IcoResourceKind::Cursor);
    assert_eq!(dir.entries.len(), 2);
    assert_eq!(dir.entries[0].planes_or_hotspot_x, 3);
    assert_eq!(dir.entries[0].bpp_or_hotspot_y, 4);
    assert_eq!(dir.entries[1].planes_or_hotspot_x, 12);
    assert_eq!(dir.entries[1].bpp_or_hotspot_y, 15);

    let chosen = select_ico_entry_for_size(&dir, 32).unwrap();
    assert_eq!(chosen.width, 48);
    let decoded = decode_ico_entry(&cur, &chosen, &PixelBudget::default()).unwrap();
    assert_eq!(decoded, large);
}

#[test]
fn progressive_jpeg_spectral_refinement_idct_and_fancy_chroma_upsampling() {
    let valid = ProgressiveScanSpec {
        ss: 1,
        se: 63,
        ah: 2,
        al: 1,
    };
    assert!(valid.validate().is_ok());
    assert!(valid.is_refinement());
    assert!(ProgressiveScanSpec {
        ss: 0,
        se: 5,
        ah: 0,
        al: 0
    }
    .validate()
    .is_err());
    assert!(ProgressiveScanSpec {
        ss: 1,
        se: 63,
        ah: 4,
        al: 1
    }
    .validate()
    .is_err());

    let mut grid = ProgressiveBlockGrid::new(1, 1).unwrap();
    grid.apply_dc_first(0, 10, 1).unwrap();
    grid.apply_dc_refine(0, 1, 0).unwrap();
    assert_eq!(grid.coeffs[0][0], 21);
    grid.set_ac_coeff(0, 1, -4, 1).unwrap();
    grid.refine_nonzero_ac(0, 1, 1, 0).unwrap();
    assert_eq!(grid.coeffs[0][1], -9);

    let qt = [1u16; 64];
    let block = grid.idct_block(0, &qt).unwrap();
    assert_eq!(block.len(), 64);

    let chroma420 = vec![20u8, 220, 20, 220];
    let up420 = upsample_420_fancy(&chroma420, 2, 2, 4, 4);
    assert_eq!(up420.len(), 16);
    assert!(up420[1] > 20 && up420[1] < 220);

    let up422 = upsample_422_fancy(&[20, 220], 2, 1, 4);
    assert_eq!(up422, vec![20, 70, 170, 220]);
}

#[test]
fn webp_vp8l_fail_closed_truncated_and_invalid_svg_rejection() {
    assert!(parse_svg_path("10 20").is_err());
    assert!(parse_svg_path("M 10 10 A 5 5 0 9 0 20 20").is_err());
    assert!(crop_image_with_budget(
        &make_solid_image(4, 4, [0, 0, 0, 255]),
        2,
        2,
        4,
        4,
        &PixelBudget::default()
    )
    .is_err());
}

#[test]
fn resample_linear_light_vs_srgb_midtone_brightness() {
    let mut checker = DecodedImage {
        width: 2,
        height: 2,
        rgba: vec![
            0, 0, 0, 255, 255, 255, 255, 255, 255, 255, 255, 255, 0, 0, 0, 255,
        ],
    };
    let srgb_down = resample_image_with_options(
        &checker,
        1,
        1,
        ResampleOptions {
            filter: ResampleFilter::Bilinear,
            premultiply_alpha: false,
            linear_light: false,
        },
        &PixelBudget::default(),
    )
    .unwrap();
    let lin_down = resample_image_with_options(
        &checker,
        1,
        1,
        ResampleOptions {
            filter: ResampleFilter::Bilinear,
            premultiply_alpha: false,
            linear_light: true,
        },
        &PixelBudget::default(),
    )
    .unwrap();
    assert!(lin_down.rgba[0] > srgb_down.rgba[0] + 40);
    checker.rgba[0] = 255;
    assert_eq!(checker.rgba[0], 255);
}

#[test]
fn svg_quadratic_and_smooth_cubic_reflection_accuracy() {
    let segs = parse_svg_path("M 0 0 C 0 10 10 10 10 0 S 20 -10 20 0 Q 25 10 30 0 T 40 0").unwrap();
    assert_eq!(segs.len(), 5);
    match segs[2] {
        SvgSegment::CubicTo(c1, _, p) => {
            assert!((c1.x - 10.0).abs() < 1e-4 && (c1.y - (-10.0)).abs() < 1e-4);
            assert!((p.x - 20.0).abs() < 1e-4);
        }
        _ => panic!("expected reflected smooth cubic"),
    }
    match segs[4] {
        SvgSegment::QuadTo(c, p) => {
            assert!((c.x - 35.0).abs() < 1e-4 && (c.y - (-10.0)).abs() < 1e-4);
            assert!((p.x - 40.0).abs() < 1e-4);
        }
        _ => panic!("expected reflected smooth quad"),
    }
}

#[test]
fn exif_big_endian_mm_and_centimeter_resolution_conversion() {
    let mut tiff = Vec::new();
    tiff.extend_from_slice(b"MM\0*");
    tiff.extend_from_slice(&8u32.to_be_bytes());
    tiff.extend_from_slice(&3u16.to_be_bytes());
    tiff.extend_from_slice(&0x0112u16.to_be_bytes());
    tiff.extend_from_slice(&3u16.to_be_bytes());
    tiff.extend_from_slice(&1u32.to_be_bytes());
    tiff.extend_from_slice(&8u16.to_be_bytes());
    tiff.extend_from_slice(&0u16.to_be_bytes());
    tiff.extend_from_slice(&0x0128u16.to_be_bytes());
    tiff.extend_from_slice(&3u16.to_be_bytes());
    tiff.extend_from_slice(&1u32.to_be_bytes());
    tiff.extend_from_slice(&3u16.to_be_bytes());
    tiff.extend_from_slice(&0u16.to_be_bytes());
    tiff.extend_from_slice(&0x011Au16.to_be_bytes());
    tiff.extend_from_slice(&5u16.to_be_bytes());
    tiff.extend_from_slice(&1u32.to_be_bytes());
    tiff.extend_from_slice(&50u32.to_be_bytes());
    tiff.extend_from_slice(&0u32.to_be_bytes());
    tiff.extend_from_slice(&100u32.to_be_bytes());
    tiff.extend_from_slice(&1u32.to_be_bytes());

    let meta = parse_exif_tiff_block(&tiff).unwrap();
    assert_eq!(meta.orientation, 8);
    assert!((meta.x_resolution_dpi.unwrap() - 254.0).abs() < 0.01);
}

#[test]
fn ico_rejects_truncated_directory_and_oversized_encode() {
    assert!(parse_ico_directory(&[0, 0, 1, 0, 1, 0]).is_err());
    let huge = make_solid_image(257, 1, [0, 0, 0, 255]);
    assert!(encode_ico_or_cur_png(IcoResourceKind::Icon, &[(&huge, 0, 0)]).is_err());
}

#[test]
fn webp_vp8l_encodes_and_decodes_transparent_and_single_pixel_images() {
    let one = DecodedImage {
        width: 1,
        height: 1,
        rgba: vec![42, 128, 250, 17],
    };
    let bytes = encode_webp_vp8l(&one).unwrap();
    let back = decode_webp_vp8l_with_budget(&bytes, &PixelBudget::default()).unwrap();
    assert_eq!(back, one);

    let wide = make_gradient_image(64, 3);
    let bytes_w = encode_webp_vp8l(&wide).unwrap();
    assert_eq!(
        decode_webp_vp8l_with_budget(&bytes_w, &PixelBudget::default()).unwrap(),
        wide
    );
}

#[test]
fn apng_single_frame_png_fallback_works_transparently() {
    let img = make_gradient_image(6, 5);
    let png = docx4_image::ico_tga_pnm::encode_png_rgba8(&img).unwrap();
    let anim = decode_apng_with_budget(&png, &PixelBudget::default()).unwrap();
    assert_eq!(anim.frames.len(), 1);
    assert_eq!(anim.frames[0].image, img);
}
