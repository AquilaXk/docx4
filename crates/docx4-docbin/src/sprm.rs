// SPDX-License-Identifier: MIT OR Apache-2.0
//! `[MS-DOC]` Single Property Modifier (`Sprm`) parser (`spra = 0..7` variable operand decoder)
//! and structured Character (`DocChp`), Paragraph (`DocPap`), Table (`DocTap`), and Section (`DocSep`) accumulators.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedSprm<'a> {
    pub opcode: u16,
    pub operand: &'a [u8],
}

pub fn sprm_opcode_name(opcode: u16) -> &'static str {
    match opcode {
        0x0000 => "sprmPIstdPermute",
        0x2403 => "sprmPJc80",
        0x2461 => "sprmPJc",
        0x2405 => "sprmPFKeep",
        0x2406 => "sprmPFKeepFollow",
        0x2407 => "sprmPFPageBreakBefore",
        0x240C => "sprmPFNoLineNumb",
        0x2416 => "sprmPFInTable",
        0x2417 => "sprmPFTtp",
        0x2423 => "sprmPFWidowControl",
        0x2430 => "sprmPFKinSoku",
        0x2431 => "sprmPFWordWrap",
        0x2432 => "sprmPFOverflowPunct",
        0x2433 => "sprmPFTopLinePunct",
        0x2434 => "sprmPFAutoSpaceDE",
        0x2435 => "sprmPFAutoSpaceDN",
        0x2447 => "sprmPFUsePgsuSettings",
        0x2448 => "sprmPFAdjustRight",
        0x244B => "sprmPFInnerTableCell",
        0x244C => "sprmPFInnerTtp",
        0x245B => "sprmPFBiDi",
        0x246D => "sprmPFContextualSpacing",
        0x260A => "sprmPIlvl",
        0x2640 => "sprmPOutLvl",
        0x4600 => "sprmPIstd",
        0x460B => "sprmPIlfo",
        0x6412 => "sprmPDyaLine",
        0x6424 => "sprmPBrcTop80",
        0x6425 => "sprmPBrcLeft80",
        0x6426 => "sprmPBrcBottom80",
        0x6427 => "sprmPBrcRight80",
        0x6649 => "sprmPItap",
        0x664A => "sprmPDtap",
        0x840E => "sprmPDxaRight80",
        0x840F => "sprmPDxaLeft80",
        0x8411 => "sprmPDxaLeft180",
        0x845D => "sprmPDxaRight",
        0x845E => "sprmPDxaLeft",
        0x8460 => "sprmPDxaLeft1",
        0xA413 => "sprmPDyaBefore",
        0xA414 => "sprmPDyaAfter",
        0xC60D => "sprmPChgTabsPapx",
        0xC615 => "sprmPChgTabs",
        0xC64D => "sprmPShd",
        0xC64E => "sprmPBrcTop",
        0xC64F => "sprmPBrcLeft",
        0xC650 => "sprmPBrcBottom",
        0xC651 => "sprmPBrcRight",
        0x0800 => "sprmCFRMarkDel",
        0x0801 => "sprmCFRMarkIns",
        0x0802 => "sprmCFFldVanish",
        0x0806 => "sprmCFData",
        0x080A => "sprmCFOle2",
        0x0835 => "sprmCFBold",
        0x0836 => "sprmCFItalic",
        0x0837 => "sprmCFStrike",
        0x0838 => "sprmCFOutline",
        0x0839 => "sprmCFShadow",
        0x083A => "sprmCFSmallCaps",
        0x083B => "sprmCFCaps",
        0x083C => "sprmCFVanish",
        0x083E => "sprmCKul_flag",
        0x0854 => "sprmCFImprint",
        0x0855 => "sprmCFSpec",
        0x0856 => "sprmCFObj",
        0x0858 => "sprmCFEmboss",
        0x085A => "sprmCFBiDi",
        0x085C => "sprmCFBoldBi",
        0x085D => "sprmCFItalicBi",
        0x2A0C => "sprmCHighlight",
        0x2A32 => "sprmCClearPlain",
        0x2A33 => "sprmCPlain",
        0x2A3E => "sprmCKul",
        0x2A42 => "sprmCIco",
        0x2A48 => "sprmCIss",
        0x2A53 => "sprmCFDStrike",
        0x4807 => "sprmCIbstRMark",
        0x4852 => "sprmCSymbol",
        0x4863 => "sprmCIbstRMarkDel",
        0x486D => "sprmCRgLid0_80",
        0x486E => "sprmCRgLid1_80",
        0x4873 => "sprmCRgLid0",
        0x4874 => "sprmCRgLid1",
        0x4A30 => "sprmCIstd",
        0x4A43 => "sprmCHps",
        0x4A4D => "sprmCHpsMul",
        0x4A4F => "sprmCRgFtc0",
        0x4A50 => "sprmCRgFtc1",
        0x4A51 => "sprmCRgFtc2",
        0x4A60 => "sprmCFtcBi",
        0x4A61 => "sprmCHpsBi",
        0x6803 => "sprmCPicLocation",
        0x680E => "sprmCObjLocation",
        0x6870 => "sprmCCv",
        0x6877 => "sprmCCvUl",
        0x8840 => "sprmCDxaSpace",
        0xCA47 => "sprmCMajority",
        0xCA71 => "sprmCShd",
        0x3009 => "sprmSBkc",
        0x300A => "sprmSFTitlePage",
        0x3014 => "sprmSBOrientation",
        0x500B => "sprmSCcolumns",
        0x900C => "sprmSDxaColumns",
        0xB01F => "sprmSXaPage",
        0xB020 => "sprmSYaPage",
        0xB021 => "sprmSDxaLeft",
        0xB022 => "sprmSDxaRight",
        0x9023 => "sprmSDyaTop",
        0x9024 => "sprmSDyaBottom",
        0xB017 => "sprmSDyaHdrTop",
        0xB018 => "sprmSDyaHdrBottom",
        0x3228 => "sprmSTextFlow",
        0x3033 => "sprmSFBiDi",
        0x5400 => "sprmTJc90",
        0x548A => "sprmTJc",
        0x9601 => "sprmTDxaLeft",
        0x9602 => "sprmTDxaGapHalf",
        0x3403 => "sprmTFCantSplit90",
        0x3404 => "sprmTTableHeader",
        0x3466 => "sprmTFCantSplit",
        0x9407 => "sprmTDyaRowHeight",
        0xD608 => "sprmTDefTable",
        0xD605 => "sprmTTableBorders80",
        0xD613 => "sprmTTableBorders",
        0x360D => "sprmTFBiDi",
        0xF614 => "sprmTWidthIndent",
        0xF661 => "sprmTTableWidth",
        _ => "sprmUnknown",
    }
}

