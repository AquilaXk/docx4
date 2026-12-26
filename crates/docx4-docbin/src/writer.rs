// SPDX-License-Identifier: MIT OR Apache-2.0
//! Pure-Rust `[MS-DOC]` (Word 97–2003) binary `.doc` writer producing valid
//! `[MS-CFB]` v3 containers (`WordDocument` + `1Table` streams).
//!
//! Emits spec-compliant `FibBase`/`FibRgW97`/`FibRgLw97`/`FibRgFcLcb97`,
//! `Stshf` (Normal + Heading 1..6), `SttbfFfn` font table, `Dop97`, `PlcfSed`
//! and `SEPX` page geometry, UTF-16LE character stream, `Clx` (`Pcdt` and
//! `PlcPcd`), 512-byte `CHPX` and `PAPX` FKP pages with `PlcfBteChpx` /
//! `PlcfBtePapx`, and native `[MS-DOC]` table structures (`0x0007` cell/row
//! marks, `sprmPFInTable`, `sprmPFTtp`, `sprmTDefTable`).

use std::collections::BTreeMap;

use docx4_cfb::build_cfb_v3_container;
use docx4_model::{
    Block, InlineNode, Justification, Paragraph, Run, RunItem, RunProps, SectPr, Table,
    VertAlignRun, WordDocument,
};
use docx4_opc::{OpcPackage, PackageLimits};

use crate::DocBinError;

const PAGE: usize = 512;
const WORD_HEAD_LEN: usize = 1024;
const FIB_FCLCB_BASE: usize = 154;
const FIB_FC_MIN: usize = 24;
const FIB_FC_MAC: usize = 28;
const FIB_CB_MAC: usize = 64;
const FIB_CCP_TEXT: usize = 76;

const IDX_STSHF_ORIG: usize = 0;
const IDX_STSHF: usize = 1;
const IDX_PLCF_SED: usize = 6;
const IDX_PLCF_BTE_CHPX: usize = 12;
const IDX_PLCF_BTE_PAPX: usize = 13;
const IDX_STTB_FFN: usize = 15;
const IDX_DOP: usize = 31;
const IDX_CLX: usize = 33;
const IDX_PLCF_BTE_LVC: usize = 86;

const MAX_TABLE_COLS_DOC: usize = 63;
const MAX_FONTS_DOC: usize = 256;

/// Fail-Closed limits applied when serializing a [`WordDocument`] into legacy
/// `[MS-DOC]` binary `.doc` bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct DocWriteLimits {
    pub max_paragraphs: usize,
    pub max_tables: usize,
    pub max_text_units: usize,
    pub max_output_bytes: usize,
}

impl Default for DocWriteLimits {
    fn default() -> Self {
        Self {
            max_paragraphs: 500_000,
            max_tables: 65_535,
            max_text_units: 8_388_608,
            max_output_bytes: 128 * 1024 * 1024,
        }
    }
}

impl DocWriteLimits {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub const fn with_max_paragraphs(mut self, n: usize) -> Self {
        self.max_paragraphs = n;
        self
    }

    #[must_use]
    pub const fn with_max_tables(mut self, n: usize) -> Self {
        self.max_tables = n;
        self
    }

    #[must_use]
    pub const fn with_max_text_units(mut self, n: usize) -> Self {
        self.max_text_units = n;
        self
    }

    #[must_use]
    pub const fn with_max_output_bytes(mut self, n: usize) -> Self {
        self.max_output_bytes = n;
        self
    }
}

fn w_u16(buf: &mut [u8], off: usize, v: u16) {
    buf[off..off + 2].copy_from_slice(&v.to_le_bytes());
}

fn w_u32(buf: &mut [u8], off: usize, v: u32) {
    buf[off..off + 4].copy_from_slice(&v.to_le_bytes());
}

fn to_u32(n: usize, label: &'static str) -> Result<u32, DocBinError> {
    u32::try_from(n).map_err(|_| DocBinError::WriteLimitExceeded(label))
}

fn set_fc_lcb(word: &mut [u8], idx: usize, fc: usize, lcb: usize) -> Result<(), DocBinError> {
    let at = FIB_FCLCB_BASE + idx * 8;
    w_u32(word, at, to_u32(fc, "stream offset overflow")?);
    w_u32(word, at + 4, to_u32(lcb, "stream length overflow")?);
    Ok(())
}

fn pad_to(buf: &mut Vec<u8>, align: usize) {
    let rem = buf.len() % align;
    if rem != 0 {
        buf.resize(buf.len() + (align - rem), 0);
    }
}

struct FontTableBuilder {
    names: Vec<String>,
    index: BTreeMap<String, u16>,
}

impl FontTableBuilder {
    fn new() -> Self {
        let mut b = Self {
            names: Vec::new(),
            index: BTreeMap::new(),
        };
        b.intern("Calibri");
        b.intern("Times New Roman");
        b.intern("Arial");
        b
    }

