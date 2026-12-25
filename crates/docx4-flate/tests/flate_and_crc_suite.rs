// SPDX-License-Identifier: MIT OR Apache-2.0
//! Genuine unit & adversarial security test suite for `docx4-flate`
//! (RFC 1951 DEFLATE, RFC 1950 zlib, Adler-32, and Slicing-by-4 IEEE 802.3 CRC-32).

use docx4_flate::{
    adler32_rfc1950, crc32_bitwise_baseline, crc32_ieee, deflate_raw, deflate_raw_vec,
    deflate_zlib, inflate_raw_bounded, inflate_zlib_bounded, FlateError,
};

#[test]
fn crc32_ieee_matches_standard_rfc_vectors() {
    assert_eq!(crc32_ieee(b""), 0x0000_0000);
    assert_eq!(crc32_ieee(b"123456789"), 0xCBF4_3926);
    assert_eq!(crc32_ieee(b"a"), 0xE8B7_BE43);
    assert_eq!(crc32_ieee(b"abc"), 0x3524_41C2);
    assert_eq!(
        crc32_ieee(b"The quick brown fox jumps over the lazy dog"),
        0x414F_A339
    );
}

#[test]
fn crc32_slicing_by_4_matches_bitwise_baseline_across_all_alignments_and_lengths() {
    for len in [
        0usize, 1, 2, 3, 4, 5, 7, 8, 15, 16, 31, 32, 63, 64, 255, 1024, 4099,
    ] {
        let data: Vec<u8> = (0..len)
            .map(|i| ((i.wrapping_mul(131) ^ (i >> 3)) & 0xFF) as u8)
            .collect();
        assert_eq!(
            crc32_ieee(&data),
            crc32_bitwise_baseline(&data),
            "CRC-32 mismatch at length {}",
            len
        );
    }
}

#[test]
fn crc32_unaligned_subslice_matches_bitwise() {
    let buf: Vec<u8> = (0..300u32).map(|i| ((i * 37 + 11) & 0xFF) as u8).collect();
    for offset in 0..8 {
        let sub = &buf[offset..buf.len() - offset];
        assert_eq!(crc32_ieee(sub), crc32_bitwise_baseline(sub));
    }
}

#[test]
fn adler32_matches_rfc1950_known_vectors_and_mod_chunk_boundary() {
    assert_eq!(adler32_rfc1950(b""), 1);
    assert_eq!(adler32_rfc1950(b"Wikipedia"), 0x11E6_0398);
    assert_eq!(adler32_rfc1950(b"123456789"), 0x091E_01DE);
    // Exercise multiple 5552-byte NMAX reduction chunks with 0xFF bytes.
    let big = vec![0xFFu8; 16_660];
    let mut s1 = 1u32;
    let mut s2 = 0u32;
    for &b in &big {
        s1 = (s1 + b as u32) % 65_521;
        s2 = (s2 + s1) % 65_521;
    }
    assert_eq!(adler32_rfc1950(&big), (s2 << 16) | s1);
}

#[test]
fn deflate_raw_and_inflate_roundtrip_empty_and_tiny_inputs() {
    for sample in [
        &b""[..],
        b"A",
        b"AB",
        b"ABC",
        b"AAAA",
        b"hello world",
        &[0u8; 16],
        &[0xFFu8; 32],
    ] {
        for level in [0, 1, 4, 6, 9] {
            let comp = deflate_raw(sample, level).expect("deflate_raw");
            let dec = inflate_raw_bounded(&comp, 64 * 1024).expect("inflate_raw");
            assert_eq!(
                dec.as_slice(),
                sample,
                "raw roundtrip failed for len={} level={}",
                sample.len(),
                level
            );
        }
    }
}

#[test]
fn deflate_raw_default_level_minus_one_and_vec_helper() {
    let input = b"Clean-room OOXML deflate payload with repeated OOXML deflate tokens!".repeat(40);
    let c_neg = deflate_raw(&input, -1).expect("level -1");
    let c_six = deflate_raw_vec(&input, 6);
    assert_eq!(c_neg, c_six);
    assert!(c_neg.len() < input.len() / 5);
    assert_eq!(inflate_raw_bounded(&c_neg, input.len()).unwrap(), input);
}

#[test]
fn deflate_raw_rejects_out_of_range_levels() {
    for bad in [-2, -100, 10, 99, i32::MIN, i32::MAX] {
        let err = deflate_raw(b"abc", bad).expect_err("must reject invalid level");
        assert!(err.as_str().contains("invalid compression level"));
        assert!(err.to_string().contains("invalid compression level"));
    }
}

