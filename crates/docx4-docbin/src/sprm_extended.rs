// SPDX-License-Identifier: MIT OR Apache-2.0
//! Extended `[MS-DOC]` SPRM operand decoders: borders (`BRC80`/`BRC`), shading (`SHD80`/`SHD`),
//! tab stops (`sprmPChgTabsPapx`/`sprmPChgTabs`), full `sprmTDefTable` `TC80` cell descriptors,
//! cell shading/borders, section extended properties, and underline/symbol character modifiers.

use crate::sprm::parse_grpprl;

/// Decoded `[MS-DOC]` border descriptor (`BRC80` or [MS-DOC] 2000+ `BRC`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DocBorder {
    pub style: &'static str,
    pub width_eighth_pt: u8,
    pub color_hex: Option<String>,
    pub space_pt: u8,
    pub shadow: bool,
    pub frame: bool,
}

impl DocBorder {
    /// Returns true if the border represents a visible line style.
    pub fn is_visible(&self) -> bool {
        !matches!(self.style, "none" | "nil") && self.width_eighth_pt > 0
    }

    /// Serializes this border as a WordprocessingML border element with tag `tag`.
    pub fn to_wml_xml(&self, tag: &str) -> String {
        let color = self.color_hex.as_deref().unwrap_or("auto");
        let mut s = format!(
            "<w:{} w:val=\"{}\" w:sz=\"{}\" w:space=\"{}\" w:color=\"{}\"",
            tag, self.style, self.width_eighth_pt, self.space_pt, color
        );
        if self.shadow {
            s.push_str(" w:shadow=\"1\"");
        }
        if self.frame {
            s.push_str(" w:frame=\"1\"");
        }
        s.push_str("/>");
        s
    }
}

/// Decoded `[MS-DOC]` shading descriptor (`SHD80` or 10-byte `SHD`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DocShading {
    pub pattern: &'static str,
    pub fg_hex: Option<String>,
    pub bg_hex: Option<String>,
}

impl DocShading {
    /// Serializes this shading descriptor as a `<w:shd .../>` element.
    pub fn to_wml_xml(&self) -> String {
        let color = self.fg_hex.as_deref().unwrap_or("auto");
        let fill = self.bg_hex.as_deref().unwrap_or("auto");
        format!(
            "<w:shd w:val=\"{}\" w:color=\"{}\" w:fill=\"{}\"/>",
            self.pattern, color, fill
        )
    }
}

/// Four-sided border set for paragraphs, table cells, or pages.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DocBorderBox {
    pub top: Option<DocBorder>,
    pub left: Option<DocBorder>,
    pub bottom: Option<DocBorder>,
    pub right: Option<DocBorder>,
    pub between: Option<DocBorder>,
    pub inside_h: Option<DocBorder>,
    pub inside_v: Option<DocBorder>,
}

impl DocBorderBox {
    /// Returns true if any border side is populated.
    pub fn has_any(&self) -> bool {
        self.top.is_some()
            || self.left.is_some()
            || self.bottom.is_some()
            || self.right.is_some()
            || self.between.is_some()
            || self.inside_h.is_some()
            || self.inside_v.is_some()
    }
}

/// Decoded paragraph tab stop from `sprmPChgTabsPapx` or `sprmPChgTabs`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocTabStop {
    pub pos_twip: i32,
    pub align: &'static str,
    pub leader: &'static str,
}

/// Per-cell descriptor parsed from `sprmTDefTable` (`TC80` + cell edges) and cell shading/border SPRMs.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DocTableCellProps {
    pub width_twip: i32,
    pub h_merge_first: bool,
    pub h_merge_cont: bool,
    pub v_merge_restart: bool,
    pub v_merge_cont: bool,
    pub v_align: &'static str,
    pub text_flow_vertical: bool,
    pub shading: Option<DocShading>,
    pub borders: DocBorderBox,
}

