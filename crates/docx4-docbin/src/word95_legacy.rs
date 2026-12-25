// SPDX-License-Identifier: MIT OR Apache-2.0
//! [MS-DOC] legacy 6.0/95 (`nFib < 0x00C1`, `wIdent` `0xA5DC`/`0xA697`/`0xA699`) legacy decoder:
//! full 8-bit SPRM catalog & operand length table, `BRC10` 2-byte border converter,
//! `TDefTable10` cell descriptor parser, and [MS-DOC] legacy 95 `DOP` / `SEPX` extractor.

use crate::fib::WordFib;
use crate::sprm_extended::{brc_type_to_wml, ico_color_hex, DocBorder, DocTableCellProps};

/// Decoded [MS-DOC] legacy 6.0/95 8-bit SPRM instruction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Word95Sprm<'a> {
    pub opcode: u8,
    pub operand: &'a [u8],
}

/// Summary of [MS-DOC] legacy 6.0/95 Document Properties (`DOP`, 84 bytes).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Word95DopDetails {
    pub facing_pages: bool,
    pub widow_control: bool,
    pub footnote_position: u8,
    pub footnote_restart: u8,
    pub endnote_position: u8,
    pub auto_hyphenate: bool,
    pub track_revisions: bool,
    pub default_tab_twip: u16,
    pub revision_count: u32,
    pub word_count: u32,
    pub char_count: u32,
    pub page_count: u16,
    pub para_count: u32,
}

impl Default for Word95DopDetails {
    fn default() -> Self {
        Self {
            facing_pages: false,
            widow_control: true,
            footnote_position: 1,
            footnote_restart: 0,
            endnote_position: 3,
            auto_hyphenate: false,
            track_revisions: false,
            default_tab_twip: 720,
            revision_count: 0,
            word_count: 0,
            char_count: 0,
            page_count: 1,
            para_count: 0,
        }
    }
}

/// Diagnostic summary of a [MS-DOC] legacy 6.0/95 document header and legacy structures.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Word95Diagnostic {
    pub w_ident: u16,
    pub n_fib: u16,
    pub is_mac: bool,
    pub is_far_east: bool,
    pub is_complex: bool,
    pub ccp_text: u32,
    pub has_clx: bool,
    pub dop: Word95DopDetails,
}

/// Fixed operand byte size (or `None` for variable-length) of a [MS-DOC] legacy 6/95 8-bit SPRM opcode.
pub(crate) fn word95_sprm_fixed_len(op8: u8) -> Option<usize> {
    match op8 {
        2 | 12 | 15 | 16 | 17 | 21 | 22 | 29 | 38 | 39 | 40 | 41 | 42 | 43 | 46 | 47 => Some(2),
        3 | 4 | 5 | 6 | 7 | 8 | 9 | 10 | 11 | 13 | 14 | 18 | 19 | 24 | 25 | 26 | 27 | 28 | 30
        | 31 => Some(1),
        20 | 37 | 44 | 45 => Some(4),
        23 => None,
        60 | 61 | 62 | 63 | 64 | 65 | 66 | 67 | 75 | 82 | 85 | 86 | 87 | 88 | 89 | 90 | 91 | 92 => {
            Some(1)
        }
        68 | 70 | 74 => Some(4),
        69 | 71 | 72 | 73 | 80 | 81 | 93 | 96 | 97 | 99 | 100 | 101 | 105 | 106 | 107 | 108 => {
            Some(2)
        }
        94 | 95 | 98 | 102 | 104 | 110 | 111 | 112 | 113 | 117 | 118 => Some(1),
        103 | 109 => Some(4),
        131 | 132 | 133 | 134 | 135 | 136 | 137 | 138 | 139 | 140 | 141 | 142 | 143 | 146 | 147
        | 148 | 149 | 150 | 151 | 152 | 153 | 154 | 158 | 159 | 160 | 162 => Some(1),
        144 | 145 | 155 | 156 | 157 | 161 | 163 | 164 | 165 | 166 | 167 | 168 | 169 | 170 | 171 => {
            Some(2)
        }
        182 | 183 | 184 | 189 => Some(2),
        185 | 186 => Some(1),
        187 | 188 | 190 | 191 | 192 | 193 | 194 | 195 | 196 | 197 | 198 | 199 | 200 => None,
        _ => None,
    }
}

