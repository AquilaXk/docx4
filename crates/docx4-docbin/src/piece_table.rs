// SPDX-License-Identifier: MIT OR Apache-2.0
//! `[MS-DOC]` `Clx` (`Prc` + `Pcdt` `PlcPcd`) fragmented Piece Table decoder, `Prm0`/`Prm1` modifier
//! expansion, compressed ANSI & UTF-16LE surrogate decoding, and CP-to-FC mapper.

use crate::codepage_cjk::decode_codepage_bytes;
use crate::fib::WordFib;

const MAX_PIECE_TABLE_CHARS: usize = 8_388_608;
const MAX_PIECE_COUNT: usize = 262_144;
const MAX_PRC_RECORDS: usize = 65_536;

/// Single `[MS-DOC]` piece descriptor mapping a character-position range to a `WordDocument` offset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PieceDescriptor {
    pub cp_start: u32,
    pub cp_end: u32,
    pub file_offset: u32,
    pub is_compressed_8bit: bool,
    pub prm_grpprl: Vec<u8>,
}

/// Decoded flat character stream with per-character file offsets (`FC`) and piece metadata.
#[derive(Debug, Clone)]
pub struct DecodedCharStream {
    pub chars: Vec<char>,
    pub char_fcs: Vec<u32>,
    pub pieces: Vec<PieceDescriptor>,
}

impl DecodedCharStream {
    /// Extracts text and FC array for `[cp_start, cp_start + cp_len)`.
    pub fn slice_cp_range(&self, cp_start: u32, cp_len: u32) -> (String, Vec<u32>) {
        let s = (cp_start as usize).min(self.chars.len());
        let e = s.saturating_add(cp_len as usize).min(self.chars.len());
        let text: String = self.chars[s..e].iter().collect();
        let fcs = self.char_fcs[s..e].to_vec();
        (text, fcs)
    }

    /// Returns piece-level `prm_grpprl` slices active at the given character position `cp`.
    pub fn prm_grpprl_for_cp(&self, cp: u32) -> Option<&[u8]> {
        let idx = self.pieces.partition_point(|p| p.cp_end <= cp);
        self.pieces
            .get(idx)
            .filter(|p| cp >= p.cp_start && cp < p.cp_end && !p.prm_grpprl.is_empty())
            .map(|p| p.prm_grpprl.as_slice())
    }
}

/// Maps a 7-bit [MS-DOC] 97 `Prm0` inline `isprm` code into its 16-bit [MS-DOC] 97 SPRM opcode.
pub fn prm0_isprm_to_sprm(isprm: u8) -> Option<u16> {
    match isprm {
        0x00 => Some(0x4600),
        0x04 => Some(0x2403),
        0x05 => Some(0x2405),
        0x06 => Some(0x2406),
        0x07 => Some(0x2407),
        0x0C => Some(0x240C),
        0x41 => Some(0x0800),
        0x42 => Some(0x0801),
        0x46 => Some(0x0835),
        0x47 => Some(0x0836),
        0x48 => Some(0x0837),
        0x49 => Some(0x0838),
        0x4A => Some(0x0839),
        0x4B => Some(0x083A),
        0x4C => Some(0x083B),
        0x4D => Some(0x083C),
        0x4E => Some(0x2A3E),
        0x52 => Some(0x2A42),
        0x53 => Some(0x4A43),
        0x58 => Some(0x2A48),
        0x60 => Some(0x0855),
        _ => None,
    }
}

fn expand_prm_grpprl(prm: u16, prc_grpprls: &[Vec<u8>]) -> Vec<u8> {
    if prm == 0 {
        return Vec::new();
    }
    if (prm & 1) != 0 {
        let igrp = (prm >> 1) as usize;
        return prc_grpprls.get(igrp).cloned().unwrap_or_default();
    }
    let isprm = ((prm >> 1) & 0x7F) as u8;
    let val = (prm >> 8) as u8;
    let Some(opcode) = prm0_isprm_to_sprm(isprm) else {
        return Vec::new();
    };
    let spra = (opcode >> 13) & 0x07;
    let mut out = Vec::with_capacity(4);
    out.extend_from_slice(&opcode.to_le_bytes());
    match spra {
        0 | 1 => out.push(val),
        2 | 4 | 5 => out.extend_from_slice(&(val as u16).to_le_bytes()),
        _ => return Vec::new(),
    }
    out
}

