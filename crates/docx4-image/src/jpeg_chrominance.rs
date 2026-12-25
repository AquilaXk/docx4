// SPDX-License-Identifier: MIT OR Apache-2.0
//! Progressive JPEG (`SOF2`) spectral selection / successive approximation coefficient plane
//! helpers, EOBRUN refinement primitives, and 4:2:0/4:2:2 chrominance upsampling filters.

use crate::ImageDecodeError;

/// Standard JPEG 8x8 zigzag scan order mapping spectral index `0..64` to raster index `y * 8 + x`.
pub const JPEG_ZIGZAG: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20,
    13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59,
    52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];

/// Spectral selection and successive approximation scan descriptor (`SOS` marker tail).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProgressiveScanSpec {
    pub ss: u8,
    pub se: u8,
    pub ah: u8,
    pub al: u8,
}

impl ProgressiveScanSpec {
    /// Validates JPEG ITU-T T.81 Table B.3 spectral and point-transform constraints.
    pub fn validate(&self) -> Result<(), ImageDecodeError> {
        if self.ss > 63 || self.se > 63 || self.ss > self.se {
            return Err(ImageDecodeError::InvalidHeader(
                "progressive JPEG spectral band Ss..Se out of range",
            ));
        }
        if self.ss == 0 && self.se != 0 {
            return Err(ImageDecodeError::InvalidHeader(
                "progressive JPEG DC scan must have Se == 0",
            ));
        }
        if self.ah > 13 || self.al > 13 {
            return Err(ImageDecodeError::InvalidHeader(
                "progressive JPEG approximation shift Ah/Al > 13",
            ));
        }
        if self.ah != 0 && self.ah != self.al + 1 {
            return Err(ImageDecodeError::InvalidHeader(
                "progressive JPEG refinement must step by 1 bit (Ah == Al + 1)",
            ));
        }
        Ok(())
    }

    /// Returns true if this scan refines previously decoded bit planes (`Ah > 0`).
    pub fn is_refinement(&self) -> bool {
        self.ah > 0
    }
}

/// Coefficient block accumulator supporting multi-scan progressive spectral/refinement updates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProgressiveBlockGrid {
    pub blocks_x: usize,
    pub blocks_y: usize,
    pub coeffs: Vec<[i16; 64]>,
}

impl ProgressiveBlockGrid {
    /// Allocates a zeroed 8x8 DCT coefficient grid with strict block-count bounds.
    pub fn new(blocks_x: usize, blocks_y: usize) -> Result<Self, ImageDecodeError> {
        let total = blocks_x
            .checked_mul(blocks_y)
            .ok_or(ImageDecodeError::DimensionsTooLarge {
                width: blocks_x as u32,
                height: blocks_y as u32,
            })?;
        if total == 0 || total > 2_000_000 {
            return Err(ImageDecodeError::DimensionsTooLarge {
                width: blocks_x as u32,
                height: blocks_y as u32,
            });
        }
        Ok(Self {
            blocks_x,
            blocks_y,
            coeffs: vec![[0i16; 64]; total],
        })
    }

    /// Applies an initial DC first-scan coefficient shifted left by `al`.
    pub fn apply_dc_first(
        &mut self,
        block_idx: usize,
        dc_val: i32,
        al: u8,
    ) -> Result<(), ImageDecodeError> {
        let blk = self
            .coeffs
            .get_mut(block_idx)
            .ok_or(ImageDecodeError::InvalidHeader(
                "progressive DC block index out of range",
            ))?;
        let shifted = dc_val.wrapping_shl(al as u32);
        blk[0] = shifted.clamp(i16::MIN as i32, i16::MAX as i32) as i16;
        Ok(())
    }

    /// Applies a single successive-approximation refinement bit to a DC coefficient.
    pub fn apply_dc_refine(
        &mut self,
        block_idx: usize,
        bit: u8,
        al: u8,
    ) -> Result<(), ImageDecodeError> {
        let blk = self
            .coeffs
            .get_mut(block_idx)
            .ok_or(ImageDecodeError::InvalidHeader(
                "progressive DC refine index out of range",
            ))?;
        if (bit & 1) != 0 {
            let delta = 1i16.wrapping_shl(al as u32);
            blk[0] |= delta;
        }
        Ok(())
    }

    /// Applies a single AC refinement bit to an already non-zero coefficient at zigzag index `k`.
    pub fn refine_nonzero_ac(
        &mut self,
        block_idx: usize,
        zigzag_k: usize,
        bit: u8,
        al: u8,
    ) -> Result<(), ImageDecodeError> {
        if zigzag_k >= 64 {
            return Err(ImageDecodeError::InvalidHeader("AC zigzag index >= 64"));
        }
        let blk = self
            .coeffs
            .get_mut(block_idx)
            .ok_or(ImageDecodeError::InvalidHeader(
                "progressive AC refine index out of range",
            ))?;
        let raster_idx = JPEG_ZIGZAG[zigzag_k];
        let cur = blk[raster_idx];
        if cur != 0 && (bit & 1) != 0 {
            let p1 = 1i16.wrapping_shl(al as u32);
            blk[raster_idx] = if cur > 0 {
                cur.saturating_add(p1)
            } else {
                cur.saturating_sub(p1)
            };
        }
        Ok(())
    }

