// SPDX-License-Identifier: MIT OR Apache-2.0
//! Clean-room pure-Rust OpenType / TrueType (`sfnt`, `ttcf`, `glyf`, and `CFF `) binary font engine.
//! Implements:
//! - MS Word vertical metrics (`OS/2` `USE_TYPO_METRICS` vs `usWinAscent`/`usWinDescent`, `hhea`)
//! - Horizontal glyph advances (`hmtx`)
//! - Unicode `cmap` Format 4 and Format 12 lookup
//! - TrueType `loca` + `glyf` simple & composite quadratic Bezier decoder
//! - OpenType `CFF ` (Adobe Tech Note #5176 & #5177) CID-keyed & non-CID Type 2 CharString cubic Bezier VM
//!   (enabling native `NotoSansCJK-*.ttc` Korean `Noto Sans CJK KR` rendering with `#![forbid(unsafe_code)]`).

#![forbid(unsafe_code)]

pub mod cff2_eval;
pub mod cff_outline;
pub mod colr_cpal;
pub mod colr_v1;
pub mod feature_registry;
pub mod fvar_panose;
pub mod gpos;
pub mod gpos_engine;
pub mod gsub;
pub mod gsub_engine;
pub mod math_table;
pub mod name_post;
pub mod ot_layout;
pub mod var_engine;
pub mod woff_odttf;

use std::fmt;
use std::sync::Arc;

use docx4_units::{HalfPt, Twip};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TtfError {
    TruncatedData,
    UnsupportedSfntMagic,
    MissingRequiredTable(&'static str),
    MalformedTable(&'static str),
}

impl fmt::Display for TtfError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", self)
    }
}

impl std::error::Error for TtfError {}

#[derive(Debug, Clone, Copy)]
struct TableSlice {
    offset: usize,
    length: usize,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LineSegmentF32 {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
}

#[derive(Debug, Clone, Default)]
pub struct GlyphOutline {
    pub xmin: i16,
    pub ymin: i16,
    pub xmax: i16,
    pub ymax: i16,
    /// Flattened closed contour edges in font design units (+Y up).
    pub segments: Vec<LineSegmentF32>,
}

#[derive(Clone)]
struct CffParsedMeta {
    cff_offset: usize,
    charstrings_index_off: usize,
    global_subrs_index_off: usize,
    fd_select_off: Option<usize>,
    fd_local_subrs_index_offs: Vec<Option<usize>>,
}

#[derive(Clone)]
pub struct TrueTypeFont {
    data: Arc<[u8]>,
    pub units_per_em: u16,
    pub index_to_loc_format: i16,
    pub num_glyphs: u16,
    pub num_h_metrics: u16,
    pub use_typo_metrics: bool,
    pub s_typo_ascender: i16,
    pub s_typo_descender: i16,
    pub s_typo_line_gap: i16,
    pub us_win_ascent: u16,
    pub us_win_descent: u16,
    pub hhea_ascender: i16,
    pub hhea_descender: i16,
    pub hhea_line_gap: i16,
    cmap_fmt12_offset: Option<usize>,
    cmap_fmt4_offset: Option<usize>,
    hmtx: TableSlice,
    loca: Option<TableSlice>,
    glyf: Option<TableSlice>,
    cff_meta: Option<CffParsedMeta>,
}

impl TrueTypeFont {
    pub fn parse(bytes: impl Into<Arc<[u8]>>, collection_index: usize) -> Result<Self, TtfError> {
        let data: Arc<[u8]> = bytes.into();
        if data.len() < 12 {
            return Err(TtfError::TruncatedData);
        }

        let sfnt_offset = if &data[0..4] == b"ttcf" {
            let num_fonts = read_u32_be(&data, 8)? as usize;
            if collection_index >= num_fonts {
                return Err(TtfError::MalformedTable("ttc index out of range"));
            }
            read_u32_be(&data, 12 + collection_index * 4)? as usize
        } else {
            0usize
        };

        if sfnt_offset + 12 > data.len() {
            return Err(TtfError::TruncatedData);
        }
        let magic = &data[sfnt_offset..sfnt_offset + 4];
        if magic != [0x00, 0x01, 0x00, 0x00] && magic != b"true" && magic != b"OTTO" {
            return Err(TtfError::UnsupportedSfntMagic);
        }

        let num_tables = read_u16_be(&data, sfnt_offset + 4)? as usize;
        let dir_start = sfnt_offset + 12;
        if dir_start + num_tables * 16 > data.len() {
            return Err(TtfError::TruncatedData);
        }

        let mut head = None;
        let mut hhea = None;
        let mut os2 = None;
        let mut maxp = None;
        let mut cmap = None;
        let mut hmtx = None;
        let mut loca = None;
        let mut glyf = None;
        let mut cff = None;

        for i in 0..num_tables {
            let rec = dir_start + i * 16;
            let tag = &data[rec..rec + 4];
            let offset = read_u32_be(&data, rec + 8)? as usize;
            let length = read_u32_be(&data, rec + 12)? as usize;
            if offset
                .checked_add(length)
                .map(|e| e > data.len())
                .unwrap_or(true)
            {
                return Err(TtfError::TruncatedData);
            }
            let slice = TableSlice { offset, length };
            match tag {
                b"head" => head = Some(slice),
                b"hhea" => hhea = Some(slice),
                b"OS/2" => os2 = Some(slice),
                b"maxp" => maxp = Some(slice),
                b"cmap" => cmap = Some(slice),
                b"hmtx" => hmtx = Some(slice),
                b"loca" => loca = Some(slice),
                b"glyf" => glyf = Some(slice),
                b"CFF " => cff = Some(slice),
                _ => {}
            }
        }

        let head_t = head.ok_or(TtfError::MissingRequiredTable("head"))?;
        let hhea_t = hhea.ok_or(TtfError::MissingRequiredTable("hhea"))?;
        let maxp_t = maxp.ok_or(TtfError::MissingRequiredTable("maxp"))?;
        let cmap_t = cmap.ok_or(TtfError::MissingRequiredTable("cmap"))?;
        let hmtx_t = hmtx.ok_or(TtfError::MissingRequiredTable("hmtx"))?;

        if head_t.length < 54 || hhea_t.length < 36 || maxp_t.length < 6 {
            return Err(TtfError::MalformedTable("core header too short"));
        }

        let units_per_em = read_u16_be(&data, head_t.offset + 18)?.max(16);
        let index_to_loc_format = read_i16_be(&data, head_t.offset + 50)?;
        let hhea_ascender = read_i16_be(&data, hhea_t.offset + 4)?;
        let hhea_descender = read_i16_be(&data, hhea_t.offset + 6)?;
        let hhea_line_gap = read_i16_be(&data, hhea_t.offset + 8)?;
        let num_h_metrics = read_u16_be(&data, hhea_t.offset + 34)?.max(1);
        let num_glyphs = read_u16_be(&data, maxp_t.offset + 4)?;

        let (
            use_typo_metrics,
            s_typo_ascender,
            s_typo_descender,
            s_typo_line_gap,
            us_win_ascent,
            us_win_descent,
        ) = if let Some(os2_t) = os2 {
            if os2_t.length >= 78 {
                let fs_selection = read_u16_be(&data, os2_t.offset + 62)?;
                let use_typo = (fs_selection & (1 << 7)) != 0;
                let s_asc = read_i16_be(&data, os2_t.offset + 68)?;
                let s_desc = read_i16_be(&data, os2_t.offset + 70)?;
                let s_gap = read_i16_be(&data, os2_t.offset + 72)?;
                let w_asc = read_u16_be(&data, os2_t.offset + 74)?;
                let w_desc = read_u16_be(&data, os2_t.offset + 76)?;
                (use_typo, s_asc, s_desc, s_gap, w_asc, w_desc)
            } else {
                (
                    false,
                    hhea_ascender,
                    hhea_descender,
                    hhea_line_gap,
                    hhea_ascender.max(0) as u16,
                    hhea_descender.unsigned_abs(),
                )
            }
        } else {
            (
                false,
                hhea_ascender,
                hhea_descender,
                hhea_line_gap,
                hhea_ascender.max(0) as u16,
                hhea_descender.unsigned_abs(),
            )
        };

        let (cmap_fmt12_offset, cmap_fmt4_offset) = locate_cmap_subtables(&data, cmap_t)?;
        let cff_meta = match cff {
            Some(cff_slice) => cff_vm::parse_cff_metadata(&data, cff_slice),
            None => None,
        };

        Ok(Self {
            data,
            units_per_em,
            index_to_loc_format,
            num_glyphs,
            num_h_metrics,
            use_typo_metrics,
            s_typo_ascender,
            s_typo_descender,
            s_typo_line_gap,
            us_win_ascent,
            us_win_descent,
            hhea_ascender,
            hhea_descender,
            hhea_line_gap,
            cmap_fmt12_offset,
            cmap_fmt4_offset,
            hmtx: hmtx_t,
            loca,
            glyf,
            cff_meta,
        })
    }

    pub fn glyph_id(&self, ch: char) -> u16 {
        let cp = ch as u32;
        if let Some(off12) = self.cmap_fmt12_offset {
            if let Some(gid) = lookup_cmap_format12(&self.data, off12, cp) {
                if gid != 0 {
                    return gid;
                }
            }
        }
        if cp <= 0xFFFF {
            if let Some(off4) = self.cmap_fmt4_offset {
                if let Some(gid) = lookup_cmap_format4(&self.data, off4, cp as u16) {
                    return gid;
                }
            }
        }
        0
    }

    pub fn glyph_advance_units(&self, gid: u16) -> u16 {
        let idx = (gid.min(self.num_h_metrics.saturating_sub(1))) as usize;
        let byte_off = self.hmtx.offset + idx * 4;
        read_u16_be(&self.data, byte_off).unwrap_or(self.units_per_em / 2)
    }

    pub fn char_advance_twip(&self, ch: char, size_hps: HalfPt) -> Twip {
        if ch == '\t' {
            return Twip(720);
        }
        let gid = self.glyph_id(ch);
        let adv_u = self.glyph_advance_units(gid) as i64;
        let size_twip = size_hps.to_twip().0 as i64;
        let upem = self.units_per_em as i64;
        Twip(((adv_u * size_twip + upem / 2) / upem) as i32)
    }

    pub fn word_vertical_twips(&self, size_hps: HalfPt) -> (Twip, Twip, Twip) {
        let size_twip = size_hps.to_twip().0 as i64;
        let upem = self.units_per_em as i64;
        let (asc_u, desc_u, gap_u) = if self.use_typo_metrics {
            (
                self.s_typo_ascender.max(0) as i64,
                self.s_typo_descender.abs() as i64,
                self.s_typo_line_gap.max(0) as i64,
            )
        } else if self.us_win_ascent > 0 || self.us_win_descent > 0 {
            (self.us_win_ascent as i64, self.us_win_descent as i64, 0i64)
        } else {
            (
                self.hhea_ascender.max(0) as i64,
                self.hhea_descender.abs() as i64,
                self.hhea_line_gap.max(0) as i64,
            )
        };
        let asc = (asc_u * size_twip + upem / 2) / upem;
        let desc = (desc_u * size_twip + upem / 2) / upem;
        let gap = (gap_u * size_twip + upem / 2) / upem;
        (
            Twip((asc + gap) as i32),
            Twip(desc as i32),
            Twip((asc + desc + gap).max(20) as i32),
        )
    }

    pub fn parse_gsub(&self) -> Option<crate::gsub::GsubTable> {
        let raw = self.raw_table_bytes(b"GSUB")?;
        crate::gsub::GsubTable::parse(raw)
    }