/// Parses a [MS-DOC] legacy 6.0/95 8-bit `grpprl` byte stream into typed `Word95Sprm` instructions.
pub fn parse_word95_grpprl(grp95: &[u8]) -> Vec<Word95Sprm<'_>> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos < grp95.len() {
        let op = grp95[pos];
        pos += 1;
        let len = if let Some(fixed) = word95_sprm_fixed_len(op) {
            fixed
        } else if op == 190 {
            if pos + 2 > grp95.len() {
                break;
            }
            let cb = u16::from_le_bytes([grp95[pos], grp95[pos + 1]]) as usize;
            pos += 2;
            cb.saturating_sub(1)
        } else if matches!(op, 23 | 187 | 188 | 191..=200) {
            if pos >= grp95.len() {
                break;
            }
            let cb = grp95[pos] as usize;
            pos += 1;
            cb
        } else {
            break;
        };
        if pos + len > grp95.len() {
            break;
        }
        out.push(Word95Sprm {
            opcode: op,
            operand: &grp95[pos..pos + len],
        });
        pos += len;
    }
    out
}

/// Decodes a [MS-DOC] legacy 6.0/95 2-byte `BRC10` border into a canonical `DocBorder`.
pub fn parse_brc10(buf: &[u8]) -> Option<DocBorder> {
    if buf.len() < 2 {
        return None;
    }
    let raw = u16::from_le_bytes([buf[0], buf[1]]);
    if raw == 0 || raw == 0xFFFF {
        return Some(DocBorder {
            style: "none",
            ..DocBorder::default()
        });
    }
    let dxp_line2_width = (raw & 0x0007) as u8;
    let dxp_space_between = ((raw >> 3) & 0x0007) as u8;
    let dxp_line1_width = ((raw >> 6) & 0x0007) as u8;
    let dxp_space = ((raw >> 9) & 0x001F) as u8;
    let f_shadow = ((raw >> 14) & 1) != 0;
    let brc_type = if dxp_line1_width > 0 && dxp_line2_width > 0 {
        3
    } else if dxp_line1_width == 6 {
        6
    } else if dxp_line1_width == 7 {
        7
    } else if dxp_line1_width > 0 {
        1
    } else {
        0
    };
    let width_eighth_pt = dxp_line1_width
        .max(dxp_line2_width)
        .saturating_mul(4)
        .max(if brc_type != 0 { 4 } else { 0 });
    Some(DocBorder {
        style: brc_type_to_wml(brc_type),
        width_eighth_pt,
        color_hex: ico_color_hex(1),
        space_pt: dxp_space.max(dxp_space_between),
        shadow: f_shadow,
        frame: false,
    })
}

/// Parses a [MS-DOC] legacy 6.0/95 `sprmTDefTable10` (`op8 = 190`) operand with 10-byte `TC10` entries.
pub fn parse_tdef_table10_cells(op: &[u8]) -> Vec<DocTableCellProps> {
    if op.is_empty() {
        return Vec::new();
    }
    let itc_mac = (op[0] as usize).min(64);
    let edges_len = (itc_mac + 1) * 2;
    if op.len() < 1 + edges_len {
        return Vec::new();
    }
    let mut edges = Vec::with_capacity(itc_mac + 1);
    for i in 0..=itc_mac {
        edges.push(i16::from_le_bytes([op[1 + i * 2], op[2 + i * 2]]) as i32);
    }
    let tc_base = 1 + edges_len;
    let mut cells = Vec::with_capacity(itc_mac);
    for i in 0..itc_mac {
        let width_twip = (edges[i + 1] - edges[i]).max(120);
        let mut cell = DocTableCellProps {
            width_twip,
            v_align: "top",
            ..DocTableCellProps::default()
        };
        let off = tc_base + i * 10;
        if off + 10 <= op.len() {
            let flags = u16::from_le_bytes([op[off], op[off + 1]]);
            cell.h_merge_first = (flags & 0x0001) != 0;
            cell.h_merge_cont = (flags & 0x0002) != 0;
            cell.borders.top = parse_brc10(&op[off + 2..off + 4]).filter(|b| b.style != "none");
            cell.borders.left = parse_brc10(&op[off + 4..off + 6]).filter(|b| b.style != "none");
            cell.borders.bottom = parse_brc10(&op[off + 6..off + 8]).filter(|b| b.style != "none");
            cell.borders.right = parse_brc10(&op[off + 8..off + 10]).filter(|b| b.style != "none");
        }
        cells.push(cell);
    }
    cells
}

