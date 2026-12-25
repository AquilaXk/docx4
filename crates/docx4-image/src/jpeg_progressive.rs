// SPDX-License-Identifier: MIT OR Apache-2.0
//! Pure-Rust ITU-T T.81 `SOF2` Progressive JPEG multi-scan decoder (spectral selection `Ss..Se`,
//! successive approximation `Ah`/`Al`, `EOBRUN`, `DRI`/`RSTn`, Grayscale/YCbCr/CMYK/YCCK).

use crate::budget::PixelBudget;
use crate::{DecodedImage, ImageDecodeError};

const ZIGZAG: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20,
    13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59,
    52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];

#[derive(Clone, Default)]
struct ProgComp {
    id: u8,
    h_samp: usize,
    v_samp: usize,
    tq: usize,
    blocks_x: usize,
    blocks_y: usize,
    coeffs: Vec<[i16; 64]>,
}

#[derive(Clone)]
struct HuffTableProg {
    maxcode: [i32; 17],
    valptr: [usize; 17],
    mincode: [i32; 17],
    huffval: Vec<u8>,
}

impl HuffTableProg {
    fn build(counts: &[u8; 16], vals: &[u8]) -> Self {
        let mut mincode = [0i32; 17];
        let mut maxcode = [-1i32; 17];
        let mut valptr = [0usize; 17];
        let mut code = 0i32;
        let mut k = 0usize;
        for bits in 1..=16 {
            let cnt = counts[bits - 1] as usize;
            if cnt == 0 {
                maxcode[bits] = -1;
            } else {
                valptr[bits] = k;
                mincode[bits] = code;
                code += cnt as i32;
                maxcode[bits] = code - 1;
                k += cnt;
            }
            code <<= 1;
        }
        Self {
            maxcode,
            valptr,
            mincode,
            huffval: vals.to_vec(),
        }
    }
}

struct ProgBitStream<'a> {
    data: &'a [u8],
    pos: usize,
    bit_buf: u32,
    bit_cnt: u8,
    hit_marker: u8,
}

impl<'a> ProgBitStream<'a> {
    fn new(data: &'a [u8], start: usize) -> Self {
        Self {
            data,
            pos: start,
            bit_buf: 0,
            bit_cnt: 0,
            hit_marker: 0,
        }
    }

    fn reset_on_restart(&mut self) {
        self.bit_buf = 0;
        self.bit_cnt = 0;
        if (0xD0..=0xD7).contains(&self.hit_marker) {
            self.hit_marker = 0;
            return;
        }
        while self.pos + 1 < self.data.len() {
            if self.data[self.pos] == 0xFF {
                let m = self.data[self.pos + 1];
                if (0xD0..=0xD7).contains(&m) {
                    self.pos += 2;
                    return;
                } else if m != 0x00 && m != 0xFF {
                    return;
                }
            }
            self.pos += 1;
        }
    }

    fn next_bit(&mut self) -> u8 {
        if self.bit_cnt == 0 {
            if self.hit_marker != 0 || self.pos >= self.data.len() {
                return 0;
            }
            let b = self.data[self.pos];
            self.pos += 1;
            if b == 0xFF {
                while self.pos < self.data.len() && self.data[self.pos] == 0xFF {
                    self.pos += 1;
                }
                if self.pos >= self.data.len() {
                    self.hit_marker = 0xD9;
                    return 0;
                }
                let m = self.data[self.pos];
                self.pos += 1;
                if m == 0x00 {
                    self.bit_buf = 0xFF;
                    self.bit_cnt = 8;
                } else {
                    self.hit_marker = m;
                    return 0;
                }
            } else {
                self.bit_buf = b as u32;
                self.bit_cnt = 8;
            }
        }
        self.bit_cnt -= 1;
        ((self.bit_buf >> self.bit_cnt) & 1) as u8
    }

    fn read_bits(&mut self, n: u8) -> i32 {
        let mut v = 0i32;
        for _ in 0..n {
            v = (v << 1) | (self.next_bit() as i32);
        }
        v
    }

