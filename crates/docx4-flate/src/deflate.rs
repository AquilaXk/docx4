// SPDX-License-Identifier: MIT OR Apache-2.0
//! Pure-Rust `#![forbid(unsafe_code)]` RFC 1951 DEFLATE and RFC 1950 zlib codec.

const LEN_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LEN_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];
const CL_ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

#[inline]
pub fn adler32_rfc1950(bytes: &[u8]) -> u32 {
    const MOD_ADLER: u32 = 65_521;
    let mut s1: u32 = 1;
    let mut s2: u32 = 0;
    for chunk in bytes.chunks(5_552) {
        for &b in chunk {
            s1 += b as u32;
            s2 += s1;
        }
        s1 %= MOD_ADLER;
        s2 %= MOD_ADLER;
    }
    (s2 << 16) | s1
}

struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
    buf: u64,
    bits: u8,
}

impl<'a> BitReader<'a> {
    #[inline]
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            pos: 0,
            buf: 0,
            bits: 0,
        }
    }

    #[inline]
    fn refill(&mut self) {
        while self.bits <= 56 && self.pos < self.data.len() {
            self.buf |= (self.data[self.pos] as u64) << self.bits;
            self.pos += 1;
            self.bits += 8;
        }
    }

    #[inline]
    fn read_bits(&mut self, n: u8) -> Result<u32, String> {
        if n == 0 {
            return Ok(0);
        }
        if self.bits < n {
            self.refill();
            if self.bits < n {
                return Err(String::from("unexpected EOF in DEFLATE bitstream"));
            }
        }
        let val = (self.buf & ((1u64 << n) - 1)) as u32;
        self.buf >>= n;
        self.bits -= n;
        Ok(val)
    }

    #[inline]
    fn align_to_byte(&mut self) {
        let drop_bits = self.bits & 7;
        self.buf >>= drop_bits;
        self.bits -= drop_bits;
    }

    fn read_aligned_slice(&mut self, len: usize) -> Result<&'a [u8], String> {
        self.align_to_byte();
        let buffered_bytes = (self.bits / 8) as usize;
        if self.pos < buffered_bytes {
            return Err(String::from("invalid bitreader state"));
        }
        self.pos -= buffered_bytes;
        self.buf = 0;
        self.bits = 0;
        let end = self
            .pos
            .checked_add(len)
            .ok_or_else(|| String::from("DEFLATE stored block overflow"))?;
        if end > self.data.len() {
            return Err(String::from("truncated stored DEFLATE block"));
        }
        let slice = &self.data[self.pos..end];
        self.pos = end;
        Ok(slice)
    }
}

const FAST_BITS: u8 = 9;
const FAST_MASK: usize = (1 << FAST_BITS) - 1;

struct HuffDecoder {
    fast: [u32; 1 << FAST_BITS],
    counts: [u16; 16],
    symbols: Vec<u16>,
    empty: bool,
}

#[inline]
fn reverse_bits_u16(mut code: u16, len: u8) -> u16 {
    let mut rev = 0u16;
    for _ in 0..len {
        rev = (rev << 1) | (code & 1);
        code >>= 1;
    }
    rev
}

impl HuffDecoder {
    fn build(lengths: &[u8]) -> Result<Self, String> {
        let mut counts = [0u16; 16];
        let mut non_zero = 0usize;
        for &l in lengths {
            if l > 15 {
                return Err(String::from("Huffman code length > 15"));
            }
            if l > 0 {
                counts[l as usize] = counts[l as usize].saturating_add(1);
                non_zero += 1;
            }
        }
        if non_zero == 0 {
            return Ok(Self {
                fast: [0; 1 << FAST_BITS],
                counts,
                symbols: Vec::new(),
                empty: true,
            });
        }

        let mut left = 1i32;
        for &count in &counts[1..=15] {
            left <<= 1;
            left -= count as i32;
            if left < 0 {
                return Err(String::from("over-subscribed Huffman tree"));
            }
        }

        let mut next_code = [0u16; 16];
        let mut code = 0u16;
        let mut offsets = [0u16; 16];
        let mut total = 0u16;
        for bits in 1..=15 {
            code = (code + counts[bits - 1]) << 1;
            next_code[bits] = code;
            offsets[bits] = total;
            total = total.saturating_add(counts[bits]);
        }

        let mut symbols = vec![0u16; total as usize];
        let mut fast = [0u32; 1 << FAST_BITS];

        for (sym, &len) in lengths.iter().enumerate() {
            if len == 0 {
                continue;
            }
            let b = len as usize;
            let c = next_code[b];
            next_code[b] = next_code[b].wrapping_add(1);
            let slot = offsets[b] as usize;
            offsets[b] += 1;
            symbols[slot] = sym as u16;

            if len <= FAST_BITS {
                let rev = reverse_bits_u16(c, len) as usize;
                let entry = ((len as u32) << 16) | (sym as u32);
                let step = 1usize << len;
                let mut idx = rev;
                while idx < (1 << FAST_BITS) {
                    fast[idx] = entry;
                    idx += step;
                }
            }
        }

        Ok(Self {
            fast,
            counts,
            symbols,
            empty: false,
        })
    }

