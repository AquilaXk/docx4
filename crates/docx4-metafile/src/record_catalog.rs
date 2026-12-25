// SPDX-License-Identifier: MIT OR Apache-2.0
//! Symbolic record opcode catalog and low-level binary stream inspector for `[MS-EMF]` and `[MS-WMF]`.

use crate::{sniff_metafile_format, MetafileError, MetafileFormat};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetafileRecordDiag {
    pub index: usize,
    pub byte_offset: usize,
    pub byte_len: usize,
    pub opcode: u32,
    pub opcode_name: &'static str,
}

pub fn emr_opcode_name(op: u32) -> &'static str {
    match op {
        1 => "EMR_HEADER",
        2 => "EMR_POLYBEZIER",
        3 => "EMR_POLYGON",
        4 => "EMR_POLYLINE",
        5 => "EMR_POLYBEZIERTO",
        6 => "EMR_POLYLINETO",
        7 => "EMR_POLYPOLYLINE",
        8 => "EMR_POLYPOLYGON",
        9 => "EMR_SETWINDOWEXTEX",
        10 => "EMR_SETWINDOWORGEX",
        11 => "EMR_SETVIEWPORTEXTEX",
        12 => "EMR_SETVIEWPORTORGEX",
        13 => "EMR_SETBRUSHORGEX",
        14 => "EMR_EOF",
        15 => "EMR_SETPIXELV",
        16 => "EMR_SETMAPPERFLAGS",
        17 => "EMR_SETMAPMODE",
        18 => "EMR_SETBKMODE",
        19 => "EMR_SETPOLYFILLMODE",
        20 => "EMR_SETROP2",
        21 => "EMR_SETSTRETCHBLTMODE",
        22 => "EMR_SETTEXTALIGN",
        23 => "EMR_SETCOLORADJUSTMENT",
        24 => "EMR_SETTEXTCOLOR",
        25 => "EMR_SETBKCOLOR",
        26 => "EMR_OFFSETCLIPRGN",
        27 => "EMR_MOVETOEX",
        28 => "EMR_SETMETARGN",
        29 => "EMR_EXCLUDECLIPRECT",
        30 => "EMR_INTERSECTCLIPRECT",
        31 => "EMR_SCALEVIEWPORTEXTEX",
        32 => "EMR_SCALEWINDOWEXTEX",
        33 => "EMR_SAVEDC",
        34 => "EMR_RESTOREDC",
        35 => "EMR_SETWORLDTRANSFORM",
        36 => "EMR_MODIFYWORLDTRANSFORM",
        37 => "EMR_SELECTOBJECT",
        38 => "EMR_CREATEPEN",
        39 => "EMR_CREATEBRUSHINDIRECT",
        40 => "EMR_DELETEOBJECT",
        41 => "EMR_ANGLEARC",
        42 => "EMR_ELLIPSE",
        43 => "EMR_RECTANGLE",
        44 => "EMR_ROUNDRECT",
        45 => "EMR_ARC",
        46 => "EMR_CHORD",
        47 => "EMR_PIE",
        48 => "EMR_SELECTPALETTE",
        49 => "EMR_CREATEPALETTE",
        50 => "EMR_SETPALETTEENTRIES",
        51 => "EMR_RESIZEPALETTE",
        52 => "EMR_REALIZEPALETTE",
        53 => "EMR_EXTFLOODFILL",
        54 => "EMR_LINETO",
        55 => "EMR_ARCTO",
        56 => "EMR_POLYDRAW",
        57 => "EMR_SETARCDIRECTION",
        58 => "EMR_SETMITERLIMIT",
        59 => "EMR_BEGINPATH",
        60 => "EMR_ENDPATH",
        61 => "EMR_CLOSEFIGURE",
        62 => "EMR_FILLPATH",
        63 => "EMR_STROKEANDFILLPATH",
        64 => "EMR_STROKEPATH",
        65 => "EMR_FLATTENPATH",
        66 => "EMR_WIDENPATH",
        67 => "EMR_SELECTCLIPPATH",
        68 => "EMR_ABORTPATH",
        70 => "EMR_COMMENT",
        71 => "EMR_FILLRGN",
        72 => "EMR_FRAMERGN",
        73 => "EMR_INVERTRGN",
        74 => "EMR_PAINTRGN",
        75 => "EMR_EXTSELECTCLIPRGN",
        76 => "EMR_BITBLT",
        77 => "EMR_STRETCHBLT",
        78 => "EMR_MASKBLT",
        79 => "EMR_PLGBLT",
        80 => "EMR_SETDIBITSTODEVICE",
        81 => "EMR_STRETCHDIBITS",
        82 => "EMR_EXTCREATEFONTINDIRECTW",
        83 => "EMR_EXTTEXTOUTA",
        84 => "EMR_EXTTEXTOUTW",
        85 => "EMR_POLYBEZIER16",
        86 => "EMR_POLYGON16",
        87 => "EMR_POLYLINE16",
        88 => "EMR_POLYBEZIERTO16",
        89 => "EMR_POLYLINETO16",
        90 => "EMR_POLYPOLYLINE16",
        91 => "EMR_POLYPOLYGON16",
        92 => "EMR_POLYDRAW16",
        93 => "EMR_CREATEMONOBRUSH",
        94 => "EMR_CREATEDIBPATTERNBRUSHPT",
        95 => "EMR_EXTCREATEPEN",
        96 => "EMR_POLYTEXTOUTA",
        97 => "EMR_POLYTEXTOUTW",
        98 => "EMR_SETICMMODE",
        99 => "EMR_CREATECOLORSPACE",
        100 => "EMR_SETCOLORSPACE",
        101 => "EMR_DELETECOLORSPACE",
        114 => "EMR_ALPHABLEND",
        115 => "EMR_SETLAYOUT",
        116 => "EMR_TRANSPARENTBLT",
        118 => "EMR_GRADIENTFILL",
        121 => "EMR_COLORMATCHTOTARGETW",
        122 => "EMR_CREATECOLORSPACEW",
        _ => "EMR_UNKNOWN",
    }
}