    /// Sets a newly non-zero AC coefficient discovered during a first or refinement scan.
    pub fn set_ac_coeff(
        &mut self,
        block_idx: usize,
        zigzag_k: usize,
        val: i32,
        al: u8,
    ) -> Result<(), ImageDecodeError> {
        if zigzag_k == 0 || zigzag_k >= 64 {
            return Err(ImageDecodeError::InvalidHeader("invalid AC zigzag index"));
        }
        let blk = self
            .coeffs
            .get_mut(block_idx)
            .ok_or(ImageDecodeError::InvalidHeader(
                "progressive AC block index out of range",
            ))?;
        let shifted = val.wrapping_shl(al as u32);
        blk[JPEG_ZIGZAG[zigzag_k]] = shifted.clamp(i16::MIN as i32, i16::MAX as i32) as i16;
        Ok(())
    }

    /// Dequantizes and performs a 2D separable floating-point IDCT on block `block_idx`,
    /// returning 64 level-shifted `[0..=255]` samples.
    pub fn idct_block(
        &self,
        block_idx: usize,
        quant_table: &[u16; 64],
    ) -> Result<[u8; 64], ImageDecodeError> {
        let blk = self
            .coeffs
            .get(block_idx)
            .ok_or(ImageDecodeError::InvalidHeader(
                "IDCT block index out of range",
            ))?;
        let mut deq = [0.0f32; 64];
        for i in 0..64 {
            deq[i] = (blk[i] as f32) * (quant_table[i] as f32);
        }
        let mut tmp = [0.0f32; 64];
        for y in 0..8 {
            idct_1d(&deq[y * 8..y * 8 + 8], &mut tmp[y * 8..y * 8 + 8]);
        }
        let mut out = [0u8; 64];
        for x in 0..8 {
            let mut col_in = [0.0f32; 8];
            let mut col_out = [0.0f32; 8];
            for y in 0..8 {
                col_in[y] = tmp[y * 8 + x];
            }
            idct_1d(&col_in, &mut col_out);
            for y in 0..8 {
                out[y * 8 + x] = (col_out[y] + 128.0).round().clamp(0.0, 255.0) as u8;
            }
        }
        Ok(out)
    }
}

fn idct_1d(input: &[f32], output: &mut [f32]) {
    let inv_sqrt2 = std::f32::consts::FRAC_1_SQRT_2;
    for (n, out_slot) in output.iter_mut().enumerate().take(8) {
        let mut sum = 0.0f32;
        for (k, &val) in input.iter().enumerate().take(8) {
            let ck = if k == 0 { inv_sqrt2 } else { 1.0 };
            let angle = ((2 * n + 1) * k) as f32 * std::f32::consts::PI / 16.0;
            sum += ck * val * angle.cos();
        }
        *out_slot = sum * 0.5;
    }
}

/// Upsamples a 4:2:0 chrominance plane (`cw x ch`) to full luma resolution (`w x h`) using
/// standard MPEG/JPEG 9:3:3:1 centered bilinear triangle taps (eliminates blocky 2x2 chroma).
pub fn upsample_420_fancy(
    chroma: &[u8],
    cw: usize,
    ch: usize,
    dst_w: usize,
    dst_h: usize,
) -> Vec<u8> {
    if cw == 0 || ch == 0 || chroma.len() < cw * ch {
        return vec![128u8; dst_w * dst_h];
    }
    let mut out = vec![0u8; dst_w * dst_h];
    for y in 0..dst_h {
        let cy_near = (y / 2).min(ch - 1);
        let cy_far = if y % 2 == 0 {
            cy_near.saturating_sub(1)
        } else {
            (cy_near + 1).min(ch - 1)
        };
        for x in 0..dst_w {
            let cx_near = (x / 2).min(cw - 1);
            let cx_far = if x % 2 == 0 {
                cx_near.saturating_sub(1)
            } else {
                (cx_near + 1).min(cw - 1)
            };
            let p_nn = chroma[cy_near * cw + cx_near] as u32;
            let p_nf = chroma[cy_near * cw + cx_far] as u32;
            let p_fn = chroma[cy_far * cw + cx_near] as u32;
            let p_ff = chroma[cy_far * cw + cx_far] as u32;
            let val = (9 * p_nn + 3 * p_nf + 3 * p_fn + p_ff + 8) >> 4;
            out[y * dst_w + x] = val.min(255) as u8;
        }
    }
    out
}

/// Upsamples a 4:2:2 horizontally subsampled chrominance plane using 3:1 centered triangle taps.
pub fn upsample_422_fancy(chroma: &[u8], cw: usize, ch: usize, dst_w: usize) -> Vec<u8> {
    if cw == 0 || ch == 0 || chroma.len() < cw * ch {
        return vec![128u8; dst_w * ch];
    }
    let mut out = vec![0u8; dst_w * ch];
    for y in 0..ch {
        let s_row = &chroma[y * cw..(y + 1) * cw];
        let d_row = &mut out[y * dst_w..(y + 1) * dst_w];
        for (x, slot) in d_row.iter_mut().enumerate() {
            let cx_near = (x / 2).min(cw - 1);
            let cx_far = if x % 2 == 0 {
                cx_near.saturating_sub(1)
            } else {
                (cx_near + 1).min(cw - 1)
            };
            *slot =
                (((3 * (s_row[cx_near] as u32) + (s_row[cx_far] as u32) + 2) >> 2).min(255)) as u8;
        }
    }
    out
}
