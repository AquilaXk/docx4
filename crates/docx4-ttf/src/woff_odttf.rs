// SPDX-License-Identifier: MIT OR Apache-2.0
//! Clean-room `#![forbid(unsafe_code)]` RFC 1950/1951 inflate decoder, WOFF 1.0 (`wOFF`) SFNT unpacker/packer,
//! and ECMA-376 Section 17.8.1 `.odttf` embedded GUID-XOR font de-obfuscator.

use crate::gsub::{r_u16, r_u32};

/// Error returned when decoding WOFF 1.0, `.odttf` embedded fonts, or raw deflate streams.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum WebFontError {
    InvalidFormat(String),
}

impl std::fmt::Display for WebFontError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidFormat(msg) => write!(f, "{}", msg),
        }
    }
}

impl std::error::Error for WebFontError {}

impl From<WebFontError> for String {
    fn from(e: WebFontError) -> Self {
        e.to_string()
    }
}

impl From<String> for WebFontError {
    fn from(s: String) -> Self {
        Self::InvalidFormat(s)
    }
}

impl From<&str> for WebFontError {
    fn from(s: &str) -> Self {
        Self::InvalidFormat(s.to_string())
    }
}

pub fn parse_odttf_guid_key(guid_str: &str) -> Result<[u8; 16], WebFontError> {
    let hex_only: Vec<u8> = guid_str.bytes().filter(|b| b.is_ascii_hexdigit()).collect();
    if hex_only.len() != 32 {
        return Err(WebFontError::from(
            "ODTTF fontKey GUID must contain 32 hex digits",
        ));
    }
    let mut key = [0u8; 16];
    for i in 0..16 {
        let s = std::str::from_utf8(&hex_only[i * 2..i * 2 + 2])
            .map_err(|_| WebFontError::from("invalid GUID ASCII"))?;
        key[15 - i] = u8::from_str_radix(s, 16).map_err(|_| WebFontError::from("bad GUID hex"))?;
    }
    Ok(key)
}

pub fn xor_odttf_font_bytes(odttf_or_sfnt: &[u8], guid_str: &str) -> Result<Vec<u8>, WebFontError> {
    if odttf_or_sfnt.len() < 32 {
        return Err(WebFontError::from("ODTTF buffer shorter than 32 bytes"));
    }
    let key = parse_odttf_guid_key(guid_str)?;
    let mut out = odttf_or_sfnt.to_vec();
    for i in 0..16 {
        out[i] ^= key[i];
        out[i + 16] ^= key[i];
    }
    Ok(out)
}

pub fn decode_woff1_to_sfnt(woff: &[u8]) -> Result<Vec<u8>, WebFontError> {
    decode_woff1_to_sfnt_inner(woff).map_err(WebFontError::InvalidFormat)
}

fn decode_woff1_to_sfnt_inner(woff: &[u8]) -> Result<Vec<u8>, String> {
    if woff.len() < 44 || &woff[0..4] != b"wOFF" {
        return Err(String::from("invalid WOFF 1.0 magic signature"));
    }
    let flavor = [woff[4], woff[5], woff[6], woff[7]];
    let num_tables = r_u16(woff, 12).ok_or_else(|| String::from("truncated WOFF header"))? as usize;
    if num_tables == 0 || 44 + num_tables * 20 > woff.len() {
        return Err(String::from("invalid WOFF table directory"));
    }

    let mut decoded_tables: Vec<([u8; 4], Vec<u8>, u32)> = Vec::with_capacity(num_tables);
    for i in 0..num_tables {
        let rec = 44 + i * 20;
        let tag = [woff[rec], woff[rec + 1], woff[rec + 2], woff[rec + 3]];
        let off =
            r_u32(woff, rec + 4).ok_or_else(|| String::from("WOFF record truncated"))? as usize;
        let comp_len =
            r_u32(woff, rec + 8).ok_or_else(|| String::from("WOFF record truncated"))? as usize;
        let orig_len =
            r_u32(woff, rec + 12).ok_or_else(|| String::from("WOFF record truncated"))? as usize;
        let orig_csum =
            r_u32(woff, rec + 16).ok_or_else(|| String::from("WOFF record truncated"))?;

        if orig_len > 64 * 1024 * 1024
            || off
                .checked_add(comp_len)
                .map(|e| e > woff.len())
                .unwrap_or(true)
        {
            return Err(String::from("WOFF table exceeds bounds"));
        }
        let slice = &woff[off..off + comp_len];
        let raw_tbl = if comp_len == orig_len {
            slice.to_vec()
        } else {
            let inflated = pure_inflate_zlib_inner(slice, orig_len)?;
            if inflated.len() != orig_len {
                return Err(String::from("WOFF inflated table length mismatch"));
            }
            inflated
        };
        decoded_tables.push((tag, raw_tbl, orig_csum));
    }

    let nt = num_tables as u16;
    let mut max_p2 = 1u16;
    let mut sel = 0u16;
    while max_p2 * 2 <= nt {
        max_p2 *= 2;
        sel += 1;
    }
    let search_range = max_p2 * 16;
    let range_shift = nt * 16 - search_range;

    let mut cur_off = 12 + num_tables * 16;
    let mut out = Vec::with_capacity(
        cur_off
            + decoded_tables
                .iter()
                .map(|t| (t.1.len() + 3) & !3)
                .sum::<usize>(),
    );
    out.extend_from_slice(&flavor);
    out.extend_from_slice(&nt.to_be_bytes());
    out.extend_from_slice(&search_range.to_be_bytes());
    out.extend_from_slice(&sel.to_be_bytes());
    out.extend_from_slice(&range_shift.to_be_bytes());

    for (tag, data, csum) in &decoded_tables {
        out.extend_from_slice(tag);
        out.extend_from_slice(&csum.to_be_bytes());
        out.extend_from_slice(&(cur_off as u32).to_be_bytes());
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        cur_off += (data.len() + 3) & !3;
    }
    for (_, data, _) in &decoded_tables {
        out.extend_from_slice(data);
        while out.len() % 4 != 0 {
            out.push(0);
        }
    }
    Ok(out)
}