fn parse_clx_prc_prefix(clx: &[u8]) -> Result<(Vec<Vec<u8>>, usize), &'static str> {
    let mut prc_grpprls = Vec::new();
    let mut pos = 0usize;
    while pos < clx.len() && clx[pos] == 0x01 {
        if prc_grpprls.len() >= MAX_PRC_RECORDS {
            return Err("Clx Prc record limit exceeded");
        }
        if pos + 3 > clx.len() {
            return Err("truncated Clx Prc");
        }
        let cb_grpprl = i16::from_le_bytes([clx[pos + 1], clx[pos + 2]]).max(0) as usize;
        pos += 3;
        if pos + cb_grpprl > clx.len() {
            return Err("truncated Clx Prc grpprl");
        }
        prc_grpprls.push(clx[pos..pos + cb_grpprl].to_vec());
        pos += cb_grpprl;
    }
    Ok((prc_grpprls, pos))
}

fn decode_compressed_piece_bytes(
    word_doc: &[u8],
    file_offset: u32,
    cp_count: usize,
    default_codepage: u16,
    chars: &mut Vec<char>,
    char_fcs: &mut Vec<u32>,
) -> Result<(), &'static str> {
    let b0 = file_offset as usize;
    let b1 = b0.saturating_add(cp_count).min(word_doc.len());
    if b0 >= b1 {
        return Ok(());
    }
    let cp_to_use = if matches!(default_codepage, 932 | 936 | 949 | 950) {
        1252
    } else {
        default_codepage
    };
    let slice = &word_doc[b0..b1];
    let decoded = decode_codepage_bytes(slice, cp_to_use);
    for (k, ch) in decoded.chars().enumerate() {
        if chars.len() >= MAX_PIECE_TABLE_CHARS {
            return Err("PieceTable total character budget exceeded");
        }
        chars.push(ch);
        char_fcs.push(file_offset.saturating_add(k as u32));
    }
    Ok(())
}

fn decode_utf16_piece_bytes(
    word_doc: &[u8],
    file_offset: u32,
    cp_count: usize,
    chars: &mut Vec<char>,
    char_fcs: &mut Vec<u32>,
) -> Result<(), &'static str> {
    let b0 = file_offset as usize;
    let byte_span = cp_count
        .checked_mul(2)
        .ok_or("PieceTable UTF-16 span overflow")?;
    let b1 = b0.saturating_add(byte_span).min(word_doc.len());
    let mut k = b0;
    while k + 1 < b1 {
        if chars.len() >= MAX_PIECE_TABLE_CHARS {
            return Err("PieceTable total character budget exceeded");
        }
        let hi = u16::from_le_bytes([word_doc[k], word_doc[k + 1]]);
        if (0xD800..=0xDBFF).contains(&hi) && k + 3 < b1 {
            let lo = u16::from_le_bytes([word_doc[k + 2], word_doc[k + 3]]);
            if (0xDC00..=0xDFFF).contains(&lo) {
                let scalar = 0x10000u32 + (((hi as u32 - 0xD800) << 10) | (lo as u32 - 0xDC00));
                chars.push(char::from_u32(scalar).unwrap_or('\u{FFFD}'));
                char_fcs.push(k as u32);
                k += 4;
                continue;
            }
        }
        let ch = if (0xD800..=0xDFFF).contains(&hi) {
            '\u{FFFD}'
        } else {
            char::from_u32(hi as u32).unwrap_or('\u{FFFD}')
        };
        chars.push(ch);
        char_fcs.push(k as u32);
        k += 2;
    }
    Ok(())
}