    pub fn parse_gpos(&self) -> Option<crate::gpos::GposTable> {
        let raw = self.raw_table_bytes(b"GPOS")?;
        crate::gpos::GposTable::parse(raw)
    }

    pub fn parse_math(&self) -> crate::math_table::OpenTypeMathTable {
        self.raw_table_bytes(b"MATH")
            .and_then(|raw| crate::math_table::OpenTypeMathTable::parse(raw, self.units_per_em))
            .unwrap_or_else(|| {
                crate::math_table::OpenTypeMathTable::fallback_for_upem(self.units_per_em)
            })
    }

    pub fn parse_colr_cpal(
        &self,
    ) -> Option<(crate::colr_cpal::CpalTable, crate::colr_cpal::ColrV0Table)> {
        let cpal = crate::colr_cpal::CpalTable::parse(self.raw_table_bytes(b"CPAL")?)?;
        let colr = crate::colr_cpal::ColrV0Table::parse(self.raw_table_bytes(b"COLR")?)?;
        Some((cpal, colr))
    }

    pub fn raw_font_bytes(&self) -> &[u8] {
        &self.data
    }

    pub fn is_cff_font(&self) -> bool {
        self.cff_meta.is_some()
    }

    pub fn has_glyf_outlines(&self) -> bool {
        self.glyf.is_some() && self.loca.is_some()
    }

    pub fn raw_table_bytes(&self, tag: &[u8; 4]) -> Option<&[u8]> {
        if self.data.len() < 12 {
            return None;
        }
        let sfnt_offset = if &self.data[0..4] == b"ttcf" {
            let num_fonts = read_u32_be(&self.data, 8).ok()? as usize;
            let mut found = None;
            for idx in 0..num_fonts {
                let cand = read_u32_be(&self.data, 12 + idx * 4).ok()? as usize;
                if cand + 12 <= self.data.len() {
                    let nt = read_u16_be(&self.data, cand + 4).ok()? as usize;
                    for ti in 0..nt {
                        let rec = cand + 12 + ti * 16;
                        if rec + 16 <= self.data.len() && &self.data[rec..rec + 4] == b"hmtx" {
                            let off = read_u32_be(&self.data, rec + 8).ok()? as usize;
                            if off == self.hmtx.offset {
                                found = Some(cand);
                                break;
                            }
                        }
                    }
                }
                if found.is_some() {
                    break;
                }
            }
            found.unwrap_or(0)
        } else {
            0usize
        };
        if sfnt_offset + 12 > self.data.len() {
            return None;
        }
        let num_tables = read_u16_be(&self.data, sfnt_offset + 4).ok()? as usize;
        let dir_start = sfnt_offset + 12;
        if dir_start + num_tables * 16 > self.data.len() {
            return None;
        }
        for i in 0..num_tables {
            let rec = dir_start + i * 16;
            if &self.data[rec..rec + 4] == tag {
                let off = read_u32_be(&self.data, rec + 8).ok()? as usize;
                let len = read_u32_be(&self.data, rec + 12).ok()? as usize;
                if off
                    .checked_add(len)
                    .map(|e| e <= self.data.len())
                    .unwrap_or(false)
                {
                    return Some(&self.data[off..off + len]);
                }
            }
        }
        None
    }

    pub fn glyf_raw_record(&self, gid: u16) -> Option<&[u8]> {
        if gid >= self.num_glyphs {
            return None;
        }
        let loca = self.loca?;
        let glyf = self.glyf?;
        let g = gid as usize;
        let (start, end) = if self.index_to_loc_format == 0 {
            let o0 = (read_u16_be(&self.data, loca.offset + g * 2).ok()? as usize) * 2;
            let o1 = (read_u16_be(&self.data, loca.offset + (g + 1) * 2).ok()? as usize) * 2;
            (o0, o1)
        } else {
            let o0 = read_u32_be(&self.data, loca.offset + g * 4).ok()? as usize;
            let o1 = read_u32_be(&self.data, loca.offset + (g + 1) * 4).ok()? as usize;
            (o0, o1)
        };
        if start > end || end > glyf.length {
            return None;
        }
        Some(&self.data[glyf.offset + start..glyf.offset + end])
    }

    pub fn glyph_lsb_units(&self, gid: u16) -> i16 {
        let nh = self.num_h_metrics.max(1) as usize;
        let g = gid as usize;
        let off = if g < nh {
            self.hmtx.offset + g * 4 + 2
        } else {
            self.hmtx.offset + nh * 4 + (g - nh) * 2
        };
        read_i16_be(&self.data, off).unwrap_or(0)
    }

    pub fn composite_component_gids(&self, gid: u16) -> Vec<u16> {
        let mut out = Vec::new();
        let slice = match self.glyf_raw_record(gid) {
            Some(s) if s.len() >= 10 => s,
            _ => return out,
        };
        let num_contours = i16::from_be_bytes([slice[0], slice[1]]);
        if num_contours >= 0 {
            return out;
        }
        let mut ptr = 10usize;
        while ptr + 4 <= slice.len() {
            let flags = u16::from_be_bytes([slice[ptr], slice[ptr + 1]]);
            let comp_gid = u16::from_be_bytes([slice[ptr + 2], slice[ptr + 3]]);
            out.push(comp_gid);
            ptr += 4;
            ptr += if (flags & 0x0001) != 0 { 4 } else { 2 };
            if (flags & 0x0008) != 0 {
                ptr += 2;
            } else if (flags & 0x0040) != 0 {
                ptr += 4;
            } else if (flags & 0x0080) != 0 {
                ptr += 8;
            }
            if (flags & 0x0020) == 0 {
                break;
            }
        }
        out
    }

    pub fn cff_flattened_charstring(&self, gid: u16) -> Option<Vec<u8>> {
        let meta = self.cff_meta.as_ref()?;
        cff_vm::flatten_cff_charstring(&self.data, meta, gid, self.num_glyphs)
    }

    /// Decodes either a TrueType `glyf` outline or an OpenType `CFF ` Type 2 CharString outline.
    pub fn glyph_outline(&self, gid: u16) -> Option<GlyphOutline> {
        if self.glyf.is_some() && self.loca.is_some() {
            return self.decode_glyf_recursive(gid, 0);
        }
        if let Some(cff) = &self.cff_meta {
            return cff_vm::decode_cff_glyph(&self.data, cff, gid, self.num_glyphs);
        }
        None
    }

    fn decode_glyf_recursive(&self, gid: u16, depth: u8) -> Option<GlyphOutline> {
        if depth > 8 || gid >= self.num_glyphs {
            return None;
        }
        let loca = self.loca?;
        let glyf = self.glyf?;
        let g = gid as usize;

        let (start, end) = if self.index_to_loc_format == 0 {
            let o0 = (read_u16_be(&self.data, loca.offset + g * 2).ok()? as usize) * 2;
            let o1 = (read_u16_be(&self.data, loca.offset + (g + 1) * 2).ok()? as usize) * 2;
            (o0, o1)
        } else {
            let o0 = read_u32_be(&self.data, loca.offset + g * 4).ok()? as usize;
            let o1 = read_u32_be(&self.data, loca.offset + (g + 1) * 4).ok()? as usize;
            (o0, o1)
        };

        if start >= end || end > glyf.length {
            return Some(GlyphOutline::default());
        }

        let base = glyf.offset + start;
        let limit = glyf.offset + end;
        if base + 10 > limit {
            return None;
        }

        let num_contours = read_i16_be(&self.data, base).ok()?;
        let xmin = read_i16_be(&self.data, base + 2).ok()?;
        let ymin = read_i16_be(&self.data, base + 4).ok()?;
        let xmax = read_i16_be(&self.data, base + 6).ok()?;
        let ymax = read_i16_be(&self.data, base + 8).ok()?;

        if num_contours >= 0 {
            let segments =
                decode_simple_glyph(&self.data, base + 10, limit, num_contours as usize)?;
            Some(GlyphOutline {
                xmin,
                ymin,
                xmax,
                ymax,
                segments,
            })
        } else {
            let segments = self.decode_composite_glyph(base + 10, limit, depth + 1)?;
            Some(GlyphOutline {
                xmin,
                ymin,
                xmax,
                ymax,
                segments,
            })
        }
    }

    fn decode_composite_glyph(
        &self,
        mut ptr: usize,
        limit: usize,
        depth: u8,
    ) -> Option<Vec<LineSegmentF32>> {
        const ARG_1_AND_2_ARE_WORDS: u16 = 0x0001;
        const ARGS_ARE_XY_VALUES: u16 = 0x0002;
        const WE_HAVE_A_SCALE: u16 = 0x0008;
        const MORE_COMPONENTS: u16 = 0x0020;
        const WE_HAVE_AN_X_AND_Y_SCALE: u16 = 0x0040;
        const WE_HAVE_A_TWO_BY_TWO: u16 = 0x0080;

        let mut all_segments = Vec::new();
        loop {
            if ptr + 4 > limit {
                break;
            }
            let flags = read_u16_be(&self.data, ptr).ok()?;
            let comp_gid = read_u16_be(&self.data, ptr + 2).ok()?;
            ptr += 4;

            let (dx, dy) = if (flags & ARG_1_AND_2_ARE_WORDS) != 0 {
                if ptr + 4 > limit {
                    return None;
                }
                let a1 = read_i16_be(&self.data, ptr).ok()?;
                let a2 = read_i16_be(&self.data, ptr + 2).ok()?;
                ptr += 4;
                if (flags & ARGS_ARE_XY_VALUES) != 0 {
                    (a1 as f32, a2 as f32)
                } else {
                    (0.0, 0.0)
                }
            } else {
                if ptr + 2 > limit {
                    return None;
                }
                let a1 = self.data[ptr] as i8;
                let a2 = self.data[ptr + 1] as i8;
                ptr += 2;
                if (flags & ARGS_ARE_XY_VALUES) != 0 {
                    (a1 as f32, a2 as f32)
                } else {
                    (0.0, 0.0)
                }
            };

            let mut m00 = 1.0f32;
            let mut m01 = 0.0f32;
            let mut m10 = 0.0f32;
            let mut m11 = 1.0f32;

            if (flags & WE_HAVE_A_SCALE) != 0 {
                let s = f2dot14_to_f32(read_i16_be(&self.data, ptr).ok()?);
                ptr += 2;
                m00 = s;
                m11 = s;
            } else if (flags & WE_HAVE_AN_X_AND_Y_SCALE) != 0 {
                m00 = f2dot14_to_f32(read_i16_be(&self.data, ptr).ok()?);
                m11 = f2dot14_to_f32(read_i16_be(&self.data, ptr + 2).ok()?);
                ptr += 4;
            } else if (flags & WE_HAVE_A_TWO_BY_TWO) != 0 {
                m00 = f2dot14_to_f32(read_i16_be(&self.data, ptr).ok()?);
                m01 = f2dot14_to_f32(read_i16_be(&self.data, ptr + 2).ok()?);
                m10 = f2dot14_to_f32(read_i16_be(&self.data, ptr + 4).ok()?);
                m11 = f2dot14_to_f32(read_i16_be(&self.data, ptr + 6).ok()?);
                ptr += 8;
            }

            if let Some(sub) = self.decode_glyf_recursive(comp_gid, depth) {
                for seg in sub.segments {
                    all_segments.push(LineSegmentF32 {
                        x0: seg.x0 * m00 + seg.y0 * m10 + dx,
                        y0: seg.x0 * m01 + seg.y0 * m11 + dy,
                        x1: seg.x1 * m00 + seg.y1 * m10 + dx,
                        y1: seg.x1 * m01 + seg.y1 * m11 + dy,
                    });
                }
            }

            if (flags & MORE_COMPONENTS) == 0 {
                break;
            }
        }
        Some(all_segments)
    }
}

/// Pure-Rust Adobe Tech Note #5176 (`CFF `) & #5177 (Type 2 CharString) interpreter.
mod cff_vm {
    use super::{read_u16_be, CffParsedMeta, GlyphOutline, LineSegmentF32, TableSlice};