/// Complete table row geometry and styling decoded from TAPX SPRMs.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DocTableRowProps {
    pub jc: u8,
    pub left_indent_twip: i32,
    pub gap_half_twip: i32,
    pub row_height_twip: i32,
    pub row_height_exact: bool,
    pub table_width_twip: Option<i32>,
    pub table_width_pct: Option<u16>,
    pub cant_split: bool,
    pub is_header: bool,
    pub bidi: bool,
    pub cell_padding_top: Option<i32>,
    pub cell_padding_bottom: Option<i32>,
    pub cell_padding_left: Option<i32>,
    pub cell_padding_right: Option<i32>,
    pub table_borders: DocBorderBox,
    pub cells: Vec<DocTableCellProps>,
}

/// Extended section properties parsed from SEPX SPRMs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocSectionExt {
    pub break_kind: &'static str,
    pub header_top_twip: i32,
    pub footer_bottom_twip: i32,
    pub gutter_twip: i32,
    pub evenly_spaced_cols: bool,
    pub col_widths_twip: Vec<i32>,
    pub col_spacings_twip: Vec<i32>,
    pub page_num_start: Option<u16>,
    pub page_num_fmt: &'static str,
    pub line_num_mod: u16,
    pub page_borders: DocBorderBox,
}

impl Default for DocSectionExt {
    fn default() -> Self {
        Self {
            break_kind: "nextPage",
            header_top_twip: 720,
            footer_bottom_twip: 720,
            gutter_twip: 0,
            evenly_spaced_cols: true,
            col_widths_twip: Vec::new(),
            col_spacings_twip: Vec::new(),
            page_num_start: None,
            page_num_fmt: "decimal",
            line_num_mod: 0,
            page_borders: DocBorderBox::default(),
        }
    }
}

/// Decoded symbol character reference from `sprmCSymbol`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DocSymbolRef {
    pub ftc_sym: u16,
    pub char_code: u16,
}

/// Maps `[MS-DOC]` `brcType` code to WordprocessingML border value string.
pub(crate) fn brc_type_to_wml(brc_type: u8) -> &'static str {
    match brc_type {
        0 => "none",
        1 | 2 => "single",
        3 => "double",
        5 => "single",
        6 => "dotted",
        7 => "dashed",
        8 => "dotDash",
        9 => "dotDotDash",
        10 => "triple",
        11 => "thinThickSmallGap",
        12 => "thickThinSmallGap",
        13 => "thinThickThinSmallGap",
        14 => "thinThickMediumGap",
        15 => "thickThinMediumGap",
        16 => "thinThickThinMediumGap",
        17 => "thinThickLargeGap",
        18 => "thickThinLargeGap",
        19 => "thinThickThinLargeGap",
        20 => "wave",
        21 => "doubleWave",
        22 => "dashSmallGap",
        23 => "dashDotStroked",
        24 => "threeDEmboss",
        25 => "threeDEngrave",
        26 => "outset",
        27 => "inset",
        255 => "nil",
        _ => "single",
    }
}

/// Maps `[MS-DOC]` `ipat` shading pattern code to WordprocessingML `w:val` pattern name.
pub(crate) fn ipat_to_wml(ipat: u16) -> &'static str {
    match ipat {
        0 => "clear",
        1 => "solid",
        2 => "pct5",
        3 => "pct10",
        4 => "pct20",
        5 => "pct25",
        6 => "pct30",
        7 => "pct40",
        8 => "pct50",
        9 => "pct60",
        10 => "pct70",
        11 => "pct75",
        12 => "pct80",
        13 => "pct90",
        14 => "horzStripe",
        15 => "vertStripe",
        16 => "reverseDiagStripe",
        17 => "diagStripe",
        18 => "horzCross",
        19 => "diagCross",
        20 => "thinHorzStripe",
        21 => "thinVertStripe",
        22 => "thinReverseDiagStripe",
        23 => "thinDiagStripe",
        24 => "thinHorzCross",
        25 => "thinDiagCross",
        35 => "pct12",
        36 => "pct15",
        37 => "pct35",
        38 => "pct45",
        39 => "pct55",
        40 => "pct62",
        41 => "pct65",
        42 => "pct85",
        43 => "pct87",
        44 => "pct95",
        0xFFFF => "nil",
        _ => "clear",
    }
}