/// Decodes the `[MS-DOC]` `Clx` piece table (or [MS-DOC] legacy 6/95 contiguous text fallback) with strict bounds.
pub fn decode_clx_piece_table(
    word_doc: &[u8],
    table_stream: &[u8],
    fib: &WordFib,
    default_codepage: u16,
) -> Result<DecodedCharStream, &'static str> {
    if !fib.fc_lcb.clx.is_present() {
        return decode_legacy_contiguous(word_doc, fib, default_codepage);
    }
    let clx_src = if fib.is_word6_or_95() {
        word_doc
    } else {
        table_stream
    };
    let clx = match fib.fc_lcb.clx.slice(clx_src) {
        Some(s) => s,
        None if fib.is_word6_or_95() => {
            return decode_legacy_contiguous(word_doc, fib, default_codepage);
        }
        None => return Err("Clx slice out of bounds"),
    };

    let (prc_grpprls, mut pos) = parse_clx_prc_prefix(clx)?;
    if pos + 5 > clx.len() || clx[pos] != 0x02 {
        return decode_legacy_contiguous(word_doc, fib, default_codepage);
    }
    let lcb_pcd =
        u32::from_le_bytes([clx[pos + 1], clx[pos + 2], clx[pos + 3], clx[pos + 4]]) as usize;
    pos += 5;
    if pos.saturating_add(lcb_pcd) > clx.len() || lcb_pcd < 16 {
        return Err("invalid PlcPcd length");
    }
    let plc = &clx[pos..pos + lcb_pcd];
    if !(lcb_pcd - 4).is_multiple_of(12) {
        return Err("misaligned PlcPcd size");
    }
    let n_pieces = (lcb_pcd - 4) / 12;
    if n_pieces > MAX_PIECE_COUNT {
        return Err("PieceTable piece count limit exceeded");
    }
    let mut cps = Vec::with_capacity(n_pieces + 1);
    for i in 0..=n_pieces {
        let o = i * 4;
        cps.push(u32::from_le_bytes([
            plc[o],
            plc[o + 1],
            plc[o + 2],
            plc[o + 3],
        ]));
    }

    let pcd_base = (n_pieces + 1) * 4;
    let mut pieces = Vec::with_capacity(n_pieces);
    let mut chars = Vec::new();
    let mut char_fcs = Vec::new();

    for i in 0..n_pieces {
        let cp0 = cps[i];
        let cp1 = cps[i + 1];
        if cp1 <= cp0 {
            continue;
        }
        let cp_count = (cp1 - cp0) as usize;
        if chars.len().saturating_add(cp_count) > MAX_PIECE_TABLE_CHARS {
            return Err("PieceTable total character budget exceeded");
        }
        let p_off = pcd_base + i * 8;
        let fc_raw = u32::from_le_bytes([
            plc[p_off + 2],
            plc[p_off + 3],
            plc[p_off + 4],
            plc[p_off + 5],
        ]);
        let prm = u16::from_le_bytes([plc[p_off + 6], plc[p_off + 7]]);
        let is_compressed = fib.is_word6_or_95() || (fc_raw & 0x4000_0000) != 0;
        let file_offset = if fib.is_word6_or_95() {
            fc_raw & 0x3FFF_FFFF
        } else if is_compressed {
            (fc_raw & 0x3FFF_FFFF) / 2
        } else {
            fc_raw & 0x3FFF_FFFF
        };

        let prm_grpprl = expand_prm_grpprl(prm, &prc_grpprls);
        if is_compressed {
            let piece_cp = if fib.is_word6_or_95() {
                default_codepage
            } else {
                1252
            };
            decode_compressed_piece_bytes(
                word_doc,
                file_offset,
                cp_count,
                piece_cp,
                &mut chars,
                &mut char_fcs,
            )?;
        } else {
            decode_utf16_piece_bytes(word_doc, file_offset, cp_count, &mut chars, &mut char_fcs)?;
        }

        pieces.push(PieceDescriptor {
            cp_start: cp0,
            cp_end: cp1,
            file_offset,
            is_compressed_8bit: is_compressed,
            prm_grpprl,
        });
    }

    Ok(DecodedCharStream {
        chars,
        char_fcs,
        pieces,
    })
}

fn decode_legacy_contiguous(
    word_doc: &[u8],
    fib: &WordFib,
    codepage: u16,
) -> Result<DecodedCharStream, &'static str> {
    let start = (fib.base.fc_min_legacy as usize).min(word_doc.len());
    let end = (fib.base.fc_mac_legacy as usize).min(word_doc.len());
    if end <= start {
        return Ok(DecodedCharStream {
            chars: Vec::new(),
            char_fcs: Vec::new(),
            pieces: Vec::new(),
        });
    }
    let span = (end - start).min(MAX_PIECE_TABLE_CHARS);
    let slice = &word_doc[start..start + span];
    let decoded = decode_codepage_bytes(slice, codepage);
    let chars: Vec<char> = decoded.chars().collect();
    let mut char_fcs = Vec::with_capacity(chars.len());
    for i in 0..chars.len() {
        char_fcs.push((start + i) as u32);
    }
    let fc_count = char_fcs.len() as u32;
    Ok(DecodedCharStream {
        chars,
        char_fcs,
        pieces: vec![PieceDescriptor {
            cp_start: 0,
            cp_end: fc_count,
            file_offset: start as u32,
            is_compressed_8bit: true,
            prm_grpprl: Vec::new(),
        }],
    })
}

/// Builds a minimal single-piece UTF-16LE `Clx` `Pcdt` payload covering `[0, cp_len)` at `fc_start`.
pub fn build_single_utf16_clx(cp_len: u32, fc_start: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity(21);
    out.push(0x02);
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&cp_len.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&fc_start.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}