/// Parses an 84-byte [MS-DOC] legacy 6.0/95 `DOP` record into `Word95DopDetails`.
pub fn parse_word95_dop_details(dop: &[u8]) -> Word95DopDetails {
    let mut out = Word95DopDetails::default();
    if dop.len() < 12 {
        return out;
    }
    let w0 = u16::from_le_bytes([dop[0], dop[1]]);
    out.facing_pages = (w0 & 0x0001) != 0;
    out.widow_control = (w0 & 0x0002) != 0;
    out.footnote_position = ((w0 >> 5) & 0x0003) as u8;
    let w2 = u16::from_le_bytes([dop[2], dop[3]]);
    out.footnote_restart = (w2 & 0x0003) as u8;
    let w4 = u16::from_le_bytes([dop[4], dop[5]]);
    out.auto_hyphenate = (w4 & 0x0001) != 0;
    let w6 = u16::from_le_bytes([dop[6], dop[7]]);
    out.track_revisions = (w6 & 0x0008) != 0;
    let tab_w = u16::from_le_bytes([dop[10], dop[11]]);
    if tab_w >= 20 {
        out.default_tab_twip = tab_w;
    }
    if dop.len() >= 54 {
        out.endnote_position = dop[52] & 0x03;
    }
    if dop.len() >= 84 {
        out.revision_count = u32::from_le_bytes([dop[56], dop[57], dop[58], dop[59]]);
        out.word_count = u32::from_le_bytes([dop[68], dop[69], dop[70], dop[71]]);
        out.char_count = u32::from_le_bytes([dop[72], dop[73], dop[74], dop[75]]);
        out.page_count = u16::from_le_bytes([dop[76], dop[77]]);
        out.para_count = u32::from_le_bytes([dop[80], dop[81], dop[82], dop[83]]);
    }
    out
}

/// Produces a diagnostic snapshot of a [MS-DOC] legacy 6.0/95 FIB and its embedded `DOP`.
pub fn diagnose_word95_document(word_doc: &[u8], fib: &WordFib) -> Word95Diagnostic {
    let dop = fib
        .fc_lcb
        .dop
        .slice(word_doc)
        .map(parse_word95_dop_details)
        .unwrap_or_default();
    Word95Diagnostic {
        w_ident: fib.base.w_ident,
        n_fib: fib.base.n_fib,
        is_mac: fib.base.is_mac,
        is_far_east: fib.base.is_far_east,
        is_complex: fib.base.is_complex_fast_saved,
        ccp_text: fib.cp_counts.ccp_text,
        has_clx: fib.fc_lcb.clx.is_present(),
        dop,
    }
}

/// Maps a [MS-DOC] legacy 6.0/95 `lid` + `is_mac` flag to a Windows/Mac codepage identifier.
pub fn resolve_word95_codepage(lid: u16, is_mac: bool, is_far_east: bool) -> u16 {
    if is_far_east {
        return match lid {
            0x0411 => 932,
            0x0412 => 949,
            0x0804 => 936,
            0x0404 => 950,
            _ => 1252,
        };
    }
    if is_mac {
        return 1252;
    }
    match lid & 0x03FF {
        0x0019 | 0x0022 | 0x0002 => 1251,
        0x0015 | 0x0005 | 0x000E | 0x0018 => 1250,
        0x0008 => 1253,
        0x001F => 1254,
        0x000D => 1255,
        0x0001 => 1256,
        0x0025..=0x0027 => 1257,
        0x002A => 1258,
        0x001E => 874,
        _ => 1252,
    }
}