pub fn encode_sfnt_to_woff1_uncompressed(sfnt: &[u8]) -> Result<Vec<u8>, WebFontError> {
    encode_sfnt_to_woff1_uncompressed_inner(sfnt).map_err(WebFontError::InvalidFormat)
}

fn encode_sfnt_to_woff1_uncompressed_inner(sfnt: &[u8]) -> Result<Vec<u8>, String> {
    if sfnt.len() < 12 {
        return Err(String::from("SFNT too short for WOFF1 encoding"));
    }
    let flavor = [sfnt[0], sfnt[1], sfnt[2], sfnt[3]];
    let num_tables = r_u16(sfnt, 4).ok_or_else(|| String::from("SFNT header truncated"))? as usize;
    if 12 + num_tables * 16 > sfnt.len() {
        return Err(String::from("SFNT table directory truncated"));
    }

    let mut entries: Vec<([u8; 4], &[u8], u32)> = Vec::with_capacity(num_tables);
    for i in 0..num_tables {
        let rec = 12 + i * 16;
        let tag = [sfnt[rec], sfnt[rec + 1], sfnt[rec + 2], sfnt[rec + 3]];
        let csum = r_u32(sfnt, rec + 4).ok_or_else(|| String::from("SFNT directory truncated"))?;
        let off =
            r_u32(sfnt, rec + 8).ok_or_else(|| String::from("SFNT directory truncated"))? as usize;
        let len =
            r_u32(sfnt, rec + 12).ok_or_else(|| String::from("SFNT directory truncated"))? as usize;
        if off.checked_add(len).map(|e| e > sfnt.len()).unwrap_or(true) {
            return Err(String::from("SFNT table slice out of bounds"));
        }
        entries.push((tag, &sfnt[off..off + len], csum));
    }

    let mut woff_data_off = 44 + num_tables * 20;
    let total_sfnt_size =
        12 + num_tables * 16 + entries.iter().map(|e| (e.1.len() + 3) & !3).sum::<usize>();
    let mut dir_records = Vec::with_capacity(num_tables);
    for (tag, slice, csum) in &entries {
        dir_records.push((*tag, woff_data_off as u32, slice.len() as u32, *csum));
        woff_data_off += (slice.len() + 3) & !3;
    }

    let mut out = Vec::with_capacity(woff_data_off);
    out.extend_from_slice(b"wOFF");
    out.extend_from_slice(&flavor);
    out.extend_from_slice(&(woff_data_off as u32).to_be_bytes());
    out.extend_from_slice(&(num_tables as u16).to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&(total_sfnt_size as u32).to_be_bytes());
    out.extend_from_slice(&1u16.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&[0u8; 20]);

    for (tag, off, len, csum) in dir_records {
        out.extend_from_slice(&tag);
        out.extend_from_slice(&off.to_be_bytes());
        out.extend_from_slice(&len.to_be_bytes());
        out.extend_from_slice(&len.to_be_bytes());
        out.extend_from_slice(&csum.to_be_bytes());
    }
    for (_, slice, _) in &entries {
        out.extend_from_slice(slice);
        while out.len() % 4 != 0 {
            out.push(0);
        }
    }
    Ok(out)
}