/// Maps `[MS-DOC]` underline code (`sprmCKul`) to WordprocessingML `w:u/@w:val`.
pub(crate) fn kul_to_wml(kul: u8) -> Option<&'static str> {
    match kul {
        0 => None,
        1 => Some("single"),
        2 => Some("words"),
        3 => Some("double"),
        4 => Some("dotted"),
        6 => Some("thick"),
        7 => Some("dash"),
        9 => Some("dotDash"),
        10 => Some("dotDotDash"),
        11 => Some("wave"),
        20 => Some("dottedHeavy"),
        23 => Some("dashedHeavy"),
        25 => Some("dashDotHeavy"),
        26 => Some("dashDotDotHeavy"),
        27 => Some("wavyHeavy"),
        39 => Some("dashLong"),
        43 => Some("wavyDouble"),
        55 => Some("dashLongHeavy"),
        _ => Some("single"),
    }
}

/// Maps `[MS-DOC]` `ico` palette index (0..=16) to a 6-digit uppercase RGB hex string.
pub(crate) fn ico_color_hex(ico: u8) -> Option<String> {
    let hex = match ico {
        1 => "000000",
        2 => "0000FF",
        3 => "00FFFF",
        4 => "00FF00",
        5 => "FF00FF",
        6 => "FF0000",
        7 => "FFFF00",
        8 => "FFFFFF",
        9 => "000080",
        10 => "008080",
        11 => "008000",
        12 => "800080",
        13 => "800000",
        14 => "808000",
        15 => "808080",
        16 => "C0C0C0",
        _ => return None,
    };
    Some(hex.to_string())
}

/// Parses a 4-byte `[MS-DOC]` `Brc80` structure.
pub fn parse_brc80(buf: &[u8]) -> Option<DocBorder> {
    if buf.len() < 4 {
        return None;
    }
    let raw = u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]);
    if raw == 0xFFFF_FFFF {
        return Some(DocBorder {
            style: "nil",
            ..DocBorder::default()
        });
    }
    let dpt_line_width = (raw & 0xFF) as u8;
    let brc_type = ((raw >> 8) & 0xFF) as u8;
    let ico = ((raw >> 16) & 0xFF) as u8;
    let dpt_space = ((raw >> 24) & 0x1F) as u8;
    let shadow = ((raw >> 29) & 1) != 0;
    let frame = ((raw >> 30) & 1) != 0;
    Some(DocBorder {
        style: brc_type_to_wml(brc_type),
        width_eighth_pt: dpt_line_width,
        color_hex: ico_color_hex(ico),
        space_pt: dpt_space,
        shadow,
        frame,
    })
}

/// Parses an 8-byte [MS-DOC] 2000+ `[MS-DOC]` `Brc` structure.
pub fn parse_brc(buf: &[u8]) -> Option<DocBorder> {
    if buf.len() < 8 {
        return parse_brc80(buf);
    }
    let cv_auto = buf[3] == 0xFF;
    let color_hex = if cv_auto {
        None
    } else {
        Some(format!("{:02X}{:02X}{:02X}", buf[0], buf[1], buf[2]))
    };
    let dpt_line_width = buf[4];
    let brc_type = buf[5];
    let flags = u16::from_le_bytes([buf[6], buf[7]]);
    let dpt_space = (flags & 0x1F) as u8;
    let shadow = ((flags >> 5) & 1) != 0;
    let frame = ((flags >> 6) & 1) != 0;
    Some(DocBorder {
        style: brc_type_to_wml(brc_type),
        width_eighth_pt: dpt_line_width,
        color_hex,
        space_pt: dpt_space,
        shadow,
        frame,
    })
}

