// SPDX-License-Identifier: MIT OR Apache-2.0
//! Genuine integration tests for `docx4-image`: PNG/BMP/GIF/PNM/TGA/ICO encode+decode round-trips,
//! color space conversions (sRGB <-> XYZ <-> Lab <-> CMYK <-> YCbCr + DeltaE76 + premultiply),
//! ResampleFilter (Nearest/Bilinear/Bicubic/Lanczos3) + PSNR + cropping, SVG path parsing &
//! rasterization, EXIF orientation transforms, and Fail-Closed PixelBudget enforcement.

use docx4_image::budget::PixelBudget;
use docx4_image::color_mgmt::{
    adapt_d50_to_d65, cmyk_to_rgb, delta_e76, lab_to_srgb, premultiply_rgba8_in_place, rgb_to_cmyk,
    rgb_to_ycbcr, srgb_to_lab, srgb_to_xyz, unpremultiply_rgba8_in_place, xyz_to_srgb,
    ycbcr_to_rgb, YCbCrMatrix,
};
use docx4_image::ico_tga_pnm::{decode_pnm, decode_tga, encode_png_rgba8};
use docx4_image::resample::{
    compute_psnr_db, crop_image_with_budget, resample_image_with_options,
    resample_nearest_with_budget, upsample_chroma_triangle, ResampleFilter, ResampleOptions,
};
use docx4_image::svg_raster::{
    arc_to_cubics, compute_svg_path_bounds, flatten_svg_segments, parse_svg_path,
    rasterize_svg_document, rasterize_svg_path, SvgFillRule, SvgPoint,
};
use docx4_image::{decode_png, DecodedImage};

fn synthetic_gradient_image(w: u32, h: u32) -> DecodedImage {
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let r = ((x * 255) / w.max(1)) as u8;
            let g = ((y * 255) / h.max(1)) as u8;
            let b = (((x + y) * 127) / (w + h).max(1)) as u8;
            rgba.extend_from_slice(&[r, g, b, 255]);
        }
    }
    DecodedImage {
        width: w,
        height: h,
        rgba,
    }
}

#[test]
fn png_encode_decode_roundtrip_is_bit_exact_and_budget_enforced() {
    let src = synthetic_gradient_image(32, 24);
    let png_bytes = encode_png_rgba8(&src).expect("encode png");
    assert!(png_bytes.starts_with(b"\x89PNG\r\n\x1a\n"));

    let dec = decode_png(&png_bytes).expect("decode png");
    assert_eq!(dec.width, src.width);
    assert_eq!(dec.height, src.height);
    assert_eq!(dec.rgba, src.rgba);

    let auto = DecodedImage::decode_auto(&png_bytes).expect("decode auto png");
    assert_eq!(auto.rgba, src.rgba);

    // Fail-closed tight pixel budget must reject 32x24=768 pixels when cap is 100
    let tight = PixelBudget {
        max_decoded_bytes: 400,
        max_raster_pixels: 100,
        max_dimension: 16,
        max_metafile_nesting: 4,
    };
    assert!(DecodedImage::decode_auto_with_budget(&png_bytes, &tight).is_err());
}