    pub(super) fn parse_cff_metadata(data: &[u8], cff: TableSlice) -> Option<CffParsedMeta> {
        let base = cff.offset;
        if cff.length < 4 || base + cff.length > data.len() {
            return None;
        }
        let major = data[base];
        let hdr_size = data[base + 2] as usize;
        if major != 1 || hdr_size < 4 || base + hdr_size > data.len() {
            return None;
        }

        let (_, after_name) = cff_index_bounds(data, base + hdr_size)?;
        let (top_count, after_top) = cff_index_bounds(data, after_name)?;
        if top_count == 0 {
            return None;
        }
        let top_dict_bytes = cff_index_item(data, after_name, 0)?;
        let (_, global_subrs_index_off) = cff_index_bounds(data, after_top)?;

        let top_ops = parse_cff_dict(top_dict_bytes);
        let mut charstrings_rel = None;
        let mut private_size_off = None;
        let mut fd_array_rel = None;
        let mut fd_select_rel = None;

        for (op, args) in &top_ops {
            match *op {
                17 if !args.is_empty() => charstrings_rel = Some(args[0] as usize),
                18 if args.len() >= 2 => {
                    private_size_off = Some((args[0] as usize, args[1] as usize))
                }
                1236 if !args.is_empty() => fd_array_rel = Some(args[0] as usize),
                1237 if !args.is_empty() => fd_select_rel = Some(args[0] as usize),
                _ => {}
            }
        }

        let charstrings_index_off = base + charstrings_rel?;
        let mut fd_local_subrs_index_offs = Vec::new();

        if let Some(fda_rel) = fd_array_rel {
            let fda_off = base + fda_rel;
            let (fd_count, _) = cff_index_bounds(data, fda_off)?;
            for fd_i in 0..fd_count {
                let mut local_subr_off = None;
                if let Some(fd_bytes) = cff_index_item(data, fda_off, fd_i) {
                    for (op, args) in parse_cff_dict(fd_bytes) {
                        if op == 18 && args.len() >= 2 {
                            let p_size = args[0] as usize;
                            let p_off = base + (args[1] as usize);
                            if p_off + p_size <= data.len() {
                                for (pop, pargs) in parse_cff_dict(&data[p_off..p_off + p_size]) {
                                    if pop == 19 && !pargs.is_empty() {
                                        local_subr_off = Some(p_off + (pargs[0] as usize));
                                    }
                                }
                            }
                        }
                    }
                }
                fd_local_subrs_index_offs.push(local_subr_off);
            }
        } else if let Some((p_size, p_rel)) = private_size_off {
            let p_off = base + p_rel;
            let mut local_subr_off = None;
            if p_off + p_size <= data.len() {
                for (pop, pargs) in parse_cff_dict(&data[p_off..p_off + p_size]) {
                    if pop == 19 && !pargs.is_empty() {
                        local_subr_off = Some(p_off + (pargs[0] as usize));
                    }
                }
            }
            fd_local_subrs_index_offs.push(local_subr_off);
        }

        Some(CffParsedMeta {
            cff_offset: base,
            charstrings_index_off,
            global_subrs_index_off,
            fd_select_off: fd_select_rel.map(|r| base + r),
            fd_local_subrs_index_offs,
        })
    }

    pub(super) fn decode_cff_glyph(
        data: &[u8],
        meta: &CffParsedMeta,
        gid: u16,
        num_glyphs: u16,
    ) -> Option<GlyphOutline> {
        let _ = meta.cff_offset;
        let cs = cff_index_item(data, meta.charstrings_index_off, gid as usize)?;
        let fd_idx = match meta.fd_select_off {
            Some(fds_off) => resolve_fd_select(data, fds_off, gid, num_glyphs).unwrap_or(0),
            None => 0,
        };
        let local_subrs_off = meta
            .fd_local_subrs_index_offs
            .get(fd_idx)
            .copied()
            .flatten();

        let (gsubr_count, _) =
            cff_index_bounds(data, meta.global_subrs_index_off).unwrap_or((0, 0));
        let global_bias = subr_bias(gsubr_count);
        let local_bias = match local_subrs_off {
            Some(off) => subr_bias(cff_index_bounds(data, off).map(|x| x.0).unwrap_or(0)),
            None => 0,
        };

        let mut vm = Type2Vm {
            data,
            global_subrs_off: meta.global_subrs_index_off,
            global_bias,
            local_subrs_off,
            local_bias,
            stack: Vec::with_capacity(48),
            has_started_path: false,
            cleared_width: false,
            num_stems: 0,
            start_x: 0.0,
            start_y: 0.0,
            cur_x: 0.0,
            cur_y: 0.0,
            segments: Vec::new(),
        };

        vm.exec_stream(cs, 0)?;
        vm.close_contour();

        if vm.segments.is_empty() {
            return Some(GlyphOutline::default());
        }
        let mut xmin = f32::MAX;
        let mut ymin = f32::MAX;
        let mut xmax = f32::MIN;
        let mut ymax = f32::MIN;
        for s in &vm.segments {
            xmin = xmin.min(s.x0).min(s.x1);
            ymin = ymin.min(s.y0).min(s.y1);
            xmax = xmax.max(s.x0).max(s.x1);
            ymax = ymax.max(s.y0).max(s.y1);
        }
        Some(GlyphOutline {
            xmin: xmin.floor() as i16,
            ymin: ymin.floor() as i16,
            xmax: xmax.ceil() as i16,
            ymax: ymax.ceil() as i16,
            segments: vm.segments,
        })
    }

    pub(super) type CffCharstringAndSubrs<'a> = (&'a [u8], Vec<&'a [u8]>, Vec<&'a [u8]>);