pub fn parse_grpprl(grpprl: &[u8]) -> Vec<ParsedSprm<'_>> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos + 2 <= grpprl.len() {
        let opcode = u16::from_le_bytes([grpprl[pos], grpprl[pos + 1]]);
        pos += 2;
        let spra = (opcode >> 13) & 0x0007;
        let op_len: usize = match spra {
            0 | 1 => 1,
            2 | 4 | 5 => 2,
            3 => 4,
            7 => 3,
            6 => {
                if opcode == 0xD608 {
                    if pos + 2 > grpprl.len() {
                        break;
                    }
                    let cb = u16::from_le_bytes([grpprl[pos], grpprl[pos + 1]]) as usize;
                    pos += 2;
                    cb.saturating_sub(1)
                } else if opcode == 0xC615 {
                    if pos >= grpprl.len() {
                        break;
                    }
                    let cb = grpprl[pos] as usize;
                    pos += 1;
                    if cb == 255 && pos < grpprl.len() {
                        let c_del = grpprl[pos] as usize;
                        let add_pos = pos + 1 + c_del * 4;
                        if add_pos < grpprl.len() {
                            let c_add = grpprl[add_pos] as usize;
                            1 + c_del * 4 + 1 + c_add * 3
                        } else {
                            grpprl.len() - pos
                        }
                    } else {
                        cb
                    }
                } else {
                    if pos >= grpprl.len() {
                        break;
                    }
                    let cb = grpprl[pos] as usize;
                    pos += 1;
                    cb
                }
            }
            _ => 0,
        };
        if pos + op_len > grpprl.len() {
            break;
        }
        out.push(ParsedSprm {
            opcode,
            operand: &grpprl[pos..pos + op_len],
        });
        pos += op_len;
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocChpProps {
    pub istd: u16,
    pub bold: bool,
    pub italic: bool,
    pub bold_bi: bool,
    pub italic_bi: bool,
    pub underline: bool,
    pub strike: bool,
    pub double_strike: bool,
    pub small_caps: bool,
    pub all_caps: bool,
    pub vanish: bool,
    pub special_char: bool,
    pub is_deleted: bool,
    pub is_inserted: bool,
    pub font_size_half_pt: u16,
    pub ftc_ascii: Option<u16>,
    pub ftc_east_asia: Option<u16>,
    pub ftc_bidi: Option<u16>,
    pub color_hex: Option<String>,
    pub highlight_name: Option<&'static str>,
    pub superscript_sub: u8,
    pub char_spacing_twip: i32,
    pub pic_fc: Option<u32>,
}