    fn decode_huff(&mut self, tbl: &HuffTableProg) -> Result<u8, ImageDecodeError> {
        let mut code = 0i32;
        for bits in 1..=16 {
            code = (code << 1) | (self.next_bit() as i32);
            if code <= tbl.maxcode[bits] {
                let idx = tbl.valptr[bits] + ((code - tbl.mincode[bits]) as usize);
                return tbl
                    .huffval
                    .get(idx)
                    .copied()
                    .ok_or(ImageDecodeError::InvalidHeader(
                        "progressive Huffman out of range",
                    ));
            }
        }
        Err(ImageDecodeError::InvalidHeader(
            "invalid progressive Huffman symbol",
        ))
    }

    fn finish_pos(&self) -> usize {
        if self.hit_marker != 0 && self.pos >= 2 {
            self.pos - 2
        } else {
            self.pos
        }
    }
}

fn huff_extend(v: i32, bits: u8) -> i32 {
    if bits == 0 {
        return 0;
    }
    let vt = 1i32 << (bits - 1);
    if v < vt {
        v - ((1i32 << bits) - 1)
    } else {
        v
    }
}

pub fn decode_jpeg_progressive(bytes: &[u8]) -> Result<DecodedImage, ImageDecodeError> {
    decode_jpeg_progressive_with_budget(bytes, &PixelBudget::default())
}