    #[inline]
    fn decode(&self, br: &mut BitReader<'_>) -> Result<u16, String> {
        if self.empty {
            return Err(String::from("Attempted decode from empty Huffman tree"));
        }
        if br.bits < 15 {
            br.refill();
        }
        if br.bits > 0 {
            let entry = self.fast[(br.buf as usize) & FAST_MASK];
            let len = (entry >> 16) as u8;
            if len != 0 && br.bits >= len {
                br.buf >>= len;
                br.bits -= len;
                return Ok((entry & 0xFFFF) as u16);
            }
        }
        let mut code: i32 = 0;
        let mut first: i32 = 0;
        let mut index: usize = 0;
        for &count_raw in &self.counts[1..=15] {
            code |= br.read_bits(1)? as i32;
            let count = count_raw as i32;
            if code - count < first {
                let sym_idx = index + ((code - first) as usize);
                return self
                    .symbols
                    .get(sym_idx)
                    .copied()
                    .ok_or_else(|| String::from("Huffman symbol out of bounds"));
            }
            index += count as usize;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err(String::from("invalid Huffman code in DEFLATE stream"))
    }
}

fn build_fixed_trees() -> Result<(HuffDecoder, HuffDecoder), String> {
    let mut lit = [0u8; 288];
    let mut i = 0;
    while i <= 143 {
        lit[i] = 8;
        i += 1;
    }
    while i <= 255 {
        lit[i] = 9;
        i += 1;
    }
    while i <= 279 {
        lit[i] = 7;
        i += 1;
    }
    while i <= 287 {
        lit[i] = 8;
        i += 1;
    }
    let dist = [5u8; 32];
    Ok((HuffDecoder::build(&lit)?, HuffDecoder::build(&dist)?))
}

fn inflate_raw_bounded_inner(input: &[u8], max_out: usize) -> Result<Vec<u8>, String> {
    let mut br = BitReader::new(input);
    let cap_hint = input.len().saturating_mul(2).min(max_out).min(65_536);
    let mut out = Vec::with_capacity(cap_hint);

    loop {
        let bfinal = br.read_bits(1)?;
        let btype = br.read_bits(2)?;
        match btype {
            0 => {
                let hdr = br.read_aligned_slice(4)?;
                let len = u16::from_le_bytes([hdr[0], hdr[1]]) as usize;
                let nlen = u16::from_le_bytes([hdr[2], hdr[3]]) as usize;
                if (len ^ 0xFFFF) != nlen {
                    return Err(String::from("DEFLATE stored LEN/NLEN mismatch"));
                }
                if out
                    .len()
                    .checked_add(len)
                    .map(|n| n > max_out)
                    .unwrap_or(true)
                {
                    return Err(String::from("exceeded_cap"));
                }
                let payload = br.read_aligned_slice(len)?;
                out.extend_from_slice(payload);
            }
            1 | 2 => {
                let (lit_dec, dist_dec) = if btype == 1 {
                    build_fixed_trees()?
                } else {
                    let hlit = (br.read_bits(5)? as usize) + 257;
                    let hdist = (br.read_bits(5)? as usize) + 1;
                    let hclen = (br.read_bits(4)? as usize) + 4;
                    if hlit > 286 || hdist > 30 {
                        return Err(String::from("invalid HLIT/HDIST in DEFLATE header"));
                    }
                    let mut cl_lens = [0u8; 19];
                    for &ord in &CL_ORDER[..hclen] {
                        cl_lens[ord] = br.read_bits(3)? as u8;
                    }
                    let cl_dec = HuffDecoder::build(&cl_lens)?;
                    let total_codes = hlit + hdist;
                    let mut lengths = Vec::with_capacity(total_codes);
                    while lengths.len() < total_codes {
                        let sym = cl_dec.decode(&mut br)?;
                        match sym {
                            0..=15 => lengths.push(sym as u8),
                            16 => {
                                let prev = *lengths
                                    .last()
                                    .ok_or_else(|| String::from("repeat code 16 at start"))?;
                                let rep = (br.read_bits(2)? as usize) + 3;
                                if lengths.len() + rep > total_codes {
                                    return Err(String::from("code length repeat overflow"));
                                }
                                lengths.resize(lengths.len() + rep, prev);
                            }
                            17 => {
                                let rep = (br.read_bits(3)? as usize) + 3;
                                if lengths.len() + rep > total_codes {
                                    return Err(String::from("zero repeat 17 overflow"));
                                }
                                lengths.resize(lengths.len() + rep, 0);
                            }
                            18 => {
                                let rep = (br.read_bits(7)? as usize) + 11;
                                if lengths.len() + rep > total_codes {
                                    return Err(String::from("zero repeat 18 overflow"));
                                }
                                lengths.resize(lengths.len() + rep, 0);
                            }
                            _ => return Err(String::from("invalid code-length symbol")),
                        }
                    }
                    if lengths[256] == 0 {
                        return Err(String::from("dynamic Huffman missing EOB symbol 256"));
                    }
                    (
                        HuffDecoder::build(&lengths[..hlit])?,
                        HuffDecoder::build(&lengths[hlit..])?,
                    )
                };

                loop {
                    let sym = lit_dec.decode(&mut br)?;
                    if sym < 256 {
                        if out.len() >= max_out {
                            return Err(String::from("exceeded_cap"));
                        }
                        out.push(sym as u8);
                    } else if sym == 256 {
                        break;
                    } else {
                        let l_idx = (sym as usize) - 257;
                        if l_idx >= LEN_BASE.len() {
                            return Err(String::from("invalid DEFLATE length symbol"));
                        }
                        let copy_len =
                            (LEN_BASE[l_idx] as usize) + (br.read_bits(LEN_EXTRA[l_idx])? as usize);
                        let d_sym = dist_dec.decode(&mut br)? as usize;
                        if d_sym >= DIST_BASE.len() {
                            return Err(String::from("invalid DEFLATE distance symbol"));
                        }
                        let dist = (DIST_BASE[d_sym] as usize)
                            + (br.read_bits(DIST_EXTRA[d_sym])? as usize);
                        if dist == 0 || dist > out.len() {
                            return Err(String::from("DEFLATE LZ77 distance exceeds window"));
                        }
                        let new_len = out
                            .len()
                            .checked_add(copy_len)
                            .ok_or_else(|| String::from("exceeded_cap"))?;
                        if new_len > max_out {
                            return Err(String::from("exceeded_cap"));
                        }
                        if dist == 1 {
                            let b = out[out.len() - 1];
                            out.resize(new_len, b);
                        } else if copy_len <= dist {
                            let start = out.len() - dist;
                            out.extend_from_within(start..start + copy_len);
                        } else {
                            for _ in 0..copy_len {
                                let b = out[out.len() - dist];
                                out.push(b);
                            }
                        }
                    }
                }
            }
            _ => return Err(String::from("reserved DEFLATE block type 3")),
        }

        if bfinal != 0 {
            break;
        }
    }

    Ok(out)
}

fn inflate_zlib_bounded_inner(input: &[u8], max_out: usize) -> Result<Vec<u8>, String> {
    if input.len() < 6 {
        return Err(String::from("zlib stream shorter than 6 bytes"));
    }
    let cmf = input[0];
    let flg = input[1];
    if (cmf & 0x0F) != 8 || (cmf >> 4) > 7 {
        return Err(String::from("unsupported RFC 1950 CMF header"));
    }
    if !((cmf as u16) << 8 | (flg as u16)).is_multiple_of(31) {
        return Err(String::from("RFC 1950 zlib FCHECK failed"));
    }
    if (flg & 0x20) != 0 {
        return Err(String::from("RFC 1950 FDICT preset dictionary unsupported"));
    }
    let trailer_pos = input.len() - 4;
    let out = inflate_raw_bounded_inner(&input[2..trailer_pos], max_out)?;
    let expected_adler = u32::from_be_bytes([
        input[trailer_pos],
        input[trailer_pos + 1],
        input[trailer_pos + 2],
        input[trailer_pos + 3],
    ]);
    let actual_adler = adler32_rfc1950(&out);
    if actual_adler != expected_adler {
        return Err(String::from("RFC 1950 Adler-32 checksum mismatch"));
    }
    Ok(out)
}

struct BitWriter {
    out: Vec<u8>,
    buf: u64,
    bits: u8,
}

impl BitWriter {
    fn with_capacity(cap: usize) -> Self {
        Self {
            out: Vec::with_capacity(cap),
            buf: 0,
            bits: 0,
        }
    }