/// Parses a 2-byte `[MS-DOC]` `Shd80` structure.
pub fn parse_shd80(buf: &[u8]) -> Option<DocShading> {
    if buf.len() < 2 {
        return None;
    }
    let raw = u16::from_le_bytes([buf[0], buf[1]]);
    let ico_fore = (raw & 0x1F) as u8;
    let ico_back = ((raw >> 5) & 0x1F) as u8;
    let ipat = (raw >> 10) & 0x3F;
    Some(DocShading {
        pattern: ipat_to_wml(ipat),
        fg_hex: ico_color_hex(ico_fore),
        bg_hex: ico_color_hex(ico_back),
    })
}

/// Parses a 10-byte [MS-DOC] 2000+ `[MS-DOC]` `Shd` structure.
pub fn parse_shd(buf: &[u8]) -> Option<DocShading> {
    if buf.len() < 10 {
        return parse_shd80(buf);
    }
    let fg_hex = if buf[3] == 0xFF {
        None
    } else {
        Some(format!("{:02X}{:02X}{:02X}", buf[0], buf[1], buf[2]))
    };
    let bg_hex = if buf[7] == 0xFF {
        None
    } else {
        Some(format!("{:02X}{:02X}{:02X}", buf[4], buf[5], buf[6]))
    };
    let ipat = u16::from_le_bytes([buf[8], buf[9]]);
    Some(DocShading {
        pattern: ipat_to_wml(ipat),
        fg_hex,
        bg_hex,
    })
}

/// Decodes `sprmPChgTabsPapx` (`0xC60D`) operand into added tab stops and deleted positions.
pub(crate) fn parse_tab_changes_papx(op: &[u8]) -> (Vec<i32>, Vec<DocTabStop>) {
    let mut del = Vec::new();
    let mut add = Vec::new();
    if op.is_empty() {
        return (del, add);
    }
    let c_del = op[0] as usize;
    let mut pos = 1usize;
    for _ in 0..c_del {
        if pos + 2 > op.len() {
            return (del, add);
        }
        del.push(i16::from_le_bytes([op[pos], op[pos + 1]]) as i32);
        pos += 2;
    }
    if pos >= op.len() {
        return (del, add);
    }
    let c_add = op[pos] as usize;
    pos += 1;
    let dxa_base = pos;
    let tbd_base = dxa_base.saturating_add(c_add.saturating_mul(2));
    for i in 0..c_add {
        let dp = dxa_base + i * 2;
        if dp + 2 > op.len() || tbd_base + i >= op.len() {
            break;
        }
        let dxa = i16::from_le_bytes([op[dp], op[dp + 1]]) as i32;
        let tbd = op[tbd_base + i];
        let align = match tbd & 0x07 {
            1 => "center",
            2 => "right",
            3 => "decimal",
            4 => "bar",
            _ => "left",
        };
        let leader = match (tbd >> 3) & 0x07 {
            1 => "dot",
            2 => "hyphen",
            3 => "underscore",
            4 => "heavy",
            5 => "middleDot",
            _ => "none",
        };
        add.push(DocTabStop {
            pos_twip: dxa,
            align,
            leader,
        });
    }
    (del, add)
}

/// Parses `sprmTDefTable` (`0xD608`) operand into per-cell widths, merge flags, v-align, and borders.
pub fn parse_tdef_table_cells(op: &[u8]) -> Vec<DocTableCellProps> {
    if op.is_empty() {
        return Vec::new();
    }
    let itc_mac = (op[0] as usize).min(64);
    let edges_bytes = (itc_mac + 1) * 2;
    if op.len() < 1 + edges_bytes {
        return Vec::new();
    }
    let mut edges = Vec::with_capacity(itc_mac + 1);
    for i in 0..=itc_mac {
        edges.push(i16::from_le_bytes([op[1 + i * 2], op[2 + i * 2]]) as i32);
    }
    let tc_base = 1 + edges_bytes;
    let mut cells = Vec::with_capacity(itc_mac);
    for i in 0..itc_mac {
        let width_twip = (edges[i + 1] - edges[i]).max(120);
        let tc_off = tc_base + i * 20;
        let mut cell = DocTableCellProps {
            width_twip,
            v_align: "top",
            ..DocTableCellProps::default()
        };
        if tc_off + 20 <= op.len() {
            decode_tc80_into(&op[tc_off..tc_off + 20], &mut cell);
        }
        cells.push(cell);
    }
    cells
}

