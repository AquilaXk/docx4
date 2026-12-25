// SPDX-License-Identifier: MIT OR Apache-2.0
#![forbid(unsafe_code)]

use std::error::Error as _;

use docx4_image::budget::{
    PixelBudget, Refusal, MAX_DECODED_BYTES, MAX_DIMENSION, MAX_METAFILE_NESTING, MAX_RASTER_PIXELS,
};
use docx4_image::ImageDecodeError;

#[test]
fn pixel_budget_defaults_strict_thumbnail_and_boundary_enforcement() {
    let def = PixelBudget::default();
    assert_eq!(def.max_decoded_bytes, MAX_DECODED_BYTES);
    assert_eq!(def.max_raster_pixels, MAX_RASTER_PIXELS);
    assert_eq!(def.max_dimension, MAX_DIMENSION);
    assert_eq!(def.max_metafile_nesting, MAX_METAFILE_NESTING);

    let thumb = PixelBudget::strict_thumbnail();
    assert_eq!(thumb.max_decoded_bytes, 32 * 1024 * 1024);
    assert_eq!(thumb.max_raster_pixels, 8_000_000);
    assert_eq!(thumb.max_dimension, 4_096);
    assert_eq!(thumb.max_metafile_nesting, 2);

    // Valid dimensions and RGBA8 allocation
    assert_eq!(thumb.check_dimensions(100, 50), Ok(20_000));
    let buf = thumb.alloc_rgba8(4, 3).expect("4x3 RGBA8 allocation");
    assert_eq!(buf.len(), 48);
    assert!(buf.iter().all(|&b| b == 0));

    // Zero dimensions
    assert_eq!(
        thumb.check_dimensions(0, 10),
        Err(Refusal::DimensionZero {
            width: 0,
            height: 10
        })
    );
    assert_eq!(
        thumb.alloc_rgba8(10, 0),
        Err(Refusal::DimensionZero {
            width: 10,
            height: 0
        })
    );

    // Side cap exceeded
    assert_eq!(
        thumb.check_dimensions(4_097, 1),
        Err(Refusal::DimensionExceedsCap {
            width: 4_097,
            height: 1,
            max_dim: 4_096,
        })
    );
    assert_eq!(
        thumb.check_dimensions(1, 4_097),
        Err(Refusal::DimensionExceedsCap {
            width: 1,
            height: 4_097,
            max_dim: 4_096,
        })
    );

    // Pixel count cap exceeded (both sides within 4096, product > 8_000_000)
    assert_eq!(
        thumb.check_dimensions(4_000, 2_001),
        Err(Refusal::TooLargePixels {
            width: 4_000,
            height: 2_001,
            pixels: 8_004_000,
            max_pixels: 8_000_000,
        })
    );

    // Byte cap exceeded while side and pixel caps allow it
    let byte_capped = PixelBudget {
        max_decoded_bytes: 64,
        max_raster_pixels: 1_000,
        max_dimension: 100,
        max_metafile_nesting: 3,
    };
    assert_eq!(
        byte_capped.check_dimensions(5, 5),
        Err(Refusal::TooLargeBytes {
            requested_bytes: 100,
            max_bytes: 64,
        })
    );
    assert_eq!(
        byte_capped.alloc_rgba8(5, 5),
        Err(Refusal::TooLargeBytes {
            requested_bytes: 100,
            max_bytes: 64,
        })
    );

    // Nesting depth enforcement
    assert_eq!(thumb.check_nesting(0), Ok(1));
    assert_eq!(thumb.check_nesting(1), Ok(2));
    assert_eq!(
        thumb.check_nesting(2),
        Err(Refusal::NestingDepthExceeded {
            depth: 2,
            max_depth: 2,
        })
    );
}

#[test]
fn refusal_display_error_trait_and_image_decode_error_conversions_cover_all_variants() {
    let cases: Vec<(Refusal, &str, ImageDecodeError)> = vec![
        (
            Refusal::DimensionZero {
                width: 0,
                height: 42,
            },
            "zero image dimension (0x42)",
            ImageDecodeError::InvalidHeader("zero image dimension"),
        ),
        (
            Refusal::DimensionExceedsCap {
                width: 40_000,
                height: 100,
                max_dim: 32_768,
            },
            "image dimensions 40000x100 exceed maximum side 32768",
            ImageDecodeError::DimensionsTooLarge {
                width: 40_000,
                height: 100,
            },
        ),
        (
            Refusal::TooLargePixels {
                width: 20_000,
                height: 10_000,
                pixels: 200_000_000,
                max_pixels: 100_000_000,
            },
            "image 20000x10000 (200000000 pixels) exceeds pixel cap 100000000",
            ImageDecodeError::DimensionsTooLarge {
                width: 20_000,
                height: 10_000,
            },
        ),
        (
            Refusal::TooLargeBytes {
                requested_bytes: 600_000_000,
                max_bytes: 536_870_912,
            },
            "decoded buffer 600000000 bytes exceeds cap 536870912 bytes",
            ImageDecodeError::DimensionsTooLarge {
                width: u32::MAX,
                height: u32::MAX,
            },
        ),
        (
            Refusal::NestingDepthExceeded {
                depth: 3,
                max_depth: 3,
            },
            "nested metafile depth 3 exceeds limit 3",
            ImageDecodeError::InvalidHeader("nested image depth exceeded"),
        ),
        (
            Refusal::CompressionRatioBomb {
                compressed: 128,
                expanded: 65_536,
            },
            "compression bomb refused (128 compressed -> 65536 expanded bytes)",
            ImageDecodeError::DecompressionError("compression ratio bomb".to_string()),
        ),
    ];

    for (refusal, expected_display, expected_decode_err) in cases {
        assert_eq!(refusal.to_string(), expected_display);
        assert!(refusal.source().is_none());
        let converted = ImageDecodeError::from(refusal);
        assert_eq!(converted, expected_decode_err);
        assert!(!converted.to_string().is_empty());
    }
}