    fn intern(&mut self, name: &str) -> u16 {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return 0;
        }
        let key = trimmed.to_ascii_lowercase();
        if let Some(&id) = self.index.get(&key) {
            return id;
        }
        if self.names.len() >= MAX_FONTS_DOC {
            return 0;
        }
        let id = self.names.len() as u16;
        self.names.push(trimmed.to_string());
        self.index.insert(key, id);
        id
    }

    fn encode_sttbf_ffn(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.names.len() * 80 + 8);
        out.extend_from_slice(&(self.names.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // cbExtra = 0
        for name in &self.names {
            let mut u16s: Vec<u16> = name.encode_utf16().take(64).collect();
            u16s.push(0);
            let entry_len = 40 + u16s.len() * 2;
            let cb_m1 = entry_len.saturating_sub(1).min(255) as u8;
            out.push(cb_m1);
            out.push(0x26); // ff=Swiss | fTrueType | prq=variable
            out.extend_from_slice(&400i16.to_le_bytes());
            out.push(0); // chs = ANSI
            out.push(0); // ixchSzAlt
            out.extend_from_slice(&[0u8; 10]); // panose
            out.extend_from_slice(&[0u8; 24]); // FONTSIGNATURE
            for u in u16s {
                out.extend_from_slice(&u.to_le_bytes());
            }
        }
        out
    }
}

struct ChpSpan {
    fc_start: u32,
    fc_end: u32,
    grpprl: Vec<u8>,
}

struct PapSpan {
    fc_start: u32,
    fc_end: u32,
    istd: u16,
    grpprl: Vec<u8>,
}

struct StreamAcc<'a> {
    limits: &'a DocWriteLimits,
    fonts: FontTableBuilder,
    text16: Vec<u16>,
    chp_runs: Vec<ChpSpan>,
    pap_runs: Vec<PapSpan>,
    para_count: usize,
    table_count: usize,
}

impl<'a> StreamAcc<'a> {
    fn new(limits: &'a DocWriteLimits) -> Self {
        Self {
            limits,
            fonts: FontTableBuilder::new(),
            text16: Vec::new(),
            chp_runs: Vec::new(),
            pap_runs: Vec::new(),
            para_count: 0,
            table_count: 0,
        }
    }

    fn current_fc(&self) -> Result<u32, DocBinError> {
        let byte_off = WORD_HEAD_LEN
            .checked_add(self.text16.len().saturating_mul(2))
            .ok_or(DocBinError::WriteLimitExceeded("text stream overflow"))?;
        to_u32(byte_off, "text stream offset overflow")
    }

    fn push_u16(&mut self, unit: u16) -> Result<(), DocBinError> {
        if self.text16.len() >= self.limits.max_text_units {
            return Err(DocBinError::WriteLimitExceeded(
                "document text exceeds max_text_units",
            ));
        }
        self.text16.push(unit);
        Ok(())
    }

    fn push_chp_run(&mut self, fc_start: u32, fc_end: u32, grpprl: Vec<u8>) {
        if fc_end <= fc_start {
            return;
        }
        if let Some(last) = self.chp_runs.last_mut() {
            if last.fc_end == fc_start && last.grpprl == grpprl {
                last.fc_end = fc_end;
                return;
            }
        }
        self.chp_runs.push(ChpSpan {
            fc_start,
            fc_end,
            grpprl,
        });
    }

    fn emit_blocks(&mut self, blocks: &[Block], in_table: bool) -> Result<(), DocBinError> {
        for blk in blocks {
            match blk {
                Block::Paragraph(p) => self.emit_paragraph(p, in_table, 0x000D)?,
                Block::Table(t) => {
                    if in_table {
                        // Flatten nested tables cleanly into cell paragraphs to avoid invalid TTP nesting.
                        for row in &t.rows {
                            for cell in &row.cells {
                                self.emit_blocks(&cell.blocks, true)?;
                            }
                        }
                    } else {
                        self.emit_table(t)?;
                    }
                }
                Block::Sdt(sdt) => self.emit_blocks(&sdt.blocks, in_table)?,
                Block::Opaque(_) => {}
            }
        }
        Ok(())
    }

    fn emit_paragraph(
        &mut self,
        p: &Paragraph,
        in_table: bool,
        term_ch: u16,
    ) -> Result<(), DocBinError> {
        self.para_count = self.para_count.saturating_add(1);
        if self.para_count > self.limits.max_paragraphs {
            return Err(DocBinError::WriteLimitExceeded(
                "paragraph count exceeds max_paragraphs",
            ));
        }
        let para_fc_start = self.current_fc()?;
        self.emit_inlines(&p.inlines, in_table)?;
        let term_fc_start = self.current_fc()?;
        self.push_u16(term_ch)?;
        let para_fc_end = self.current_fc()?;
        self.push_chp_run(term_fc_start, para_fc_end, Vec::new());

        let (istd, grpprl) = encode_pap_props(p, in_table);
        self.pap_runs.push(PapSpan {
            fc_start: para_fc_start,
            fc_end: para_fc_end,
            istd,
            grpprl,
        });
        Ok(())
    }