    #[inline]
    fn write_bits(&mut self, val: u32, count: u8) {
        self.buf |= ((val as u64) & ((1u64 << count) - 1)) << self.bits;
        self.bits += count;
        while self.bits >= 8 {
            self.out.push((self.buf & 0xFF) as u8);
            self.buf >>= 8;
            self.bits -= 8;
        }
    }

    #[inline]
    fn write_huff_msb(&mut self, mut code: u16, len: u8) {
        let mut rev = 0u32;
        for _ in 0..len {
            rev = (rev << 1) | ((code & 1) as u32);
            code >>= 1;
        }
        self.write_bits(rev, len);
    }

    #[inline]
    fn write_fixed_lit(&mut self, sym: u16) {
        match sym {
            0..=143 => self.write_huff_msb(0x30 + sym, 8),
            144..=255 => self.write_huff_msb(0x190 + (sym - 144), 9),
            256..=279 => self.write_huff_msb(sym - 256, 7),
            _ => self.write_huff_msb(0xC0 + (sym - 280), 8),
        }
    }

    fn write_match(&mut self, len: usize, dist: usize) {
        let l_idx = if len == 258 {
            28
        } else {
            let mut idx = 0usize;
            for i in 0..28 {
                let next_base = LEN_BASE[i + 1] as usize;
                if len < next_base {
                    idx = i;
                    break;
                }
                idx = i;
            }
            idx
        };
        self.write_fixed_lit((257 + l_idx) as u16);
        let extra_l = LEN_EXTRA[l_idx];
        if extra_l > 0 {
            self.write_bits((len - (LEN_BASE[l_idx] as usize)) as u32, extra_l);
        }

        let mut d_idx = 0usize;
        for i in 0..30 {
            if i + 1 == 30 || dist < (DIST_BASE[i + 1] as usize) {
                d_idx = i;
                break;
            }
        }
        self.write_huff_msb(d_idx as u16, 5);
        let extra_d = DIST_EXTRA[d_idx];
        if extra_d > 0 {
            self.write_bits((dist - (DIST_BASE[d_idx] as usize)) as u32, extra_d);
        }
    }