fn decode_tc80_into(tc: &[u8], cell: &mut DocTableCellProps) {
    let flags = u16::from_le_bytes([tc[0], tc[1]]);
    cell.h_merge_first = (flags & 0x0001) != 0;
    cell.h_merge_cont = (flags & 0x0002) != 0;
    cell.text_flow_vertical = (flags & 0x0004) != 0;
    cell.v_merge_restart = (flags & 0x0020) != 0;
    cell.v_merge_cont = (flags & 0x0040) != 0;
    cell.v_align = match (flags >> 7) & 0x03 {
        1 => "center",
        2 => "bottom",
        _ => "top",
    };
    cell.borders.top = parse_brc80(&tc[4..8]).filter(|b| b.style != "none");
    cell.borders.left = parse_brc80(&tc[8..12]).filter(|b| b.style != "none");
    cell.borders.bottom = parse_brc80(&tc[12..16]).filter(|b| b.style != "none");
    cell.borders.right = parse_brc80(&tc[16..20]).filter(|b| b.style != "none");
}

/// Applies all table-level SPRMs from a row-end `grpprl` into a structured `DocTableRowProps`.
pub fn decode_table_row_props(grpprl: &[u8]) -> DocTableRowProps {
    let mut row = DocTableRowProps::default();
    for s in parse_grpprl(grpprl) {
        apply_table_sprm(&mut row, s.opcode, s.operand);
    }
    row
}

fn apply_table_sprm(row: &mut DocTableRowProps, opcode: u16, op: &[u8]) {
    match opcode {
        0x5400 | 0x548A if op.len() >= 2 => {
            row.jc = (u16::from_le_bytes([op[0], op[1]]) & 0xFF) as u8
        }
        0x9601 if op.len() >= 2 => row.left_indent_twip = i16::from_le_bytes([op[0], op[1]]) as i32,
        0x9602 if op.len() >= 2 => row.gap_half_twip = i16::from_le_bytes([op[0], op[1]]) as i32,
        0x3403 | 0x3466 if !op.is_empty() => row.cant_split = op[0] != 0,
        0x3404 if !op.is_empty() => row.is_header = op[0] != 0,
        0x360D if !op.is_empty() => row.bidi = op[0] != 0,
        0x9407 if op.len() >= 2 => {
            let h = i16::from_le_bytes([op[0], op[1]]);
            row.row_height_exact = h < 0;
            row.row_height_twip = h.unsigned_abs() as i32;
        }
        0xD608 => {
            if op.len() >= 3 && row.left_indent_twip == 0 {
                row.left_indent_twip = i16::from_le_bytes([op[1], op[2]]) as i32;
            }
            row.cells = parse_tdef_table_cells(op);
        }
        0xD605 if op.len() >= 24 => {
            row.table_borders.top = parse_brc80(&op[0..4]);
            row.table_borders.left = parse_brc80(&op[4..8]);
            row.table_borders.bottom = parse_brc80(&op[8..12]);
            row.table_borders.right = parse_brc80(&op[12..16]);
            row.table_borders.inside_h = parse_brc80(&op[16..20]);
            row.table_borders.inside_v = parse_brc80(&op[20..24]);
        }
        0xD613 if op.len() >= 48 => {
            row.table_borders.top = parse_brc(&op[0..8]);
            row.table_borders.left = parse_brc(&op[8..16]);
            row.table_borders.bottom = parse_brc(&op[16..24]);
            row.table_borders.right = parse_brc(&op[24..32]);
            row.table_borders.inside_h = parse_brc(&op[32..40]);
            row.table_borders.inside_v = parse_brc(&op[40..48]);
        }
        0xD609 => apply_cell_shading_80(&mut row.cells, op),
        0xD612 | 0xD616 | 0xD60C => apply_cell_shading_10(&mut row.cells, op, 0),
        0xD617 => apply_cell_shading_10(&mut row.cells, op, 22),
        0xD618 => apply_cell_shading_10(&mut row.cells, op, 44),
        0xF661 if op.len() >= 3 => {
            let fts = op[0];
            let w = u16::from_le_bytes([op[1], op[2]]);
            if fts == 3 {
                row.table_width_twip = Some(w as i32);
            } else if fts == 2 {
                row.table_width_pct = Some(w);
            }
        }
        0xD634 if op.len() >= 6 => apply_cell_padding_default(row, op),
        _ => {}
    }
}