pub fn decode_jpeg_progressive_with_budget(
    bytes: &[u8],
    budget: &PixelBudget,
) -> Result<DecodedImage, ImageDecodeError> {
    if bytes.len() < 4 || bytes[0] != 0xFF || bytes[1] != 0xD8 {
        return Err(ImageDecodeError::InvalidHeader("missing SOI"));
    }
    let mut pos = 2usize;
    let mut qtables = [[1i32; 64]; 4];
    let mut dc_tables: [Option<HuffTableProg>; 4] = [None, None, None, None];
    let mut ac_tables: [Option<HuffTableProg>; 4] = [None, None, None, None];
    let mut comps: Vec<ProgComp> = Vec::new();
    let mut width = 0u32;
    let mut height = 0u32;
    let mut max_h = 1usize;
    let mut max_v = 1usize;
    let mut mcu_cols = 0usize;
    let mut mcu_rows = 0usize;
    let mut restart_interval = 0usize;
    let mut adobe_transform: Option<u8> = None;

    while pos + 2 <= bytes.len() {
        if bytes[pos] != 0xFF {
            pos += 1;
            continue;
        }
        while pos < bytes.len() && bytes[pos] == 0xFF {
            pos += 1;
        }
        if pos >= bytes.len() {
            break;
        }
        let marker = bytes[pos];
        pos += 1;
        if marker == 0xD9 {
            break;
        }
        if (0xD0..=0xD8).contains(&marker) || marker == 0x01 {
            continue;
        }
        if pos + 2 > bytes.len() {
            return Err(ImageDecodeError::TruncatedData);
        }
        let seg_len = u16::from_be_bytes([bytes[pos], bytes[pos + 1]]) as usize;
        if seg_len < 2 || pos + seg_len > bytes.len() {
            return Err(ImageDecodeError::TruncatedData);
        }
        let seg = &bytes[pos + 2..pos + seg_len];
        pos += seg_len;

        match marker {
            0xEE => {
                if seg.len() >= 12 && &seg[0..5] == b"Adobe" {
                    adobe_transform = Some(seg[11]);
                }
            }
            0xDB => {
                let mut sp = 0usize;
                while sp < seg.len() {
                    let pq_tq = seg[sp];
                    sp += 1;
                    let prec = pq_tq >> 4;
                    let tq = (pq_tq & 0x0F) as usize;
                    if tq >= 4 {
                        return Err(ImageDecodeError::InvalidHeader("DQT >= 4"));
                    }
                    if prec == 0 {
                        if sp + 64 > seg.len() {
                            return Err(ImageDecodeError::TruncatedData);
                        }
                        for i in 0..64 {
                            qtables[tq][ZIGZAG[i]] = seg[sp + i] as i32;
                        }
                        sp += 64;
                    } else {
                        if sp + 128 > seg.len() {
                            return Err(ImageDecodeError::TruncatedData);
                        }
                        for i in 0..64 {
                            qtables[tq][ZIGZAG[i]] =
                                u16::from_be_bytes([seg[sp + i * 2], seg[sp + i * 2 + 1]]) as i32;
                        }
                        sp += 128;
                    }
                }
            }
            0xC4 => {
                let mut sp = 0usize;
                while sp + 17 <= seg.len() {
                    let tc_th = seg[sp];
                    let tc = tc_th >> 4;
                    let th = (tc_th & 0x0F) as usize;
                    if th >= 4 {
                        return Err(ImageDecodeError::InvalidHeader("DHT >= 4"));
                    }
                    let mut counts = [0u8; 16];
                    counts.copy_from_slice(&seg[sp + 1..sp + 17]);
                    sp += 17;
                    let total: usize = counts.iter().map(|&c| c as usize).sum();
                    if sp + total > seg.len() {
                        return Err(ImageDecodeError::TruncatedData);
                    }
                    let tbl = HuffTableProg::build(&counts, &seg[sp..sp + total]);
                    sp += total;
                    if tc == 0 {
                        dc_tables[th] = Some(tbl);
                    } else {
                        ac_tables[th] = Some(tbl);
                    }
                }
            }
            0xDD => {
                if seg.len() >= 2 {
                    restart_interval = u16::from_be_bytes([seg[0], seg[1]]) as usize;
                }
            }
            0xC0..=0xC2 => {
                if seg.len() < 6 {
                    return Err(ImageDecodeError::TruncatedData);
                }
                height = u16::from_be_bytes([seg[1], seg[2]]) as u32;
                width = u16::from_be_bytes([seg[3], seg[4]]) as u32;
                budget.check_dimensions(width, height)?;
                let ncomp = seg[5] as usize;
                if !(1..=4).contains(&ncomp) || seg.len() < 6 + ncomp * 3 {
                    return Err(ImageDecodeError::InvalidHeader("invalid SOF2 components"));
                }
                comps.clear();
                max_h = 1;
                max_v = 1;
                for i in 0..ncomp {
                    let c_id = seg[6 + i * 3];
                    let hv = seg[7 + i * 3];
                    let h = ((hv >> 4) as usize).max(1);
                    let v = ((hv & 0x0F) as usize).max(1);
                    let tq = (seg[8 + i * 3] as usize).min(3);
                    max_h = max_h.max(h);
                    max_v = max_v.max(v);
                    comps.push(ProgComp {
                        id: c_id,
                        h_samp: h,
                        v_samp: v,
                        tq,
                        blocks_x: 0,
                        blocks_y: 0,
                        coeffs: Vec::new(),
                    });
                }
                mcu_cols = (width as usize).div_ceil(max_h * 8);
                mcu_rows = (height as usize).div_ceil(max_v * 8);
                for c in &mut comps {
                    c.blocks_x = mcu_cols * c.h_samp;
                    c.blocks_y = mcu_rows * c.v_samp;
                    c.coeffs = vec![[0i16; 64]; c.blocks_x * c.blocks_y];
                }
            }
            0xDA => {
                if comps.is_empty() || seg.is_empty() {
                    return Err(ImageDecodeError::InvalidHeader("SOS before SOF2"));
                }
                let ns = seg[0] as usize;
                if !(1..=4).contains(&ns) || seg.len() < 1 + ns * 2 + 3 {
                    return Err(ImageDecodeError::InvalidHeader("invalid SOS length"));
                }
                let mut scan_comps = Vec::with_capacity(ns);
                for i in 0..ns {
                    let cid = seg[1 + i * 2];
                    let td_ta = seg[2 + i * 2];
                    let td = ((td_ta >> 4) as usize).min(3);
                    let ta = ((td_ta & 0x0F) as usize).min(3);
                    let c_idx = comps
                        .iter()
                        .position(|c| c.id == cid)
                        .ok_or(ImageDecodeError::InvalidHeader("unknown SOS component ID"))?;
                    scan_comps.push((c_idx, td, ta));
                }
                let ss = seg[1 + ns * 2] as usize;
                let se = seg[2 + ns * 2] as usize;
                let ah_al = seg[3 + ns * 2];
                let ah = ah_al >> 4;
                let al = ah_al & 0x0F;
                if ss > se || se >= 64 {
                    return Err(ImageDecodeError::InvalidHeader(
                        "invalid spectral selection Ss..Se",
                    ));
                }

                let mut bs = ProgBitStream::new(bytes, pos);
                decode_progressive_scan(
                    &mut bs,
                    &mut comps,
                    &scan_comps,
                    &dc_tables,
                    &ac_tables,
                    mcu_cols,
                    mcu_rows,
                    max_h,
                    max_v,
                    width as usize,
                    height as usize,
                    restart_interval,
                    ss,
                    se,
                    ah,
                    al,
                )?;
                pos = bs.finish_pos();
            }
            _ => {}
        }
    }

    if comps.is_empty() {
        return Err(ImageDecodeError::InvalidHeader("no SOF frame found"));
    }

    reconstruct_rgba_from_coeffs(
        &comps,
        &qtables,
        width,
        height,
        max_h,
        max_v,
        adobe_transform,
        budget,
    )
}