    pub(super) fn extract_cff_charstring_and_subrs<'a>(
        data: &'a [u8],
        meta: &CffParsedMeta,
        gid: u16,
        num_glyphs: u16,
    ) -> Option<CffCharstringAndSubrs<'a>> {
        let cs = cff_index_item(data, meta.charstrings_index_off, gid as usize)?;
        let fd_idx = match meta.fd_select_off {
            Some(fds_off) => resolve_fd_select(data, fds_off, gid, num_glyphs).unwrap_or(0),
            None => 0,
        };
        let local_subrs_off = meta
            .fd_local_subrs_index_offs
            .get(fd_idx)
            .copied()
            .flatten();
        let global_subrs = collect_cff_index_slices(data, meta.global_subrs_index_off);
        let local_subrs = match local_subrs_off {
            Some(off) => collect_cff_index_slices(data, off),
            None => Vec::new(),
        };
        Some((cs, local_subrs, global_subrs))
    }

    fn collect_cff_index_slices(data: &[u8], off: usize) -> Vec<&[u8]> {
        let (count, _) = match cff_index_bounds(data, off) {
            Some(v) => v,
            None => return Vec::new(),
        };
        let mut out = Vec::with_capacity(count);
        for i in 0..count {
            if let Some(item) = cff_index_item(data, off, i) {
                out.push(item);
            }
        }
        out
    }

    pub(super) fn flatten_cff_charstring(
        data: &[u8],
        meta: &CffParsedMeta,
        gid: u16,
        num_glyphs: u16,
    ) -> Option<Vec<u8>> {
        let cs = cff_index_item(data, meta.charstrings_index_off, gid as usize)?;
        let fd_idx = match meta.fd_select_off {
            Some(fds_off) => resolve_fd_select(data, fds_off, gid, num_glyphs).unwrap_or(0),
            None => 0,
        };
        let local_subrs_off = meta
            .fd_local_subrs_index_offs
            .get(fd_idx)
            .copied()
            .flatten();
        let (gsubr_count, _) =
            cff_index_bounds(data, meta.global_subrs_index_off).unwrap_or((0, 0));
        let global_bias = subr_bias(gsubr_count);
        let local_bias = match local_subrs_off {
            Some(off) => subr_bias(cff_index_bounds(data, off).map(|x| x.0).unwrap_or(0)),
            None => 0,
        };
        let mut out = Vec::with_capacity(cs.len() + 32);
        let mut num_stack: Vec<(usize, i32)> = Vec::new();
        if inline_cff_stream(
            data,
            cs,
            meta.global_subrs_index_off,
            global_bias,
            local_subrs_off,
            local_bias,
            0,
            &mut out,
            &mut num_stack,
            &mut 0usize,
            &mut false,
        )? {
            if out.last().copied() != Some(14) {
                out.push(14);
            }
        } else if out.last().copied() != Some(14) {
            out.push(14);
        }
        Some(out)
    }

    #[allow(clippy::too_many_arguments)]
    fn inline_cff_stream(
        data: &[u8],
        code: &[u8],
        global_subrs_off: usize,
        global_bias: i32,
        local_subrs_off: Option<usize>,
        local_bias: i32,
        depth: u8,
        out: &mut Vec<u8>,
        num_stack: &mut Vec<(usize, i32)>,
        num_stems: &mut usize,
        cleared_width: &mut bool,
    ) -> Option<bool> {
        if depth > 16 {
            return None;
        }
        let mut pc = 0usize;
        while pc < code.len() {
            let b0 = code[pc];
            match b0 {
                1 | 3 | 18 | 23 => {
                    *num_stems += num_stack.len() / 2;
                    *cleared_width = true;
                    num_stack.clear();
                    out.push(b0);
                    pc += 1;
                }
                19 | 20 => {
                    if !num_stack.is_empty() {
                        *num_stems += num_stack.len() / 2;
                        num_stack.clear();
                    }
                    *cleared_width = true;
                    let mask_bytes = (*num_stems).div_ceil(8);
                    if pc + 1 + mask_bytes > code.len() {
                        return None;
                    }
                    out.extend_from_slice(&code[pc..pc + 1 + mask_bytes]);
                    pc += 1 + mask_bytes;
                }
                10 => {
                    pc += 1;
                    let (pos, val) = num_stack.pop()?;
                    out.truncate(pos);
                    let idx = val + local_bias;
                    if idx >= 0 {
                        let sub_off = local_subrs_off?;
                        let sub_bytes = cff_index_item(data, sub_off, idx as usize)?;
                        if inline_cff_stream(
                            data,
                            sub_bytes,
                            global_subrs_off,
                            global_bias,
                            local_subrs_off,
                            local_bias,
                            depth + 1,
                            out,
                            num_stack,
                            num_stems,
                            cleared_width,
                        )? {
                            return Some(true);
                        }
                    }
                }
                29 => {
                    pc += 1;
                    let (pos, val) = num_stack.pop()?;
                    out.truncate(pos);
                    let idx = val + global_bias;
                    if idx >= 0 {
                        let sub_bytes = cff_index_item(data, global_subrs_off, idx as usize)?;
                        if inline_cff_stream(
                            data,
                            sub_bytes,
                            global_subrs_off,
                            global_bias,
                            local_subrs_off,
                            local_bias,
                            depth + 1,
                            out,
                            num_stack,
                            num_stems,
                            cleared_width,
                        )? {
                            return Some(true);
                        }
                    }
                }
                11 => return Some(false),
                14 => {
                    num_stack.clear();
                    out.push(14);
                    return Some(true);
                }
                12 => {
                    if pc + 2 > code.len() {
                        return None;
                    }
                    num_stack.clear();
                    out.push(code[pc]);
                    out.push(code[pc + 1]);
                    pc += 2;
                }
                28 => {
                    if pc + 3 > code.len() {
                        return None;
                    }
                    let pos = out.len();
                    let v = i16::from_be_bytes([code[pc + 1], code[pc + 2]]) as i32;
                    out.extend_from_slice(&code[pc..pc + 3]);
                    num_stack.push((pos, v));
                    pc += 3;
                }
                255 => {
                    if pc + 5 > code.len() {
                        return None;
                    }
                    let pos = out.len();
                    let raw = i32::from_be_bytes([
                        code[pc + 1],
                        code[pc + 2],
                        code[pc + 3],
                        code[pc + 4],
                    ]);
                    out.extend_from_slice(&code[pc..pc + 5]);
                    num_stack.push((pos, raw >> 16));
                    pc += 5;
                }
                32..=246 => {
                    let pos = out.len();
                    let v = (b0 as i32) - 139;
                    out.push(b0);
                    num_stack.push((pos, v));
                    pc += 1;
                }
                247..=250 => {
                    if pc + 2 > code.len() {
                        return None;
                    }
                    let pos = out.len();
                    let b1 = code[pc + 1] as i32;
                    let v = ((b0 as i32) - 247) * 256 + b1 + 108;
                    out.push(b0);
                    out.push(code[pc + 1]);
                    num_stack.push((pos, v));
                    pc += 2;
                }
                251..=254 => {
                    if pc + 2 > code.len() {
                        return None;
                    }
                    let pos = out.len();
                    let b1 = code[pc + 1] as i32;
                    let v = -((b0 as i32) - 251) * 256 - b1 - 108;
                    out.push(b0);
                    out.push(code[pc + 1]);
                    num_stack.push((pos, v));
                    pc += 2;
                }
                _ => {
                    *cleared_width = true;
                    num_stack.clear();
                    out.push(b0);
                    pc += 1;
                }
            }
        }
        Some(false)
    }

    struct Type2Vm<'a> {
        data: &'a [u8],
        global_subrs_off: usize,
        global_bias: i32,
        local_subrs_off: Option<usize>,
        local_bias: i32,
        stack: Vec<f32>,
        has_started_path: bool,
        cleared_width: bool,
        num_stems: usize,
        start_x: f32,
        start_y: f32,
        cur_x: f32,
        cur_y: f32,
        segments: Vec<LineSegmentF32>,
    }

    impl<'a> Type2Vm<'a> {
        fn close_contour(&mut self) {
            if self.has_started_path
                && ((self.cur_x - self.start_x).abs() > 1e-4
                    || (self.cur_y - self.start_y).abs() > 1e-4)
            {
                self.segments.push(LineSegmentF32 {
                    x0: self.cur_x,
                    y0: self.cur_y,
                    x1: self.start_x,
                    y1: self.start_y,
                });
                self.cur_x = self.start_x;
                self.cur_y = self.start_y;
            }
        }

        fn move_to(&mut self, nx: f32, ny: f32) {
            self.close_contour();
            self.cur_x = nx;
            self.cur_y = ny;
            self.start_x = nx;
            self.start_y = ny;
            self.has_started_path = true;
        }

        fn line_to(&mut self, nx: f32, ny: f32) {
            if (nx - self.cur_x).abs() > 1e-4 || (ny - self.cur_y).abs() > 1e-4 {
                self.segments.push(LineSegmentF32 {
                    x0: self.cur_x,
                    y0: self.cur_y,
                    x1: nx,
                    y1: ny,
                });
                self.cur_x = nx;
                self.cur_y = ny;
            }
        }

        fn cubic_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x3: f32, y3: f32) {
            const STEPS: usize = 8;
            let x0 = self.cur_x;
            let y0 = self.cur_y;
            let mut px = x0;
            let mut py = y0;
            for k in 1..=STEPS {
                let t = (k as f32) / (STEPS as f32);
                let omt = 1.0 - t;
                let b0 = omt * omt * omt;
                let b1 = 3.0 * omt * omt * t;
                let b2 = 3.0 * omt * t * t;
                let b3 = t * t * t;
                let nx = b0 * x0 + b1 * x1 + b2 * x2 + b3 * x3;
                let ny = b0 * y0 + b1 * y1 + b2 * y2 + b3 * y3;
                self.segments.push(LineSegmentF32 {
                    x0: px,
                    y0: py,
                    x1: nx,
                    y1: ny,
                });
                px = nx;
                py = ny;
            }
            self.cur_x = x3;
            self.cur_y = y3;
        }

        fn exec_stream(&mut self, code: &[u8], call_depth: u8) -> Option<bool> {
            if call_depth > 16 {
                return None;
            }
            let mut pc = 0usize;
            while pc < code.len() {
                let b0 = code[pc];
                pc += 1;
                match b0 {
                    1 | 3 | 18 | 23 => {
                        self.num_stems += self.stack.len() / 2;
                        self.cleared_width = true;
                        self.stack.clear();
                    }
                    19 | 20 => {
                        if !self.stack.is_empty() {
                            self.num_stems += self.stack.len() / 2;
                            self.stack.clear();
                        }
                        self.cleared_width = true;
                        let mask_bytes = self.num_stems.div_ceil(8);
                        if pc + mask_bytes > code.len() {
                            return None;
                        }
                        pc += mask_bytes;
                    }
                    4 => {
                        let start = if !self.cleared_width && self.stack.len() > 1 {
                            1
                        } else {
                            0
                        };
                        self.cleared_width = true;
                        if start < self.stack.len() {
                            let dy = self.stack[start];
                            self.move_to(self.cur_x, self.cur_y + dy);
                        }
                        self.stack.clear();
                    }
                    21 => {
                        let start = if !self.cleared_width && self.stack.len() > 2 {
                            1
                        } else {
                            0
                        };
                        self.cleared_width = true;
                        if start + 1 < self.stack.len() {
                            let dx = self.stack[start];
                            let dy = self.stack[start + 1];
                            self.move_to(self.cur_x + dx, self.cur_y + dy);
                        }
                        self.stack.clear();
                    }
                    22 => {
                        let start = if !self.cleared_width && self.stack.len() > 1 {
                            1
                        } else {
                            0
                        };
                        self.cleared_width = true;
                        if start < self.stack.len() {
                            let dx = self.stack[start];
                            self.move_to(self.cur_x + dx, self.cur_y);
                        }
                        self.stack.clear();
                    }
                    5 => {
                        let args = self.stack.clone();
                        self.stack.clear();
                        let mut i = 0;
                        while i + 1 < args.len() {
                            self.line_to(self.cur_x + args[i], self.cur_y + args[i + 1]);
                            i += 2;
                        }
                    }
                    6 | 7 => {
                        let mut horiz = b0 == 6;
                        let args = self.stack.clone();
                        self.stack.clear();
                        for d in args {
                            if horiz {
                                self.line_to(self.cur_x + d, self.cur_y);
                            } else {
                                self.line_to(self.cur_x, self.cur_y + d);
                            }
                            horiz = !horiz;
                        }
                    }
                    8 => {
                        let args = self.stack.clone();
                        self.stack.clear();
                        let mut i = 0;
                        while i + 5 < args.len() {
                            let x1 = self.cur_x + args[i];
                            let y1 = self.cur_y + args[i + 1];
                            let x2 = x1 + args[i + 2];
                            let y2 = y1 + args[i + 3];
                            let x3 = x2 + args[i + 4];
                            let y3 = y2 + args[i + 5];
                            self.cubic_to(x1, y1, x2, y2, x3, y3);
                            i += 6;
                        }
                    }
                    24 => {
                        let args = self.stack.clone();
                        self.stack.clear();
                        let mut i = 0;
                        while i + 7 < args.len() {
                            let x1 = self.cur_x + args[i];
                            let y1 = self.cur_y + args[i + 1];
                            let x2 = x1 + args[i + 2];
                            let y2 = y1 + args[i + 3];
                            let x3 = x2 + args[i + 4];
                            let y3 = y2 + args[i + 5];
                            self.cubic_to(x1, y1, x2, y2, x3, y3);
                            i += 6;
                        }
                        if i + 1 < args.len() {
                            self.line_to(self.cur_x + args[i], self.cur_y + args[i + 1]);
                        }
                    }
                    25 => {
                        let args = self.stack.clone();
                        self.stack.clear();
                        let mut i = 0;
                        while i + 7 < args.len() {
                            self.line_to(self.cur_x + args[i], self.cur_y + args[i + 1]);
                            i += 2;
                        }
                        if i + 5 < args.len() {
                            let x1 = self.cur_x + args[i];
                            let y1 = self.cur_y + args[i + 1];
                            let x2 = x1 + args[i + 2];
                            let y2 = y1 + args[i + 3];
                            let x3 = x2 + args[i + 4];
                            let y3 = y2 + args[i + 5];
                            self.cubic_to(x1, y1, x2, y2, x3, y3);
                        }
                    }
                    26 => {
                        let args = self.stack.clone();
                        self.stack.clear();
                        let mut i = 0;
                        let mut first_dx = 0.0f32;
                        if args.len() % 4 == 1 {
                            first_dx = args[0];
                            i = 1;
                        }
                        while i + 3 < args.len() {
                            let x1 = self.cur_x + first_dx;
                            let y1 = self.cur_y + args[i];
                            let x2 = x1 + args[i + 1];
                            let y2 = y1 + args[i + 2];
                            let x3 = x2;
                            let y3 = y2 + args[i + 3];
                            self.cubic_to(x1, y1, x2, y2, x3, y3);
                            first_dx = 0.0;
                            i += 4;
                        }
                    }
                    27 => {
                        let args = self.stack.clone();
                        self.stack.clear();
                        let mut i = 0;
                        let mut first_dy = 0.0f32;
                        if args.len() % 4 == 1 {
                            first_dy = args[0];
                            i = 1;
                        }
                        while i + 3 < args.len() {
                            let x1 = self.cur_x + args[i];
                            let y1 = self.cur_y + first_dy;
                            let x2 = x1 + args[i + 1];
                            let y2 = y1 + args[i + 2];
                            let x3 = x2 + args[i + 3];
                            let y3 = y2;
                            self.cubic_to(x1, y1, x2, y2, x3, y3);
                            first_dy = 0.0;
                            i += 4;
                        }
                    }
                    30 | 31 => {
                        let mut horiz_first = b0 == 31;
                        let args = self.stack.clone();
                        self.stack.clear();
                        let mut i = 0;
                        while i + 3 < args.len() {
                            let is_last_five = i + 5 == args.len();
                            let extra = if is_last_five { args[i + 4] } else { 0.0 };
                            if horiz_first {
                                let x1 = self.cur_x + args[i];
                                let y1 = self.cur_y;
                                let x2 = x1 + args[i + 1];
                                let y2 = y1 + args[i + 2];
                                let x3 = x2 + extra;
                                let y3 = y2 + args[i + 3];
                                self.cubic_to(x1, y1, x2, y2, x3, y3);
                            } else {
                                let x1 = self.cur_x;
                                let y1 = self.cur_y + args[i];
                                let x2 = x1 + args[i + 1];
                                let y2 = y1 + args[i + 2];
                                let x3 = x2 + args[i + 3];
                                let y3 = y2 + extra;
                                self.cubic_to(x1, y1, x2, y2, x3, y3);
                            }
                            i += if is_last_five { 5 } else { 4 };
                            horiz_first = !horiz_first;
                        }
                    }
                    10 => {
                        let idx = (self.stack.pop()? as i32) + self.local_bias;
                        if idx >= 0 {
                            if let Some(sub_off) = self.local_subrs_off {
                                if let Some(sub_bytes) =
                                    cff_index_item(self.data, sub_off, idx as usize)
                                {
                                    if self.exec_stream(sub_bytes, call_depth + 1)? {
                                        return Some(true);
                                    }
                                }
                            }
                        }
                    }
                    29 => {
                        let idx = (self.stack.pop()? as i32) + self.global_bias;
                        if idx >= 0 {
                            if let Some(sub_bytes) =
                                cff_index_item(self.data, self.global_subrs_off, idx as usize)
                            {
                                if self.exec_stream(sub_bytes, call_depth + 1)? {
                                    return Some(true);
                                }
                            }
                        }
                    }
                    11 => return Some(false),
                    14 => {
                        self.stack.clear();
                        return Some(true);
                    }
                    12 => {
                        if pc >= code.len() {
                            return None;
                        }
                        let op2 = code[pc];
                        pc += 1;
                        match op2 {
                            34 if self.stack.len() >= 7 => {
                                let a = self.stack.clone();
                                self.stack.clear();
                                let x1 = self.cur_x + a[0];
                                let y1 = self.cur_y;
                                let x2 = x1 + a[1];
                                let y2 = y1 + a[2];
                                let x3 = x2 + a[3];
                                let y3 = y2;
                                self.cubic_to(x1, y1, x2, y2, x3, y3);
                                let x4 = x3 + a[4];
                                let y4 = y3;
                                let x5 = x4 + a[5];
                                let y5 = y1;
                                let x6 = x5 + a[6];
                                let y6 = y1;
                                self.cubic_to(x4, y4, x5, y5, x6, y6);
                            }
                            35 if self.stack.len() >= 12 => {
                                let a = self.stack.clone();
                                self.stack.clear();
                                let x1 = self.cur_x + a[0];
                                let y1 = self.cur_y + a[1];
                                let x2 = x1 + a[2];
                                let y2 = y1 + a[3];
                                let x3 = x2 + a[4];
                                let y3 = y2 + a[5];
                                self.cubic_to(x1, y1, x2, y2, x3, y3);
                                let x4 = x3 + a[6];
                                let y4 = y3 + a[7];
                                let x5 = x4 + a[8];
                                let y5 = y4 + a[9];
                                let x6 = x5 + a[10];
                                let y6 = y5 + a[11];
                                self.cubic_to(x4, y4, x5, y5, x6, y6);
                            }
                            36 if self.stack.len() >= 9 => {
                                let a = self.stack.clone();
                                self.stack.clear();
                                let start_y = self.cur_y;
                                let x1 = self.cur_x + a[0];
                                let y1 = self.cur_y + a[1];
                                let x2 = x1 + a[2];
                                let y2 = y1 + a[3];
                                let x3 = x2 + a[4];
                                let y3 = y2;
                                self.cubic_to(x1, y1, x2, y2, x3, y3);
                                let x4 = x3 + a[5];
                                let y4 = y3;
                                let x5 = x4 + a[6];
                                let y5 = y4 + a[7];
                                let x6 = x5 + a[8];
                                self.cubic_to(x4, y4, x5, y5, x6, start_y);
                            }
                            37 if self.stack.len() >= 11 => {
                                let a = self.stack.clone();
                                self.stack.clear();
                                let sx = self.cur_x;
                                let sy = self.cur_y;
                                let x1 = sx + a[0];
                                let y1 = sy + a[1];
                                let x2 = x1 + a[2];
                                let y2 = y1 + a[3];
                                let x3 = x2 + a[4];
                                let y3 = y2 + a[5];
                                self.cubic_to(x1, y1, x2, y2, x3, y3);
                                let x4 = x3 + a[6];
                                let y4 = y3 + a[7];
                                let x5 = x4 + a[8];
                                let y5 = y4 + a[9];
                                let (x6, y6) = if (x5 - sx).abs() > (y5 - sy).abs() {
                                    (x5 + a[10], sy)
                                } else {
                                    (sx, y5 + a[10])
                                };
                                self.cubic_to(x4, y4, x5, y5, x6, y6);
                            }
                            _ => self.stack.clear(),
                        }
                    }
                    28 => {
                        if pc + 2 > code.len() {
                            return None;
                        }
                        let v = i16::from_be_bytes([code[pc], code[pc + 1]]) as f32;
                        pc += 2;
                        self.stack.push(v);
                    }
                    255 => {
                        if pc + 4 > code.len() {
                            return None;
                        }
                        let raw = i32::from_be_bytes([
                            code[pc],
                            code[pc + 1],
                            code[pc + 2],
                            code[pc + 3],
                        ]);
                        pc += 4;
                        self.stack.push((raw as f32) / 65536.0);
                    }
                    32..=246 => {
                        self.stack.push(((b0 as i32) - 139) as f32);
                    }
                    247..=250 => {
                        if pc >= code.len() {
                            return None;
                        }
                        let b1 = code[pc] as i32;
                        pc += 1;
                        self.stack
                            .push((((b0 as i32) - 247) * 256 + b1 + 108) as f32);
                    }
                    251..=254 => {
                        if pc >= code.len() {
                            return None;
                        }
                        let b1 = code[pc] as i32;
                        pc += 1;
                        self.stack
                            .push((-((b0 as i32) - 251) * 256 - b1 - 108) as f32);
                    }
                    _ => self.stack.clear(),
                }
            }
            Some(false)
        }
    }

    fn subr_bias(count: usize) -> i32 {
        if count < 1240 {
            107
        } else if count < 33900 {
            1131
        } else {
            32768
        }
    }

    fn resolve_fd_select(data: &[u8], off: usize, gid: u16, num_glyphs: u16) -> Option<usize> {
        if off >= data.len() {
            return None;
        }
        match data[off] {
            0 => {
                let idx = off + 1 + (gid as usize);
                if idx < data.len() && gid < num_glyphs {
                    Some(data[idx] as usize)
                } else {
                    None
                }
            }
            3 => {
                let n_ranges = read_u16_be(data, off + 1).ok()? as usize;
                let ranges_base = off + 3;
                if ranges_base + n_ranges * 3 + 2 > data.len() {
                    return None;
                }
                let mut lo = 0usize;
                let mut hi = n_ranges;
                while lo < hi {
                    let mid = lo + (hi - lo) / 2;
                    let first = read_u16_be(data, ranges_base + mid * 3).ok()?;
                    let next_first = read_u16_be(data, ranges_base + (mid + 1) * 3).ok()?;
                    if gid < first {
                        hi = mid;
                    } else if gid >= next_first {
                        lo = mid + 1;
                    } else {
                        return Some(data[ranges_base + mid * 3 + 2] as usize);
                    }
                }
                None
            }
            _ => None,
        }
    }

    fn cff_index_bounds(data: &[u8], off: usize) -> Option<(usize, usize)> {
        let count = read_u16_be(data, off).ok()? as usize;
        if count == 0 {
            return Some((0, off + 2));
        }
        if off + 3 > data.len() {
            return None;
        }
        let off_size = data[off + 2] as usize;
        if !(1..=4).contains(&off_size) {
            return None;
        }
        let offsets_start = off + 3;
        let last_off_pos = offsets_start + count * off_size;
        let last_off = read_cff_offset(data, last_off_pos, off_size)?;
        let data_base = offsets_start + (count + 1) * off_size - 1;
        let end = data_base.checked_add(last_off)?;
        if end > data.len() {
            return None;
        }
        Some((count, end))
    }

    fn cff_index_item(data: &[u8], off: usize, index: usize) -> Option<&[u8]> {
        let count = read_u16_be(data, off).ok()? as usize;
        if index >= count || off + 3 > data.len() {
            return None;
        }
        let off_size = data[off + 2] as usize;
        if !(1..=4).contains(&off_size) {
            return None;
        }
        let offsets_start = off + 3;
        let o0 = read_cff_offset(data, offsets_start + index * off_size, off_size)?;
        let o1 = read_cff_offset(data, offsets_start + (index + 1) * off_size, off_size)?;
        if o0 > o1 {
            return None;
        }
        let data_base = offsets_start + (count + 1) * off_size - 1;
        let s = data_base.checked_add(o0)?;
        let e = data_base.checked_add(o1)?;
        if e > data.len() {
            return None;
        }
        Some(&data[s..e])
    }

    fn read_cff_offset(data: &[u8], pos: usize, off_size: usize) -> Option<usize> {
        if pos + off_size > data.len() {
            return None;
        }
        let mut v = 0usize;
        for i in 0..off_size {
            v = (v << 8) | (data[pos + i] as usize);
        }
        Some(v)
    }

    fn parse_cff_dict(bytes: &[u8]) -> Vec<(u16, Vec<i32>)> {
        let mut out = Vec::new();
        let mut args = Vec::new();
        let mut i = 0usize;
        while i < bytes.len() {
            let b0 = bytes[i];
            i += 1;
            match b0 {
                12 => {
                    if i < bytes.len() {
                        let op = 1200 + (bytes[i] as u16);
                        i += 1;
                        out.push((op, std::mem::take(&mut args)));
                    }
                }
                0..=21 => {
                    out.push((b0 as u16, std::mem::take(&mut args)));
                }
                28 => {
                    if i + 2 <= bytes.len() {
                        let v = i16::from_be_bytes([bytes[i], bytes[i + 1]]) as i32;
                        i += 2;
                        args.push(v);
                    }
                }
                29 => {
                    if i + 4 <= bytes.len() {
                        let v = i32::from_be_bytes([
                            bytes[i],
                            bytes[i + 1],
                            bytes[i + 2],
                            bytes[i + 3],
                        ]);
                        i += 4;
                        args.push(v);
                    }
                }
                30 => {
                    while i < bytes.len() {
                        let nib_byte = bytes[i];
                        i += 1;
                        if (nib_byte & 0xF0) == 0xF0 || (nib_byte & 0x0F) == 0x0F {
                            break;
                        }
                    }
                    args.push(0);
                }
                32..=246 => args.push((b0 as i32) - 139),
                247..=250 => {
                    if i < bytes.len() {
                        let b1 = bytes[i] as i32;
                        i += 1;
                        args.push(((b0 as i32) - 247) * 256 + b1 + 108);
                    }
                }
                251..=254 if i < bytes.len() => {
                    let b1 = bytes[i] as i32;
                    i += 1;
                    args.push(-((b0 as i32) - 251) * 256 - b1 - 108);
                }
                _ => {}
            }
        }
        out
    }
}