    fn emit_run(&mut self, r: &Run, in_table: bool) -> Result<(), DocBinError> {
        let grpprl = encode_chp_props(&r.props, &mut self.fonts);
        let fc0 = self.current_fc()?;
        for item in &r.items {
            match item {
                RunItem::Text(text) => self.push_sanitized_text(text, !in_table)?,
                RunItem::Tab => self.push_u16(if in_table { b' ' as u16 } else { 0x0009 })?,
                RunItem::Break(_) => self.push_u16(0x000B)?,
                RunItem::DeletedText(_)
                | RunItem::FootnoteReference { .. }
                | RunItem::EndnoteReference { .. }
                | RunItem::CommentReference { .. }
                | RunItem::Opaque(_) => {}
            }
        }
        let fc1 = self.current_fc()?;
        self.push_chp_run(fc0, fc1, grpprl);
        Ok(())
    }

    fn emit_inlines(&mut self, inlines: &[InlineNode], in_table: bool) -> Result<(), DocBinError> {
        for node in inlines {
            match node {
                InlineNode::Run(r) => self.emit_run(r, in_table)?,
                InlineNode::Inserted { runs, .. } | InlineNode::MovedTo { runs, .. } => {
                    for r in runs {
                        self.emit_run(r, in_table)?;
                    }
                }
                InlineNode::Hyperlink(h) => self.emit_inlines(&h.children, in_table)?,
                InlineNode::SimpleField(sf) => self.emit_inlines(&sf.children, in_table)?,
                InlineNode::Sdt(sdt) => self.emit_inlines(&sdt.children, in_table)?,
                InlineNode::SmartTag(st) => self.emit_inlines(&st.children, in_table)?,
                InlineNode::Deleted { .. }
                | InlineNode::MovedFrom { .. }
                | InlineNode::BookmarkStart { .. }
                | InlineNode::BookmarkEnd { .. }
                | InlineNode::CommentRangeStart { .. }
                | InlineNode::CommentRangeEnd { .. }
                | InlineNode::Opaque(_) => {}
            }
        }
        Ok(())
    }

    fn push_sanitized_text(&mut self, text: &str, tab_ok: bool) -> Result<(), DocBinError> {
        for ch in text.chars() {
            let mapped = match ch {
                '\r' | '\n' | '\u{000B}' => '\u{000B}',
                '\t' if tab_ok => '\t',
                c if (c as u32) < 0x20 || c == '\u{007F}' => ' ',
                c => c,
            };
            let mut buf = [0u16; 2];
            for u in mapped.encode_utf16(&mut buf).iter().copied() {
                self.push_u16(u)?;
            }
        }
        Ok(())
    }

    fn emit_table(&mut self, table: &Table) -> Result<(), DocBinError> {
        self.table_count = self.table_count.saturating_add(1);
        if self.table_count > self.limits.max_tables {
            return Err(DocBinError::WriteLimitExceeded(
                "table count exceeds max_tables",
            ));
        }
        for row in &table.rows {
            if row.cells.is_empty() {
                continue;
            }
            let cells = &row.cells[..row.cells.len().min(MAX_TABLE_COLS_DOC)];
            let mut widths_twip: Vec<i32> = Vec::with_capacity(cells.len());
            for (ci, cell) in cells.iter().enumerate() {
                let w = cell
                    .width_twip
                    .map(|t| t.0)
                    .or_else(|| table.tbl_grid.get(ci).map(|t| t.0))
                    .unwrap_or((9000 / cells.len().max(1)) as i32)
                    .clamp(240, 20_000);
                widths_twip.push(w);

                let paras: Vec<&Paragraph> = cell
                    .blocks
                    .iter()
                    .filter_map(|b| match b {
                        Block::Paragraph(p) => Some(p),
                        _ => None,
                    })
                    .collect();
                if paras.is_empty() {
                    let empty = Paragraph::default();
                    self.emit_paragraph(&empty, true, 0x0007)?;
                } else {
                    for (pi, p) in paras.iter().enumerate() {
                        let term = if pi + 1 == paras.len() {
                            0x0007
                        } else {
                            0x000D
                        };
                        self.emit_paragraph(p, true, term)?;
                    }
                }
            }

            // Row terminator mark (`0x0007`) carrying `sprmPFInTable`, `sprmPFTtp`, and `sprmTDefTable`.
            let ttp_start = self.current_fc()?;
            self.push_u16(0x0007)?;
            let ttp_end = self.current_fc()?;
            self.push_chp_run(ttp_start, ttp_end, Vec::new());

            let mut grp = Vec::with_capacity(32 + widths_twip.len() * 2);
            grp.extend_from_slice(&0x2416u16.to_le_bytes());
            grp.push(1);
            grp.extend_from_slice(&0x2417u16.to_le_bytes());
            grp.push(1);
            if row.is_header {
                grp.extend_from_slice(&0x3404u16.to_le_bytes());
                grp.push(1);
            }
            if row.cant_split {
                grp.extend_from_slice(&0x3403u16.to_le_bytes());
                grp.push(1);
            }
            let ncols = widths_twip.len();
            // `[MS-DOC] §2.6.3`: sprmTDefTable operand is `cb: u16` (total bytes incl. cb minus 1,
            // reader uses `cb.saturating_sub(1)` in `parse_grpprl`!), followed by `itcMac` + `rgdxaCenter`.
            let payload_len = 1 + (ncols + 1) * 2;
            let cb = (payload_len + 1) as u16;
            grp.extend_from_slice(&0xD608u16.to_le_bytes());
            grp.extend_from_slice(&cb.to_le_bytes());
            grp.push(ncols as u8);
            let mut acc: i32 = 0;
            grp.extend_from_slice(&(acc as i16).to_le_bytes());
            for w in &widths_twip {
                acc = acc.saturating_add(*w).min(i16::MAX as i32);
                grp.extend_from_slice(&(acc as i16).to_le_bytes());
            }

            self.pap_runs.push(PapSpan {
                fc_start: ttp_start,
                fc_end: ttp_end,
                istd: 0,
                grpprl: grp,
            });
        }
        Ok(())
    }
}