fn apply_cell_shading_80(cells: &mut [DocTableCellProps], op: &[u8]) {
    let count = (op.len() / 2).min(cells.len());
    for i in 0..count {
        if let Some(shd) = parse_shd80(&op[i * 2..i * 2 + 2]) {
            if shd.bg_hex.is_some() || shd.pattern != "clear" {
                cells[i].shading = Some(shd);
            }
        }
    }
}

fn apply_cell_shading_10(cells: &mut [DocTableCellProps], op: &[u8], base_cell: usize) {
    let count = op.len() / 10;
    for i in 0..count {
        let target = base_cell + i;
        if target >= cells.len() {
            break;
        }
        if let Some(shd) = parse_shd(&op[i * 10..i * 10 + 10]) {
            if shd.bg_hex.is_some() || shd.pattern != "clear" {
                cells[target].shading = Some(shd);
            }
        }
    }
}

fn apply_cell_padding_default(row: &mut DocTableRowProps, op: &[u8]) {
    let fbrc = op[2];
    let fts = op[3];
    if fts != 3 {
        return;
    }
    let val = u16::from_le_bytes([op[4], op[5]]) as i32;
    if (fbrc & 0x01) != 0 {
        row.cell_padding_top = Some(val);
    }
    if (fbrc & 0x02) != 0 {
        row.cell_padding_left = Some(val);
    }
    if (fbrc & 0x04) != 0 {
        row.cell_padding_bottom = Some(val);
    }
    if (fbrc & 0x08) != 0 {
        row.cell_padding_right = Some(val);
    }
}