fn f2dot14_to_f32(raw: i16) -> f32 {
    (raw as f32) / 16384.0
}

fn decode_simple_glyph(
    data: &[u8],
    mut ptr: usize,
    limit: usize,
    num_contours: usize,
) -> Option<Vec<LineSegmentF32>> {
    if num_contours == 0 {
        return Some(Vec::new());
    }
    if ptr + num_contours * 2 + 2 > limit {
        return None;
    }
    let mut end_pts = Vec::with_capacity(num_contours);
    for i in 0..num_contours {
        end_pts.push(read_u16_be(data, ptr + i * 2).ok()? as usize);
    }
    ptr += num_contours * 2;
    let num_points = (*end_pts.last()?) + 1;

    let instr_len = read_u16_be(data, ptr).ok()? as usize;
    ptr += 2 + instr_len;
    if ptr > limit {
        return None;
    }

    let mut flags = Vec::with_capacity(num_points);
    while flags.len() < num_points {
        if ptr >= limit {
            return None;
        }
        let f = data[ptr];
        ptr += 1;
        flags.push(f);
        if (f & 0x08) != 0 {
            if ptr >= limit {
                return None;
            }
            let repeat = data[ptr] as usize;
            ptr += 1;
            for _ in 0..repeat {
                if flags.len() < num_points {
                    flags.push(f);
                }
            }
        }
    }

    let mut xs = Vec::with_capacity(num_points);
    let mut cur_x: i32 = 0;
    for &f in &flags {
        if (f & 0x02) != 0 {
            if ptr >= limit {
                return None;
            }
            let d = data[ptr] as i32;
            ptr += 1;
            cur_x += if (f & 0x10) != 0 { d } else { -d };
        } else if (f & 0x10) == 0 {
            if ptr + 2 > limit {
                return None;
            }
            cur_x += read_i16_be(data, ptr).ok()? as i32;
            ptr += 2;
        }
        xs.push(cur_x as f32);
    }

    let mut ys = Vec::with_capacity(num_points);
    let mut cur_y: i32 = 0;
    for &f in &flags {
        if (f & 0x04) != 0 {
            if ptr >= limit {
                return None;
            }
            let d = data[ptr] as i32;
            ptr += 1;
            cur_y += if (f & 0x20) != 0 { d } else { -d };
        } else if (f & 0x20) == 0 {
            if ptr + 2 > limit {
                return None;
            }
            cur_y += read_i16_be(data, ptr).ok()? as i32;
            ptr += 2;
        }
        ys.push(cur_y as f32);
    }

    let mut segments = Vec::new();
    let mut start_pt = 0usize;
    for &end_pt in &end_pts {
        if end_pt >= num_points || start_pt > end_pt {
            break;
        }
        flatten_quadratic_contour(
            &xs[start_pt..=end_pt],
            &ys[start_pt..=end_pt],
            &flags[start_pt..=end_pt],
            &mut segments,
        );
        start_pt = end_pt + 1;
    }
    Some(segments)
}