fn infer_heading_istd(p: &Paragraph) -> Option<u16> {
    if let Some(lvl) = p.props.outline_lvl {
        if lvl < 6 {
            return Some((lvl + 1) as u16);
        }
    }
    let sid = p.props.style_id.as_deref()?;
    let low = sid.to_ascii_lowercase();
    for level in 1u16..=6 {
        if low == format!("heading{level}") || low == format!("heading {level}") {
            return Some(level);
        }
    }
    None
}

fn encode_pap_props(p: &Paragraph, in_table: bool) -> (u16, Vec<u8>) {
    let mut grp = Vec::new();
    let istd = infer_heading_istd(p).unwrap_or(0);
    if in_table {
        grp.extend_from_slice(&0x2416u16.to_le_bytes());
        grp.push(1);
    }
    if let Some(jc) = p.props.justification {
        let code: u8 = match jc {
            Justification::Start => 0,
            Justification::Center => 1,
            Justification::End => 2,
            Justification::Both | Justification::Distribute => 3,
        };
        if code != 0 {
            grp.extend_from_slice(&0x2461u16.to_le_bytes());
            grp.push(code);
        }
    }
    if istd > 0 && istd <= 6 {
        grp.extend_from_slice(&0x2640u16.to_le_bytes());
        grp.push((istd - 1) as u8);
    } else if let Some(lvl) = p.props.outline_lvl {
        if lvl < 9 {
            grp.extend_from_slice(&0x2640u16.to_le_bytes());
            grp.push(lvl);
        }
    }
    if let Some(l) = p.props.indent_left {
        if l.0 != 0 {
            let v = l.0.clamp(i16::MIN as i32, i16::MAX as i32) as i16;
            grp.extend_from_slice(&0x845Eu16.to_le_bytes());
            grp.extend_from_slice(&v.to_le_bytes());
        }
    }
    if let Some(r) = p.props.indent_right {
        if r.0 != 0 {
            let v = r.0.clamp(i16::MIN as i32, i16::MAX as i32) as i16;
            grp.extend_from_slice(&0x845Du16.to_le_bytes());
            grp.extend_from_slice(&v.to_le_bytes());
        }
    }
    if let Some(fl) = p.props.indent_first_line {
        if fl.0 != 0 {
            let v = fl.0.clamp(i16::MIN as i32, i16::MAX as i32) as i16;
            grp.extend_from_slice(&0x8460u16.to_le_bytes());
            grp.extend_from_slice(&v.to_le_bytes());
        }
    } else if let Some(hang) = p.props.indent_hanging {
        if hang.0 != 0 {
            let v = (-hang.0).clamp(i16::MIN as i32, i16::MAX as i32) as i16;
            grp.extend_from_slice(&0x8460u16.to_le_bytes());
            grp.extend_from_slice(&v.to_le_bytes());
        }
    }
    if let Some(sb) = p.props.space_before {
        let v = sb.0.clamp(0, u16::MAX as i32) as u16;
        grp.extend_from_slice(&0xA413u16.to_le_bytes());
        grp.extend_from_slice(&v.to_le_bytes());
    }
    if let Some(sa) = p.props.space_after {
        let v = sa.0.clamp(0, u16::MAX as i32) as u16;
        grp.extend_from_slice(&0xA414u16.to_le_bytes());
        grp.extend_from_slice(&v.to_le_bytes());
    }
    if p.props.keep_lines == Some(true) {
        grp.extend_from_slice(&0x2405u16.to_le_bytes());
        grp.push(1);
    }
    if p.props.keep_next == Some(true) {
        grp.extend_from_slice(&0x2406u16.to_le_bytes());
        grp.push(1);
    }
    if p.props.page_break_before == Some(true) {
        grp.extend_from_slice(&0x2407u16.to_le_bytes());
        grp.push(1);
    }
    (istd, grp)
}

fn parse_rgb_hex(hex: &str) -> Option<[u8; 3]> {
    let h = hex.trim().trim_start_matches('#');
    if h.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&h[0..2], 16).ok()?;
    let g = u8::from_str_radix(&h[2..4], 16).ok()?;
    let b = u8::from_str_radix(&h[4..6], 16).ok()?;
    Some([r, g, b])
}