#[allow(clippy::too_many_arguments)]
fn decode_progressive_scan(
    bs: &mut ProgBitStream<'_>,
    comps: &mut [ProgComp],
    scan_comps: &[(usize, usize, usize)],
    dc_tables: &[Option<HuffTableProg>; 4],
    ac_tables: &[Option<HuffTableProg>; 4],
    mcu_cols: usize,
    mcu_rows: usize,
    max_h: usize,
    max_v: usize,
    width: usize,
    height: usize,
    restart_interval: usize,
    ss: usize,
    se: usize,
    ah: u8,
    al: u8,
) -> Result<(), ImageDecodeError> {
    let mut last_dc = [0i32; 4];
    let mut eobrun = 0u32;
    let mut mcu_counter = 0usize;

    if ss == 0 {
        for my in 0..mcu_rows {
            for mx in 0..mcu_cols {
                if restart_interval > 0
                    && mcu_counter > 0
                    && mcu_counter.is_multiple_of(restart_interval)
                {
                    bs.reset_on_restart();
                    last_dc = [0; 4];
                }
                for &(c_idx, td, ta) in scan_comps {
                    let h_cnt = if scan_comps.len() == 1 {
                        1
                    } else {
                        comps[c_idx].h_samp
                    };
                    let v_cnt = if scan_comps.len() == 1 {
                        1
                    } else {
                        comps[c_idx].v_samp
                    };
                    for vy in 0..v_cnt {
                        for hx in 0..h_cnt {
                            let bx = if scan_comps.len() == 1 {
                                mx
                            } else {
                                mx * h_cnt + hx
                            };
                            let by = if scan_comps.len() == 1 {
                                my
                            } else {
                                my * v_cnt + vy
                            };
                            if bx >= comps[c_idx].blocks_x || by >= comps[c_idx].blocks_y {
                                continue;
                            }
                            let blk_idx = by * comps[c_idx].blocks_x + bx;
                            if ah == 0 {
                                let dc_tbl = dc_tables[td].as_ref().ok_or(
                                    ImageDecodeError::InvalidHeader("missing DC HuffTable"),
                                )?;
                                let s = bs.decode_huff(dc_tbl)?;
                                let diff = if s > 0 {
                                    huff_extend(bs.read_bits(s), s)
                                } else {
                                    0
                                };
                                last_dc[c_idx] += diff;
                                comps[c_idx].coeffs[blk_idx][0] = (last_dc[c_idx] << al) as i16;
                                if se > 0 {
                                    let ac_tbl = ac_tables[ta].as_ref().ok_or(
                                        ImageDecodeError::InvalidHeader("missing AC HuffTable"),
                                    )?;
                                    let mut k = 1usize;
                                    while k <= se {
                                        let rs = bs.decode_huff(ac_tbl)?;
                                        let r = (rs >> 4) as usize;
                                        let s_ac = rs & 0x0F;
                                        if s_ac == 0 {
                                            if r == 15 {
                                                k += 16;
                                                continue;
                                            }
                                            break;
                                        }
                                        k += r;
                                        if k <= se {
                                            let v = huff_extend(bs.read_bits(s_ac), s_ac);
                                            comps[c_idx].coeffs[blk_idx][ZIGZAG[k]] =
                                                (v << al) as i16;
                                        }
                                        k += 1;
                                    }
                                }
                            } else if bs.next_bit() != 0 {
                                comps[c_idx].coeffs[blk_idx][0] |= 1i16 << al;
                            }
                        }
                    }
                }
                mcu_counter += 1;
            }
        }
    } else {
        let (c_idx, _, ta) = scan_comps[0];
        let ac_tbl = ac_tables[ta]
            .as_ref()
            .ok_or(ImageDecodeError::InvalidHeader(
                "missing progressive AC HuffTable",
            ))?;
        let vis_bx = (width * comps[c_idx].h_samp).div_ceil(max_h).div_ceil(8);
        let vis_by = (height * comps[c_idx].v_samp).div_ceil(max_v).div_ceil(8);
        let bx_limit = vis_bx.min(comps[c_idx].blocks_x);
        let by_limit = vis_by.min(comps[c_idx].blocks_y);

        for by in 0..by_limit {
            for bx in 0..bx_limit {
                if restart_interval > 0
                    && mcu_counter > 0
                    && mcu_counter.is_multiple_of(restart_interval)
                {
                    bs.reset_on_restart();
                    eobrun = 0;
                }
                let blk_idx = by * comps[c_idx].blocks_x + bx;
                let block = &mut comps[c_idx].coeffs[blk_idx];

                if ah == 0 {
                    if eobrun > 0 {
                        eobrun -= 1;
                    } else {
                        let mut k = ss;
                        while k <= se {
                            let rs = bs.decode_huff(ac_tbl)?;
                            let r = (rs >> 4) as usize;
                            let s = rs & 0x0F;
                            if s == 0 {
                                if r == 15 {
                                    k += 16;
                                    continue;
                                }
                                eobrun = 1u32 << r;
                                if r > 0 {
                                    eobrun += bs.read_bits(r as u8) as u32;
                                }
                                eobrun -= 1;
                                break;
                            }
                            k += r;
                            if k <= se {
                                let v = huff_extend(bs.read_bits(s), s);
                                block[ZIGZAG[k]] = (v << al) as i16;
                            }
                            k += 1;
                        }
                    }
                } else {
                    let p1 = 1i16 << al;
                    let m1 = (-1i16) << al;
                    let mut k = ss;
                    if eobrun == 0 {
                        while k <= se {
                            let rs = bs.decode_huff(ac_tbl)?;
                            let mut r = (rs >> 4) as i32;
                            let s = rs & 0x0F;
                            let mut new_val = 0i16;
                            if s != 0 {
                                new_val = if bs.next_bit() != 0 { p1 } else { m1 };
                            } else if r != 15 {
                                eobrun = 1u32 << (r as u32);
                                if r > 0 {
                                    eobrun += bs.read_bits(r as u8) as u32;
                                }
                                break;
                            }
                            while k <= se {
                                let z = ZIGZAG[k];
                                if block[z] != 0 {
                                    if bs.next_bit() != 0 {
                                        if block[z] > 0 {
                                            block[z] += p1;
                                        } else {
                                            block[z] += m1;
                                        }
                                    }
                                } else {
                                    if r == 0 {
                                        break;
                                    }
                                    r -= 1;
                                }
                                k += 1;
                            }
                            if new_val != 0 && k <= se {
                                block[ZIGZAG[k]] = new_val;
                            }
                            k += 1;
                        }
                    }
                    if eobrun > 0 {
                        while k <= se {
                            let z = ZIGZAG[k];
                            if block[z] != 0 && bs.next_bit() != 0 {
                                if block[z] > 0 {
                                    block[z] += p1;
                                } else {
                                    block[z] += m1;
                                }
                            }
                            k += 1;
                        }
                        eobrun -= 1;
                    }
                }
                mcu_counter += 1;
            }
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn reconstruct_rgba_from_coeffs(
    comps: &[ProgComp],
    qtables: &[[i32; 64]; 4],
    width: u32,
    height: u32,
    max_h: usize,
    max_v: usize,
    adobe_transform: Option<u8>,
    budget: &PixelBudget,
) -> Result<DecodedImage, ImageDecodeError> {
    let mut rgba = budget.alloc_rgba8(width, height)?;
    let mut planes: Vec<Vec<u8>> = Vec::with_capacity(comps.len());

    for c in comps {
        let pw = c.blocks_x * 8;
        let ph = c.blocks_y * 8;
        let mut plane = vec![128u8; pw * ph];
        let qt = &qtables[c.tq];
        let mut deq = [0i32; 64];
        let mut pix8 = [0u8; 64];
        for by in 0..c.blocks_y {
            for bx in 0..c.blocks_x {
                let src = &c.coeffs[by * c.blocks_x + bx];
                for k in 0..64 {
                    deq[k] = (src[k] as i32) * qt[k];
                }
                idct_8x8_q13(&deq, &mut pix8);
                for py in 0..8 {
                    let dst_off = (by * 8 + py) * pw + bx * 8;
                    plane[dst_off..dst_off + 8].copy_from_slice(&pix8[py * 8..py * 8 + 8]);
                }
            }
        }
        planes.push(plane);
    }

    let w = width as usize;
    let h = height as usize;
    for y in 0..h {
        for x in 0..w {
            let mut ch = [0u8; 4];
            for (ci, c) in comps.iter().enumerate() {
                let cx = (x * c.h_samp) / max_h;
                let cy = (y * c.v_samp) / max_v;
                let pw = c.blocks_x * 8;
                ch[ci] = planes[ci][cy * pw + cx];
            }
            let dst = (y * w + x) * 4;
            match comps.len() {
                1 => {
                    rgba[dst..dst + 4].copy_from_slice(&[ch[0], ch[0], ch[0], 255]);
                }
                3 => {
                    let (r, g, b) = if adobe_transform == Some(0) {
                        (ch[0], ch[1], ch[2])
                    } else {
                        ycbcr_to_rgb(ch[0], ch[1], ch[2])
                    };
                    rgba[dst..dst + 4].copy_from_slice(&[r, g, b, 255]);
                }
                4 => {
                    let (c_inv, m_inv, y_inv, k_inv) = if adobe_transform == Some(2) {
                        let (r_ycc, g_ycc, b_ycc) = ycbcr_to_rgb(ch[0], ch[1], ch[2]);
                        (
                            255 - r_ycc as u32,
                            255 - g_ycc as u32,
                            255 - b_ycc as u32,
                            ch[3] as u32,
                        )
                    } else {
                        (ch[0] as u32, ch[1] as u32, ch[2] as u32, ch[3] as u32)
                    };
                    let r = ((c_inv * k_inv + 127) / 255) as u8;
                    let g = ((m_inv * k_inv + 127) / 255) as u8;
                    let b = ((y_inv * k_inv + 127) / 255) as u8;
                    rgba[dst..dst + 4].copy_from_slice(&[r, g, b, 255]);
                }
                _ => {}
            }
        }
    }

    Ok(DecodedImage {
        width,
        height,
        rgba,
    })
}

fn ycbcr_to_rgb(y: u8, cb: u8, cr: u8) -> (u8, u8, u8) {
    let yf = (y as i32) << 16;
    let cbf = (cb as i32) - 128;
    let crf = (cr as i32) - 128;
    let r = (yf + 91881 * crf + 32768) >> 16;
    let g = (yf - 22554 * cbf - 46802 * crf + 32768) >> 16;
    let b = (yf + 116130 * cbf + 32768) >> 16;
    (
        r.clamp(0, 255) as u8,
        g.clamp(0, 255) as u8,
        b.clamp(0, 255) as u8,
    )
}

fn idct_8x8_q13(coeffs: &[i32; 64], out: &mut [u8; 64]) {
    const BASIS_Q13: [[i64; 8]; 8] = [
        [2896, 2896, 2896, 2896, 2896, 2896, 2896, 2896],
        [4017, 3406, 2276, 799, -799, -2276, -3406, -4017],
        [3784, 1567, -1567, -3784, -3784, -1567, 1567, 3784],
        [3406, -799, -4017, -2276, 2276, 4017, 799, -3406],
        [2896, -2896, -2896, 2896, 2896, -2896, -2896, 2896],
        [2276, -4017, 799, 3406, -3406, -799, 4017, -2276],
        [1567, -3784, 3784, -1567, -1567, 3784, -3784, 1567],
        [799, -2276, 3406, -4017, 4017, -3406, 2276, -799],
    ];

    let mut tmp = [[0i64; 8]; 8];
    for y in 0..8 {
        for x in 0..8 {
            let mut s = 0i64;
            for u in 0..8 {
                let c = coeffs[y * 8 + u] as i64;
                if c != 0 {
                    s += c * BASIS_Q13[u][x];
                }
            }
            tmp[y][x] = s;
        }
    }
    for x in 0..8 {
        for y in 0..8 {
            let mut s = 0i64;
            for v in 0..8 {
                s += tmp[v][x] * BASIS_Q13[v][y];
            }
            let sample = ((s + (1i64 << 25)) >> 26) + 128;
            out[y * 8 + x] = sample.clamp(0, 255) as u8;
        }
    }
}

pub fn synthesize_progressive_jpeg_gray_8x8(dc_val: i16, ac1_val: i16) -> Vec<u8> {
    let mut out = vec![0xFF, 0xD8];
    out.extend_from_slice(&[0xFF, 0xDB, 0x00, 67, 0x00]);
    out.extend_from_slice(&[16u8; 64]);
    out.extend_from_slice(&[0xFF, 0xC2, 0x00, 11, 8, 0, 8, 0, 8, 1, 1, 0x11, 0]);

    let mut write_dht = |tc_th: u8, sym: u8| {
        out.extend_from_slice(&[0xFF, 0xC4, 0x00, 20, tc_th]);
        let mut counts = [0u8; 16];
        counts[0] = 1;
        out.extend_from_slice(&counts);
        out.push(sym);
    };
    let dc_cat = if dc_val == 0 {
        0u8
    } else {
        (16 - dc_val.unsigned_abs().leading_zeros()) as u8
    };
    write_dht(0x00, dc_cat);

    out.extend_from_slice(&[0xFF, 0xDA, 0x00, 8, 1, 1, 0x00, 0, 0, 0]);
    if dc_cat == 0 {
        out.push(0x00);
    } else {
        let mag = if dc_val > 0 {
            dc_val as u16
        } else {
            ((1u16 << dc_cat) - 1).wrapping_add(dc_val as u16)
        };
        let shift = 7u8.saturating_sub(dc_cat);
        let byte = ((mag << shift) & 0x7F) as u8;
        out.push(byte);
        if byte == 0xFF {
            out.push(0x00);
        }
    }

    let ac_cat = if ac1_val == 0 {
        0u8
    } else {
        (16 - ac1_val.unsigned_abs().leading_zeros()) as u8
    };
    out.extend_from_slice(&[0xFF, 0xC4, 0x00, 21, 0x10]);
    let mut ac_counts = [0u8; 16];
    if ac_cat == 0 {
        let patch_idx = out.len() - 2;
        out[patch_idx] = 20;
        ac_counts[0] = 1;
        out.extend_from_slice(&ac_counts);
        out.push(0x00);
    } else {
        ac_counts[1] = 2;
        out.extend_from_slice(&ac_counts);
        out.push(ac_cat);
        out.push(0x00);
    }
    out.extend_from_slice(&[0xFF, 0xDA, 0x00, 8, 1, 1, 0x00, 1, 63, 0]);
    if ac_cat == 0 {
        out.push(0x00);
    } else {
        let mag = if ac1_val > 0 {
            ac1_val as u32
        } else {
            ((1u32 << ac_cat) - 1).wrapping_add(ac1_val as i32 as u32)
        };
        let total_bits = 2 + ac_cat + 2;
        let bits = (mag << 2) | 0b01;
        let aligned = bits << (16 - total_bits);
        let b0 = ((aligned >> 8) & 0xFF) as u8;
        let b1 = (aligned & 0xFF) as u8;
        out.push(b0);
        if b0 == 0xFF {
            out.push(0x00);
        }
        out.push(b1);
        if b1 == 0xFF {
            out.push(0x00);
        }
    }

    out.extend_from_slice(&[0xFF, 0xD9]);
    out
}