/// Applies extended section SPRMs from a SEPX `grpprl` into `DocSectionExt`.
pub fn decode_section_ext(grpprl: &[u8]) -> DocSectionExt {
    let mut ext = DocSectionExt::default();
    for s in parse_grpprl(grpprl) {
        let op = s.operand;
        match s.opcode {
            0x3009 if !op.is_empty() => {
                ext.break_kind = match op[0] {
                    0 => "continuous",
                    1 => "nextColumn",
                    2 => "nextPage",
                    3 => "evenPage",
                    4 => "oddPage",
                    _ => "nextPage",
                };
            }
            0xB017 if op.len() >= 2 => {
                ext.header_top_twip = u16::from_le_bytes([op[0], op[1]]) as i32;
            }
            0xB018 if op.len() >= 2 => {
                ext.footer_bottom_twip = u16::from_le_bytes([op[0], op[1]]) as i32;
            }
            0xB025 if op.len() >= 2 => {
                ext.gutter_twip = u16::from_le_bytes([op[0], op[1]]) as i32;
            }
            0x3005 if !op.is_empty() => ext.evenly_spaced_cols = op[0] != 0,
            0x5015 if op.len() >= 2 => {
                ext.line_num_mod = u16::from_le_bytes([op[0], op[1]]);
            }
            0x501C if op.len() >= 2 => {
                ext.page_num_start = Some(u16::from_le_bytes([op[0], op[1]]));
            }
            0x300E if !op.is_empty() => {
                ext.page_num_fmt = match op[0] {
                    1 => "upperRoman",
                    2 => "lowerRoman",
                    3 => "upperLetter",
                    4 => "lowerLetter",
                    _ => "decimal",
                };
            }
            0xF203 if op.len() >= 3 => {
                let idx = op[0] as usize;
                let w = u16::from_le_bytes([op[1], op[2]]) as i32;
                if idx < 45 {
                    if ext.col_widths_twip.len() <= idx {
                        ext.col_widths_twip.resize(idx + 1, 0);
                    }
                    ext.col_widths_twip[idx] = w;
                }
            }
            0xF204 if op.len() >= 3 => {
                let idx = op[0] as usize;
                let sp = u16::from_le_bytes([op[1], op[2]]) as i32;
                if idx < 45 {
                    if ext.col_spacings_twip.len() <= idx {
                        ext.col_spacings_twip.resize(idx + 1, 0);
                    }
                    ext.col_spacings_twip[idx] = sp;
                }
            }
            0x702B => ext.page_borders.top = parse_brc80(op),
            0x702C => ext.page_borders.left = parse_brc80(op),
            0x702D => ext.page_borders.bottom = parse_brc80(op),
            0x702E => ext.page_borders.right = parse_brc80(op),
            0xD234 => ext.page_borders.top = parse_brc(op),
            0xD235 => ext.page_borders.left = parse_brc(op),
            0xD236 => ext.page_borders.bottom = parse_brc(op),
            0xD237 => ext.page_borders.right = parse_brc(op),
            _ => {}
        }
    }
    ext
}

/// Extracts paragraph borders (`DocBorderBox`) and tab stops from a PAPX `grpprl`.
pub fn decode_paragraph_borders_and_tabs(grpprl: &[u8]) -> (DocBorderBox, Vec<DocTabStop>) {
    let mut box_b = DocBorderBox::default();
    let mut tabs = Vec::new();
    for s in parse_grpprl(grpprl) {
        let op = s.operand;
        match s.opcode {
            0x6424 => box_b.top = parse_brc80(op),
            0x6425 => box_b.left = parse_brc80(op),
            0x6426 => box_b.bottom = parse_brc80(op),
            0x6427 => box_b.right = parse_brc80(op),
            0x6428 => box_b.between = parse_brc80(op),
            0xC64E => box_b.top = parse_brc(op),
            0xC64F => box_b.left = parse_brc(op),
            0xC650 => box_b.bottom = parse_brc(op),
            0xC651 => box_b.right = parse_brc(op),
            0xC652 => box_b.between = parse_brc(op),
            0xC60D => {
                let (deleted, added) = parse_tab_changes_papx(op);
                for d in deleted {
                    tabs.push(DocTabStop {
                        pos_twip: d,
                        align: "clear",
                        leader: "none",
                    });
                }
                tabs.extend(added);
            }
            _ => {}
        }
    }
    (box_b, tabs)
}

/// Decodes extended character properties (`DocSymbolRef`, underline style, underline color) from CHPX.
pub(crate) fn decode_chp_symbol_and_underline(
    grpprl: &[u8],
) -> (Option<DocSymbolRef>, Option<&'static str>, Option<String>) {
    let mut sym = None;
    let mut ul_style = None;
    let mut ul_color = None;
    for s in parse_grpprl(grpprl) {
        let op = s.operand;
        match s.opcode {
            0x6A09 if op.len() >= 4 => {
                sym = Some(DocSymbolRef {
                    ftc_sym: u16::from_le_bytes([op[0], op[1]]),
                    char_code: u16::from_le_bytes([op[2], op[3]]),
                });
            }
            0x2A3E if !op.is_empty() => ul_style = kul_to_wml(op[0]),
            0x6877 if op.len() >= 4 && op[3] != 0xFF => {
                ul_color = Some(format!("{:02X}{:02X}{:02X}", op[0], op[1], op[2]));
            }
            _ => {}
        }
    }
    (sym, ul_style, ul_color)
}