pub fn wmf_opcode_name(op: u16) -> &'static str {
    match op {
        0x0000 => "META_EOF",
        0x001E => "META_SAVEDC",
        0x0035 => "META_REALIZEPALETTE",
        0x0037 => "META_SETPALENTRIES",
        0x00F7 => "META_CREATEPALETTE",
        0x0102 => "META_SETBKMODE",
        0x0103 => "META_SETMAPMODE",
        0x0104 => "META_SETROP2",
        0x0105 => "META_SETRELABS",
        0x0106 => "META_SETPOLYFILLMODE",
        0x0107 => "META_SETSTRETCHBLTMODE",
        0x0108 => "META_SETTEXTCHAREXTRA",
        0x0127 => "META_RESTOREDC",
        0x012A => "META_INVERTREGION",
        0x012B => "META_PAINTREGION",
        0x012C => "META_SELECTCLIPREGION",
        0x012D => "META_SELECTOBJECT",
        0x012E => "META_SETTEXTALIGN",
        0x0139 => "META_RESIZEPALETTE",
        0x0142 => "META_DIBCREATEPATTERNBRUSH",
        0x0149 => "META_SETLAYOUT",
        0x01F0 => "META_DELETEOBJECT",
        0x01F9 => "META_CREATEPATTERNBRUSH",
        0x0201 => "META_SETBKCOLOR",
        0x0209 => "META_SETTEXTCOLOR",
        0x020A => "META_SETTEXTJUSTIFICATION",
        0x020B => "META_SETWINDOWORG",
        0x020C => "META_SETWINDOWEXT",
        0x020D => "META_SETVIEWPORTORG",
        0x020E => "META_SETVIEWPORTEXT",
        0x020F => "META_OFFSETWINDOWORG",
        0x0211 => "META_OFFSETVIEWPORTORG",
        0x0213 => "META_LINETO",
        0x0214 => "META_MOVETO",
        0x0220 => "META_OFFSETCLIPRGN",
        0x0228 => "META_FILLREGION",
        0x0231 => "META_SETMAPPERFLAGS",
        0x0234 => "META_SELECTPALETTE",
        0x02FA => "META_CREATEPENINDIRECT",
        0x02FB => "META_CREATEFONTINDIRECT",
        0x02FC => "META_CREATEBRUSHINDIRECT",
        0x0324 => "META_POLYGON",
        0x0325 => "META_POLYLINE",
        0x0410 => "META_SCALEWINDOWEXT",
        0x0412 => "META_SCALEVIEWPORTEXT",
        0x0415 => "META_EXCLUDECLIPRECT",
        0x0416 => "META_INTERSECTCLIPRECT",
        0x0418 => "META_ELLIPSE",
        0x0419 => "META_FLOODFILL",
        0x041B => "META_RECTANGLE",
        0x041F => "META_SETPIXEL",
        0x0429 => "META_FRAMEREGION",
        0x0436 => "META_ANIMATEPALETTE",
        0x0521 => "META_TEXTOUT",
        0x0538 => "META_POLYPOLYGON",
        0x0548 => "META_EXTFLOODFILL",
        0x061C => "META_ROUNDRECT",
        0x061D => "META_PATBLT",
        0x0626 => "META_ESCAPE",
        0x06FF => "META_CREATEREGION",
        0x0817 => "META_ARC",
        0x081A => "META_PIE",
        0x0830 => "META_CHORD",
        0x0922 => "META_BITBLT",
        0x0940 => "META_DIBBITBLT",
        0x0A32 => "META_EXTTEXTOUT",
        0x0B23 => "META_STRETCHBLT",
        0x0B41 => "META_DIBSTRETCHBLT",
        0x0D33 => "META_SETDIBTODEV",
        0x0F43 => "META_STRETCHDIB",
        _ => "META_UNKNOWN",
    }
}

