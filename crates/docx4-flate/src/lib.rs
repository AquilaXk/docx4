// SPDX-License-Identifier: MIT OR Apache-2.0
//! Pure-Rust spec-compliant RFC 1950/1951 DEFLATE/zlib codec and Slicing-by-4 IEEE 802.3 CRC-32.
//!
//! # Examples
//!
//! ```
//! use docx4_flate::{crc32_ieee, deflate_zlib, inflate_zlib_bounded};
//!
//! let payload = b"pure-Rust deflate round-trip";
//! let compressed = deflate_zlib(payload, 6)?;
//! let restored = inflate_zlib_bounded(&compressed, 1024)?;
//! assert_eq!(restored, payload);
//! assert_ne!(crc32_ieee(payload), 0);
//! # Ok::<(), docx4_flate::FlateError>(())
//! ```

#![forbid(unsafe_code)]

pub mod deflate;

pub use deflate::{
    adler32_rfc1950, deflate_raw, deflate_raw_vec, deflate_zlib, inflate_raw_bounded,
    inflate_zlib_bounded, FlateError,
};

/// Compile-time 4-way Slicing (`[[u32; 256]; 4]`) IEEE 802.3 CRC-32 lookup tables.
const CRC32_SLICE4: [[u32; 256]; 4] = {
    let mut tabs = [[0u32; 256]; 4];
    let mut i = 0usize;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            if (c & 1) != 0 {
                c = (c >> 1) ^ 0xEDB8_8320;
            } else {
                c >>= 1;
            }
            k += 1;
        }
        tabs[0][i] = c;
        i += 1;
    }
    let mut t = 1usize;
    while t < 4 {
        let mut j = 0usize;
        while j < 256 {
            let prev = tabs[t - 1][j];
            tabs[t][j] = (prev >> 8) ^ tabs[0][(prev & 0xFF) as usize];
            j += 1;
        }
        t += 1;
    }
    tabs
};

/// High-throughput Slicing-by-4 IEEE 802.3 CRC-32 processing 32 bits per iteration.
#[inline]
pub fn crc32_ieee(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    let (chunks, rem) = bytes.as_chunks::<4>();
    for &chunk in chunks {
        let word = u32::from_le_bytes(chunk) ^ crc;
        crc = CRC32_SLICE4[3][(word & 0xFF) as usize]
            ^ CRC32_SLICE4[2][((word >> 8) & 0xFF) as usize]
            ^ CRC32_SLICE4[1][((word >> 16) & 0xFF) as usize]
            ^ CRC32_SLICE4[0][((word >> 24) & 0xFF) as usize];
    }
    for &b in rem {
        crc = (crc >> 8) ^ CRC32_SLICE4[0][((crc ^ (b as u32)) & 0xFF) as usize];
    }
    !crc
}

/// Reference bit-by-bit CRC-32 kept for equivalence testing and microbenchmark baseline comparison.
pub fn crc32_bitwise_baseline(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in bytes {
        let mut x = (crc ^ (b as u32)) & 0xFF;
        for _ in 0..8 {
            x = if (x & 1) != 0 {
                (x >> 1) ^ 0xEDB8_8320
            } else {
                x >> 1
            };
        }
        crc = (crc >> 8) ^ x;
    }
    !crc
}