pub fn pure_inflate_zlib(zlib_bytes: &[u8], max_out: usize) -> Result<Vec<u8>, WebFontError> {
    pure_inflate_zlib_inner(zlib_bytes, max_out).map_err(WebFontError::InvalidFormat)
}

fn pure_inflate_zlib_inner(zlib_bytes: &[u8], max_out: usize) -> Result<Vec<u8>, String> {
    if zlib_bytes.len() < 6 {
        return Err(String::from("zlib stream shorter than 6 bytes"));
    }
    let cmf = zlib_bytes[0];
    let flg = zlib_bytes[1];
    if (cmf & 0x0F) != 8 || !((cmf as u16) * 256 + (flg as u16)).is_multiple_of(31) {
        return Err(String::from("invalid RFC 1950 zlib header"));
    }
    let start = if (flg & 0x20) != 0 { 6 } else { 2 };
    let end = zlib_bytes.len().saturating_sub(4);
    if start > end {
        return Err(String::from("truncated zlib body"));
    }
    pure_inflate_raw_inner(&zlib_bytes[start..end], max_out)
}

pub fn pure_inflate_raw(deflate: &[u8], max_out: usize) -> Result<Vec<u8>, WebFontError> {
    pure_inflate_raw_inner(deflate, max_out).map_err(WebFontError::InvalidFormat)
}