    fn finish(mut self) -> Vec<u8> {
        if self.bits > 0 {
            self.out.push((self.buf & 0xFF) as u8);
        }
        self.out
    }
}

#[inline]
fn hash3(b0: u8, b1: u8, b2: u8) -> usize {
    let v = ((b0 as u32) << 16) ^ ((b1 as u32) << 8) ^ (b2 as u32);
    (v.wrapping_mul(0x1E35_A7BD) >> 17) as usize
}

pub fn deflate_raw_vec(input: &[u8], level: i32) -> Vec<u8> {
    if level == 0 {
        let mut out = Vec::with_capacity(input.len() + (input.len() / 65_535 + 1) * 5);
        if input.is_empty() {
            out.extend_from_slice(&[0x01, 0x00, 0x00, 0xFF, 0xFF]);
            return out;
        }
        let chunks: Vec<&[u8]> = input.chunks(65_535).collect();
        for (idx, chunk) in chunks.iter().enumerate() {
            let bfinal = if idx + 1 == chunks.len() {
                0x01u8
            } else {
                0x00u8
            };
            let len = chunk.len() as u16;
            let nlen = !len;
            out.push(bfinal);
            out.extend_from_slice(&len.to_le_bytes());
            out.extend_from_slice(&nlen.to_le_bytes());
            out.extend_from_slice(chunk);
        }
        return out;
    }

    let max_chain: usize = match level {
        i32::MIN..=1 => 4,
        2..=3 => 12,
        4..=6 => 32,
        _ => 96,
    };

    let mut bw = BitWriter::with_capacity(input.len() / 2 + 16);
    bw.write_bits(1, 1);
    bw.write_bits(1, 2);

    const HASH_SIZE: usize = 1 << 15;
    const WIN_SIZE: usize = 32_768;
    const WIN_MASK: usize = WIN_SIZE - 1;
    let mut head = vec![usize::MAX; HASH_SIZE];
    let mut prev = vec![usize::MAX; WIN_SIZE];

    let n = input.len();
    let mut pos = 0usize;
    while pos < n {
        if pos + 3 <= n {
            let h = hash3(input[pos], input[pos + 1], input[pos + 2]);
            let mut cand = head[h];
            head[h] = pos;
            prev[pos & WIN_MASK] = cand;

            let mut best_len = 2usize;
            let mut best_dist = 0usize;
            let max_len = (n - pos).min(258);
            let min_pos = pos.saturating_sub(WIN_SIZE);
            let mut steps = 0usize;

            while cand != usize::MAX && cand >= min_pos && steps < max_chain {
                let dist = pos - cand;
                if dist > 0
                    && dist <= WIN_SIZE
                    && input[cand + best_len.min(max_len - 1)]
                        == input[pos + best_len.min(max_len - 1)]
                    && input[cand] == input[pos]
                    && input[cand + 1] == input[pos + 1]
                    && input[cand + 2] == input[pos + 2]
                {
                    let mut l = 3usize;
                    while l < max_len && input[cand + l] == input[pos + l] {
                        l += 1;
                    }
                    if l > best_len {
                        best_len = l;
                        best_dist = dist;
                        if best_len == max_len {
                            break;
                        }
                    }
                }
                let next_cand = prev[cand & WIN_MASK];
                if next_cand >= cand {
                    break;
                }
                cand = next_cand;
                steps += 1;
            }

            if best_len >= 3 {
                bw.write_match(best_len, best_dist);
                let end_insert = (pos + best_len).min(n.saturating_sub(2));
                let mut k = pos + 1;
                while k < end_insert {
                    let hk = hash3(input[k], input[k + 1], input[k + 2]);
                    prev[k & WIN_MASK] = head[hk];
                    head[hk] = k;
                    k += 1;
                }
                pos += best_len;
                continue;
            }
        }
        bw.write_fixed_lit(input[pos] as u16);
        pos += 1;
    }

    bw.write_fixed_lit(256);
    bw.finish()
}

fn deflate_raw_inner(input: &[u8], level: i32) -> Result<Vec<u8>, String> {
    if !(-1..=9).contains(&level) {
        return Err(format!("invalid compression level: {}", level));
    }
    let eff = if level < 0 { 6 } else { level };
    Ok(deflate_raw_vec(input, eff))
}

fn deflate_zlib_inner(input: &[u8], level: i32) -> Result<Vec<u8>, String> {
    if !(-1..=9).contains(&level) {
        return Err(format!("invalid compression level: {}", level));
    }
    let eff = if level < 0 { 6 } else { level };
    let body = deflate_raw_vec(input, eff);
    let flg: u8 = match eff {
        0..=1 => 0x01,
        2..=5 => 0x5E,
        6 => 0x9C,
        _ => 0xDA,
    };
    let adler = adler32_rfc1950(input);
    let mut out = Vec::with_capacity(body.len() + 6);
    out.push(0x78);
    out.push(flg);
    out.extend_from_slice(&body);
    out.extend_from_slice(&adler.to_be_bytes());
    Ok(out)
}

/// Typed error returned by pure-Rust RFC 1950/1951 deflate/inflate operations.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum FlateError {
    Codec(String),
}

impl FlateError {
    pub fn as_str(&self) -> &str {
        match self {
            Self::Codec(s) => s.as_str(),
        }
    }
}

impl std::fmt::Display for FlateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

impl std::error::Error for FlateError {}

impl From<FlateError> for String {
    fn from(e: FlateError) -> Self {
        e.to_string()
    }
}

impl From<String> for FlateError {
    fn from(s: String) -> Self {
        Self::Codec(s)
    }
}

pub fn inflate_raw_bounded(src: &[u8], max_out: usize) -> Result<Vec<u8>, FlateError> {
    inflate_raw_bounded_inner(src, max_out).map_err(FlateError::Codec)
}

pub fn inflate_zlib_bounded(src: &[u8], max_out: usize) -> Result<Vec<u8>, FlateError> {
    inflate_zlib_bounded_inner(src, max_out).map_err(FlateError::Codec)
}

pub fn deflate_raw(src: &[u8], level: i32) -> Result<Vec<u8>, FlateError> {
    deflate_raw_inner(src, level).map_err(FlateError::Codec)
}

pub fn deflate_zlib(src: &[u8], level: i32) -> Result<Vec<u8>, FlateError> {
    deflate_zlib_inner(src, level).map_err(FlateError::Codec)
}