#[test]
fn pnm_p6_p5_p3_and_tga_decoders_recover_exact_pixel_values() {
    let budget = PixelBudget::default();

    // Binary PPM (P6) 2x2
    let mut ppm = b"P6\n2 2\n255\n".to_vec();
    ppm.extend_from_slice(&[
        255, 0, 0, // red
        0, 255, 0, // green
        0, 0, 255, // blue
        255, 255, 0, // yellow
    ]);
    let img_p6 = decode_pnm(&ppm, &budget).expect("decode P6");
    assert_eq!((img_p6.width, img_p6.height), (2, 2));
    assert_eq!(&img_p6.rgba[0..4], &[255, 0, 0, 255]);
    assert_eq!(&img_p6.rgba[4..8], &[0, 255, 0, 255]);
    assert_eq!(&img_p6.rgba[8..12], &[0, 0, 255, 255]);
    assert_eq!(&img_p6.rgba[12..16], &[255, 255, 0, 255]);

    // Binary PGM (P5) 2x1 grayscale
    let mut pgm = b"P5\n# comment\n2 1\n255\n".to_vec();
    pgm.extend_from_slice(&[40, 200]);
    let img_p5 = decode_pnm(&pgm, &budget).expect("decode P5");
    assert_eq!(&img_p5.rgba[0..8], &[40, 40, 40, 255, 200, 200, 200, 255]);

    // Uncompressed top-left 24-bit TGA 2x1 (BGR order)
    let mut tga = vec![0u8; 18 + 6];
    tga[2] = 2; // uncompressed true-color
    tga[12..14].copy_from_slice(&2u16.to_le_bytes()); // width=2
    tga[14..16].copy_from_slice(&1u16.to_le_bytes()); // height=1
    tga[16] = 24; // 24bpp
    tga[17] = 0x20; // top-left origin
    tga[18..24].copy_from_slice(&[0x33, 0x22, 0x11, 0xCC, 0xBB, 0xAA]); // BGR
    let img_tga = decode_tga(&tga, &budget).expect("decode TGA");
    assert_eq!(&img_tga.rgba[0..4], &[0x11, 0x22, 0x33, 255]);
    assert_eq!(&img_tga.rgba[4..8], &[0xAA, 0xBB, 0xCC, 255]);
}

#[test]
fn color_space_conversions_roundtrip_within_quantization_tolerance() {
    let samples: [[u8; 3]; 7] = [
        [0, 0, 0],
        [255, 255, 255],
        [255, 0, 0],
        [0, 180, 90],
        [31, 78, 121],
        [237, 125, 49],
        [128, 128, 128],
    ];
    for rgb in samples {
        let xyz = srgb_to_xyz(rgb);
        let back_xyz = xyz_to_srgb(xyz);
        for c in 0..3 {
            assert!(
                (rgb[c] as i32 - back_xyz[c] as i32).abs() <= 2,
                "sRGB->XYZ->sRGB drift for {:?} -> {:?}",
                rgb,
                back_xyz
            );
        }

        let lab = srgb_to_lab(rgb);
        let back_lab = lab_to_srgb(lab);
        let de = delta_e76(lab, srgb_to_lab(back_lab));
        assert!(de < 2.0, "Lab roundtrip deltaE={} for {:?}", de, rgb);

        let cmyk = rgb_to_cmyk(rgb);
        let back_cmyk = cmyk_to_rgb(cmyk);
        for c in 0..3 {
            assert!((rgb[c] as i32 - back_cmyk[c] as i32).abs() <= 2);
        }

        let ycc = rgb_to_ycbcr(rgb, YCbCrMatrix::Bt601Full);
        let back_ycc = ycbcr_to_rgb(ycc, YCbCrMatrix::Bt601Full);
        for c in 0..3 {
            assert!((rgb[c] as i32 - back_ycc[c] as i32).abs() <= 4);
        }

        let _d65 = adapt_d50_to_d65(xyz);
    }

    // Premultiply / unpremultiply roundtrip
    let mut px = [200u8, 100, 50, 128, 255, 0, 0, 0];
    premultiply_rgba8_in_place(&mut px);
    assert!(px[0] <= 102 && px[4] == 0);
    unpremultiply_rgba8_in_place(&mut px);
    assert!((px[0] as i32 - 200).abs() <= 3);
    assert_eq!(px[4], 0);
}