fn pure_inflate_raw_inner(deflate: &[u8], max_out: usize) -> Result<Vec<u8>, String> {
    struct BitStream<'a> {
        data: &'a [u8],
        byte_pos: usize,
        bit_buf: u64,
        bit_cnt: u8,
    }

    impl<'a> BitStream<'a> {
        fn fill(&mut self) {
            while self.bit_cnt <= 56 && self.byte_pos < self.data.len() {
                self.bit_buf |= (self.data[self.byte_pos] as u64) << self.bit_cnt;
                self.byte_pos += 1;
                self.bit_cnt += 8;
            }
        }

        fn read_bits(&mut self, n: u8) -> Result<u32, String> {
            if n == 0 {
                return Ok(0);
            }
            self.fill();
            if self.bit_cnt < n {
                return Err(String::from("unexpected EOF in DEFLATE bit stream"));
            }
            let mask = (1u64 << n) - 1;
            let val = (self.bit_buf & mask) as u32;
            self.bit_buf >>= n;
            self.bit_cnt -= n;
            Ok(val)
        }

        fn align_byte(&mut self) {
            let rem = self.bit_cnt & 7;
            self.bit_buf >>= rem;
            self.bit_cnt -= rem;
        }
    }

    struct HuffTree {
        counts: [u16; 16],
        symbols: Vec<u16>,
    }

    impl HuffTree {
        fn build(lengths: &[u8]) -> Result<Self, String> {
            let mut counts = [0u16; 16];
            for &l in lengths {
                if l > 15 {
                    return Err(String::from("Huffman code length > 15"));
                }
                if l > 0 {
                    counts[l as usize] += 1;
                }
            }
            let mut offs = [0u16; 16];
            let mut total = 0u16;
            for bits in 1..=15 {
                offs[bits] = total;
                total = total.saturating_add(counts[bits]);
            }
            let mut symbols = vec![0u16; total as usize];
            for (sym, &l) in lengths.iter().enumerate() {
                if l > 0 {
                    let pos = offs[l as usize] as usize;
                    symbols[pos] = sym as u16;
                    offs[l as usize] += 1;
                }
            }
            Ok(Self { counts, symbols })
        }

        fn decode(&self, bs: &mut BitStream<'_>) -> Result<u16, String> {
            let mut code: i32 = 0;
            let mut first: i32 = 0;
            let mut index: usize = 0;
            for len in 1..=15 {
                code |= bs.read_bits(1)? as i32;
                let cnt = self.counts[len] as i32;
                if code - cnt < first {
                    return self
                        .symbols
                        .get(index + ((code - first) as usize))
                        .copied()
                        .ok_or_else(|| String::from("Huffman symbol out of range"));
                }
                index += cnt as usize;
                first = (first + cnt) << 1;
                code <<= 1;
            }
            Err(String::from("invalid Huffman code in DEFLATE block"))
        }
    }

    const LEN_BASE: [u16; 29] = [
        3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115,
        131, 163, 195, 227, 258,
    ];
    const LEN_EXTRA: [u8; 29] = [
        0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
    ];
    const DIST_BASE: [u16; 30] = [
        1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
        2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
    ];
    const DIST_EXTRA: [u8; 30] = [
        0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12,
        13, 13,
    ];
    const CL_ORDER: [usize; 19] = [
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ];

    let mut bs = BitStream {
        data: deflate,
        byte_pos: 0,
        bit_buf: 0,
        bit_cnt: 0,
    };
    let mut out = Vec::new();

    loop {
        let bfinal = bs.read_bits(1)?;
        let btype = bs.read_bits(2)?;
        match btype {
            0 => {
                bs.align_byte();
                let len = bs.read_bits(16)? as usize;
                let nlen = bs.read_bits(16)? as usize;
                if (len ^ 0xFFFF) != nlen {
                    return Err(String::from("stored DEFLATE block LEN/NLEN mismatch"));
                }
                if out.len().saturating_add(len) > max_out {
                    return Err(String::from("DEFLATE output exceeds max_out"));
                }
                for _ in 0..len {
                    out.push(bs.read_bits(8)? as u8);
                }
            }
            1 | 2 => {
                let (lit_tree, dist_tree) = if btype == 1 {
                    let mut ll = vec![0u8; 288];
                    for v in &mut ll[0..=143] {
                        *v = 8;
                    }
                    for v in &mut ll[144..=255] {
                        *v = 9;
                    }
                    for v in &mut ll[256..=279] {
                        *v = 7;
                    }
                    for v in &mut ll[280..=287] {
                        *v = 8;
                    }
                    let dl = vec![5u8; 32];
                    (HuffTree::build(&ll)?, HuffTree::build(&dl)?)
                } else {
                    let hlit = (bs.read_bits(5)? as usize) + 257;
                    let hdist = (bs.read_bits(5)? as usize) + 1;
                    let hclen = (bs.read_bits(4)? as usize) + 4;
                    let mut cl_lens = [0u8; 19];
                    for i in 0..hclen {
                        cl_lens[CL_ORDER[i]] = bs.read_bits(3)? as u8;
                    }
                    let cl_tree = HuffTree::build(&cl_lens)?;
                    let mut combined = Vec::with_capacity(hlit + hdist);
                    while combined.len() < hlit + hdist {
                        let sym = cl_tree.decode(&mut bs)?;
                        match sym {
                            0..=15 => combined.push(sym as u8),
                            16 => {
                                let prev =
                                    *combined.last().ok_or_else(|| String::from("bad CL 16"))?;
                                let rep = (bs.read_bits(2)? as usize) + 3;
                                combined.resize(combined.len().saturating_add(rep), prev);
                            }
                            17 => {
                                let rep = (bs.read_bits(3)? as usize) + 3;
                                combined.resize(combined.len().saturating_add(rep), 0);
                            }
                            18 => {
                                let rep = (bs.read_bits(7)? as usize) + 11;
                                combined.resize(combined.len().saturating_add(rep), 0);
                            }
                            _ => return Err(String::from("invalid CL symbol")),
                        }
                    }
                    combined.truncate(hlit + hdist);
                    (
                        HuffTree::build(&combined[..hlit])?,
                        HuffTree::build(&combined[hlit..])?,
                    )
                };

                loop {
                    let sym = lit_tree.decode(&mut bs)?;
                    if sym < 256 {
                        if out.len() >= max_out {
                            return Err(String::from("DEFLATE output exceeds max_out"));
                        }
                        out.push(sym as u8);
                    } else if sym == 256 {
                        break;
                    } else {
                        let l_idx = (sym as usize) - 257;
                        if l_idx >= LEN_BASE.len() {
                            return Err(String::from("invalid length symbol"));
                        }
                        let copy_len =
                            (LEN_BASE[l_idx] as usize) + (bs.read_bits(LEN_EXTRA[l_idx])? as usize);
                        let d_sym = dist_tree.decode(&mut bs)? as usize;
                        if d_sym >= DIST_BASE.len() {
                            return Err(String::from("invalid distance symbol"));
                        }
                        let dist = (DIST_BASE[d_sym] as usize)
                            + (bs.read_bits(DIST_EXTRA[d_sym])? as usize);
                        if dist == 0 || dist > out.len() {
                            return Err(String::from("LZ77 distance out of history window"));
                        }
                        if out.len().saturating_add(copy_len) > max_out {
                            return Err(String::from("DEFLATE output exceeds max_out"));
                        }
                        for _ in 0..copy_len {
                            let b = out[out.len() - dist];
                            out.push(b);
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
