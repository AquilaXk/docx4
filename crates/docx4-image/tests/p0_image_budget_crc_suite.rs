// SPDX-License-Identifier: MIT OR Apache-2.0
#![forbid(unsafe_code)]

use docx4_flate::{self as zlib_ffi, crc32_ieee};
use docx4_image::budget::PixelBudget;
use docx4_image::{DecodedImage, ImageDecodeError};

fn make_png_chunk(tag: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(12 + data.len());
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(tag);
    out.extend_from_slice(data);
    let crc = crc32_ieee(&out[4..]);
    out.extend_from_slice(&crc.to_be_bytes());
    out
}

#[test]
fn png_rejects_illegal_bit_depth_255_bad_crc32_and_checks_budget_before_idat_inflate() {
    let mut ihdr_ok = Vec::new();
    ihdr_ok.extend_from_slice(&4u32.to_be_bytes());
    ihdr_ok.extend_from_slice(&4u32.to_be_bytes());
    ihdr_ok.extend_from_slice(&[8, 6, 0, 0, 0]);
    let raw_rows = vec![0u8; (4 * 4 + 1) * 4];
    let idat_z = zlib_ffi::deflate_zlib(&raw_rows, 6).unwrap();

    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    png.extend_from_slice(&make_png_chunk(b"IHDR", &ihdr_ok));
    png.extend_from_slice(&make_png_chunk(b"IDAT", &idat_z));
    png.extend_from_slice(&make_png_chunk(b"IEND", &[]));

    assert_eq!(DecodedImage::decode_auto(&png).unwrap().width, 4);

    let tiny_budget = PixelBudget {
        max_dimension: 2,
        max_raster_pixels: 4,
        max_decoded_bytes: 16,
        max_metafile_nesting: 8,
    };
    assert!(matches!(
        DecodedImage::decode_auto_with_budget(&png, &tiny_budget),
        Err(ImageDecodeError::DimensionsTooLarge {
            width: 4,
            height: 4
        })
    ));

    let mut bad_crc_png = png.clone();
    bad_crc_png[29] ^= 0xFF;
    assert!(matches!(
        DecodedImage::decode_auto(&bad_crc_png),
        Err(ImageDecodeError::InvalidHeader(_))
    ));

    let mut ihdr_bd255 = Vec::new();
    ihdr_bd255.extend_from_slice(&8000u32.to_be_bytes());
    ihdr_bd255.extend_from_slice(&8000u32.to_be_bytes());
    ihdr_bd255.extend_from_slice(&[255, 6, 0, 0, 0]);
    let mut bomb_png = b"\x89PNG\r\n\x1a\n".to_vec();
    bomb_png.extend_from_slice(&make_png_chunk(b"IHDR", &ihdr_bd255));
    bomb_png.extend_from_slice(&make_png_chunk(
        b"IDAT",
        &[0x78, 0x9C, 0x03, 0x00, 0x00, 0x00, 0x00, 0x01],
    ));
    bomb_png.extend_from_slice(&make_png_chunk(b"IEND", &[]));
    assert!(matches!(
        DecodedImage::decode_auto(&bomb_png),
        Err(ImageDecodeError::InvalidHeader(_))
    ));
}