#[test]
fn deflate_zlib_rejects_out_of_range_levels() {
    let err = deflate_zlib(b"abc", 10).expect_err("must reject level 10");
    assert!(err.as_str().contains("invalid compression level"));
    let err2 = deflate_zlib(b"abc", -5).expect_err("must reject level -5");
    assert!(err2.as_str().contains("invalid compression level"));
}

#[test]
fn deflate_zlib_header_fcheck_and_adler32_trailer_valid_for_all_levels() {
    let payload = b"WordprocessingML <w:p><w:r><w:t>Hello</w:t></w:r></w:p>".repeat(80);
    for level in 0..=9 {
        let z = deflate_zlib(&payload, level).expect("deflate_zlib");
        assert!(z.len() >= 6);
        let cmf = z[0] as u16;
        let flg = z[1] as u16;
        assert_eq!(z[0], 0x78);
        assert_eq!(
            (cmf * 256 + flg) % 31,
            0,
            "FCHECK failed at level {}",
            level
        );
        let stored_adler = u32::from_be_bytes([
            z[z.len() - 4],
            z[z.len() - 3],
            z[z.len() - 2],
            z[z.len() - 1],
        ]);
        assert_eq!(stored_adler, adler32_rfc1950(&payload));
        let dec = inflate_zlib_bounded(&z, payload.len()).expect("inflate_zlib");
        assert_eq!(dec, payload);
    }
}

#[test]
fn deflate_handles_stored_block_over_65535_bytes() {
    let payload: Vec<u8> = (0..140_000usize)
        .map(|i| ((i.wrapping_mul(251) ^ (i >> 7)) & 0xFF) as u8)
        .collect();
    let stored = deflate_raw(&payload, 0).expect("stored multi-chunk");
    assert!(stored.len() > payload.len());
    let dec = inflate_raw_bounded(&stored, payload.len()).expect("inflate multi-chunk stored");
    assert_eq!(dec, payload);
}

#[test]
fn deflate_handles_lz77_long_distances_and_max_match_lengths() {
    let mut payload = Vec::new();
    // 258-byte+ zero runs, periodic runs, and 30 KiB back-reference distances.
    payload.extend_from_slice(&vec![b'X'; 4096]);
    for i in 0..24_000usize {
        payload.push(((i.wrapping_mul(73) + 19) & 0xFF) as u8);
    }
    let anchor = payload[100..600].to_vec();
    payload.extend_from_slice(&anchor);
    payload.extend_from_slice(b"ABCD".repeat(300).as_slice());

    let comp = deflate_zlib(&payload, 9).expect("deflate_zlib level 9");
    let dec = inflate_zlib_bounded(&comp, payload.len()).expect("inflate_zlib");
    assert_eq!(dec, payload);
}

#[test]
fn deflate_handles_incompressible_pseudorandom_data() {
    let mut x = 0x1234_5678_9ABC_DEF0u64;
    let mut raw = Vec::with_capacity(32_768);
    for _ in 0..32_768 {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        raw.push((x & 0xFF) as u8);
    }
    let comp = deflate_zlib(&raw, 6).expect("deflate random");
    let dec = inflate_zlib_bounded(&comp, raw.len()).expect("inflate random");
    assert_eq!(dec, raw);
}

#[test]
fn inflate_raw_bounded_enforces_decompression_bomb_limit_fail_closed() {
    let big = vec![b'A'; 100_000];
    let comp = deflate_raw(&big, 9).expect("compress bomb");
    assert!(comp.len() < 1000, "highly compressible payload");
    let err = inflate_raw_bounded(&comp, 4096).expect_err("must refuse bomb above max_out");
    assert!(!err.as_str().is_empty());
    assert_eq!(inflate_raw_bounded(&comp, 100_000).unwrap().len(), 100_000);
}

#[test]
fn inflate_zlib_bounded_enforces_decompression_bomb_limit_fail_closed() {
    let big = vec![0x55u8; 80_000];
    let comp = deflate_zlib(&big, 6).expect("compress zlib bomb");
    let err = inflate_zlib_bounded(&comp, 1024).expect_err("must reject over max_out");
    assert!(!err.as_str().is_empty());
}