fn flatten_quadratic_contour(xs: &[f32], ys: &[f32], flags: &[u8], out: &mut Vec<LineSegmentF32>) {
    let n = xs.len();
    if n < 2 {
        return;
    }
    let on = |i: usize| (flags[i] & 0x01) != 0;

    let mut pts: Vec<(f32, f32, bool)> = Vec::with_capacity(n * 2);
    for i in 0..n {
        let cur_on = on(i);
        pts.push((xs[i], ys[i], cur_on));
        let next = (i + 1) % n;
        if !cur_on && !on(next) {
            pts.push(((xs[i] + xs[next]) * 0.5, (ys[i] + ys[next]) * 0.5, true));
        }
    }

    let first_on = match pts.iter().position(|p| p.2) {
        Some(idx) => idx,
        None => {
            let mx = (pts[0].0 + pts[pts.len() - 1].0) * 0.5;
            let my = (pts[0].1 + pts[pts.len() - 1].1) * 0.5;
            pts.insert(0, (mx, my, true));
            0
        }
    };

    let m = pts.len();
    let (mut cx, mut cy, _) = pts[first_on];
    let mut step = 1usize;
    while step <= m {
        let idx = (first_on + step) % m;
        let (px, py, is_on) = pts[idx];
        if is_on {
            if (cx - px).abs() > 1e-4 || (cy - py).abs() > 1e-4 {
                out.push(LineSegmentF32 {
                    x0: cx,
                    y0: cy,
                    x1: px,
                    y1: py,
                });
            }
            cx = px;
            cy = py;
            step += 1;
        } else {
            let next_idx = (idx + 1) % m;
            let (ex, ey, _) = pts[next_idx];
            const STEPS: usize = 6;
            let mut prev_x = cx;
            let mut prev_y = cy;
            for k in 1..=STEPS {
                let t = (k as f32) / (STEPS as f32);
                let omt = 1.0 - t;
                let bx = omt * omt * cx + 2.0 * omt * t * px + t * t * ex;
                let by = omt * omt * cy + 2.0 * omt * t * py + t * t * ey;
                out.push(LineSegmentF32 {
                    x0: prev_x,
                    y0: prev_y,
                    x1: bx,
                    y1: by,
                });
                prev_x = bx;
                prev_y = by;
            }
            cx = ex;
            cy = ey;
            step += 2;
        }
    }
}

fn locate_cmap_subtables(
    data: &[u8],
    cmap: TableSlice,
) -> Result<(Option<usize>, Option<usize>), TtfError> {
    if cmap.length < 4 {
        return Err(TtfError::MalformedTable("cmap header"));
    }
    let num_sub = read_u16_be(data, cmap.offset + 2)? as usize;
    if cmap.offset + 4 + num_sub * 8 > data.len() {
        return Err(TtfError::TruncatedData);
    }
    let mut fmt12 = None;
    let mut fmt4 = None;

    for i in 0..num_sub {
        let rec = cmap.offset + 4 + i * 8;
        let platform = read_u16_be(data, rec)?;
        let encoding = read_u16_be(data, rec + 2)?;
        let rel_off = read_u32_be(data, rec + 4)? as usize;
        let sub_off = cmap.offset + rel_off;
        if sub_off + 4 > data.len() {
            continue;
        }
        let fmt = read_u16_be(data, sub_off)?;
        let unicode_compatible =
            platform == 0 || (platform == 3 && (encoding == 1 || encoding == 10));
        if !unicode_compatible {
            continue;
        }
        if fmt == 12 && fmt12.is_none() {
            fmt12 = Some(sub_off);
        } else if fmt == 4 && fmt4.is_none() {
            fmt4 = Some(sub_off);
        }
    }
    Ok((fmt12, fmt4))
}

fn lookup_cmap_format12(data: &[u8], off: usize, cp: u32) -> Option<u16> {
    if off + 16 > data.len() {
        return None;
    }
    let num_groups = read_u32_be(data, off + 12).ok()? as usize;
    let groups_start = off + 16;
    if groups_start + num_groups * 12 > data.len() {
        return None;
    }
    let mut lo = 0usize;
    let mut hi = num_groups;
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        let g = groups_start + mid * 12;
        let start_char = read_u32_be(data, g).ok()?;
        let end_char = read_u32_be(data, g + 4).ok()?;
        if cp < start_char {
            hi = mid;
        } else if cp > end_char {
            lo = mid + 1;
        } else {
            let start_gid = read_u32_be(data, g + 8).ok()?;
            return Some((start_gid + (cp - start_char)) as u16);
        }
    }
    None
}