fn encode_chp_props(props: &RunProps, fonts: &mut FontTableBuilder) -> Vec<u8> {
    let mut grp = Vec::new();
    if props.bold == Some(true) {
        grp.extend_from_slice(&0x0835u16.to_le_bytes());
        grp.push(1);
    }
    if props.italic == Some(true) {
        grp.extend_from_slice(&0x0836u16.to_le_bytes());
        grp.push(1);
    }
    if props.strike == Some(true) {
        grp.extend_from_slice(&0x0837u16.to_le_bytes());
        grp.push(1);
    }
    if props.dstrike == Some(true) {
        grp.extend_from_slice(&0x2A53u16.to_le_bytes());
        grp.push(1);
    }
    if let Some(ul) = &props.underline {
        if ul.is_active() {
            grp.extend_from_slice(&0x2A3Eu16.to_le_bytes());
            grp.push(1);
        }
    }
    if let Some(va) = props.vert_align {
        let code = match va {
            VertAlignRun::Superscript => 1u8,
            VertAlignRun::Subscript => 2u8,
            VertAlignRun::Baseline => 0u8,
        };
        if code != 0 {
            grp.extend_from_slice(&0x2A48u16.to_le_bytes());
            grp.push(code);
        }
    }
    if let Some(sz) = props.size_hps {
        let hps = sz.0.clamp(2, 3276) as u16;
        grp.extend_from_slice(&0x4A43u16.to_le_bytes());
        grp.extend_from_slice(&hps.to_le_bytes());
    }
    if let Some(hex) = &props.color_hex {
        if let Some([r, g, b]) = parse_rgb_hex(hex) {
            grp.extend_from_slice(&0x6870u16.to_le_bytes());
            grp.extend_from_slice(&[r, g, b, 0]);
        }
    }
    if let Some(fs) = &props.fonts {
        if let Some(ascii) = &fs.ascii {
            let ftc = fonts.intern(ascii);
            grp.extend_from_slice(&0x4A4Fu16.to_le_bytes());
            grp.extend_from_slice(&ftc.to_le_bytes());
        }
        if let Some(ea) = &fs.east_asia {
            let ftc = fonts.intern(ea);
            grp.extend_from_slice(&0x4A50u16.to_le_bytes());
            grp.extend_from_slice(&ftc.to_le_bytes());
        }
    }
    grp
}

fn build_word_head() -> Vec<u8> {
    let mut head = vec![0u8; WORD_HEAD_LEN];
    w_u16(&mut head, 0, 0xA5EC); // wIdent
    w_u16(&mut head, 2, 0x00C1); // nFib (Word 97)
    w_u16(&mut head, 6, 0x0409); // lid (en-US)
    w_u16(&mut head, 10, 0x0200 | 0x1000); // fWhichTblStm (1Table) | fExtChar
    w_u16(&mut head, 12, 0x00BF); // nFibBack
    w_u16(&mut head, 32, 14); // csw
    w_u16(&mut head, 60, 0x0409); // FibRgW97.lidFE
    w_u16(&mut head, 62, 22); // cslw
    w_u16(&mut head, 152, 93); // cbRgFcLcb (FibRgFcLcb97)
    head
}

fn build_sepx(sect: Option<&SectPr>) -> Vec<u8> {
    let w = sect
        .map(|s| s.page_width.0)
        .unwrap_or(12_240)
        .clamp(1_440, 31_680) as u16;
    let h = sect
        .map(|s| s.page_height.0)
        .unwrap_or(15_840)
        .clamp(1_440, 31_680) as u16;
    let left = sect
        .map(|s| s.margin_left.0)
        .unwrap_or(1_440)
        .clamp(0, 15_000) as u16;
    let right = sect
        .map(|s| s.margin_right.0)
        .unwrap_or(1_440)
        .clamp(0, 15_000) as u16;
    let top = sect
        .map(|s| s.margin_top.0)
        .unwrap_or(1_440)
        .clamp(0, 15_000) as u16;
    let bottom = sect
        .map(|s| s.margin_bottom.0)
        .unwrap_or(1_440)
        .clamp(0, 15_000) as u16;

    let mut grp = Vec::with_capacity(32);
    for (sprm, val) in [
        (0xB01Fu16, w),
        (0xB020u16, h),
        (0xB021u16, left),
        (0xB022u16, right),
        (0x9023u16, top),
        (0x9024u16, bottom),
        (0xB025u16, 0u16),
    ] {
        grp.extend_from_slice(&sprm.to_le_bytes());
        grp.extend_from_slice(&val.to_le_bytes());
    }
    if w > h {
        grp.extend_from_slice(&0x301Du16.to_le_bytes());
        grp.push(2); // dmOrientLandscape
    }
    let mut out = Vec::with_capacity(2 + grp.len());
    out.extend_from_slice(&(grp.len() as u16).to_le_bytes());
    out.extend_from_slice(&grp);
    out
}