#[test]
fn inflate_zlib_rejects_corrupted_header_fcheck_and_adler32() {
    let z = deflate_zlib(b"integrity check payload", 6).expect("deflate");

    // Truncated stream
    assert!(inflate_zlib_bounded(&[], 1024).is_err());
    assert!(inflate_zlib_bounded(&[0x78], 1024).is_err());
    assert!(inflate_zlib_bounded(&z[..z.len() - 2], 1024).is_err());

    // Wrong compression method (not 8)
    let mut bad_cm = z.clone();
    bad_cm[0] = 0x79;
    assert!(inflate_zlib_bounded(&bad_cm, 1024).is_err());

    // Corrupted FCHECK
    let mut bad_fcheck = z.clone();
    bad_fcheck[1] ^= 0x01;
    assert!(inflate_zlib_bounded(&bad_fcheck, 1024).is_err());

    // Preset dictionary flag (FDICT bit 5) rejected
    let mut bad_fdict = z.clone();
    bad_fdict[0] = 0x78;
    bad_fdict[1] = 0xBB; // (0x78*256 + 0xBB) % 31 == 0 with FDICT bit set
    assert!(inflate_zlib_bounded(&bad_fdict, 1024).is_err());

    // Corrupted Adler-32 checksum
    let mut bad_adler = z.clone();
    let last = bad_adler.len() - 1;
    bad_adler[last] ^= 0x01;
    assert!(inflate_zlib_bounded(&bad_adler, 1024).is_err());
}

#[test]
fn inflate_raw_rejects_invalid_block_type_and_bad_stored_nlen() {
    // BTYPE = 0b11 (reserved/invalid): byte = 0b0000_0111
    assert!(inflate_raw_bounded(&[0x07], 1024).is_err());

    // Stored block with mismatched LEN/NLEN: BFINAL=1, BTYPE=00 => 0x01, LEN=4, NLEN=0x0000 (invalid)
    assert!(inflate_raw_bounded(&[0x01, 0x04, 0x00, 0x00, 0x00, 1, 2, 3, 4], 1024).is_err());

    // Stored block with truncated payload
    assert!(inflate_raw_bounded(&[0x01, 0x04, 0x00, 0xFB, 0xFF, 1, 2], 1024).is_err());

    // Empty raw stream
    assert!(inflate_raw_bounded(&[], 1024).is_err());
}

#[test]
fn inflate_raw_decodes_rfc1951_standard_zlib_vectors() {
    let expected = [
        b"The quick brown fox jumps over the lazy dog! ".repeat(6),
        b"0123456789 ABCDEFGHIJKLMNOPQRSTUVWXYZ ".repeat(5),
    ]
    .concat();
    let vector: &[u8] = &[
        0x0b, 0xc9, 0x48, 0x55, 0x28, 0x2c, 0xcd, 0x4c, 0xce, 0x56, 0x48, 0x2a, 0xca, 0x2f, 0xcf,
        0x53, 0x48, 0xcb, 0xaf, 0x50, 0xc8, 0x2a, 0xcd, 0x2d, 0x28, 0x56, 0xc8, 0x2f, 0x4b, 0x2d,
        0x52, 0x28, 0x01, 0x4a, 0xe7, 0x24, 0x56, 0x55, 0x2a, 0xa4, 0xe4, 0xa7, 0x2b, 0x2a, 0x84,
        0x0c, 0x77, 0xc5, 0x06, 0x86, 0x46, 0xc6, 0x26, 0xa6, 0x66, 0xe6, 0x16, 0x96, 0x0a, 0x8e,
        0x4e, 0xce, 0x2e, 0xae, 0x6e, 0xee, 0x1e, 0x9e, 0x5e, 0xde, 0x3e, 0xbe, 0x7e, 0xfe, 0x01,
        0x81, 0x41, 0xc1, 0x21, 0xa1, 0x61, 0xe1, 0x11, 0x91, 0x51, 0x83, 0x56, 0x15, 0x00,
    ];
    let out = inflate_raw_bounded(vector, 4096).expect("decode standard RFC 1951 vector");
    assert_eq!(out, expected);
}

#[test]
fn inflate_raw_handles_overlapping_rle_distance_one_copy() {
    // Distance=1, length=20 after literal 'Z' produces 21 'Z's.
    let src = vec![b'Z'; 512];
    let comp = deflate_raw(&src, 6).expect("compress RLE");
    let dec = inflate_raw_bounded(&comp, 1024).expect("inflate RLE");
    assert_eq!(dec, src);
}

#[test]
fn flate_error_implements_std_error_and_string_conversions() {
    let err = FlateError::from(String::from("test codec error"));
    let dyn_err: &dyn std::error::Error = &err;
    assert_eq!(dyn_err.to_string(), "test codec error");
    let s: String = err.into();
    assert_eq!(s, "test codec error");
}