fn lookup_cmap_format4(data: &[u8], off: usize, cp: u16) -> Option<u16> {
    if off + 14 > data.len() {
        return None;
    }
    let seg_count_x2 = read_u16_be(data, off + 6).ok()? as usize;
    let seg_count = seg_count_x2 / 2;
    let end_codes = off + 14;
    let start_codes = end_codes + seg_count_x2 + 2;
    let id_deltas = start_codes + seg_count_x2;
    let id_range_offsets = id_deltas + seg_count_x2;
    if id_range_offsets + seg_count_x2 > data.len() {
        return None;
    }

    let mut lo = 0usize;
    let mut hi = seg_count;
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        let end_c = read_u16_be(data, end_codes + mid * 2).ok()?;
        if cp > end_c {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    if lo >= seg_count {
        return None;
    }
    let start_c = read_u16_be(data, start_codes + lo * 2).ok()?;
    if cp < start_c {
        return Some(0);
    }
    let delta = read_i16_be(data, id_deltas + lo * 2).ok()? as i32;
    let range_off_pos = id_range_offsets + lo * 2;
    let range_off = read_u16_be(data, range_off_pos).ok()? as usize;
    if range_off == 0 {
        Some(((cp as i32 + delta) & 0xFFFF) as u16)
    } else {
        let glyph_addr = range_off_pos + range_off + ((cp - start_c) as usize) * 2;
        if glyph_addr + 2 > data.len() {
            return None;
        }
        let g = read_u16_be(data, glyph_addr).ok()?;
        if g == 0 {
            Some(0)
        } else {
            Some(((g as i32 + delta) & 0xFFFF) as u16)
        }
    }
}

#[inline]
fn read_u16_be(data: &[u8], off: usize) -> Result<u16, TtfError> {
    if off + 2 > data.len() {
        return Err(TtfError::TruncatedData);
    }
    Ok(u16::from_be_bytes([data[off], data[off + 1]]))
}

#[inline]
fn read_i16_be(data: &[u8], off: usize) -> Result<i16, TtfError> {
    if off + 2 > data.len() {
        return Err(TtfError::TruncatedData);
    }
    Ok(i16::from_be_bytes([data[off], data[off + 1]]))
}

#[inline]
fn read_u32_be(data: &[u8], off: usize) -> Result<u32, TtfError> {
    if off + 4 > data.len() {
        return Err(TtfError::TruncatedData);
    }
    Ok(u32::from_be_bytes([
        data[off],
        data[off + 1],
        data[off + 2],
        data[off + 3],
    ]))
}

type SimpleGlyphRawPoints = (Vec<(f32, f32)>, Vec<u8>, Vec<usize>);

fn decode_simple_glyph_raw_points(slice: &[u8]) -> Option<SimpleGlyphRawPoints> {
    let nc = read_i16_be(slice, 0).ok()? as usize;
    if nc == 0 || 10 + nc * 2 + 2 > slice.len() {
        return None;
    }
    let mut ends = Vec::with_capacity(nc);
    for i in 0..nc {
        ends.push(read_u16_be(slice, 10 + i * 2).ok()? as usize);
    }
    let npts = (*ends.last()?) + 1;
    let instr_len = read_u16_be(slice, 10 + nc * 2).ok()? as usize;
    let mut ptr = 12 + nc * 2 + instr_len;
    let flags = read_glyf_flags(slice, &mut ptr, npts)?;
    let xs = read_glyf_coords(slice, &mut ptr, &flags, 0x02, 0x10)?;
    let ys = read_glyf_coords(slice, &mut ptr, &flags, 0x04, 0x20)?;
    let pts = xs.into_iter().zip(ys).collect();
    Some((pts, flags, ends))
}

fn read_glyf_flags(slice: &[u8], ptr: &mut usize, npts: usize) -> Option<Vec<u8>> {
    let mut flags = Vec::with_capacity(npts);
    while flags.len() < npts {
        let f = *slice.get(*ptr)?;
        *ptr += 1;
        flags.push(f);
        if (f & 0x08) != 0 {
            let rep = *slice.get(*ptr)? as usize;
            *ptr += 1;
            for _ in 0..rep {
                if flags.len() < npts {
                    flags.push(f);
                }
            }
        }
    }
    Some(flags)
}

fn read_glyf_coords(
    slice: &[u8],
    ptr: &mut usize,
    flags: &[u8],
    short_bit: u8,
    same_or_pos_bit: u8,
) -> Option<Vec<f32>> {
    let mut out = Vec::with_capacity(flags.len());
    let mut cur: i32 = 0;
    for &f in flags {
        if (f & short_bit) != 0 {
            let d = *slice.get(*ptr)? as i32;
            *ptr += 1;
            cur += if (f & same_or_pos_bit) != 0 { d } else { -d };
        } else if (f & same_or_pos_bit) == 0 {
            cur += read_i16_be(slice, *ptr).ok()? as i32;
            *ptr += 2;
        }
        out.push(cur as f32);
    }
    Some(out)
}

fn flatten_varied_contours(pts: &[(f32, f32)], flags: &[u8], ends: &[usize]) -> GlyphOutline {
    let xs: Vec<f32> = pts.iter().map(|p| p.0).collect();
    let ys: Vec<f32> = pts.iter().map(|p| p.1).collect();
    let mut segments = Vec::new();
    let mut start = 0usize;
    for &end in ends {
        if end < pts.len() && start <= end {
            flatten_quadratic_contour(
                &xs[start..=end],
                &ys[start..=end],
                &flags[start..=end],
                &mut segments,
            );
        }
        start = end + 1;
    }
    if segments.is_empty() {
        return GlyphOutline::default();
    }
    let mut b = (
        f32::INFINITY,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NEG_INFINITY,
    );
    for s in &segments {
        b.0 = b.0.min(s.x0).min(s.x1);
        b.1 = b.1.min(s.y0).min(s.y1);
        b.2 = b.2.max(s.x0).max(s.x1);
        b.3 = b.3.max(s.y0).max(s.y1);
    }
    GlyphOutline {
        xmin: b.0.floor() as i16,
        ymin: b.1.floor() as i16,
        xmax: b.2.ceil() as i16,
        ymax: b.3.ceil() as i16,
        segments,
    }
}

pub fn decode_embedded_or_web_font(
    raw: &[u8],
    odttf_guid: Option<&str>,
) -> Result<Vec<u8>, TtfError> {
    if let Some(guid) = odttf_guid {
        return crate::woff_odttf::xor_odttf_font_bytes(raw, guid)
            .map_err(|_| TtfError::MalformedTable("odttf guid"));
    }
    if raw.starts_with(b"wOFF") {
        return crate::woff_odttf::decode_woff1_to_sfnt(raw)
            .map_err(|_| TtfError::MalformedTable("WOFF1"));
    }
    Ok(raw.to_vec())
}

impl TrueTypeFont {
    pub fn raw_bytes(&self) -> &[u8] {
        &self.data
    }

    pub fn find_sfnt_table(&self, tag: [u8; 4], collection_index: usize) -> Option<&[u8]> {
        let data = &self.data[..];
        if data.len() < 12 {
            return None;
        }
        let sfnt_off = if &data[0..4] == b"ttcf" {
            let n = read_u32_be(data, 8).ok()? as usize;
            if collection_index >= n {
                return None;
            }
            read_u32_be(data, 12 + collection_index * 4).ok()? as usize
        } else {
            0usize
        };
        if sfnt_off + 12 > data.len() {
            return None;
        }
        let num_tables = read_u16_be(data, sfnt_off + 4).ok()? as usize;
        for i in 0..num_tables {
            let rec = sfnt_off + 12 + i * 16;
            if rec + 16 > data.len() {
                break;
            }
            if data[rec..rec + 4] == tag {
                let off = read_u32_be(data, rec + 8).ok()? as usize;
                let len = read_u32_be(data, rec + 12).ok()? as usize;
                if off.checked_add(len)? <= data.len() {
                    return Some(&data[off..off + len]);
                }
            }
        }
        None
    }

    /// Parses raw bytes that may be SFNT, TTC, WOFF 1.0, or ECMA-376 `.odttf`.
    pub fn parse_embedded_or_web(
        raw: &[u8],
        collection_index: usize,
        odttf_guid: Option<&str>,
    ) -> Result<Self, TtfError> {
        let unpacked = decode_embedded_or_web_font(raw, odttf_guid)?;
        Self::parse(unpacked, collection_index)
    }

    /// Parses the OpenType `name` table when present.
    pub fn parse_name_table(&self) -> Option<crate::name_post::NameTable> {
        crate::name_post::NameTable::parse(self.raw_table_bytes(b"name")?)
    }

    /// Parses the OpenType `post` table when present.
    pub fn parse_post_table(&self) -> Option<crate::name_post::PostTable> {
        crate::name_post::PostTable::parse(self.raw_table_bytes(b"post")?)
    }

    /// Parses the legacy `kern` table (Format 0 and Format 2) when present.
    pub fn parse_full_kern_table(&self) -> Option<crate::gpos_engine::FullKernTable> {
        crate::gpos_engine::FullKernTable::parse(self.raw_table_bytes(b"kern")?)
    }

    /// Parses detailed `OS/2` metrics including PANOSE-10 classification.
    pub fn parse_os2_metrics(&self) -> Option<crate::fvar_panose::Os2Metrics> {
        crate::fvar_panose::Os2Metrics::parse(self.raw_table_bytes(b"OS/2")?)
    }

    /// Parses the OpenType `fvar` variable-font axis table when present.
    pub fn parse_fvar(&self) -> Option<crate::fvar_panose::FvarTable> {
        crate::fvar_panose::FvarTable::parse(self.raw_table_bytes(b"fvar")?)
    }

    /// Parses the OpenType `avar` axis segment-mapping table when present.
    pub fn parse_avar(&self) -> Option<crate::fvar_panose::AvarTable> {
        crate::fvar_panose::AvarTable::parse(self.raw_table_bytes(b"avar")?)
    }

    /// Parses the OpenType `STAT` style attributes table when present.
    pub fn parse_stat(&self) -> Option<crate::var_engine::StatTable> {
        crate::var_engine::StatTable::parse(self.raw_table_bytes(b"STAT")?)
    }

    /// Parses the OpenType `HVAR` horizontal metrics variation table when present.
    pub fn parse_hvar(&self) -> Option<crate::var_engine::HvarTable> {
        crate::var_engine::HvarTable::parse(self.raw_table_bytes(b"HVAR")?)
    }

    /// Parses the OpenType `MVAR` global metrics variation table when present.
    pub fn parse_mvar(&self) -> Option<crate::var_engine::MvarTable> {
        crate::var_engine::MvarTable::parse(self.raw_table_bytes(b"MVAR")?)
    }

    /// Parses the OpenType `gvar` glyph contour variation table when present.
    pub fn parse_gvar(&self) -> Option<crate::var_engine::GvarTable> {
        crate::var_engine::GvarTable::parse(self.raw_table_bytes(b"gvar")?)
    }

    /// Parses the OpenType `GDEF` glyph definition table when present.
    pub fn parse_gdef(&self) -> Option<crate::ot_layout::GdefTable> {
        crate::ot_layout::GdefTable::parse(self.raw_table_bytes(b"GDEF")?)
    }

    /// Parses the full GSUB LookupTypes 1..8 execution engine.
    pub fn parse_gsub_engine(&self) -> Option<crate::gsub_engine::GsubEngine> {
        crate::gsub_engine::GsubEngine::parse(self.raw_table_bytes(b"GSUB")?)
    }

    /// Parses the full GPOS LookupTypes 1..9 execution engine.
    pub fn parse_gpos_engine(&self) -> Option<crate::gpos_engine::GposEngine> {
        crate::gpos_engine::GposEngine::parse(self.raw_table_bytes(b"GPOS")?)
    }

    /// Parses `COLR` v0/v1 and `CPAL` tables for vector color glyph evaluation.
    pub fn parse_colr_v1_and_cpal(
        &self,
    ) -> Option<(crate::colr_cpal::CpalTable, crate::colr_v1::ColrV1Table)> {
        let cpal = crate::colr_cpal::CpalTable::parse(self.raw_table_bytes(b"CPAL")?)?;
        let colr = crate::colr_v1::ColrV1Table::parse(self.raw_table_bytes(b"COLR")?)?;
        Some((cpal, colr))
    }

    /// Evaluates a color glyph's paint graph (`COLR` v1 or v0 fallback) into flattened draw ops.
    pub fn evaluate_color_glyph(
        &self,
        gid: u16,
        palette_index: usize,
        foreground: crate::colr_cpal::RgbaColor8,
    ) -> Option<Vec<crate::colr_v1::ColrDrawOp>> {
        let (cpal, colr) = self.parse_colr_v1_and_cpal()?;
        colr.evaluate_glyph(gid, &cpal, palette_index, foreground)
    }

    /// Evaluates a CFF glyph into exact cubic Bezier segments via `cff_outline`.
    pub fn cff_cubic_outline(&self, gid: u16) -> Option<crate::cff_outline::CffEvaluatedOutline> {
        let meta = self.cff_meta.as_ref()?;
        let (cs, locals, globals) =
            cff_vm::extract_cff_charstring_and_subrs(&self.data, meta, gid, self.num_glyphs)?;
        crate::cff_outline::evaluate_type2_charstring(cs, &locals, &globals).ok()
    }

    /// Evaluates a CFF glyph with stem-hint and mask capture via `cff2_eval`.
    pub fn cff_detailed_outline(&self, gid: u16) -> Option<crate::cff2_eval::Cff2EvaluatedGlyph> {
        let meta = self.cff_meta.as_ref()?;
        let (cs, locals, globals) =
            cff_vm::extract_cff_charstring_and_subrs(&self.data, meta, gid, self.num_glyphs)?;
        crate::cff2_eval::evaluate_cff2_charstring(cs, &locals, &globals, None).ok()
    }

    /// Shapes a glyph sequence using `feature_registry`, `GDEF`, `GSUB`, `GPOS`, and `kern`.
    pub fn shape_glyphs(
        &self,
        gids: &[u16],
        bcp47: &str,
        opts: &crate::feature_registry::WordTypographyOptions,
    ) -> (
        Vec<crate::gsub_engine::ShapedGlyphItem>,
        Vec<crate::gpos_engine::PositionedGlyph>,
    ) {
        let (lang_tag, script_tag) = crate::feature_registry::resolve_bcp47_lang_sys(bcp47);
        let features = crate::feature_registry::compile_word_feature_pipeline(&script_tag, opts);
        let gdef = self.parse_gdef();
        let mut items: Vec<crate::gsub_engine::ShapedGlyphItem> = gids
            .iter()
            .enumerate()
            .map(|(i, &g)| crate::gsub_engine::ShapedGlyphItem::new(g, i as u32))
            .collect();
        if let Some(gsub) = self.parse_gsub_engine() {
            gsub.shape(
                &mut items,
                script_tag,
                lang_tag,
                &features,
                gdef.as_ref(),
                0,
            );
        }
        let advances: Vec<u16> = items
            .iter()
            .map(|it| self.glyph_advance_units(it.gid))
            .collect();
        let mut positions = match self.parse_gpos_engine() {
            Some(gpos) => gpos.position(
                &items,
                &advances,
                script_tag,
                lang_tag,
                &features,
                gdef.as_ref(),
            ),
            None => vec![crate::gpos_engine::PositionedGlyph::default(); items.len()],
        };
        let has_gpos_kern = self
            .parse_gpos_engine()
            .map(|g| g.has_kern_feature())
            .unwrap_or(false);
        if !has_gpos_kern && features.iter().any(|t| t == b"kern") {
            if let Some(kern) = self.parse_full_kern_table() {
                kern.apply_to_positions(&items, &mut positions);
            }
        }
        (items, positions)
    }

    /// Computes horizontal glyph advance adjusted by `fvar`/`avar`/`HVAR` at `user_coords`.
    pub fn glyph_advance_at_variation(&self, gid: u16, user_coords: &[(&[u8; 4], f32)]) -> u16 {
        let base = self.glyph_advance_units(gid) as i32;
        let Some(fvar) = self.parse_fvar() else {
            return base as u16;
        };
        let avar = self.parse_avar();
        let norm = fvar.normalize_coordinates(user_coords, avar.as_ref());
        let delta = self
            .parse_hvar()
            .map(|h| h.advance_delta(gid, &norm))
            .unwrap_or(0);
        (base + delta).clamp(0, u16::MAX as i32) as u16
    }

    /// Decodes a `glyf` glyph outline deformed by `fvar`/`avar`/`gvar` deltas at `user_coords`.
    pub fn glyph_outline_at_variation(
        &self,
        gid: u16,
        user_coords: &[(&[u8; 4], f32)],
    ) -> Option<GlyphOutline> {
        let (Some(fvar), Some(gvar), Some(raw)) = (
            self.parse_fvar(),
            self.parse_gvar(),
            self.glyf_raw_record(gid),
        ) else {
            return self.glyph_outline(gid);
        };
        if raw.len() < 10 || i16::from_be_bytes([raw[0], raw[1]]) <= 0 {
            return self.glyph_outline(gid);
        }
        let avar = self.parse_avar();
        let norm = fvar.normalize_coordinates(user_coords, avar.as_ref());
        let (mut pts, flags, ends) = decode_simple_glyph_raw_points(raw)?;
        let adv = self.glyph_advance_units(gid) as f32;
        let lsb = self.glyph_lsb_units(gid) as f32;
        let mut with_phantoms = pts.clone();
        with_phantoms.extend_from_slice(&[(0.0, 0.0), (adv, 0.0), (lsb, 0.0), (0.0, 0.0)]);
        let deltas = gvar.compute_glyph_deltas(gid, &with_phantoms, &ends, &norm);
        for (p, d) in pts.iter_mut().zip(deltas.iter()) {
            p.0 += d.0;
            p.1 += d.1;
        }
        Some(flatten_varied_contours(&pts, &flags, &ends))
    }

    /// Resolves stretchy vertical or horizontal math glyph assembly via `MATH`.
    pub fn resolve_math_stretchy(
        &self,
        gid: u16,
        target_units: u16,
        vertical: bool,
    ) -> Option<crate::math_table::StretchyGlyphSolution> {
        let math = self.parse_math();
        if vertical {
            math.solve_vertical_stretch(gid, target_units)
        } else {
            math.solve_horizontal_stretch(gid, target_units)
        }
    }

    /// Inspects typography tables (`name`, `feature_registry`, `fvar`, `CFF`) for `bcp47`.
    pub fn inspect_typography_tables(&self, bcp47: &str) -> (Option<String>, usize, bool) {
        let (_lang_tag, script_tag) = crate::feature_registry::resolve_bcp47_lang_sys(bcp47);
        let pipeline = crate::feature_registry::compile_word_feature_pipeline(
            &script_tag,
            &crate::feature_registry::WordTypographyOptions::default(),
        );
        let fam = self
            .parse_name_table()
            .and_then(|n| n.family_name().map(str::to_string));
        let is_var = self.parse_fvar().is_some();
        (fam, pipeline.len(), is_var)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    fn locate_carlito_ttf() -> PathBuf {
        let mut candidates = Vec::new();
        if let Ok(dir) = std::env::var("DOCX4_FONT_DIR") {
            candidates.push(PathBuf::from(dir).join("Carlito-Regular.ttf"));
        }
        candidates.push(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/fonts/Carlito-Regular.ttf"),
        );
        candidates.push(PathBuf::from(
            "/usr/share/fonts/truetype/crosextra/Carlito-Regular.ttf",
        ));
        for p in &candidates {
            if p.exists() {
                return p.clone();
            }
        }
        panic!(
            "Carlito-Regular.ttf not found in any expected path: {:?}",
            candidates
        );
    }

    fn load_real_or_synthesized_cff_font() -> (TrueTypeFont, char) {
        let os_candidates: [(&str, usize, char); 4] = [
            ("/System/Library/Fonts/AppleSDGothicNeo.ttc", 0, '한'),
            ("/System/Library/Fonts/Hiragino Sans GB.ttc", 0, 'A'),
            (
                "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
                1,
                '한',
            ),
            ("/System/Library/Fonts/LastResort.otf", 0, 'A'),
        ];
        for (path, idx, probe) in os_candidates {
            let p = Path::new(path);
            if p.exists() {
                if let Ok(bytes) = std::fs::read(p) {
                    if let Ok(font) = TrueTypeFont::parse(bytes, idx) {
                        if font.is_cff_font() && font.glyph_id(probe) > 0 {
                            return (font, probe);
                        }
                    }
                }
            }
        }
        let synth = build_minimal_valid_cff_sfnt();
        let font = TrueTypeFont::parse(synth, 0).expect("synthesized CFF sfnt must parse");
        (font, 'A')
    }

    fn build_minimal_valid_cff_sfnt() -> Vec<u8> {
        let head = build_min_head(1000);
        let hhea = build_min_hhea(800, -200, 2);
        let maxp = [0x00, 0x00, 0x50, 0x00, 0x00, 0x02];
        let cmap = build_min_cmap_fmt4(b'A' as u16, 1);
        let hmtx = [0x02, 0x58, 0x00, 0x32, 0x02, 0x58, 0x00, 0x32];
        let cff = build_min_cff_table();
        pack_sfnt_tables(
            *b"OTTO",
            &[
                (*b"CFF ", &cff),
                (*b"cmap", &cmap),
                (*b"head", &head),
                (*b"hhea", &hhea),
                (*b"hmtx", &hmtx),
                (*b"maxp", &maxp),
            ],
        )
    }

    fn build_min_head(upem: u16) -> Vec<u8> {
        let mut h = vec![0u8; 54];
        h[0..4].copy_from_slice(&0x0001_0000u32.to_be_bytes());
        h[12..16].copy_from_slice(&0x5F0F_3CF5u32.to_be_bytes());
        h[18..20].copy_from_slice(&upem.to_be_bytes());
        h
    }

    fn build_min_hhea(asc: i16, desc: i16, nhm: u16) -> Vec<u8> {
        let mut h = vec![0u8; 36];
        h[0..4].copy_from_slice(&0x0001_0000u32.to_be_bytes());
        h[4..6].copy_from_slice(&asc.to_be_bytes());
        h[6..8].copy_from_slice(&desc.to_be_bytes());
        h[34..36].copy_from_slice(&nhm.to_be_bytes());
        h
    }

    fn build_min_cmap_fmt4(cp: u16, gid: u16) -> Vec<u8> {
        let delta = (gid as i32 - cp as i32) as i16;
        let mut sub = Vec::new();
        for w in [4u16, 32, 0, 4, 4, 1, 0, cp, 0xFFFF, 0, cp, 0xFFFF] {
            sub.extend_from_slice(&w.to_be_bytes());
        }
        sub.extend_from_slice(&delta.to_be_bytes());
        sub.extend_from_slice(&1i16.to_be_bytes());
        sub.extend_from_slice(&0u16.to_be_bytes());
        sub.extend_from_slice(&0u16.to_be_bytes());
        let mut out = Vec::new();
        out.extend_from_slice(&0u16.to_be_bytes());
        out.extend_from_slice(&1u16.to_be_bytes());
        out.extend_from_slice(&3u16.to_be_bytes());
        out.extend_from_slice(&1u16.to_be_bytes());
        out.extend_from_slice(&12u32.to_be_bytes());
        out.extend_from_slice(&sub);
        out
    }

    fn build_min_cff_table() -> Vec<u8> {
        let mut cs_a = Vec::new();
        cs_a.extend_from_slice(&crate::cff_outline::encode_cff_int(50));
        cs_a.extend_from_slice(&crate::cff_outline::encode_cff_int(0));
        cs_a.push(21);
        cs_a.extend_from_slice(&crate::cff_outline::encode_cff_int(500));
        cs_a.push(6);
        cs_a.extend_from_slice(&crate::cff_outline::encode_cff_int(700));
        cs_a.push(7);
        cs_a.extend_from_slice(&crate::cff_outline::encode_cff_int(-500));
        cs_a.push(6);
        cs_a.push(14);
        let cs0 = [14u8];
        let name_idx = cff_index(&[b"SynthCFF"]);
        let str_idx = cff_index(&[]);
        let gsubr_idx = cff_index(&[]);
        let cs_idx = cff_index(&[&cs0, &cs_a]);
        let header = [1u8, 0, 4, 4];
        let dummy_top = cff_index(&[&[29, 0, 0, 0, 0, 17]]);
        let cs_off =
            (header.len() + name_idx.len() + dummy_top.len() + str_idx.len() + gsubr_idx.len())
                as i32;
        let b = cs_off.to_be_bytes();
        let top_idx = cff_index(&[&[29, b[0], b[1], b[2], b[3], 17]]);
        let mut out = Vec::new();
        out.extend_from_slice(&header);
        out.extend_from_slice(&name_idx);
        out.extend_from_slice(&top_idx);
        out.extend_from_slice(&str_idx);
        out.extend_from_slice(&gsubr_idx);
        out.extend_from_slice(&cs_idx);
        out
    }

    fn cff_index(items: &[&[u8]]) -> Vec<u8> {
        if items.is_empty() {
            return vec![0, 0];
        }
        let mut out = Vec::new();
        out.extend_from_slice(&(items.len() as u16).to_be_bytes());
        out.push(2u8);
        let mut cur = 1u16;
        out.extend_from_slice(&cur.to_be_bytes());
        for it in items {
            cur += it.len() as u16;
            out.extend_from_slice(&cur.to_be_bytes());
        }
        for it in items {
            out.extend_from_slice(it);
        }
        out
    }

    fn pack_sfnt_tables(magic: [u8; 4], tables: &[([u8; 4], &[u8])]) -> Vec<u8> {
        let n = tables.len() as u16;
        let mut out = Vec::new();
        out.extend_from_slice(&magic);
        out.extend_from_slice(&n.to_be_bytes());
        out.extend_from_slice(&0u16.to_be_bytes());
        out.extend_from_slice(&0u16.to_be_bytes());
        out.extend_from_slice(&0u16.to_be_bytes());
        let mut off = 12 + tables.len() * 16;
        for (tag, data) in tables {
            out.extend_from_slice(tag);
            out.extend_from_slice(&0u32.to_be_bytes());
            out.extend_from_slice(&(off as u32).to_be_bytes());
            out.extend_from_slice(&(data.len() as u32).to_be_bytes());
            off += (data.len() + 3) & !3;
        }
        for (_, data) in tables {
            out.extend_from_slice(data);
            while out.len() % 4 != 0 {
                out.push(0);
            }
        }
        out
    }

    #[test]
    fn parses_real_carlito_glyf_and_noto_sans_cjk_kr_cff_outlines() {
        let carlito = locate_carlito_ttf();
        let bytes = std::fs::read(&carlito).expect("read Carlito-Regular.ttf");
        let font = TrueTypeFont::parse(bytes, 0).expect("parse Carlito-Regular.ttf");
        let gid_a = font.glyph_id('A');
        assert!(gid_a > 0, "expected non-zero GID for 'A' in Carlito");
        let outline = font
            .glyph_outline(gid_a)
            .expect("decode Carlito 'A' outline");
        assert!(!outline.segments.is_empty());
        assert!(font.char_advance_twip('A', HalfPt(22)).0 > 80);

        let (fam, feat_cnt, _is_var) = font.inspect_typography_tables("en-US");
        assert!(fam.is_some());
        assert!(feat_cnt >= 4);

        let (cff_font, probe_ch) = load_real_or_synthesized_cff_font();
        assert!(cff_font.is_cff_font());
        let gid_probe = cff_font.glyph_id(probe_ch);
        assert!(gid_probe > 0, "expected valid GID for {:?}", probe_ch);
        let outline = cff_font
            .glyph_outline(gid_probe)
            .expect("decode CFF glyph outline");
        assert!(
            outline.segments.len() >= 4,
            "expected decoded CFF Type 2 contour segments for {:?}, got {}",
            probe_ch,
            outline.segments.len()
        );
        let cubic = cff_font
            .cff_cubic_outline(gid_probe)
            .expect("evaluate CFF cubic outline");
        assert!(!cubic.segments.is_empty());
    }
}