impl Default for DocChpProps {
    fn default() -> Self {
        Self {
            istd: 10,
            bold: false,
            italic: false,
            bold_bi: false,
            italic_bi: false,
            underline: false,
            strike: false,
            double_strike: false,
            small_caps: false,
            all_caps: false,
            vanish: false,
            special_char: false,
            is_deleted: false,
            is_inserted: false,
            font_size_half_pt: 20,
            ftc_ascii: None,
            ftc_east_asia: None,
            ftc_bidi: None,
            color_hex: None,
            highlight_name: None,
            superscript_sub: 0,
            char_spacing_twip: 0,
            pic_fc: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DocPapProps {
    pub istd: u16,
    pub jc: u8,
    pub keep_lines: bool,
    pub keep_next: bool,
    pub page_break_before: bool,
    pub contextual_spacing: bool,
    pub in_table: bool,
    pub is_table_row_end: bool,
    pub table_depth: u32,
    pub bidi: bool,
    pub outline_level: Option<u8>,
    pub ilvl: u8,
    pub ilfo: u16,
    pub dxa_left: i32,
    pub dxa_right: i32,
    pub dxa_first_line: i32,
    pub dya_before: u32,
    pub dya_after: u32,
    pub dya_before_set: bool,
    pub dya_after_set: bool,
    pub dya_line: Option<(i16, bool)>,
    pub shading_fill_hex: Option<String>,
    pub cell_widths_twip: Vec<i32>,
    pub row_cant_split: bool,
    pub row_is_header: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocSepProps {
    pub page_width_twip: i32,
    pub page_height_twip: i32,
    pub landscape: bool,
    pub margin_left_twip: i32,
    pub margin_right_twip: i32,
    pub margin_top_twip: i32,
    pub margin_bottom_twip: i32,
    pub cols: u16,
    pub col_space_twip: i32,
    pub title_page: bool,
    pub bidi: bool,
    pub vertical_text_flow: bool,
}

impl Default for DocSepProps {
    fn default() -> Self {
        Self {
            page_width_twip: 12240,
            page_height_twip: 15840,
            landscape: false,
            margin_left_twip: 1440,
            margin_right_twip: 1440,
            margin_top_twip: 1440,
            margin_bottom_twip: 1440,
            cols: 1,
            col_space_twip: 720,
            title_page: false,
            bidi: false,
            vertical_text_flow: false,
        }
    }
}

fn toggle_bit(cur: bool, byte: u8) -> bool {
    match byte {
        0 => false,
        1 => true,
        0x80 => cur,
        0x81 => !cur,
        v => (v & 1) != 0,
    }
}

fn ico_to_hex(ico: u8) -> Option<String> {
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

fn ico_to_highlight(ico: u8) -> Option<&'static str> {
    match ico {
        2 => Some("blue"),
        3 => Some("cyan"),
        4 => Some("green"),
        5 => Some("magenta"),
        6 => Some("red"),
        7 => Some("yellow"),
        9 => Some("darkBlue"),
        10 => Some("darkCyan"),
        11 => Some("darkGreen"),
        12 => Some("darkMagenta"),
        13 => Some("darkRed"),
        14 => Some("darkYellow"),
        15 => Some("darkGray"),
        16 => Some("lightGray"),
        _ => None,
    }
}

impl DocChpProps {
    pub fn apply_grpprl(&mut self, grpprl: &[u8]) {
        for s in parse_grpprl(grpprl) {
            let op = s.operand;
            match s.opcode {
                0x2A32 | 0x2A33 => {
                    let istd = self.istd;
                    *self = Self::default();
                    self.istd = istd;
                }
                0x4A30 if op.len() >= 2 => self.istd = u16::from_le_bytes([op[0], op[1]]),
                0x0800 if !op.is_empty() => self.is_deleted = op[0] != 0,
                0x0801 if !op.is_empty() => self.is_inserted = op[0] != 0,
                0x0835 if !op.is_empty() => self.bold = toggle_bit(self.bold, op[0]),
                0x085C if !op.is_empty() => self.bold_bi = toggle_bit(self.bold_bi, op[0]),
                0x0836 if !op.is_empty() => self.italic = toggle_bit(self.italic, op[0]),
                0x085D if !op.is_empty() => self.italic_bi = toggle_bit(self.italic_bi, op[0]),
                0x0837 if !op.is_empty() => self.strike = toggle_bit(self.strike, op[0]),
                0x2A53 if !op.is_empty() => self.double_strike = op[0] != 0,
                0x083A if !op.is_empty() => self.small_caps = toggle_bit(self.small_caps, op[0]),
                0x083B if !op.is_empty() => self.all_caps = toggle_bit(self.all_caps, op[0]),
                0x083C if !op.is_empty() => self.vanish = toggle_bit(self.vanish, op[0]),
                0x0855 if !op.is_empty() => self.special_char = op[0] != 0,
                0x2A3E if !op.is_empty() => self.underline = op[0] != 0,
                0x2A48 if !op.is_empty() => self.superscript_sub = op[0],
                0x8840 if op.len() >= 2 => {
                    self.char_spacing_twip = i16::from_le_bytes([op[0], op[1]]) as i32;
                }
                0x4A43 if op.len() >= 2 => {
                    self.font_size_half_pt = u16::from_le_bytes([op[0], op[1]]).max(2);
                }
                0x4A4F if op.len() >= 2 => {
                    self.ftc_ascii = Some(u16::from_le_bytes([op[0], op[1]]))
                }
                0x4A50 if op.len() >= 2 => {
                    self.ftc_east_asia = Some(u16::from_le_bytes([op[0], op[1]]))
                }
                0x4A51 if op.len() >= 2 => {
                    let ftc = u16::from_le_bytes([op[0], op[1]]);
                    if self.ftc_ascii.is_none() {
                        self.ftc_ascii = Some(ftc);
                    }
                }
                0x4A60 if op.len() >= 2 => self.ftc_bidi = Some(u16::from_le_bytes([op[0], op[1]])),
                0x2A42 if !op.is_empty() => self.color_hex = ico_to_hex(op[0]),
                0x6870 if op.len() >= 4 => {
                    if op[3] != 0xFF {
                        self.color_hex = Some(format!("{:02X}{:02X}{:02X}", op[0], op[1], op[2]));
                    }
                }
                0x2A0C if !op.is_empty() => self.highlight_name = ico_to_highlight(op[0]),
                0x6803 if op.len() >= 4 => {
                    self.pic_fc = Some(u32::from_le_bytes([op[0], op[1], op[2], op[3]]));
                }
                _ => {}
            }
        }
    }
}

impl DocPapProps {
    pub fn apply_grpprl(&mut self, grpprl: &[u8]) {
        for s in parse_grpprl(grpprl) {
            let op = s.operand;
            match s.opcode {
                0x4600 if op.len() >= 2 => self.istd = u16::from_le_bytes([op[0], op[1]]),
                0x2403 | 0x2461 if !op.is_empty() => self.jc = op[0],
                0x2405 if !op.is_empty() => self.keep_lines = op[0] != 0,
                0x2406 if !op.is_empty() => self.keep_next = op[0] != 0,
                0x2407 if !op.is_empty() => self.page_break_before = op[0] != 0,
                0x246D if !op.is_empty() => self.contextual_spacing = op[0] != 0,
                0x2416 if !op.is_empty() => {
                    self.in_table = op[0] != 0;
                    if self.in_table && self.table_depth == 0 {
                        self.table_depth = 1;
                    }
                }
                0x2417 | 0x244C if !op.is_empty() => {
                    self.is_table_row_end = op[0] != 0;
                    if self.is_table_row_end {
                        self.in_table = true;
                        if self.table_depth == 0 {
                            self.table_depth = 1;
                        }
                    }
                }
                0x244B if !op.is_empty() && op[0] != 0 => {
                    self.in_table = true;
                    if self.table_depth < 2 {
                        self.table_depth = 2;
                    }
                }
                0x6649 if op.len() >= 4 => {
                    let d = i32::from_le_bytes([op[0], op[1], op[2], op[3]]).max(0) as u32;
                    self.table_depth = d;
                    if d > 0 {
                        self.in_table = true;
                    }
                }
                0x245B if !op.is_empty() => self.bidi = op[0] != 0,
                0x2640 if !op.is_empty() => {
                    self.outline_level = if op[0] < 9 { Some(op[0]) } else { None };
                }
                0x260A if !op.is_empty() => self.ilvl = op[0].min(8),
                0x460B if op.len() >= 2 => self.ilfo = u16::from_le_bytes([op[0], op[1]]),
                0x840E | 0x845D if op.len() >= 2 => {
                    self.dxa_right = i16::from_le_bytes([op[0], op[1]]) as i32;
                }
                0x840F | 0x845E if op.len() >= 2 => {
                    self.dxa_left = i16::from_le_bytes([op[0], op[1]]) as i32;
                }
                0x8411 | 0x8460 if op.len() >= 2 => {
                    self.dxa_first_line = i16::from_le_bytes([op[0], op[1]]) as i32;
                }
                0xA413 if op.len() >= 2 => {
                    self.dya_before = u16::from_le_bytes([op[0], op[1]]) as u32;
                    self.dya_before_set = true;
                }
                0xA414 if op.len() >= 2 => {
                    self.dya_after = u16::from_le_bytes([op[0], op[1]]) as u32;
                    self.dya_after_set = true;
                }
                0x6412 if op.len() >= 4 => {
                    let dya = i16::from_le_bytes([op[0], op[1]]);
                    let mult = u16::from_le_bytes([op[2], op[3]]) != 0;
                    self.dya_line = Some((dya, mult));
                }
                0xC64D if op.len() >= 8 => {
                    if op[7] != 0xFF {
                        self.shading_fill_hex =
                            Some(format!("{:02X}{:02X}{:02X}", op[4], op[5], op[6]));
                    }
                }
                0x3403 | 0x3466 if !op.is_empty() => self.row_cant_split = op[0] != 0,
                0x3404 if !op.is_empty() => self.row_is_header = op[0] != 0,
                0xD608 if !op.is_empty() => {
                    let itc_mac = op[0] as usize;
                    if op.len() > (itc_mac + 1) * 2 {
                        let mut edges = Vec::with_capacity(itc_mac + 1);
                        for i in 0..=itc_mac {
                            let e = i16::from_le_bytes([op[1 + i * 2], op[2 + i * 2]]) as i32;
                            edges.push(e);
                        }
                        self.cell_widths_twip.clear();
                        for w in edges.windows(2) {
                            self.cell_widths_twip.push((w[1] - w[0]).max(120));
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

impl DocSepProps {
    pub fn apply_grpprl(&mut self, grpprl: &[u8]) {
        for s in parse_grpprl(grpprl) {
            let op = s.operand;
            match s.opcode {
                0xB01F if op.len() >= 2 => {
                    self.page_width_twip = (u16::from_le_bytes([op[0], op[1]]) as i32).max(1440)
                }
                0xB020 if op.len() >= 2 => {
                    self.page_height_twip = (u16::from_le_bytes([op[0], op[1]]) as i32).max(1440)
                }
                0x3014 if !op.is_empty() => self.landscape = op[0] == 2,
                0xB021 if op.len() >= 2 => {
                    self.margin_left_twip = u16::from_le_bytes([op[0], op[1]]) as i32
                }
                0xB022 if op.len() >= 2 => {
                    self.margin_right_twip = u16::from_le_bytes([op[0], op[1]]) as i32
                }
                0x9023 if op.len() >= 2 => {
                    self.margin_top_twip = i16::from_le_bytes([op[0], op[1]]).abs() as i32
                }
                0x9024 if op.len() >= 2 => {
                    self.margin_bottom_twip = i16::from_le_bytes([op[0], op[1]]).abs() as i32
                }
                0x500B if op.len() >= 2 => {
                    self.cols = u16::from_le_bytes([op[0], op[1]]).saturating_add(1)
                }
                0x900C if op.len() >= 2 => {
                    self.col_space_twip = i16::from_le_bytes([op[0], op[1]]).max(0) as i32
                }
                0x300A if !op.is_empty() => self.title_page = op[0] != 0,
                0x3033 if !op.is_empty() => self.bidi = op[0] != 0,
                0x3228 if op.len() >= 2 => {
                    let tf = u16::from_le_bytes([op[0], op[1]]);
                    self.vertical_text_flow = matches!(tf, 1 | 3 | 5);
                }
                _ => {}
            }
        }
    }
}