pub fn inspect_metafile_records(bytes: &[u8]) -> Result<Vec<MetafileRecordDiag>, MetafileError> {
    let fmt = sniff_metafile_format(bytes).ok_or(MetafileError::UnrecognizedFormat)?;
    let mut out = Vec::new();
    match fmt {
        MetafileFormat::Emf | MetafileFormat::EmfPlusDual => {
            let mut pos = 0usize;
            let mut idx = 0usize;
            while pos + 8 <= bytes.len() {
                let op = u32::from_le_bytes([
                    bytes[pos],
                    bytes[pos + 1],
                    bytes[pos + 2],
                    bytes[pos + 3],
                ]);
                let sz = u32::from_le_bytes([
                    bytes[pos + 4],
                    bytes[pos + 5],
                    bytes[pos + 6],
                    bytes[pos + 7],
                ]) as usize;
                if sz < 8 || pos + sz > bytes.len() {
                    break;
                }
                out.push(MetafileRecordDiag {
                    index: idx,
                    byte_offset: pos,
                    byte_len: sz,
                    opcode: op,
                    opcode_name: emr_opcode_name(op),
                });
                idx += 1;
                pos += sz;
                if op == 14 {
                    break;
                }
            }
        }
        MetafileFormat::AldusPlaceableWmf | MetafileFormat::StandardWmf => {
            let mut pos = if fmt == MetafileFormat::AldusPlaceableWmf {
                22
            } else {
                0
            };
            if pos + 18 > bytes.len() {
                return Err(MetafileError::TruncatedRecord);
            }
            let hdr_words = u16::from_le_bytes([bytes[pos + 2], bytes[pos + 3]]) as usize;
            pos += hdr_words * 2;
            let mut idx = 0usize;
            while pos + 6 <= bytes.len() {
                let words = u32::from_le_bytes([
                    bytes[pos],
                    bytes[pos + 1],
                    bytes[pos + 2],
                    bytes[pos + 3],
                ]) as usize;
                let op = u16::from_le_bytes([bytes[pos + 4], bytes[pos + 5]]);
                let sz = words.saturating_mul(2).max(6);
                if pos + sz > bytes.len() {
                    break;
                }
                out.push(MetafileRecordDiag {
                    index: idx,
                    byte_offset: pos,
                    byte_len: sz,
                    opcode: op as u32,
                    opcode_name: wmf_opcode_name(op),
                });
                idx += 1;
                pos += sz;
                if op == 0 {
                    break;
                }
            }
        }
        MetafileFormat::MacPictV1 | MetafileFormat::MacPictV2 => {}
    }
    Ok(out)
}