fn build_stsh() -> Vec<u8> {
    const STYLES: [(u16, &str); 7] = [
        (0, "Normal"),
        (1, "heading 1"),
        (2, "heading 2"),
        (3, "heading 3"),
        (4, "heading 4"),
        (5, "heading 5"),
        (6, "heading 6"),
    ];
    let mut out = Vec::with_capacity(320);
    out.extend_from_slice(&18u16.to_le_bytes()); // cbStshi
    out.extend_from_slice(&(STYLES.len() as u16).to_le_bytes()); // cstd
    out.extend_from_slice(&10u16.to_le_bytes()); // cbSTDBaseInFile
    out.extend_from_slice(&1u16.to_le_bytes()); // fStdStylenamesWritten
    out.extend_from_slice(&(STYLES.len() as u16).to_le_bytes()); // stiMaxWhenSaved
    out.extend_from_slice(&10u16.to_le_bytes()); // istdMaxFixedWhenSaved
    out.extend_from_slice(&2u16.to_le_bytes()); // nVerBuiltInNamesWhenSaved
    out.extend_from_slice(&[0u8; 6]); // ftcAsci, ftcFE, ftcOther

    for &(sti, name) in &STYLES {
        let name16: Vec<u16> = name.encode_utf16().collect();
        let cb_std = 10 + 2 + (name16.len() + 1) * 2;
        let word0: u16 = sti & 0x0FFF;
        let base_istd: u16 = if sti == 0 { 0x0FFF } else { 0 };
        let word1: u16 = (base_istd << 4) | 0x0001; // stk = 1 (paragraph)
        let word2: u16 = 0; // istdNext = 0 | cupx = 0
        out.extend_from_slice(&(cb_std as u16).to_le_bytes());
        out.extend_from_slice(&word0.to_le_bytes());
        out.extend_from_slice(&word1.to_le_bytes());
        out.extend_from_slice(&word2.to_le_bytes());
        out.extend_from_slice(&(cb_std as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(name16.len() as u16).to_le_bytes());
        for u in name16 {
            out.extend_from_slice(&u.to_le_bytes());
        }
        out.extend_from_slice(&0u16.to_le_bytes());
    }
    out
}

fn build_dop97() -> Vec<u8> {
    let mut dop = vec![0u8; 500];
    w_u16(&mut dop, 10, 720);
    dop
}

fn single_empty_fkp(fc_first: u32, fc_lim: u32) -> [u8; PAGE] {
    let mut page = [0u8; PAGE];
    w_u32(&mut page, 0, fc_first);
    w_u32(&mut page, 4, fc_lim);
    page[PAGE - 1] = 1;
    page
}

fn pack_chpx_fkps(
    runs: &[ChpSpan],
    fallback_start: u32,
    fallback_end: u32,
) -> Vec<(u32, u32, [u8; PAGE])> {
    if runs.is_empty() {
        return vec![(
            fallback_start,
            fallback_end,
            single_empty_fkp(fallback_start, fallback_end),
        )];
    }
    let mut pages = Vec::new();
    let mut idx = 0usize;
    while idx < runs.len() {
        let mut page = [0u8; PAGE];
        let mut heap_pos = 510usize;
        let mut dedup: BTreeMap<&[u8], u8> = BTreeMap::new();
        let mut fcs: Vec<u32> = Vec::new();
        let mut offsets: Vec<u8> = Vec::new();

        while idx < runs.len() && offsets.len() < 100 {
            let r = &runs[idx];
            let grp = if r.grpprl.len() > 250 {
                &r.grpprl[..0]
            } else {
                r.grpprl.as_slice()
            };
            let next_crun = offsets.len() + 1;
            let meta_end = (next_crun + 1) * 4 + next_crun;

            let word_off = if grp.is_empty() {
                0u8
            } else if let Some(&cached) = dedup.get(grp) {
                cached
            } else {
                let need = 1 + grp.len();
                let mut cand = heap_pos.saturating_sub(need);
                if (cand & 1) != 0 {
                    cand = cand.saturating_sub(1);
                }
                if cand < meta_end {
                    if offsets.is_empty() {
                        // Drop overly huge grpprl rather than looping forever.
                        0u8
                    } else {
                        break;
                    }
                } else {
                    page[cand] = grp.len() as u8;
                    page[cand + 1..cand + 1 + grp.len()].copy_from_slice(grp);
                    heap_pos = cand;
                    let off = (cand / 2) as u8;
                    dedup.insert(grp, off);
                    off
                }
            };
            if meta_end > heap_pos && !offsets.is_empty() {
                break;
            }
            if fcs.is_empty() {
                fcs.push(r.fc_start);
            }
            fcs.push(r.fc_end);
            offsets.push(word_off);
            idx += 1;
        }

        let crun = offsets.len();
        for (i, &fc) in fcs.iter().enumerate() {
            w_u32(&mut page, i * 4, fc);
        }
        let rgb_base = (crun + 1) * 4;
        for (i, &off) in offsets.iter().enumerate() {
            page[rgb_base + i] = off;
        }
        page[PAGE - 1] = crun as u8;
        pages.push((fcs[0], *fcs.last().unwrap_or(&fcs[0]), page));
    }
    pages
}

fn pack_papx_fkps(
    runs: &[PapSpan],
    fallback_start: u32,
    fallback_end: u32,
) -> Vec<(u32, u32, [u8; PAGE])> {
    if runs.is_empty() {
        return vec![(
            fallback_start,
            fallback_end,
            single_empty_fkp(fallback_start, fallback_end),
        )];
    }
    let mut pages = Vec::new();
    let mut idx = 0usize;
    while idx < runs.len() {
        let mut page = [0u8; PAGE];
        let mut heap_pos = 510usize;
        let mut dedup: BTreeMap<Vec<u8>, u8> = BTreeMap::new();
        let mut fcs: Vec<u32> = Vec::new();
        let mut offsets: Vec<u8> = Vec::new();

        while idx < runs.len() && offsets.len() < 29 {
            let r = &runs[idx];
            let mut full = Vec::with_capacity(2 + r.grpprl.len());
            full.extend_from_slice(&r.istd.to_le_bytes());
            full.extend_from_slice(&r.grpprl);
            if full.len() > 460 {
                full.truncate(2);
            }
            let next_crun = offsets.len() + 1;
            let meta_end = (next_crun + 1) * 4 + next_crun * 13;

            let word_off = if let Some(&cached) = dedup.get(&full) {
                cached
            } else {
                let is_even = (full.len() & 1) == 0;
                let need = if is_even {
                    2 + full.len()
                } else {
                    1 + full.len()
                };
                let mut cand = heap_pos.saturating_sub(need);
                if (cand & 1) != 0 {
                    cand = cand.saturating_sub(1);
                }
                if cand < meta_end {
                    if offsets.is_empty() {
                        0u8
                    } else {
                        break;
                    }
                } else {
                    if is_even {
                        page[cand] = 0;
                        page[cand + 1] = (full.len() / 2) as u8;
                        page[cand + 2..cand + 2 + full.len()].copy_from_slice(&full);
                    } else {
                        page[cand] = full.len().div_ceil(2) as u8;
                        page[cand + 1..cand + 1 + full.len()].copy_from_slice(&full);
                    }
                    heap_pos = cand;
                    let off = (cand / 2) as u8;
                    dedup.insert(full, off);
                    off
                }
            };
            if meta_end > heap_pos && !offsets.is_empty() {
                break;
            }
            if fcs.is_empty() {
                fcs.push(r.fc_start);
            }
            fcs.push(r.fc_end);
            offsets.push(word_off);
            idx += 1;
        }

        let crun = offsets.len();
        for (i, &fc) in fcs.iter().enumerate() {
            w_u32(&mut page, i * 4, fc);
        }
        let bx_base = (crun + 1) * 4;
        for (i, &off) in offsets.iter().enumerate() {
            page[bx_base + i * 13] = off;
        }
        page[PAGE - 1] = crun as u8;
        pages.push((fcs[0], *fcs.last().unwrap_or(&fcs[0]), page));
    }
    pages
}

fn build_plcf_bte(entries: &[(u32, u32, u32)]) -> Vec<u8> {
    let mut out = Vec::with_capacity((entries.len() + 1) * 4 + entries.len() * 4);
    for (i, &(fc0, fc1, _)) in entries.iter().enumerate() {
        if i == 0 {
            out.extend_from_slice(&fc0.to_le_bytes());
        }
        out.extend_from_slice(&fc1.to_le_bytes());
    }
    for &(_, _, pn) in entries {
        out.extend_from_slice(&pn.to_le_bytes());
    }
    out
}

/// Serializes a [`WordDocument`] into valid `[MS-DOC]` (Word 97–2003) CFB bytes
/// under explicit [`DocWriteLimits`].
pub fn write_doc_bytes(
    doc: &WordDocument,
    limits: &DocWriteLimits,
) -> Result<Vec<u8>, DocBinError> {
    let mut acc = StreamAcc::new(limits);
    acc.emit_blocks(&doc.body.blocks, false)?;
    if acc.text16.is_empty() {
        let empty = Paragraph::default();
        acc.emit_paragraph(&empty, false, 0x000D)?;
    }

    let ccp = to_u32(acc.text16.len(), "character count overflow")?;
    let mut word = build_word_head();
    let text_fc = word.len();
    for &unit in &acc.text16 {
        word.extend_from_slice(&unit.to_le_bytes());
    }
    let text_end_fc = word.len();
    pad_to(&mut word, PAGE);

    let sepx = build_sepx(doc.body.final_sect_pr.as_ref());
    let sepx_fc = word.len();
    word.extend_from_slice(&sepx);
    pad_to(&mut word, PAGE);

    let chpx_pages = pack_chpx_fkps(&acc.chp_runs, text_fc as u32, text_end_fc as u32);
    let mut chpx_bte: Vec<(u32, u32, u32)> = Vec::with_capacity(chpx_pages.len());
    for (fc0, fc1, page) in chpx_pages {
        let pn = to_u32(word.len() / PAGE, "CHPX FKP page number overflow")?;
        word.extend_from_slice(&page);
        chpx_bte.push((fc0, fc1, pn));
    }

    let papx_pages = pack_papx_fkps(&acc.pap_runs, text_fc as u32, text_end_fc as u32);
    let mut papx_bte: Vec<(u32, u32, u32)> = Vec::with_capacity(papx_pages.len());
    for (fc0, fc1, page) in papx_pages {
        let pn = to_u32(word.len() / PAGE, "PAPX FKP page number overflow")?;
        word.extend_from_slice(&page);
        papx_bte.push((fc0, fc1, pn));
    }

    let lvc_pn = to_u32(word.len() / PAGE, "LVC FKP page number overflow")?;
    let lvc_page = single_empty_fkp(text_fc as u32, text_end_fc as u32);
    word.extend_from_slice(&lvc_page);

    let cb_mac = to_u32(word.len(), "WordDocument stream overflow")?;

    // ---- 1Table stream
    let mut table = Vec::new();
    let stsh = build_stsh();
    let stsh_fc = table.len();
    table.extend_from_slice(&stsh);

    // PlcfSed: 2 CPs (0, ccp) + 1 Sed (12 bytes: fn=0, fcSepx, fnMpr=0, fcMpr=0xFFFFFFFF).
    let plcf_sed_fc = table.len();
    table.extend_from_slice(&0u32.to_le_bytes());
    table.extend_from_slice(&ccp.to_le_bytes());
    table.extend_from_slice(&0u16.to_le_bytes());
    table.extend_from_slice(&to_u32(sepx_fc, "SEPX offset overflow")?.to_le_bytes());
    table.extend_from_slice(&0u16.to_le_bytes());
    table.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
    let plcf_sed_lcb = table.len() - plcf_sed_fc;

    let chpx_plc = build_plcf_bte(&chpx_bte);
    let chpx_plc_fc = table.len();
    table.extend_from_slice(&chpx_plc);

    let papx_plc = build_plcf_bte(&papx_bte);
    let papx_plc_fc = table.len();
    table.extend_from_slice(&papx_plc);

    let ffn = acc.fonts.encode_sttbf_ffn();
    let ffn_fc = table.len();
    table.extend_from_slice(&ffn);

    let dop = build_dop97();
    let dop_fc = table.len();
    table.extend_from_slice(&dop);

    // Clx: Pcdt tag (0x02) + lcb (16) + 2 CPs (0, ccp) + 1 Pcd (8 bytes: flags=0, fc=text_fc, prm=0).
    let clx_fc = table.len();
    table.push(0x02);
    table.extend_from_slice(&16u32.to_le_bytes());
    table.extend_from_slice(&0u32.to_le_bytes());
    table.extend_from_slice(&ccp.to_le_bytes());
    table.extend_from_slice(&0u16.to_le_bytes());
    table.extend_from_slice(&(text_fc as u32).to_le_bytes());
    table.extend_from_slice(&0u16.to_le_bytes());
    let clx_lcb = table.len() - clx_fc;

    let lvc_plc = build_plcf_bte(&[(text_fc as u32, text_end_fc as u32, lvc_pn)]);
    let lvc_plc_fc = table.len();
    table.extend_from_slice(&lvc_plc);

    // Patch FIB header fields.
    w_u32(&mut word, FIB_FC_MIN, text_fc as u32);
    w_u32(&mut word, FIB_FC_MAC, text_end_fc as u32);
    w_u32(&mut word, FIB_CB_MAC, cb_mac);
    w_u32(&mut word, FIB_CCP_TEXT, ccp);
    set_fc_lcb(&mut word, IDX_STSHF_ORIG, stsh_fc, stsh.len())?;
    set_fc_lcb(&mut word, IDX_STSHF, stsh_fc, stsh.len())?;
    set_fc_lcb(&mut word, IDX_PLCF_SED, plcf_sed_fc, plcf_sed_lcb)?;
    set_fc_lcb(&mut word, IDX_PLCF_BTE_CHPX, chpx_plc_fc, chpx_plc.len())?;
    set_fc_lcb(&mut word, IDX_PLCF_BTE_PAPX, papx_plc_fc, papx_plc.len())?;
    set_fc_lcb(&mut word, IDX_STTB_FFN, ffn_fc, ffn.len())?;
    set_fc_lcb(&mut word, IDX_DOP, dop_fc, dop.len())?;
    set_fc_lcb(&mut word, IDX_CLX, clx_fc, clx_lcb)?;
    set_fc_lcb(&mut word, IDX_PLCF_BTE_LVC, lvc_plc_fc, lvc_plc.len())?;

    if word.len().saturating_add(table.len()) > limits.max_output_bytes {
        return Err(DocBinError::WriteLimitExceeded(
            "serialized streams exceed max_output_bytes",
        ));
    }

    let cfb = build_cfb_v3_container(&[("WordDocument", &word), ("1Table", &table)]);
    if cfb.len() > limits.max_output_bytes {
        return Err(DocBinError::WriteLimitExceeded(
            "CFB container exceeds max_output_bytes",
        ));
    }
    Ok(cfb)
}

/// Converts `.docx` bytes into legacy `[MS-DOC]` binary `.doc` bytes using
/// default [`DocWriteLimits`].
pub fn convert_docx_to_doc_bytes(docx_bytes: &[u8]) -> Result<Vec<u8>, DocBinError> {
    convert_docx_to_doc_bytes_with_limits(docx_bytes, &DocWriteLimits::default())
}

/// Converts `.docx` bytes into legacy `[MS-DOC]` binary `.doc` bytes under
/// explicit [`DocWriteLimits`].
pub fn convert_docx_to_doc_bytes_with_limits(
    docx_bytes: &[u8],
    limits: &DocWriteLimits,
) -> Result<Vec<u8>, DocBinError> {
    use docx4_model::OpcPackageModelExt;
    let pkg_limits = PackageLimits::word_reader_compatible();
    let pkg = OpcPackage::open(docx_bytes, &pkg_limits)
        .map_err(|e| DocBinError::Bridge(format!("OPC open failed: {e}")))?;
    let doc = pkg
        .load_main_document(&pkg_limits.xml_limits)
        .map_err(|e| DocBinError::Bridge(format!("main document parse failed: {e}")))?;
    write_doc_bytes(&doc, limits)
}