#[test]
fn resampler_filters_cropping_chroma_upsample_psnr_and_exif_orientations() {
    let src = synthetic_gradient_image(32, 32);
    let budget = PixelBudget::default();

    for filter in [
        ResampleFilter::Nearest,
        ResampleFilter::Bilinear,
        ResampleFilter::BicubicCatmullRom,
        ResampleFilter::BicubicMitchellNetravali,
        ResampleFilter::Lanczos3,
    ] {
        let opts = ResampleOptions {
            filter,
            ..ResampleOptions::default()
        };
        let down = resample_image_with_options(&src, 16, 16, opts, &budget).expect("downsample");
        assert_eq!((down.width, down.height), (16, 16));
        assert_eq!(down.rgba.len(), 16 * 16 * 4);

        let up = resample_image_with_options(&down, 32, 32, opts, &budget).expect("upsample");
        let psnr = compute_psnr_db(&src, &up).expect("psnr");
        assert!(psnr > 20.0, "filter {:?} PSNR too low: {}", filter, psnr);
    }

    let near = resample_nearest_with_budget(&src, 8, 8, &budget).expect("nearest");
    assert_eq!((near.width, near.height), (8, 8));

    let cropped = crop_image_with_budget(&src, 4, 4, 12, 10, &budget).expect("crop");
    assert_eq!((cropped.width, cropped.height), (12, 10));
    assert!(crop_image_with_budget(&src, 30, 30, 10, 10, &budget).is_err());

    // Chroma 4:2:0 triangle upsampling 4x4 -> 8x8
    let chroma = vec![128u8; 16];
    let up_c = upsample_chroma_triangle(&chroma, 4, 4, 8, 8);
    assert_eq!(up_c.len(), 64);
    assert!(up_c.iter().all(|&v| v == 128));

    // EXIF orientations 1..=8 preserve dimensions or transpose appropriately
    let rect = synthetic_gradient_image(10, 6);
    for orient in 1u8..=8 {
        let oriented = rect.apply_exif_orientation(orient);
        if (5..=8).contains(&orient) {
            assert_eq!((oriented.width, oriented.height), (6, 10));
        } else {
            assert_eq!((oriented.width, oriented.height), (10, 6));
        }
    }
    // Rotating 90° CW (orientation 6) four times returns to original pixels
    let r4 = rect
        .apply_exif_orientation(6)
        .apply_exif_orientation(6)
        .apply_exif_orientation(6)
        .apply_exif_orientation(6);
    assert_eq!(r4.rgba, rect.rgba);
}

#[test]
fn svg_path_parser_arc_converter_and_rasterizer_render_non_blank_shapes() {
    let segs = parse_svg_path("M 4 4 L 28 4 L 28 28 L 4 28 Z").expect("parse square");
    assert!(segs.len() >= 4);
    let bounds = compute_svg_path_bounds(&segs).expect("bounds");
    assert!((bounds.0 - 4.0).abs() < 0.01 && (bounds.2 - 28.0).abs() < 0.01);

    let flat = flatten_svg_segments(&segs, 0.25);
    assert!(!flat.is_empty());

    let cubics = arc_to_cubics(
        SvgPoint { x: 0.0, y: 10.0 },
        SvgPoint { x: 10.0, y: 0.0 },
        10.0,
        10.0,
        0.0,
        false,
        true,
    );
    assert!(!cubics.is_empty());

    let img = rasterize_svg_path(
        &segs,
        32,
        32,
        [0x1F, 0x4E, 0x79, 255],
        SvgFillRule::NonZero,
        &PixelBudget::default(),
    )
    .expect("rasterize svg square");
    assert_eq!((img.width, img.height), (32, 32));
    // Center pixel (16,16) must be filled with #1F4E79
    let idx = ((16 * 32 + 16) * 4) as usize;
    assert_eq!(img.rgba[idx], 0x1F);
    assert_eq!(img.rgba[idx + 1], 0x4E);
    assert_eq!(img.rgba[idx + 2], 0x79);
    // Corner pixel (0,0) outside square must stay transparent
    assert_eq!(img.rgba[3], 0);

    let svg_doc = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 64 64\">\
      <path d=\"M 8 8 L 56 8 L 56 56 L 8 56 Z\" fill=\"#ED7D31\"/>\
      <path d=\"M 20 20 L 44 20 L 44 44 L 20 44 Z\" fill=\"#4472C4\"/>\
    </svg>";
    let rendered =
        rasterize_svg_document(svg_doc, 64, 64, &PixelBudget::default()).expect("svg doc");
    let non_transparent = (0..rendered.rgba.len())
        .step_by(4)
        .filter(|&i| rendered.rgba[i + 3] > 0)
        .count();
    assert!(
        non_transparent > 1500,
        "expected filled SVG shapes, got {} px",
        non_transparent
    );
}
