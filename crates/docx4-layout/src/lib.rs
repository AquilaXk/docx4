// SPDX-License-Identifier: MIT OR Apache-2.0
//! Phase 2 Multi-Story, Multi-Section, Multi-Column, 2-Pass Field, List Numbering, and Floating
//! Anchor MS Word 1:1 Layout & Pagination Engine.

#![forbid(unsafe_code)]

pub mod bidi_layout;
pub mod calibrated_font_metrics;
pub mod columns_balance;
pub mod drawing_anchor_flow;
pub mod drop_cap;
pub mod floating_exclusion;
pub mod footnote_endnote_engine;
pub mod footnote_flow;
pub mod frame_dropcap_solver;
pub mod header_footer_layout;
pub mod hyphen_wrap;
pub mod incremental_diff_engine;
pub mod kinsoku;
pub mod knuth_plass_optimal;
pub mod line_justification_kashida;
pub mod linebreak_uax14;
pub mod list_counter_formats;
pub mod multicolumn_balancer;
pub mod page_decor;
pub mod pagination_solver;
pub mod paragraph_layout_passes;
pub mod preset_shapes_parametric;
pub mod ruby;
pub mod smartart_algorithms;
pub mod spatial_hit_index;
pub mod tab_leader_solver;
pub mod table_autofit;
pub mod table_border_grid_solver;
pub mod table_split_engine;
pub mod textbox_chain;
pub mod typography_engine;
pub mod vertical_tbrl;
pub mod view_modes;
pub mod wordart_warp;
pub mod wrap_polygon;

use std::collections::{BTreeMap, HashMap};
use std::hash::{Hash, Hasher};
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use docx4_chart::{
    compile_chart_layout, ChartPrimitive, ChartSpaceModel, ChartTextAlign, CompiledChart,
};
use docx4_drawing::{DrawingScene, TextboxVAnchor};
use docx4_fields::{FieldEvalContext, ParsedField, TocHeadingEntry};
use docx4_image::DecodedImage;
use docx4_model::{
    extract_child_runs_from_element, extract_drawing_spec, parse_block, Block, CellVAlign,
    CommentsStory, DrawingSpec, HeaderFooterSlot, HeaderFooterStory, InlineNode, Justification,
    LineRule, ModelBorderEdge, NotesStory, Paragraph, Run, RunItem, SectPr, SectionBreakKind,
    TabLeaderKind, TabStopKind, Table, VMergeState, VertAlignRun, WordDocument,
};
use docx4_numbering::{NumberingEvaluator, NumberingSheet, ResolvedListMarker};
use docx4_omml::{
    layout_math_expr, parse_omath_expr, parse_omath_para, LaidOutMath, MathAtomRole,
    MathJustification, MathMetricsOracle, MathPrimitive,
};
use docx4_style::{
    resolve_tc_border_conflict, BorderSpec, ResolvedParagraphStyle, ResolvedRunStyle, StyleSheet,
};
use docx4_ttf::TrueTypeFont;
use docx4_units::{
    AabbTwip, BlockSummaryMask, DashPatternBits, FenwickIndex, FieldDirtyMask, HalfPt, PointTwip,
    Twip,
};
use docx4_xml::{XmlElement, XmlNode};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CompatibilityMode {
    Word2007Mode12,
    Word2010Mode14,
    #[default]
    Word2013PlusMode15,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MarkupViewMode {
    #[default]
    AllMarkup,
    FinalAccepted,
}

#[derive(Debug, Clone, Default)]
pub struct MultiStoryContext {
    pub headers_by_rel: HashMap<String, HeaderFooterStory>,
    pub footers_by_rel: HashMap<String, HeaderFooterStory>,
    pub footnotes: Option<NotesStory>,
    pub endnotes: Option<NotesStory>,
    pub comments: Option<CommentsStory>,
    pub numbering: Option<NumberingSheet>,
    pub media_images: HashMap<String, Arc<DecodedImage>>,
    pub charts: HashMap<String, Arc<ChartSpaceModel>>,
    pub smartart_scenes: HashMap<String, Arc<DrawingScene>>,
    pub doc_author: String,
    pub doc_title: String,
    pub even_and_odd_headers: bool,
    pub adjust_line_height_in_table: bool,
    pub auto_hyphenation: bool,
    pub markup_mode: MarkupViewMode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpenTypeVerticalMetrics {
    pub units_per_em: u16,
    pub use_typo_metrics: bool,
    pub s_typo_ascender: i16,
    pub s_typo_descender: i16,
    pub s_typo_line_gap: i16,
    pub us_win_ascent: u16,
    pub us_win_descent: u16,
}

impl OpenTypeVerticalMetrics {
    pub const fn default_calibri_like() -> Self {
        Self {
            units_per_em: 2048,
            use_typo_metrics: false,
            s_typo_ascender: 1536,
            s_typo_descender: -512,
            s_typo_line_gap: 452,
            us_win_ascent: 1950,
            us_win_descent: 550,
        }
    }

    pub fn scaled_vertical_twips(&self, hps: HalfPt) -> (Twip, Twip, Twip) {
        let size_twip = hps.to_twip().0 as i64;
        let upem = (self.units_per_em.max(1)) as i64;
        let (asc_u, desc_u, gap_u) = if self.use_typo_metrics {
            (
                self.s_typo_ascender.max(0) as i64,
                self.s_typo_descender.abs() as i64,
                self.s_typo_line_gap.max(0) as i64,
            )
        } else {
            (self.us_win_ascent as i64, self.us_win_descent as i64, 0i64)
        };
        let asc = ((asc_u * size_twip) + upem / 2) / upem;
        let desc = ((desc_u * size_twip) + upem / 2) / upem;
        let gap = ((gap_u * size_twip) + upem / 2) / upem;
        (
            Twip((asc + gap) as i32),
            Twip(desc as i32),
            Twip((asc + desc + gap).max(20) as i32),
        )
    }
}

pub trait FontMetricsProvider {
    fn vertical_metrics(&self, font_family: &str, bold: bool) -> OpenTypeVerticalMetrics;
    fn char_advance_twip(&self, font_family: &str, bold: bool, ch: char, size_hps: HalfPt) -> Twip;
    fn char_advance_styled_twip(
        &self,
        font_family: &str,
        bold: bool,
        italic: bool,
        ch: char,
        size_hps: HalfPt,
    ) -> Twip {
        let _ = italic;
        self.char_advance_twip(font_family, bold, ch, size_hps)
    }
    fn resolve_ttf(&self, _font_family: &str, _bold: bool, _ch: char) -> Option<&TrueTypeFont> {
        None
    }
    fn resolve_ttf_styled(
        &self,
        font_family: &str,
        bold: bool,
        italic: bool,
        ch: char,
    ) -> (Option<&TrueTypeFont>, bool) {
        (self.resolve_ttf(font_family, bold, ch), italic)
    }
    fn metrics_fingerprint(&self) -> u64 {
        0x444F_4358_345F_464D
    }
}

#[derive(Clone, Default)]
pub struct TrueTypeFontRegistry {
    pub latin_regular: Option<TrueTypeFont>,
    pub latin_bold: Option<TrueTypeFont>,
    pub latin_italic: Option<TrueTypeFont>,
    pub latin_bold_italic: Option<TrueTypeFont>,
    pub east_asia_regular: Option<TrueTypeFont>,
    pub east_asia_bold: Option<TrueTypeFont>,
    pub named: BTreeMap<String, TrueTypeFont>,
}

fn external_font_search_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    for env_key in ["DOCX4_FONT_DIR", "EASYOFFICE_FONT_DIR"] {
        if let Ok(val) = std::env::var(env_key) {
            if !val.trim().is_empty() {
                dirs.push(PathBuf::from(val));
            }
        }
    }
    dirs.push(PathBuf::from("assets/fonts"));
    dirs.push(PathBuf::from("../../assets/fonts"));
    dirs.push(PathBuf::from("/usr/share/fonts/truetype/crosextra"));
    dirs.push(PathBuf::from("/usr/share/fonts/opentype/noto"));
    dirs.push(PathBuf::from("/usr/share/fonts/truetype/noto"));
    dirs
}

fn runtime_font_candidates(
    extra_dir: Option<&Path>,
    filename: &str,
    fallbacks: &[&str],
) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(d) = extra_dir {
        out.push(d.join(filename));
    }
    for d in external_font_search_dirs() {
        out.push(d.join(filename));
    }
    for &fb in fallbacks {
        out.push(PathBuf::from(fb));
    }
    out
}

fn load_first_ttf(paths: &[PathBuf]) -> Option<TrueTypeFont> {
    for p in paths {
        if let Ok(b) = std::fs::read(p) {
            if let Ok(f) = TrueTypeFont::parse(b, 0) {
                return Some(f);
            }
        }
    }
    None
}

impl TrueTypeFontRegistry {
    pub fn from_font_dir(dir: &Path) -> Self {
        Self::load_with_optional_dir(Some(dir))
    }

    pub fn load_system_word_compatible_defaults() -> Self {
        Self::load_with_optional_dir(None)
    }

    fn load_with_optional_dir(extra_dir: Option<&Path>) -> Self {
        let mut reg = Self {
            latin_regular: load_first_ttf(&runtime_font_candidates(
                extra_dir,
                "Carlito-Regular.ttf",
                &[
                    "/usr/share/fonts/truetype/liberation2/LiberationSans-Regular.ttf",
                    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
                    "/System/Library/Fonts/Supplemental/Arial.ttf",
                    "/System/Library/Fonts/Helvetica.ttc",
                ],
            )),
            latin_bold: load_first_ttf(&runtime_font_candidates(
                extra_dir,
                "Carlito-Bold.ttf",
                &[
                    "/usr/share/fonts/truetype/liberation2/LiberationSans-Bold.ttf",
                    "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
                    "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
                ],
            )),
            latin_italic: load_first_ttf(&runtime_font_candidates(
                extra_dir,
                "Carlito-Italic.ttf",
                &[
                    "/usr/share/fonts/truetype/liberation2/LiberationSans-Italic.ttf",
                    "/usr/share/fonts/truetype/dejavu/DejaVuSans-Oblique.ttf",
                    "/System/Library/Fonts/Supplemental/Arial Italic.ttf",
                ],
            )),
            latin_bold_italic: load_first_ttf(&runtime_font_candidates(
                extra_dir,
                "Carlito-BoldItalic.ttf",
                &[
                    "/usr/share/fonts/truetype/liberation2/LiberationSans-BoldItalic.ttf",
                    "/usr/share/fonts/truetype/dejavu/DejaVuSans-BoldOblique.ttf",
                    "/System/Library/Fonts/Supplemental/Arial Bold Italic.ttf",
                ],
            )),
            ..Self::default()
        };
        let mut cjk_reg_cands: Vec<(PathBuf, usize)> = Vec::new();
        let mut cjk_bold_cands: Vec<(PathBuf, usize)> = Vec::new();
        let mut search_roots = Vec::new();
        if let Some(d) = extra_dir {
            search_roots.push(d.to_path_buf());
        }
        search_roots.extend(external_font_search_dirs());
        for d in &search_roots {
            cjk_reg_cands.push((d.join("NotoSansKR-Regular.ttf"), 0));
            cjk_reg_cands.push((d.join("NotoSansKR-Regular.otf"), 0));
            cjk_reg_cands.push((d.join("NotoSansCJK-Regular.ttc"), 1));
            cjk_bold_cands.push((d.join("NotoSansKR-Bold.ttf"), 0));
            cjk_bold_cands.push((d.join("NotoSansKR-Bold.otf"), 0));
            cjk_bold_cands.push((d.join("NotoSansCJK-Bold.ttc"), 1));
        }
        cjk_reg_cands.push((
            PathBuf::from("/System/Library/Fonts/AppleSDGothicNeo.ttc"),
            0,
        ));
        cjk_bold_cands.push((
            PathBuf::from("/System/Library/Fonts/AppleSDGothicNeo.ttc"),
            2,
        ));

        for (p, idx) in cjk_reg_cands {
            if let Ok(b) = std::fs::read(&p) {
                if let Ok(f) = TrueTypeFont::parse(b, idx) {
                    reg.east_asia_regular = Some(f);
                    break;
                }
            }
        }
        for (p, idx) in cjk_bold_cands {
            if let Ok(b) = std::fs::read(&p) {
                if let Ok(f) = TrueTypeFont::parse(b, idx) {
                    reg.east_asia_bold = Some(f);
                    break;
                }
            }
        }
        reg
    }

    pub fn register_font_bytes(
        &mut self,
        family: &str,
        bytes: Vec<u8>,
        collection_index: usize,
    ) -> Result<(), docx4_ttf::TtfError> {
        let parsed = TrueTypeFont::parse(bytes, collection_index)?;
        let low = family.to_ascii_lowercase();
        if low == "latin-regular" {
            self.latin_regular = Some(parsed);
        } else if low == "latin-bold" {
            self.latin_bold = Some(parsed);
        } else if low == "latin-italic" {
            self.latin_italic = Some(parsed);
        } else if low == "latin-bold-italic" {
            self.latin_bold_italic = Some(parsed);
        } else if low == "east-asia-regular" || low == "noto sans kr" {
            if self.east_asia_regular.is_none() {
                self.east_asia_regular = Some(parsed.clone());
            }
            self.named.insert(family.to_string(), parsed);
        } else if low == "east-asia-bold" {
            self.east_asia_bold = Some(parsed);
        } else {
            if self.latin_regular.is_none() {
                self.latin_regular = Some(parsed.clone());
            }
            self.named.insert(family.to_string(), parsed);
        }
        Ok(())
    }

    pub fn select_font(&self, family: &str, bold: bool, sample_ch: char) -> Option<&TrueTypeFont> {
        self.select_font_styled(family, bold, false, sample_ch).0
    }

    pub fn select_font_styled(
        &self,
        family: &str,
        bold: bool,
        italic: bool,
        sample_ch: char,
    ) -> (Option<&TrueTypeFont>, bool) {
        if let Some(f) = self.named.get(family) {
            if f.glyph_id(sample_ch) != 0 {
                return (Some(f), italic);
            }
        }
        let needs_ea = is_fullwidth_cjk_or_hangul(sample_ch) || (sample_ch as u32) > 0x04FF;
        if needs_ea {
            if bold {
                if let Some(eab) = &self.east_asia_bold {
                    if eab.glyph_id(sample_ch) != 0 {
                        return (Some(eab), italic);
                    }
                }
            }
            if let Some(ea) = &self.east_asia_regular {
                if ea.glyph_id(sample_ch) != 0 {
                    return (Some(ea), italic);
                }
            }
        }
        if bold && italic {
            if let Some(lbi) = &self.latin_bold_italic {
                if lbi.glyph_id(sample_ch) != 0 || sample_ch == ' ' {
                    return (Some(lbi), false);
                }
            }
        }
        if italic {
            if let Some(li) = &self.latin_italic {
                if li.glyph_id(sample_ch) != 0 || sample_ch == ' ' {
                    return (Some(li), false);
                }
            }
        }
        if bold {
            if let Some(lb) = &self.latin_bold {
                if lb.glyph_id(sample_ch) != 0 || sample_ch == ' ' {
                    return (Some(lb), italic);
                }
            }
        }
        if let Some(lr) = &self.latin_regular {
            if lr.glyph_id(sample_ch) != 0 || sample_ch == ' ' {
                return (Some(lr), italic);
            }
        }
        (
            self.east_asia_regular
                .as_ref()
                .or(self.latin_regular.as_ref()),
            italic,
        )
    }
}

impl FontMetricsProvider for TrueTypeFontRegistry {
    fn vertical_metrics(&self, font_family: &str, bold: bool) -> OpenTypeVerticalMetrics {
        let low = font_family.to_ascii_lowercase();
        let is_ea = low.contains("cjk")
            || low.contains("gothic")
            || low.contains("malgun")
            || low.contains("batang")
            || low.contains("gulim")
            || low.contains("dotum")
            || low.contains("nanum")
            || low.contains("pingfang")
            || low.contains("mincho")
            || low.contains("meiryo")
            || low.contains("simsun")
            || low.contains("yahei")
            || font_family.contains("맑은")
            || font_family.contains("돋움")
            || font_family.contains("바탕")
            || font_family.contains("굴림");
        let probe_ch = if is_ea { '가' } else { 'A' };
        if let Some(f) = self.select_font(font_family, bold, probe_ch) {
            OpenTypeVerticalMetrics {
                units_per_em: f.units_per_em,
                use_typo_metrics: f.use_typo_metrics,
                s_typo_ascender: f.s_typo_ascender,
                s_typo_descender: f.s_typo_descender,
                s_typo_line_gap: f.s_typo_line_gap,
                us_win_ascent: f.us_win_ascent,
                us_win_descent: f.us_win_descent,
            }
        } else {
            crate::typography_engine::calibrated_vertical_metrics_for_family(font_family)
        }
    }

    fn char_advance_twip(&self, font_family: &str, bold: bool, ch: char, size_hps: HalfPt) -> Twip {
        self.char_advance_styled_twip(font_family, bold, false, ch, size_hps)
    }

    fn char_advance_styled_twip(
        &self,
        font_family: &str,
        bold: bool,
        italic: bool,
        ch: char,
        size_hps: HalfPt,
    ) -> Twip {
        if let Some(f) = self.select_font_styled(font_family, bold, italic, ch).0 {
            f.char_advance_twip(ch, size_hps)
        } else {
            crate::typography_engine::calibrated_fallback_advance_twip(
                font_family,
                bold,
                ch,
                size_hps,
            )
        }
    }

    fn resolve_ttf(&self, font_family: &str, bold: bool, ch: char) -> Option<&TrueTypeFont> {
        self.select_font(font_family, bold, ch)
    }

    fn resolve_ttf_styled(
        &self,
        font_family: &str,
        bold: bool,
        italic: bool,
        ch: char,
    ) -> (Option<&TrueTypeFont>, bool) {
        self.select_font_styled(font_family, bold, italic, ch)
    }

    fn metrics_fingerprint(&self) -> u64 {
        let mut h = FxHasher64::new();
        let mut tag_font = |slot: u8, f_opt: &Option<TrueTypeFont>| {
            slot.hash(&mut h);
            if let Some(f) = f_opt {
                f.units_per_em.hash(&mut h);
                f.s_typo_ascender.hash(&mut h);
                f.s_typo_descender.hash(&mut h);
                f.us_win_ascent.hash(&mut h);
                f.us_win_descent.hash(&mut h);
                f.num_glyphs.hash(&mut h);
            }
        };
        tag_font(1, &self.latin_regular);
        tag_font(2, &self.latin_bold);
        tag_font(3, &self.latin_italic);
        tag_font(4, &self.latin_bold_italic);
        tag_font(5, &self.east_asia_regular);
        tag_font(6, &self.east_asia_bold);
        for (name, nf) in &self.named {
            name.hash(&mut h);
            nf.units_per_em.hash(&mut h);
            nf.num_glyphs.hash(&mut h);
        }
        h.finish()
    }
}

#[derive(Debug, Default, Clone)]
pub struct DeterministicFontOracle;

impl FontMetricsProvider for DeterministicFontOracle {
    fn vertical_metrics(&self, _font_family: &str, _bold: bool) -> OpenTypeVerticalMetrics {
        OpenTypeVerticalMetrics::default_calibri_like()
    }

    fn char_advance_twip(
        &self,
        _font_family: &str,
        _bold: bool,
        ch: char,
        size_hps: HalfPt,
    ) -> Twip {
        let em_twip = size_hps.to_twip().0;
        if ch == ' ' {
            Twip((em_twip * 25) / 100)
        } else if ch == '\t' {
            Twip(720)
        } else if is_fullwidth_cjk_or_hangul(ch) {
            Twip(em_twip)
        } else {
            Twip((em_twip * 52) / 100)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RevisionDecoration {
    None,
    InsertedUnderline,
    DeletedStrikethrough,
    HyperlinkUnderline,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PositionedCluster {
    pub utf8_start: usize,
    pub utf8_end: usize,
    pub text: String,
    pub font_family: String,
    pub size_hps: HalfPt,
    pub color_hex: String,
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub dstrike: bool,
    pub underline_style: Option<String>,
    pub underline_color_hex: Option<String>,
    pub highlight_hex: Option<String>,
    pub shading_fill_hex: Option<String>,
    pub tab_leader: Option<(TabLeaderKind, Twip)>,
    pub rev_decoration: RevisionDecoration,
    pub x_twip: Twip,
    pub advance_twip: Twip,
    pub baseline_shift_twip: Twip,
    pub is_trailing_space: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineAfterBreak {
    None,
    Column,
    Page,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LaidOutLine {
    pub after_break: LineAfterBreak,
    pub utf8_start: usize,
    pub utf8_end: usize,
    pub x_twip: Twip,
    pub width_twip: Twip,
    pub height_twip: Twip,
    pub baseline_offset_twip: Twip,
    pub has_revision: bool,
    pub referenced_footnotes: Vec<i32>,
    pub referenced_endnotes: Vec<i32>,
    pub referenced_comments: Vec<String>,
    pub clusters: Vec<PositionedCluster>,
    pub prebuilt_cmds: Vec<DrawCmd>,
    pub inline_math_boxes: Vec<(Twip, Twip, Arc<LaidOutMath>)>,
    pub inline_vector_scenes: Vec<(Twip, Twip, Arc<DrawingScene>, Vec<PlacedLineRef>)>,
    pub inline_charts: Vec<(Twip, Twip, Arc<CompiledChart>)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CachedParagraphLayout {
    pub lines: Vec<Arc<LaidOutLine>>,
    pub floating_anchors: Vec<DrawingSpec>,
    pub field_dirty_mask: FieldDirtyMask,
    pub space_before: Twip,
    pub space_after: Twip,
    pub style_id: Option<String>,
    pub p_style: ResolvedParagraphStyle,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DrawCmd {
    FillRect {
        x: Twip,
        y: Twip,
        w: Twip,
        h: Twip,
        rgba_hex: String,
    },
    StrokeRect {
        x: Twip,
        y: Twip,
        w: Twip,
        h: Twip,
        stroke_twip: Twip,
        rgba_hex: String,
    },
    FillRoundedRect {
        x: Twip,
        y: Twip,
        w: Twip,
        h: Twip,
        radius_twip: Twip,
        fill_hex: Option<String>,
        stroke_hex: Option<String>,
        stroke_twip: Twip,
    },
    DrawImage {
        x: Twip,
        y: Twip,
        w: Twip,
        h: Twip,
        image: Arc<DecodedImage>,
    },
    DrawLine {
        x0: Twip,
        y0: Twip,
        x1: Twip,
        y1: Twip,
        stroke_twip: Twip,
        rgba_hex: String,
    },
    DrawGlyphCluster {
        font_family: String,
        size_hps: HalfPt,
        bold: bool,
        italic: bool,
        color_hex: String,
        x: Twip,
        baseline_y: Twip,
        text: String,
    },
    FillPolygon {
        points: Vec<PointTwip>,
        fill_hex: String,
    },
    StrokePolyline {
        points: Vec<PointTwip>,
        closed: bool,
        stroke_twip: Twip,
        dash: DashPatternBits,
        rgba_hex: String,
    },
}

/// Bit-packed 32-bit hit-test container identifier with 2-bit top discriminant (`bits 31..30`):
/// - `0b00`: top-level body paragraph (`0`)
/// - `0b01`: DrawingML textbox `[29..18: shape_id (12b)] | [17..6: txbx_para (12b)] | [5..0: group_depth (6b)]`
/// - `0b10`: table cell `[29..20: row (10b)] | [19..12: col (8b)] | [11..0: cell_block (12b)]`
/// - `0b11`: Office Math `m:oMath` atom `[29..16: math_expr_idx (14b)] | [15..4: atom_id (12b)] | [3..0: role (4b)]`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct HitContainerTag(pub u32);

impl HitContainerTag {
    pub const BODY: Self = Self(0);

    #[inline]
    pub const fn is_body(self) -> bool {
        (self.0 & 0xC000_0000) == 0
    }

    #[inline]
    pub const fn textbox(shape_id: u16, txbx_para: u16, group_depth: u8) -> Self {
        Self(
            0x4000_0000
                | (((shape_id as u32) & 0xFFF) << 18)
                | (((txbx_para as u32) & 0xFFF) << 6)
                | ((group_depth as u32) & 0x3F),
        )
    }

    #[inline]
    pub const fn is_textbox(self) -> bool {
        (self.0 & 0xC000_0000) == 0x4000_0000
    }

    #[inline]
    pub const fn textbox_coords(self) -> Option<(u16, u16, u8)> {
        if !self.is_textbox() {
            None
        } else {
            let sid = ((self.0 >> 18) & 0xFFF) as u16;
            let p_idx = ((self.0 >> 6) & 0xFFF) as u16;
            let depth = (self.0 & 0x3F) as u8;
            Some((sid, p_idx, depth))
        }
    }

    #[inline]
    pub const fn table_cell(row: u16, col: u8, cell_block: u16) -> Self {
        Self(
            0x8000_0000
                | (((row as u32) & 0x3FF) << 20)
                | ((col as u32) << 12)
                | ((cell_block as u32) & 0xFFF),
        )
    }

    #[inline]
    pub const fn is_table_cell(self) -> bool {
        (self.0 & 0xC000_0000) == 0x8000_0000
    }

    #[inline]
    pub const fn table_coords(self) -> Option<(u16, u8, u16)> {
        if !self.is_table_cell() {
            None
        } else {
            let row = ((self.0 >> 20) & 0x3FF) as u16;
            let col = ((self.0 >> 12) & 0xFF) as u8;
            let cb = (self.0 & 0xFFF) as u16;
            Some((row, col, cb))
        }
    }

    #[inline]
    pub const fn omath_atom(math_expr_idx: u16, atom_id: u16, role: MathAtomRole) -> Self {
        Self(
            0xC000_0000
                | (((math_expr_idx as u32) & 0x3FFF) << 16)
                | (((atom_id as u32) & 0xFFF) << 4)
                | ((role as u32) & 0xF),
        )
    }

    #[inline]
    pub const fn is_omath_atom(self) -> bool {
        (self.0 & 0xC000_0000) == 0xC000_0000
    }

    #[inline]
    pub const fn omath_coords(self) -> Option<(u16, u16, MathAtomRole)> {
        if !self.is_omath_atom() {
            None
        } else {
            let expr_idx = ((self.0 >> 16) & 0x3FFF) as u16;
            let atom_id = ((self.0 >> 4) & 0xFFF) as u16;
            let role = MathAtomRole::from_u4((self.0 & 0xF) as u8);
            Some((expr_idx, atom_id, role))
        }
    }

    #[inline]
    pub(crate) const fn layer_priority(self) -> i32 {
        match self.0 >> 30 {
            1 => 0, // TEXTBOX (topmost floating/diagram layer)
            3 => 0, // OMATH_ATOM
            2 => 1, // TABLE_CELL
            _ => 2, // BODY
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlacedLineRef {
    pub block_index: usize,
    pub line_index: usize,
    pub container: HitContainerTag,
    pub origin_x: Twip,
    pub y_top: Twip,
    pub line: Arc<LaidOutLine>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlacedVectorShapeRef {
    pub block_index: usize,
    pub origin_x: Twip,
    pub origin_y: Twip,
    pub page_bounds: AabbTwip,
    pub scene: Arc<DrawingScene>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlacedChartRef {
    pub block_index: usize,
    pub origin_x: Twip,
    pub origin_y: Twip,
    pub page_bounds: AabbTwip,
    pub chart: Arc<CompiledChart>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlacedChartHit {
    pub block_index: usize,
    pub series_index: u16,
    pub point_index: u32,
    pub series_name: String,
    pub label: String,
    pub x_value: f64,
    pub y_value: f64,
    pub page_bounds: AabbTwip,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlacedMathBoxRef {
    pub block_index: usize,
    pub math_expr_index: u16,
    pub origin_x: Twip,
    pub baseline_y: Twip,
    pub page_bounds: AabbTwip,
    pub math: Arc<LaidOutMath>,
}

impl PlacedMathBoxRef {
    #[inline]
    pub fn top_y(&self) -> Twip {
        Twip(self.baseline_y.0 - self.math.ascent.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlacedShapeHit {
    pub block_index: usize,
    pub shape_id: u16,
    pub shape_name: String,
    pub group_depth: u8,
    pub in_textbox_area: bool,
    pub distance_twip: i32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PageDisplayList {
    pub page_index: usize,
    pub width_twip: Twip,
    pub height_twip: Twip,
    pub commands: Vec<DrawCmd>,
    pub placed_lines: Vec<PlacedLineRef>,
    pub placed_shapes: Vec<PlacedVectorShapeRef>,
    pub placed_charts: Vec<PlacedChartRef>,
    pub placed_math_boxes: Vec<PlacedMathBoxRef>,
}

impl PageDisplayList {
    /// Builds the hybrid 2D spatial-grid + interval-tree hit-test index (`SpatialHitIndex`)
    /// with automatic strategy selection via `DocQueryOptimizer`.
    pub fn build_spatial_hit_index(&self) -> crate::spatial_hit_index::SpatialHitIndex {
        crate::spatial_hit_index::SpatialHitIndex::build(self)
    }

    /// Builds `SpatialHitIndex` using an explicit `DocQueryOptimizer` cost threshold configuration.
    pub fn build_spatial_hit_index_with_optimizer(
        &self,
        opt: crate::spatial_hit_index::DocQueryOptimizer,
    ) -> crate::spatial_hit_index::SpatialHitIndex {
        crate::spatial_hit_index::SpatialHitIndex::build_with_optimizer(self, opt)
    }
}

#[derive(Debug, Clone)]
pub struct DocumentLayoutResult {
    pub pages: Vec<PageDisplayList>,
    pub page_y_fenwick: FenwickIndex,
    pub layout_passes_executed: u8,
}

impl DocumentLayoutResult {
    pub fn page_at_scroll_y(&self, scroll_y_twip: i64) -> (usize, Twip) {
        let (idx, top) = self.page_y_fenwick.find_bucket(scroll_y_twip);
        (idx, Twip(top as i32))
    }

    pub fn build_viewport_hit_index(&self) -> ViewportHitIndex {
        ViewportHitIndex::build(&self.pages, self.page_y_fenwick.clone())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaretAffinity {
    Upstream,
    Downstream,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayoutCaretHit {
    pub block_index: usize,
    pub line_index: usize,
    pub container: HitContainerTag,
    pub utf8_offset: usize,
    pub affinity: CaretAffinity,
    pub caret_x_twip: Twip,
    pub line_y_top_twip: Twip,
    pub line_height_twip: Twip,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CaretVisualRect {
    pub page_index: usize,
    pub x_twip: Twip,
    pub y_top_twip: Twip,
    pub height_twip: Twip,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SelectionHighlightRect {
    pub page_index: usize,
    pub x_twip: Twip,
    pub y_top_twip: Twip,
    pub width_twip: Twip,
    pub height_twip: Twip,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PageBoundaryCheckpoint {
    start_block_idx: usize,
    sect_idx: u16,
    num_eval: NumberingEvaluator,
    seq_counters: BTreeMap<String, i32>,
    at_auto_wrap: bool,
}

struct IncrementalSnapshot {
    sections: Vec<SectPr>,
    block_sect_idx: Vec<u16>,
    block_hashes: Vec<u64>,
    block_flags: Vec<u32>,
    pages_arc: Vec<Arc<PageDisplayList>>,
    checkpoints: Vec<Option<Arc<PageBoundaryCheckpoint>>>,
    converged_field_ctx: FieldEvalContext,
    had_second_pass: bool,
    mode_tag: u8,
    stories_fingerprint: u64,
    style_font_fp: u64,
}

pub const PARA_CACHE_MAX_ENTRIES: usize = 4096;
type ParaCacheKey = (u64, i32, u8, u64);

#[derive(Default)]
struct ParaLruCache {
    entries: HashMap<ParaCacheKey, (Arc<CachedParagraphLayout>, u64)>,
    tick: u64,
}

impl ParaLruCache {
    fn clear(&mut self) {
        self.entries.clear();
        self.tick = 0;
    }

    fn len(&self) -> usize {
        self.entries.len()
    }

    fn get(&mut self, key: &ParaCacheKey) -> Option<Arc<CachedParagraphLayout>> {
        self.tick = self.tick.wrapping_add(1);
        let now = self.tick;
        self.entries.get_mut(key).map(|(v, t)| {
            *t = now;
            Arc::clone(v)
        })
    }

    fn insert(&mut self, key: ParaCacheKey, val: Arc<CachedParagraphLayout>) {
        self.tick = self.tick.wrapping_add(1);
        let now = self.tick;
        if self.entries.len() >= PARA_CACHE_MAX_ENTRIES && !self.entries.contains_key(&key) {
            if let Some(oldest_k) = self
                .entries
                .iter()
                .min_by_key(|(_, (_, t))| *t)
                .map(|(k, _)| *k)
            {
                self.entries.remove(&oldest_k);
            }
        }
        self.entries.insert(key, (val, now));
    }
}

fn remap_page_for_delta(
    page: &Arc<PageDisplayList>,
    new_page_idx: usize,
    block_delta: isize,
) -> Arc<PageDisplayList> {
    if page.page_index == new_page_idx && block_delta == 0 {
        return Arc::clone(page);
    }
    let mut cloned = (**page).clone();
    cloned.page_index = new_page_idx;
    if block_delta != 0 {
        let shift = |b: usize| -> usize { ((b as isize) + block_delta).max(0) as usize };
        for pl in &mut cloned.placed_lines {
            pl.block_index = shift(pl.block_index);
        }
        for ps in &mut cloned.placed_shapes {
            ps.block_index = shift(ps.block_index);
        }
        for pc in &mut cloned.placed_charts {
            pc.block_index = shift(pc.block_index);
        }
        for pm in &mut cloned.placed_math_boxes {
            pm.block_index = shift(pm.block_index);
        }
    }
    Arc::new(cloned)
}

fn remap_ckpt_for_delta(
    ck_opt: &Option<Arc<PageBoundaryCheckpoint>>,
    block_delta: isize,
) -> Option<Arc<PageBoundaryCheckpoint>> {
    match ck_opt {
        None => None,
        Some(ck) if block_delta == 0 => Some(Arc::clone(ck)),
        Some(ck) => {
            let mut c = (**ck).clone();
            c.start_block_idx = ((c.start_block_idx as isize) + block_delta).max(0) as usize;
            Some(Arc::new(c))
        }
    }
}

#[derive(Debug, Clone)]
pub struct IncrementalLayoutResult {
    pub pages: Vec<Arc<PageDisplayList>>,
    pub page_y_fenwick: FenwickIndex,
    pub layout_passes_executed: u8,
    pub reused_prefix_pages: usize,
    pub recomputed_pages: usize,
    pub reused_suffix_pages: usize,
}

#[derive(Clone, Copy, Default)]
struct VisualAssets<'a> {
    media_images: Option<&'a HashMap<String, Arc<DecodedImage>>>,
    charts: Option<&'a HashMap<String, Arc<ChartSpaceModel>>>,
    smartart_scenes: Option<&'a HashMap<String, Arc<DrawingScene>>>,
    auto_hyphenation: bool,
}

impl<'a> VisualAssets<'a> {
    fn from_stories(stories: &'a MultiStoryContext) -> Self {
        Self {
            media_images: Some(&stories.media_images),
            charts: Some(&stories.charts),
            smartart_scenes: Some(&stories.smartart_scenes),
            auto_hyphenation: stories.auto_hyphenation,
        }
    }

    fn get_image(&self, rid: &str) -> Option<&'a Arc<DecodedImage>> {
        self.media_images.and_then(|m| m.get(rid))
    }

    fn get_chart(&self, rid: &str) -> Option<&'a Arc<ChartSpaceModel>> {
        self.charts.and_then(|m| m.get(rid))
    }

    fn get_smartart(&self, rid: &str) -> Option<&'a Arc<DrawingScene>> {
        self.smartart_scenes.and_then(|m| m.get(rid))
    }
}

fn partition_document_sections(doc: &WordDocument) -> (Vec<SectPr>, Vec<u16>) {
    let n = doc.body.blocks.len();
    let default_sect = doc.body.final_sect_pr.clone().unwrap_or_default();
    if n == 0 {
        return (vec![default_sect], Vec::new());
    }
    let mut rev_sects: Vec<SectPr> = vec![default_sect];
    let mut block_sect_idx = vec![0u16; n];
    let mut cur_idx = 0u16;
    for idx in (0..n).rev() {
        let blk = &doc.body.blocks[idx];
        if (blk.summary_mask().flags() & BlockSummaryMask::HAS_SECT_BREAK) != 0 {
            if let Block::Paragraph(p) = blk {
                if let Some(sp) = &p.props.sect_pr {
                    if sp != &rev_sects[cur_idx as usize] {
                        rev_sects.push(sp.clone());
                        cur_idx = (rev_sects.len() - 1) as u16;
                    }
                }
            }
        }
        block_sect_idx[idx] = cur_idx;
    }
    (rev_sects, block_sect_idx)
}

fn fingerprint_stories(stories: &MultiStoryContext) -> u64 {
    let mut h = FxHasher64::new();
    stories.doc_author.hash(&mut h);
    stories.doc_title.hash(&mut h);
    stories.even_and_odd_headers.hash(&mut h);
    stories.adjust_line_height_in_table.hash(&mut h);
    stories.headers_by_rel.len().hash(&mut h);
    stories.footers_by_rel.len().hash(&mut h);
    stories.numbering.is_some().hash(&mut h);
    stories.media_images.len().hash(&mut h);
    stories.charts.len().hash(&mut h);
    stories.smartart_scenes.len().hash(&mut h);
    stories
        .footnotes
        .as_ref()
        .map(|n| n.notes.len())
        .hash(&mut h);
    stories
        .endnotes
        .as_ref()
        .map(|n| n.notes.len())
        .hash(&mut h);
    stories
        .comments
        .as_ref()
        .map(|c| c.comments.len())
        .hash(&mut h);
    stories.auto_hyphenation.hash(&mut h);
    h.finish()
}

fn compute_style_font_fingerprint(styles: &StyleSheet, fonts: &dyn FontMetricsProvider) -> u64 {
    styles.fingerprint() ^ fonts.metrics_fingerprint().rotate_left(17)
}

pub struct LayoutEngine {
    para_cache: ParaLruCache,
    prev_snapshot: Option<IncrementalSnapshot>,
    pub cache_hits: usize,
    pub cache_misses: usize,
    pub compat_mode: CompatibilityMode,
    pub view_mode: crate::view_modes::LayoutViewMode,
    pub optimal_line_breaking: bool,
}

impl Default for LayoutEngine {
    fn default() -> Self {
        Self {
            para_cache: ParaLruCache::default(),
            prev_snapshot: None,
            cache_hits: 0,
            cache_misses: 0,
            compat_mode: CompatibilityMode::default(),
            view_mode: crate::view_modes::LayoutViewMode::PrintLayout,
            optimal_line_breaking: false,
        }
    }
}

impl LayoutEngine {
    pub fn new(compat_mode: CompatibilityMode) -> Self {
        Self {
            para_cache: ParaLruCache::default(),
            prev_snapshot: None,
            cache_hits: 0,
            cache_misses: 0,
            compat_mode,
            view_mode: crate::view_modes::LayoutViewMode::PrintLayout,
            optimal_line_breaking: false,
        }
    }

    fn compute_section_columns_for_view(&self, sect: &SectPr) -> Vec<(Twip, Twip)> {
        let vg = crate::view_modes::resolve_view_mode_geometry(
            self.view_mode,
            sect.page_width,
            sect.margin_left,
            sect.margin_right,
        );
        let typo = crate::typography_engine::extract_section_typography(sect);
        crate::multicolumn_balancer::resolve_visual_columns(
            sect.margin_left,
            vg.effective_text_width,
            sect.cols.num_cols.max(1),
            sect.cols.equal_width,
            sect.cols.space,
            &sect.cols.custom_cols,
            typo.rtl_section,
        )
    }

    pub fn clear_caches(&mut self) {
        self.para_cache.clear();
        self.prev_snapshot = None;
    }

    /// Analyzes cross-block dependency invalidation (bookmarks, TOC headings, list sequences)
    /// for a document using `incremental_diff_engine::DocumentDependencyGraph`.
    pub fn build_dependency_graph(
        &self,
        doc: &WordDocument,
    ) -> crate::incremental_diff_engine::DocumentDependencyGraph {
        crate::incremental_diff_engine::DocumentDependencyGraph::build(doc)
    }

    pub fn para_cache_len(&self) -> usize {
        self.para_cache.len()
    }

    pub fn layout_document(
        &mut self,
        doc: &WordDocument,
        styles: &StyleSheet,
        fonts: &dyn FontMetricsProvider,
    ) -> Vec<PageDisplayList> {
        self.layout_document_with_stories(doc, styles, fonts, &MultiStoryContext::default())
            .pages
    }

    pub fn layout_document_with_stories(
        &mut self,
        doc: &WordDocument,
        styles: &StyleSheet,
        fonts: &dyn FontMetricsProvider,
        stories: &MultiStoryContext,
    ) -> DocumentLayoutResult {
        let inc = self.run_full_and_record_snapshot(doc, styles, fonts, stories);
        let pages = inc
            .pages
            .into_iter()
            .map(|arc_p| match Arc::try_unwrap(arc_p) {
                Ok(owned) => owned,
                Err(shared) => (*shared).clone(),
            })
            .collect();
        DocumentLayoutResult {
            pages,
            page_y_fenwick: inc.page_y_fenwick,
            layout_passes_executed: inc.layout_passes_executed,
        }
    }

    pub fn layout_document_incremental(
        &mut self,
        doc: &WordDocument,
        styles: &StyleSheet,
        fonts: &dyn FontMetricsProvider,
        stories: &MultiStoryContext,
    ) -> IncrementalLayoutResult {
        self.cache_hits = 0;
        self.cache_misses = 0;

        let (sections, block_sect_idx) = partition_document_sections(doc);
        let n_blocks = doc.body.blocks.len();
        let mut block_hashes = Vec::with_capacity(n_blocks);
        let mut block_flags = Vec::with_capacity(n_blocks);
        for (i, b) in doc.body.blocks.iter().enumerate() {
            let pitch = block_sect_idx
                .get(i)
                .and_then(|&si| sections[si as usize].line_pitch);
            block_hashes.push(hash_block_fast(b, pitch));
            block_flags.push(b.summary_mask().flags());
        }
        let mode_tag = match stories.markup_mode {
            MarkupViewMode::AllMarkup => 1u8,
            MarkupViewMode::FinalAccepted => 0u8,
        };
        let stories_fp = fingerprint_stories(stories);
        let style_font_fp = compute_style_font_fingerprint(styles, fonts);

        if let Some(prev) = self.prev_snapshot.take() {
            let old_n = prev.block_hashes.len();
            let has_endnotes = stories
                .endnotes
                .as_ref()
                .map(|e| !e.notes.is_empty())
                .unwrap_or(false);
            let compatible = prev.mode_tag == mode_tag
                && prev.stories_fingerprint == stories_fp
                && prev.style_font_fp == style_font_fp
                && prev.sections == sections
                && !has_endnotes
                && old_n > 0
                && n_blocks > 0;

            if compatible {
                let min_n = old_n.min(n_blocks);
                let mut common_prefix = 0usize;
                while common_prefix < min_n
                    && prev.block_hashes[common_prefix] == block_hashes[common_prefix]
                    && prev.block_sect_idx[common_prefix] == block_sect_idx[common_prefix]
                {
                    common_prefix += 1;
                }

                if common_prefix == old_n && old_n == n_blocks {
                    let heights: Vec<i64> = prev
                        .pages_arc
                        .iter()
                        .map(|p| (p.height_twip.0 + 240) as i64)
                        .collect();
                    let fenwick = FenwickIndex::from_slice(&heights);
                    let total_p = prev.pages_arc.len();
                    let pages_out = prev.pages_arc.clone();
                    self.prev_snapshot = Some(prev);
                    return IncrementalLayoutResult {
                        pages: pages_out,
                        page_y_fenwick: fenwick,
                        layout_passes_executed: 0,
                        reused_prefix_pages: total_p,
                        recomputed_pages: 0,
                        reused_suffix_pages: 0,
                    };
                }

                let max_suf = min_n - common_prefix;
                let mut common_suffix = 0usize;
                while common_suffix < max_suf
                    && prev.block_hashes[old_n - 1 - common_suffix]
                        == block_hashes[n_blocks - 1 - common_suffix]
                    && prev.block_sect_idx[old_n - 1 - common_suffix]
                        == block_sect_idx[n_blocks - 1 - common_suffix]
                {
                    common_suffix += 1;
                }

                let old_dirty_end = old_n - common_suffix;
                let new_dirty_end = n_blocks - common_suffix;
                let block_delta = (n_blocks as isize) - (old_n as isize);

                let global_ref_mask = BlockSummaryMask::HAS_BOOKMARK
                    | BlockSummaryMask::HAS_OUTLINE_HEADING
                    | BlockSummaryMask::HAS_SECT_BREAK;
                let old_touched = prev.block_flags[common_prefix..old_dirty_end]
                    .iter()
                    .any(|&f| (f & global_ref_mask) != 0);
                let new_touched = block_flags[common_prefix..new_dirty_end]
                    .iter()
                    .any(|&f| (f & global_ref_mask) != 0);
                let line_num_continuous = sections.iter().any(|s| {
                    s.ln_num_type
                        .as_ref()
                        .map(|l| l.restart == "continuous")
                        .unwrap_or(false)
                });
                let touched_global_refs =
                    (prev.had_second_pass && (old_touched || new_touched)) || line_num_continuous;

                if !touched_global_refs {
                    let mut resume_page = 0usize;
                    for (p_i, ck_opt) in prev.checkpoints.iter().enumerate() {
                        if let Some(ck) = ck_opt {
                            if ck.start_block_idx < common_prefix {
                                resume_page = p_i;
                            } else {
                                break;
                            }
                        }
                    }
                    if let Some(resume_ckpt) =
                        prev.checkpoints.get(resume_page).and_then(|c| c.as_ref())
                    {
                        let had_p2 = prev.had_second_pass;
                        let prev_len = prev.pages_arc.len();

                        let (new_pages, new_ckpts, _, _, reconv_stats) = self.run_pagination_core(
                            doc,
                            styles,
                            fonts,
                            stories,
                            &sections,
                            &block_sect_idx,
                            &block_hashes,
                            &prev.converged_field_ctx,
                            true,
                            Some((
                                resume_page,
                                resume_ckpt.as_ref(),
                                &prev.pages_arc,
                                &prev.checkpoints,
                                new_dirty_end,
                                block_delta,
                            )),
                        );

                        if new_pages.len() == prev_len || !had_p2 {
                            let (rp, rc, rs) = reconv_stats.unwrap_or((
                                resume_page,
                                new_pages.len().saturating_sub(resume_page),
                                0,
                            ));
                            let heights: Vec<i64> = new_pages
                                .iter()
                                .map(|p| (p.height_twip.0 + 240) as i64)
                                .collect();
                            let page_y_fenwick = FenwickIndex::from_slice(&heights);
                            let mut updated_ctx = prev.converged_field_ctx;
                            updated_ctx.total_pages = new_pages.len().max(1) as u32;
                            updated_ctx.current_section_pages = updated_ctx.total_pages;
                            self.prev_snapshot = Some(IncrementalSnapshot {
                                sections,
                                block_sect_idx,
                                block_hashes,
                                block_flags,
                                pages_arc: new_pages.clone(),
                                checkpoints: new_ckpts,
                                converged_field_ctx: updated_ctx,
                                had_second_pass: had_p2,
                                mode_tag,
                                stories_fingerprint: stories_fp,
                                style_font_fp,
                            });
                            return IncrementalLayoutResult {
                                pages: new_pages,
                                page_y_fenwick,
                                layout_passes_executed: 1,
                                reused_prefix_pages: rp,
                                recomputed_pages: rc,
                                reused_suffix_pages: rs,
                            };
                        }
                    }
                }
            }
        }

        self.run_full_with_precomputed(
            doc,
            styles,
            fonts,
            stories,
            sections,
            block_sect_idx,
            block_hashes,
            block_flags,
            mode_tag,
            stories_fp,
            style_font_fp,
        )
    }

    fn run_full_and_record_snapshot(
        &mut self,
        doc: &WordDocument,
        styles: &StyleSheet,
        fonts: &dyn FontMetricsProvider,
        stories: &MultiStoryContext,
    ) -> IncrementalLayoutResult {
        self.cache_hits = 0;
        self.cache_misses = 0;
        let (sections, block_sect_idx) = partition_document_sections(doc);
        let n_blocks = doc.body.blocks.len();
        let mut block_hashes = Vec::with_capacity(n_blocks);
        let mut block_flags = Vec::with_capacity(n_blocks);
        for (i, b) in doc.body.blocks.iter().enumerate() {
            let pitch = block_sect_idx
                .get(i)
                .and_then(|&si| sections[si as usize].line_pitch);
            block_hashes.push(hash_block_fast(b, pitch));
            block_flags.push(b.summary_mask().flags());
        }
        let mode_tag = match stories.markup_mode {
            MarkupViewMode::AllMarkup => 1u8,
            MarkupViewMode::FinalAccepted => 0u8,
        };
        let stories_fp = fingerprint_stories(stories);
        let style_font_fp = compute_style_font_fingerprint(styles, fonts);
        self.run_full_with_precomputed(
            doc,
            styles,
            fonts,
            stories,
            sections,
            block_sect_idx,
            block_hashes,
            block_flags,
            mode_tag,
            stories_fp,
            style_font_fp,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn run_full_with_precomputed(
        &mut self,
        doc: &WordDocument,
        styles: &StyleSheet,
        fonts: &dyn FontMetricsProvider,
        stories: &MultiStoryContext,
        sections: Vec<SectPr>,
        block_sect_idx: Vec<u16>,
        block_hashes: Vec<u64>,
        block_flags: Vec<u32>,
        mode_tag: u8,
        stories_fp: u64,
        style_font_fp: u64,
    ) -> IncrementalLayoutResult {
        let mut field_ctx = FieldEvalContext::new();
        field_ctx.doc_author = stories.doc_author.clone();
        field_ctx.doc_title = stories.doc_title.clone();

        let (pages_p1, ckpts_p1, dirty_mask, collected_ctx, _) = self.run_pagination_core(
            doc,
            styles,
            fonts,
            stories,
            &sections,
            &block_sect_idx,
            &block_hashes,
            &field_ctx,
            true,
            None,
        );

        let had_second_pass = dirty_mask.requires_second_layout_pass();
        let (final_pages, final_ckpts, converged_ctx, passes) = if had_second_pass {
            let (pages_p2, ckpts_p2, _, ctx_p2, _) = self.run_pagination_core(
                doc,
                styles,
                fonts,
                stories,
                &sections,
                &block_sect_idx,
                &block_hashes,
                &collected_ctx,
                true,
                None,
            );
            (pages_p2, ckpts_p2, ctx_p2, 2u8)
        } else {
            (pages_p1, ckpts_p1, collected_ctx, 1u8)
        };

        let heights: Vec<i64> = final_pages
            .iter()
            .map(|p| (p.height_twip.0 + 240) as i64)
            .collect();
        let page_y_fenwick = FenwickIndex::from_slice(&heights);
        let recomputed = final_pages.len();

        self.prev_snapshot = Some(IncrementalSnapshot {
            sections,
            block_sect_idx,
            block_hashes,
            block_flags,
            pages_arc: final_pages.clone(),
            checkpoints: final_ckpts,
            converged_field_ctx: converged_ctx,
            had_second_pass,
            mode_tag,
            stories_fingerprint: stories_fp,
            style_font_fp,
        });

        IncrementalLayoutResult {
            pages: final_pages,
            page_y_fenwick,
            layout_passes_executed: passes,
            reused_prefix_pages: 0,
            recomputed_pages: recomputed,
            reused_suffix_pages: 0,
        }
    }

    #[allow(clippy::too_many_arguments, unused_assignments)]
    fn run_pagination_core(
        &mut self,
        doc: &WordDocument,
        styles: &StyleSheet,
        fonts: &dyn FontMetricsProvider,
        stories: &MultiStoryContext,
        sections: &[SectPr],
        block_sect_idx: &[u16],
        block_hashes: &[u64],
        seed_field_ctx: &FieldEvalContext,
        allow_para_cache: bool,
        resume_slice: Option<PaginationResumeSlice<'_>>,
    ) -> PaginationCoreResult {
        let mut live_fctx = seed_field_ctx.clone();
        live_fctx.reset_sequences();
        let mut next_fctx = seed_field_ctx.clone();
        next_fctx.bookmark_pages.clear();
        next_fctx.bookmark_texts.clear();
        next_fctx.toc_headings.clear();
        next_fctx.toc_captions.clear();
        next_fctx.index_entries.clear();

        let mut total_dirty = FieldDirtyMask::empty();
        let mode_tag = match stories.markup_mode {
            MarkupViewMode::AllMarkup => 1u8,
            MarkupViewMode::FinalAccepted => 0u8,
        };
        let visual_assets = VisualAssets::from_stories(stories);

        let mut pages_arc: Vec<Arc<PageDisplayList>>;
        let mut checkpoints: Vec<Option<Arc<PageBoundaryCheckpoint>>>;
        let start_b_idx: usize;
        let mut active_sect_idx: u16;
        let mut num_eval: NumberingEvaluator;
        #[allow(unused_assignments)]
        let mut at_auto_wrap: bool;
        let start_page_idx: usize;

        let style_font_fp = compute_style_font_fingerprint(styles, fonts);
        if let Some((r_page, ckpt, prev_pages, prev_ckpts, _, _)) = resume_slice {
            pages_arc = Vec::with_capacity(prev_pages.len());
            pages_arc.extend_from_slice(&prev_pages[..r_page]);
            checkpoints = Vec::with_capacity(prev_ckpts.len());
            checkpoints.extend_from_slice(&prev_ckpts[..r_page]);
            start_b_idx = ckpt.start_block_idx;
            active_sect_idx = ckpt.sect_idx;
            num_eval = ckpt.num_eval.clone();
            live_fctx.seq_counters = ckpt.seq_counters.clone();
            at_auto_wrap = ckpt.at_auto_wrap;
            start_page_idx = r_page;
            checkpoints.push(Some(Arc::new(ckpt.clone())));
        } else {
            pages_arc = Vec::new();
            checkpoints = Vec::new();
            start_b_idx = 0;
            active_sect_idx = block_sect_idx.first().copied().unwrap_or(0);
            num_eval = NumberingEvaluator::new();
            at_auto_wrap = false;
            start_page_idx = 0;
            checkpoints.push(Some(Arc::new(PageBoundaryCheckpoint {
                start_block_idx: 0,
                sect_idx: active_sect_idx,
                num_eval: num_eval.clone(),
                seq_counters: live_fctx.seq_counters.clone(),
                at_auto_wrap: false,
            })));
        }

        let (mut cur_page, mut body_top, mut body_bottom, hdr_dirty) = self.prepare_page_chrome(
            start_page_idx,
            &sections[active_sect_idx as usize],
            styles,
            fonts,
            stories,
            &mut live_fctx,
        );
        total_dirty = total_dirty.union(hdr_dirty);

        let mut cols = self.compute_section_columns_for_view(&sections[active_sect_idx as usize]);
        let mut col_idx = 0usize;
        let mut col_top_anchor = body_top;
        let mut cur_y = body_top;
        let mut max_col_y_seen = body_top;
        let mut prev_after = Twip::ZERO;
        let mut prev_style_id: Option<String> = None;
        let mut prev_contextual = false;
        let mut page_footnotes: Vec<i32> = Vec::new();
        let mut carry_footnotes: Vec<(i32, usize)> = Vec::new();
        let mut doc_endnotes: Vec<i32> = Vec::new();
        let mut page_comments: Vec<(String, Twip)> = Vec::new();
        let mut reserved_footnote_h = 0i32;
        let mut active_anchors: Vec<crate::floating_exclusion::ResolvedFloatingAnchor> = Vec::new();
        let mut foreground_anchor_cmds: Vec<DrawCmd> = Vec::new();
        let mut page_line_num_counter: usize = sections[active_sect_idx as usize]
            .ln_num_type
            .as_ref()
            .map(|l| l.start.max(1) as usize)
            .unwrap_or(1);

        macro_rules! flush_and_advance_page {
            ($cand_ckpt:expr, $next_sect_idx:expr, $next_auto_wrap:expr) => {{
                let cur_sect_ref = &sections[active_sect_idx as usize];
                if cur_sect_ref.cols.draw_separator && cols.len() > 1 {
                    for w_pair in cols.windows(2) {
                        let c0_right = w_pair[0].0 + w_pair[0].1;
                        let c1_left = w_pair[1].0;
                        let mid_x = Twip((c0_right.0 + c1_left.0) / 2);
                        let sep_bottom =
                            Twip((body_bottom.0 - reserved_footnote_h).max(col_top_anchor.0 + 240));
                        cur_page.commands.push(DrawCmd::DrawLine {
                            x0: mid_x,
                            y0: col_top_anchor,
                            x1: mid_x,
                            y1: sep_bottom,
                            stroke_twip: Twip(10),
                            rgba_hex: "999999".to_string(),
                        });
                    }
                }
                if !page_footnotes.is_empty() || !carry_footnotes.is_empty() {
                    let body_left = cur_sect_ref.margin_left;
                    let body_width = Twip(
                        (cur_sect_ref.page_width.0
                            - cur_sect_ref.margin_left.0
                            - cur_sect_ref.margin_right.0)
                            .max(720),
                    );
                    carry_footnotes = emit_footnotes_on_page_with_split(
                        &mut cur_page,
                        &page_footnotes,
                        &carry_footnotes,
                        stories.footnotes.as_ref(),
                        styles,
                        fonts,
                        body_left,
                        body_width,
                        body_bottom,
                        reserved_footnote_h,
                        self.compat_mode,
                    );
                    page_footnotes.clear();
                    reserved_footnote_h = measure_carry_footnotes_height(
                        &carry_footnotes,
                        stories.footnotes.as_ref(),
                        styles,
                        fonts,
                        body_width,
                        self.compat_mode,
                        (body_bottom.0 - body_top.0) / 2,
                    );
                }
                if !page_comments.is_empty() {
                    emit_margin_comments_on_page(
                        &mut cur_page,
                        &page_comments,
                        stories.comments.as_ref(),
                        cur_sect_ref,
                        styles,
                        fonts,
                    );
                    page_comments.clear();
                }
                cur_page.commands.append(&mut foreground_anchor_cmds);
                active_anchors.clear();

                let next_sect_i: u16 = $next_sect_idx;
                let cand_opt: Option<PageBoundaryCheckpoint> = $cand_ckpt;
                let finished_page = std::mem::replace(
                    &mut cur_page,
                    new_blank_page(pages_arc.len() + 1, &sections[next_sect_i as usize]),
                );
                pages_arc.push(Arc::new(finished_page));
                let new_p_idx = pages_arc.len();

                if let Some((r_page, _, prev_pages, prev_ckpts, min_reconv_b, block_delta)) =
                    resume_slice
                {
                    if let Some(ref ck) = cand_opt {
                        if ck.start_block_idx >= min_reconv_b {
                            let has_hf = !stories.headers_by_rel.is_empty()
                                || !stories.footers_by_rel.is_empty();
                            let matched_prev_idx =
                                prev_ckpts.iter().enumerate().find_map(|(pi, opt)| {
                                    if has_hf && pi != new_p_idx {
                                        return None;
                                    }
                                    let pck = opt.as_deref()?;
                                    let shifted_start =
                                        (pck.start_block_idx as isize) + block_delta;
                                    if shifted_start == (ck.start_block_idx as isize)
                                        && pck.sect_idx == ck.sect_idx
                                        && pck.num_eval == ck.num_eval
                                        && pck.seq_counters == ck.seq_counters
                                        && pck.at_auto_wrap == ck.at_auto_wrap
                                    {
                                        Some(pi)
                                    } else {
                                        None
                                    }
                                });
                            if let Some(prev_pi) = matched_prev_idx {
                                let recomputed = new_p_idx - r_page;
                                let reused_suffix = prev_pages.len() - prev_pi;
                                checkpoints.push(Some(Arc::new(ck.clone())));
                                for offset in 0..reused_suffix {
                                    let src_page = &prev_pages[prev_pi + offset];
                                    let dst_p_idx = new_p_idx + offset;
                                    pages_arc.push(remap_page_for_delta(
                                        src_page,
                                        dst_p_idx,
                                        block_delta,
                                    ));
                                    if offset > 0 {
                                        if let Some(src_ck) = prev_ckpts.get(prev_pi + offset) {
                                            checkpoints
                                                .push(remap_ckpt_for_delta(src_ck, block_delta));
                                        }
                                    }
                                }
                                next_fctx.index_entries = live_fctx.index_entries.clone();
                                next_fctx.toc_captions = live_fctx.toc_captions.clone();
                                next_fctx.total_pages = pages_arc.len().max(1) as u32;
                                next_fctx.current_section_pages = next_fctx.total_pages;
                                return (
                                    pages_arc,
                                    checkpoints,
                                    total_dirty,
                                    next_fctx,
                                    Some((r_page, recomputed, reused_suffix)),
                                );
                            }
                        }
                    }
                }

                let sect_changed = active_sect_idx != next_sect_i;
                active_sect_idx = next_sect_i;
                if let Some(lnt) = &sections[active_sect_idx as usize].ln_num_type {
                    if lnt.restart == "newPage" || (sect_changed && lnt.restart == "newSection") {
                        page_line_num_counter = lnt.start.max(1) as usize;
                    }
                }
                cols = self.compute_section_columns_for_view(&sections[active_sect_idx as usize]);
                col_idx = 0;
                at_auto_wrap = $next_auto_wrap;
                live_fctx.current_page_1based = (new_p_idx + 1) as u32;
                let (np, nt, nb, hd) = self.prepare_page_chrome(
                    new_p_idx,
                    &sections[active_sect_idx as usize],
                    styles,
                    fonts,
                    stories,
                    &mut live_fctx,
                );
                total_dirty = total_dirty.union(hd);
                cur_page = np;
                body_top = nt;
                body_bottom = nb;
                col_top_anchor = nt;
                cur_y = nt;
                max_col_y_seen = nt;
                checkpoints.push(cand_opt.map(Arc::new));
                ControlFlow::<(), ()>::Continue(())
            }};
        }

        for (b_idx, block) in doc.body.blocks.iter().enumerate().skip(start_b_idx) {
            let (col_left, col_width) = cols[col_idx];
            let had_active_anchors_before = !active_anchors.is_empty();
            let same_col0_width = col_width == cols[0].1;
            let num_eval_before = num_eval.clone();
            let seq_before = live_fctx.seq_counters.clone();

            match block {
                Block::Paragraph(p) => {
                    let outline_lvl = detect_heading_outline_level(p);
                    let (outline_visible, _first_line_only, _outline_indent) =
                        crate::view_modes::filter_outline_paragraph_visibility(
                            outline_lvl,
                            self.view_mode,
                        );
                    if !outline_visible {
                        continue;
                    }
                    let sect_typo = crate::typography_engine::extract_section_typography(
                        &sections[active_sect_idx as usize],
                    );
                    if sect_typo.vertical_mode.is_vertical() {
                        let p_text = p.plain_text();
                        let def_r =
                            styles.resolve_run(&p.props, &docx4_model::RunProps::default(), None);
                        let v_span = crate::paragraph_layout_passes::emit_vertical_section_text(
                            &p_text,
                            sect_typo.vertical_mode,
                            cols[col_idx].0,
                            cur_y,
                            cols[col_idx].1,
                            Twip((body_bottom.0 - cur_y.0).max(720)),
                            &def_r,
                            styles,
                            fonts,
                            &mut cur_page.commands,
                        );
                        cur_y += v_span.max(Twip(240));
                        if cur_y > max_col_y_seen {
                            max_col_y_seen = cur_y;
                        }
                        continue;
                    }
                    let list_marker = match (&stories.numbering, p.props.num_id) {
                        (Some(ns), Some(nid)) if nid > 0 => {
                            num_eval.next_marker(ns, nid, p.props.num_ilvl.unwrap_or(0))
                        }
                        _ => None,
                    };

                    let has_field = p.summary_mask.may_match(BlockSummaryMask::HAS_FIELD, 0);
                    let has_dyn_features = has_field
                        || p.summary_mask.may_match(
                            BlockSummaryMask::HAS_DRAWING
                                | BlockSummaryMask::HAS_OMATH
                                | BlockSummaryMask::HAS_OMATH_PARA,
                            0,
                        )
                        || list_marker.is_some()
                        || had_active_anchors_before;

                    live_fctx.current_page_1based = (pages_arc.len() + 1) as u32;
                    let cur_line_pitch = sect_typo.effective_line_pitch;

                    let mut layout =
                        if allow_para_cache && !has_dyn_features && !stories.auto_hyphenation {
                            let h = block_hashes[b_idx];
                            let key = (h, col_width.0, mode_tag, style_font_fp);
                            if let Some(cached) = self.para_cache.get(&key) {
                                self.cache_hits += 1;
                                cached
                            } else {
                                self.cache_misses += 1;
                                let computed = Arc::new(layout_paragraph_full(
                                    p,
                                    styles,
                                    fonts,
                                    col_width,
                                    cur_line_pitch,
                                    self.compat_mode,
                                    stories.markup_mode,
                                    None,
                                    visual_assets,
                                    &mut live_fctx,
                                ));
                                self.para_cache.insert(key, Arc::clone(&computed));
                                computed
                            }
                        } else {
                            self.cache_misses += 1;
                            let eff_width = compute_available_width_at_y(
                                col_left,
                                col_width,
                                cur_y,
                                Twip(280),
                                &active_anchors,
                            )
                            .map(|(_, w)| w)
                            .unwrap_or(col_width);
                            Arc::new(layout_paragraph_full(
                                p,
                                styles,
                                fonts,
                                eff_width,
                                cur_line_pitch,
                                self.compat_mode,
                                stories.markup_mode,
                                list_marker.as_ref(),
                                visual_assets,
                                &mut live_fctx,
                            ))
                        };

                    total_dirty = total_dirty.union(layout.field_dirty_mask);
                    let can_ckpt_before_block = !had_active_anchors_before
                        && same_col0_width
                        && !has_field
                        && layout.floating_anchors.is_empty();

                    if layout.p_style.page_break_before && !cur_page.placed_lines.is_empty() {
                        if col_idx + 1 < cols.len() {
                            col_idx += 1;
                            cur_y = col_top_anchor;
                            prev_after = Twip::ZERO;
                            at_auto_wrap = false;
                        } else {
                            let ck = if can_ckpt_before_block {
                                Some(PageBoundaryCheckpoint {
                                    start_block_idx: b_idx,
                                    sect_idx: active_sect_idx,
                                    num_eval: num_eval_before.clone(),
                                    seq_counters: seq_before.clone(),
                                    at_auto_wrap: false,
                                })
                            } else {
                                None
                            };
                            let _ = flush_and_advance_page!(ck, active_sect_idx, false);
                            prev_after = Twip::ZERO;
                        }
                    }

                    if !layout.floating_anchors.is_empty() {
                        for ds in &layout.floating_anchors {
                            place_floating_anchor_on_page(
                                b_idx,
                                ds,
                                &sections[active_sect_idx as usize],
                                cols[col_idx].0,
                                cols[col_idx].1,
                                cur_y,
                                visual_assets,
                                styles,
                                fonts,
                                self.compat_mode,
                                stories.markup_mode,
                                &mut cur_page,
                                &mut foreground_anchor_cmds,
                                &mut active_anchors,
                            );
                        }
                        if let Some((_, narrowed_w)) = compute_available_width_at_y(
                            cols[col_idx].0,
                            cols[col_idx].1,
                            cur_y,
                            Twip(280),
                            &active_anchors,
                        ) {
                            if narrowed_w < cols[col_idx].1 {
                                let mut fctx_snapshot = live_fctx.clone();
                                layout = Arc::new(layout_paragraph_full(
                                    p,
                                    styles,
                                    fonts,
                                    narrowed_w,
                                    cur_line_pitch,
                                    self.compat_mode,
                                    stories.markup_mode,
                                    list_marker.as_ref(),
                                    visual_assets,
                                    &mut fctx_snapshot,
                                ));
                            }
                        }
                    }

                    let effective_gap = if cur_y == col_top_anchor {
                        if at_auto_wrap {
                            Twip::ZERO
                        } else {
                            layout.space_before
                        }
                    } else if prev_contextual
                        && prev_style_id.is_some()
                        && prev_style_id == layout.style_id
                    {
                        Twip((layout.space_before.0 - prev_after.0).max(0))
                    } else {
                        Twip(prev_after.0.max(layout.space_before.0))
                    };

                    let total_para_h: i32 = layout.lines.iter().map(|l| l.height_twip.0).sum();
                    let eff_limit = body_bottom.0 - reserved_footnote_h;
                    let full_col_avail = body_bottom.0 - col_top_anchor.0;

                    if cur_y == col_top_anchor {
                        cur_y += effective_gap;
                    } else {
                        let rem = eff_limit - (cur_y.0 + effective_gap.0);
                        let must_move_whole = (layout.p_style.keep_lines
                            && total_para_h <= full_col_avail
                            && total_para_h > rem)
                            || (layout.p_style.widow_control
                                && layout.lines.len() == 3
                                && total_para_h > rem
                                && total_para_h <= full_col_avail)
                            || (layout.p_style.widow_control
                                && layout.lines.len() >= 2
                                && (layout.lines[0].height_twip.0 + layout.lines[1].height_twip.0)
                                    > rem);
                        if must_move_whole {
                            if col_idx + 1 < cols.len() {
                                col_idx += 1;
                                cur_y = col_top_anchor;
                                at_auto_wrap = true;
                            } else {
                                let ck = if can_ckpt_before_block {
                                    Some(PageBoundaryCheckpoint {
                                        start_block_idx: b_idx,
                                        sect_idx: active_sect_idx,
                                        num_eval: num_eval_before.clone(),
                                        seq_counters: seq_before.clone(),
                                        at_auto_wrap: true,
                                    })
                                } else {
                                    None
                                };
                                let _ = flush_and_advance_page!(ck, active_sect_idx, true);
                            }
                        } else {
                            cur_y += effective_gap;
                        }
                    }

                    let n_lines = layout.lines.len();
                    let mut l_idx = 0usize;
                    let mut recorded_landing = false;
                    while l_idx < n_lines {
                        let line = &layout.lines[l_idx];

                        if !active_anchors.is_empty() {
                            while compute_available_width_at_y(
                                cols[col_idx].0,
                                cols[col_idx].1,
                                cur_y,
                                line.height_twip,
                                &active_anchors,
                            )
                            .is_none()
                            {
                                cur_y += Twip(120);
                                if cur_y.0 >= body_bottom.0 - reserved_footnote_h {
                                    break;
                                }
                            }
                        }

                        let fn_extra_h = measure_new_footnotes_height(
                            &line.referenced_footnotes,
                            &page_footnotes,
                            stories.footnotes.as_ref(),
                            styles,
                            fonts,
                            cols[col_idx].1,
                            self.compat_mode,
                        );
                        let eff_limit_now = body_bottom.0 - reserved_footnote_h - fn_extra_h;
                        let rem = eff_limit_now - cur_y.0;
                        let leaves_single_widow = layout.p_style.widow_control
                            && (n_lines - l_idx == 2)
                            && (line.height_twip.0 + layout.lines[l_idx + 1].height_twip.0 > rem)
                            && l_idx > 0;

                        if cur_y > col_top_anchor
                            && (line.height_twip.0 > rem || leaves_single_widow)
                        {
                            if col_idx + 1 < cols.len() {
                                col_idx += 1;
                                cur_y = col_top_anchor;
                                at_auto_wrap = true;
                            } else {
                                let ck = if l_idx == 0 && can_ckpt_before_block {
                                    Some(PageBoundaryCheckpoint {
                                        start_block_idx: b_idx,
                                        sect_idx: active_sect_idx,
                                        num_eval: num_eval_before.clone(),
                                        seq_counters: seq_before.clone(),
                                        at_auto_wrap: true,
                                    })
                                } else {
                                    None
                                };
                                let _ = flush_and_advance_page!(ck, active_sect_idx, true);
                            }
                        }

                        if !recorded_landing {
                            recorded_landing = true;
                            let landed_page_1based = (pages_arc.len() + 1) as u32;
                            for node in &p.inlines {
                                if let InlineNode::BookmarkStart { name, .. } = node {
                                    if !name.is_empty() && !name.starts_with('_') {
                                        next_fctx
                                            .bookmark_pages
                                            .insert(name.clone(), landed_page_1based);
                                        next_fctx
                                            .bookmark_texts
                                            .insert(name.clone(), p.plain_text());
                                    }
                                }
                            }
                            if let Some(ol) = detect_heading_outline_level(p) {
                                let title = p.plain_text().trim().to_string();
                                if !title.is_empty() {
                                    next_fctx.toc_headings.push(TocHeadingEntry {
                                        outline_level: ol,
                                        title,
                                        page_number_1based: landed_page_1based,
                                        bookmark_anchor: None,
                                    });
                                }
                            }
                        }

                        if !line.referenced_footnotes.is_empty() {
                            let max_fn_cap = ((body_bottom.0 - col_top_anchor.0) * 3) / 5;
                            let added = measure_new_footnotes_height(
                                &line.referenced_footnotes,
                                &page_footnotes,
                                stories.footnotes.as_ref(),
                                styles,
                                fonts,
                                cols[col_idx].1,
                                self.compat_mode,
                            );
                            reserved_footnote_h =
                                (reserved_footnote_h + added).min(max_fn_cap.max(360));
                            for &fid in &line.referenced_footnotes {
                                if !page_footnotes.contains(&fid) {
                                    page_footnotes.push(fid);
                                }
                            }
                        }
                        for &eid in &line.referenced_endnotes {
                            if !doc_endnotes.contains(&eid) {
                                doc_endnotes.push(eid);
                            }
                        }
                        if stories.markup_mode == MarkupViewMode::AllMarkup {
                            for cid in &line.referenced_comments {
                                if !page_comments.iter().any(|(c, _)| c == cid) {
                                    page_comments.push((cid.clone(), cur_y));
                                }
                            }
                        }

                        let (line_origin_x, line_avail_w) = compute_available_width_at_y(
                            cols[col_idx].0,
                            cols[col_idx].1,
                            cur_y,
                            line.height_twip,
                            &active_anchors,
                        )
                        .unwrap_or((cols[col_idx].0, cols[col_idx].1));

                        emit_paragraph_line_box_decorations(
                            &mut cur_page.commands,
                            styles,
                            &layout.p_style,
                            line_origin_x,
                            cur_y,
                            line_avail_w,
                            line.height_twip,
                            l_idx == 0,
                            l_idx + 1 == n_lines,
                        );

                        if let Some(lnt) = &sections[active_sect_idx as usize].ln_num_type {
                            if !layout.p_style.suppress_line_numbers {
                                let num = page_line_num_counter;
                                page_line_num_counter += 1;
                                if num.is_multiple_of(lnt.count_by.max(1) as usize) {
                                    let dist = lnt.distance.unwrap_or(Twip(360));
                                    let num_str = num.to_string();
                                    let def_rs = styles.resolve_run(
                                        &docx4_model::ParagraphProps::default(),
                                        &docx4_model::RunProps::default(),
                                        None,
                                    );
                                    let ff = styles.font_for_char(&def_rs, '1');
                                    let num_hps = HalfPt(18);
                                    let mut nw = 0i32;
                                    for ch in num_str.chars() {
                                        nw += fonts.char_advance_twip(&ff, false, ch, num_hps).0;
                                    }
                                    let nx = Twip((cols[col_idx].0 .0 - dist.0 - nw).max(72));
                                    cur_page.commands.push(DrawCmd::DrawGlyphCluster {
                                        font_family: ff,
                                        size_hps: num_hps,
                                        bold: false,
                                        italic: false,
                                        color_hex: "64748B".to_string(),
                                        x: nx,
                                        baseline_y: cur_y + line.baseline_offset_twip,
                                        text: num_str,
                                    });
                                }
                            }
                        }

                        emit_line_to_page(&mut cur_page, b_idx, l_idx, line_origin_x, cur_y, line);
                        cur_y += line.height_twip;
                        at_auto_wrap = false;
                        if cur_y > max_col_y_seen {
                            max_col_y_seen = cur_y;
                        }
                        if line.after_break == LineAfterBreak::Column && col_idx + 1 < cols.len() {
                            col_idx += 1;
                            cur_y = col_top_anchor;
                            at_auto_wrap = false;
                        } else if line.after_break == LineAfterBreak::Page
                            || (line.after_break == LineAfterBreak::Column
                                && col_idx + 1 >= cols.len())
                        {
                            let ck = if l_idx + 1 == n_lines
                                && p.props.sect_pr.is_none()
                                && b_idx + 1 < doc.body.blocks.len()
                            {
                                Some(PageBoundaryCheckpoint {
                                    start_block_idx: b_idx + 1,
                                    sect_idx: active_sect_idx,
                                    num_eval: num_eval.clone(),
                                    seq_counters: live_fctx.seq_counters.clone(),
                                    at_auto_wrap: false,
                                })
                            } else {
                                None
                            };
                            let _ = flush_and_advance_page!(ck, active_sect_idx, false);
                        }
                        l_idx += 1;
                    }

                    prev_after = layout.space_after;
                    prev_style_id = layout.style_id.clone();
                    prev_contextual = layout.p_style.contextual_spacing;

                    if p.props.sect_pr.is_some() {
                        let next_sect_i = block_sect_idx.get(b_idx + 1).copied().unwrap_or(0);
                        let next_sect = &sections[next_sect_i as usize];
                        if next_sect.break_kind == SectionBreakKind::Continuous {
                            let sep_xs =
                                crate::multicolumn_balancer::compute_column_separator_xs(&cols);
                            if sections[active_sect_idx as usize].cols.draw_separator
                                && !sep_xs.is_empty()
                            {
                                for mid_x in sep_xs {
                                    cur_page.commands.push(DrawCmd::DrawLine {
                                        x0: mid_x,
                                        y0: col_top_anchor,
                                        x1: mid_x,
                                        y1: max_col_y_seen,
                                        stroke_twip: Twip(10),
                                        rgba_hex: "999999".to_string(),
                                    });
                                }
                            }
                            active_sect_idx = next_sect_i;
                            cols = self.compute_section_columns_for_view(
                                &sections[active_sect_idx as usize],
                            );
                            col_idx = 0;
                            col_top_anchor = max_col_y_seen + prev_after;
                            cur_y = col_top_anchor;
                            max_col_y_seen = cur_y;
                            prev_after = Twip::ZERO;
                            at_auto_wrap = false;
                        } else if b_idx + 1 < doc.body.blocks.len() {
                            let ck = Some(PageBoundaryCheckpoint {
                                start_block_idx: b_idx + 1,
                                sect_idx: next_sect_i,
                                num_eval: num_eval.clone(),
                                seq_counters: live_fctx.seq_counters.clone(),
                                at_auto_wrap: false,
                            });
                            let _ = flush_and_advance_page!(ck, next_sect_i, false);
                            if crate::pagination_solver::section_break_needs_blank_page(
                                next_sect.break_kind,
                                pages_arc.len() + 1,
                            ) {
                                let _ = flush_and_advance_page!(None, next_sect_i, false);
                            }
                            prev_after = Twip::ZERO;
                        }
                    }
                }
                Block::Table(t) => {
                    if cur_y > col_top_anchor && prev_after.0 > 0 {
                        cur_y += prev_after;
                    }
                    let tbl_pitch = if stories.adjust_line_height_in_table {
                        sections[active_sect_idx as usize].line_pitch
                    } else {
                        None
                    };
                    let shaped_tbl = layout_table_with_merges(
                        t,
                        styles,
                        fonts,
                        cols[col_idx].1,
                        tbl_pitch,
                        self.compat_mode,
                        stories.markup_mode,
                        visual_assets,
                        &mut live_fctx,
                    );
                    total_dirty = total_dirty.union(shaped_tbl.dirty_mask);

                    let header_count = shaped_tbl.rows.iter().take_while(|r| r.is_header).count();

                    let row_heights: Vec<Twip> = shaped_tbl.rows.iter().map(|r| r.height).collect();
                    let header_h = crate::table_split_engine::compute_repeating_header_height(
                        &row_heights,
                        header_count,
                    );
                    let row_break_infos: Vec<crate::pagination_solver::TableRowBreakInfo> =
                        shaped_tbl
                            .rows
                            .iter()
                            .enumerate()
                            .map(|(i, r)| crate::pagination_solver::TableRowBreakInfo {
                                row_index: i,
                                height_twip: r.height.0,
                                is_header: r.is_header,
                                cant_split: r.cant_split,
                                vmerge_group_end: i,
                            })
                            .collect();

                    for r_idx in 0..shaped_tbl.rows.len() {
                        let row = &shaped_tbl.rows[r_idx];
                        let eff_limit_now = body_bottom.0 - reserved_footnote_h;
                        let rem_now = eff_limit_now - cur_y.0;
                        let full_avail = body_bottom.0 - col_top_anchor.0;
                        let decision = crate::pagination_solver::decide_table_row_pagination(
                            &row_break_infos,
                            r_idx,
                            rem_now,
                            full_avail,
                            header_h.0,
                            cur_y == col_top_anchor,
                        );
                        if matches!(
                            decision,
                            crate::pagination_solver::RowPageDecision::MoveToNextPageWithHeaders
                        ) {
                            if col_idx + 1 < cols.len() {
                                col_idx += 1;
                                cur_y = col_top_anchor;
                                at_auto_wrap = true;
                            } else {
                                let ck = if r_idx == 0
                                    && !had_active_anchors_before
                                    && same_col0_width
                                    && !shaped_tbl.dirty_mask.requires_second_layout_pass()
                                {
                                    Some(PageBoundaryCheckpoint {
                                        start_block_idx: b_idx,
                                        sect_idx: active_sect_idx,
                                        num_eval: num_eval_before.clone(),
                                        seq_counters: seq_before.clone(),
                                        at_auto_wrap: true,
                                    })
                                } else {
                                    None
                                };
                                let _ = flush_and_advance_page!(ck, active_sect_idx, true);
                            }
                            if r_idx >= header_count {
                                for h_i in 0..header_count {
                                    emit_merged_table_row(
                                        &mut cur_page,
                                        b_idx,
                                        cols[col_idx].0,
                                        cur_y,
                                        &shaped_tbl,
                                        h_i,
                                    );
                                    cur_y += shaped_tbl.rows[h_i].height;
                                }
                            }
                        }
                        emit_merged_table_row(
                            &mut cur_page,
                            b_idx,
                            cols[col_idx].0,
                            cur_y,
                            &shaped_tbl,
                            r_idx,
                        );
                        cur_y += row.height;
                        at_auto_wrap = false;
                        if cur_y > max_col_y_seen {
                            max_col_y_seen = cur_y;
                        }
                    }
                    prev_after = Twip::ZERO;
                    prev_style_id = None;
                    prev_contextual = false;
                }
                Block::Opaque(el)
                    if el.qname == "m:oMathPara"
                        || el.local_name() == "oMathPara"
                        || el.qname == "m:oMath"
                        || el.local_name() == "oMath" =>
                {
                    let mut synth_p = Paragraph::default();
                    synth_p.inlines.push(InlineNode::Opaque(el.clone()));
                    let pl = layout_paragraph_full(
                        &synth_p,
                        styles,
                        fonts,
                        cols[col_idx].1,
                        sections[active_sect_idx as usize].line_pitch,
                        self.compat_mode,
                        stories.markup_mode,
                        None,
                        visual_assets,
                        &mut live_fctx,
                    );
                    for (l_idx, line) in pl.lines.iter().enumerate() {
                        let eff_limit_now = body_bottom.0 - reserved_footnote_h;
                        if cur_y > col_top_anchor && cur_y.0 + line.height_twip.0 > eff_limit_now {
                            if col_idx + 1 < cols.len() {
                                col_idx += 1;
                                cur_y = col_top_anchor;
                                at_auto_wrap = true;
                            } else {
                                let _ = flush_and_advance_page!(None, active_sect_idx, true);
                            }
                        }
                        emit_line_to_page(
                            &mut cur_page,
                            b_idx,
                            l_idx,
                            cols[col_idx].0,
                            cur_y,
                            line,
                        );
                        cur_y += line.height_twip;
                        at_auto_wrap = false;
                        if cur_y > max_col_y_seen {
                            max_col_y_seen = cur_y;
                        }
                    }
                    prev_after = pl.space_after;
                    prev_style_id = None;
                    prev_contextual = false;
                }
                Block::Opaque(_) => {}
            }
        }

        let final_sect = &sections[active_sect_idx as usize];
        if final_sect.cols.draw_separator && cols.len() > 1 {
            for w_pair in cols.windows(2) {
                let mid_x = Twip((w_pair[0].0 .0 + w_pair[0].1 .0 + w_pair[1].0 .0) / 2);
                let sep_end = max_col_y_seen.max(col_top_anchor + Twip(240));
                cur_page.commands.push(DrawCmd::DrawLine {
                    x0: mid_x,
                    y0: col_top_anchor,
                    x1: mid_x,
                    y1: sep_end,
                    stroke_twip: Twip(10),
                    rgba_hex: "999999".to_string(),
                });
            }
        }
        if !doc_endnotes.is_empty() && !final_sect.no_endnote {
            if let Some(en_story) = stories.endnotes.as_ref() {
                let (en_left, en_width) = cols[col_idx];
                let sep_h = Twip(220);
                if cur_y.0 + sep_h.0 > body_bottom.0 - reserved_footnote_h {
                    let _ = flush_and_advance_page!(None, active_sect_idx, true);
                }
                if cur_y > col_top_anchor {
                    cur_y += Twip(120);
                }
                cur_page.commands.push(DrawCmd::DrawLine {
                    x0: cols[col_idx].0,
                    y0: cur_y + Twip(40),
                    x1: cols[col_idx].0 + Twip(2880.min(en_width.0)),
                    y1: cur_y + Twip(40),
                    stroke_twip: Twip(12),
                    rgba_hex: "555555".to_string(),
                });
                cur_y += Twip(140);
                let _ = en_left;
                let mut fctx_en = live_fctx.clone();
                for (en_ord, &eid) in doc_endnotes.iter().enumerate() {
                    if let Some(entry) = en_story.notes.get(&eid) {
                        let roman = crate::footnote_endnote_engine::FootnoteOverflowTracker::format_endnote_marker(
                            (en_ord + 1) as i32,
                            None,
                        );
                        for (eb_i, eb) in entry.blocks.iter().enumerate() {
                            if let Block::Paragraph(ep) = eb {
                                let mut ep_mod = ep.clone();
                                if eb_i == 0 {
                                    let mut prefix_r = Run::default();
                                    prefix_r.props.vert_align = Some(VertAlignRun::Superscript);
                                    prefix_r.items.push(RunItem::Text(format!("{} ", roman)));
                                    ep_mod.inlines.insert(0, InlineNode::Run(prefix_r));
                                }
                                let pl = layout_paragraph_full(
                                    &ep_mod,
                                    styles,
                                    fonts,
                                    cols[col_idx].1,
                                    None,
                                    self.compat_mode,
                                    MarkupViewMode::FinalAccepted,
                                    None,
                                    visual_assets,
                                    &mut fctx_en,
                                );
                                for line in &pl.lines {
                                    if cur_y > col_top_anchor
                                        && cur_y.0 + line.height_twip.0
                                            > body_bottom.0 - reserved_footnote_h
                                    {
                                        if col_idx + 1 < cols.len() {
                                            col_idx += 1;
                                            cur_y = col_top_anchor;
                                        } else {
                                            let _ = flush_and_advance_page!(
                                                None,
                                                active_sect_idx,
                                                true
                                            );
                                        }
                                    }
                                    emit_line_commands_only(
                                        &mut cur_page,
                                        cols[col_idx].0,
                                        cur_y,
                                        line,
                                    );
                                    cur_y += line.height_twip;
                                    if cur_y > max_col_y_seen {
                                        max_col_y_seen = cur_y;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        while !page_footnotes.is_empty() || !carry_footnotes.is_empty() {
            let cur_sect_now = &sections[active_sect_idx as usize];
            let body_left = cur_sect_now.margin_left;
            let body_width = Twip(
                (cur_sect_now.page_width.0
                    - cur_sect_now.margin_left.0
                    - cur_sect_now.margin_right.0)
                    .max(720),
            );
            carry_footnotes = emit_footnotes_on_page_with_split(
                &mut cur_page,
                &page_footnotes,
                &carry_footnotes,
                stories.footnotes.as_ref(),
                styles,
                fonts,
                body_left,
                body_width,
                body_bottom,
                reserved_footnote_h.max(360),
                self.compat_mode,
            );
            page_footnotes.clear();
            if carry_footnotes.is_empty() {
                break;
            }
            reserved_footnote_h = measure_carry_footnotes_height(
                &carry_footnotes,
                stories.footnotes.as_ref(),
                styles,
                fonts,
                body_width,
                self.compat_mode,
                (body_bottom.0 - body_top.0) / 2,
            );
            let _ = flush_and_advance_page!(None, active_sect_idx, true);
        }
        if !page_comments.is_empty() {
            emit_margin_comments_on_page(
                &mut cur_page,
                &page_comments,
                stories.comments.as_ref(),
                &sections[active_sect_idx as usize],
                styles,
                fonts,
            );
            page_comments.clear();
        }
        cur_page.commands.append(&mut foreground_anchor_cmds);
        pages_arc.push(Arc::new(cur_page));
        let _ = body_top;

        next_fctx.index_entries = live_fctx.index_entries.clone();
        next_fctx.toc_captions = live_fctx.toc_captions.clone();
        next_fctx.total_pages = pages_arc.len().max(1) as u32;
        next_fctx.current_section_pages = next_fctx.total_pages;

        let stats = resume_slice.map(|(r_page, _, _, _, _, _)| {
            (r_page, pages_arc.len().saturating_sub(r_page), 0usize)
        });
        (pages_arc, checkpoints, total_dirty, next_fctx, stats)
    }

    fn prepare_page_chrome(
        &self,
        page_idx: usize,
        sect: &SectPr,
        styles: &StyleSheet,
        fonts: &dyn FontMetricsProvider,
        stories: &MultiStoryContext,
        field_ctx: &mut FieldEvalContext,
    ) -> (PageDisplayList, Twip, Twip, FieldDirtyMask) {
        field_ctx.current_page_1based = (page_idx + 1) as u32;
        let mut page = new_blank_page(page_idx, sect);
        let gutter_spec = crate::header_footer_layout::parse_section_gutter_spec(sect, false);
        let margins = crate::header_footer_layout::resolve_page_margins_for_index(
            sect,
            page_idx,
            gutter_spec,
        );
        let body_left = margins.left;
        let body_width = margins.printable_width;
        let mut eff_top = margins.top;
        let mut eff_bottom = Twip((sect.page_height.0 - margins.bottom.0).max(eff_top.0 + 720));
        let mut chrome_dirty = FieldDirtyMask::empty();

        if let Some(hdr) = select_header_or_footer(
            sect,
            page_idx,
            false,
            stories.even_and_odd_headers,
            &stories.headers_by_rel,
        ) {
            let mut hy = sect.header_margin;
            for hb in &hdr.blocks {
                if let Block::Paragraph(hp) = hb {
                    let hl = layout_paragraph_full(
                        hp,
                        styles,
                        fonts,
                        body_width,
                        None,
                        self.compat_mode,
                        stories.markup_mode,
                        None,
                        VisualAssets::from_stories(stories),
                        field_ctx,
                    );
                    chrome_dirty = chrome_dirty.union(hl.field_dirty_mask);
                    for line in &hl.lines {
                        emit_line_commands_only(&mut page, body_left, hy, line);
                        hy += line.height_twip;
                    }
                }
            }
            if sect.margin_top.0 > 0 && hy.0 + 120 > eff_top.0 {
                eff_top = Twip(hy.0 + 120);
            }
        }

        if let Some(ftr) = select_header_or_footer(
            sect,
            page_idx,
            true,
            stories.even_and_odd_headers,
            &stories.footers_by_rel,
        ) {
            let mut f_lines = Vec::new();
            let mut total_fh = 0i32;
            for fb in &ftr.blocks {
                if let Block::Paragraph(fp) = fb {
                    let fl = layout_paragraph_full(
                        fp,
                        styles,
                        fonts,
                        body_width,
                        None,
                        self.compat_mode,
                        stories.markup_mode,
                        None,
                        VisualAssets::from_stories(stories),
                        field_ctx,
                    );
                    chrome_dirty = chrome_dirty.union(fl.field_dirty_mask);
                    for l in fl.lines {
                        total_fh += l.height_twip.0;
                        f_lines.push(l);
                    }
                }
            }
            let fy_start =
                Twip((sect.page_height.0 - sect.footer_margin.0 - total_fh).max(eff_top.0 + 720));
            let mut fy = fy_start;
            for line in &f_lines {
                emit_line_commands_only(&mut page, body_left, fy, line);
                fy += line.height_twip;
            }
            if sect.margin_bottom.0 > 0 && fy_start.0 - 120 < eff_bottom.0 {
                eff_bottom = Twip((fy_start.0 - 120).max(eff_top.0 + 720));
            }
        }

        if let Some(pgb) = &sect.pg_borders {
            let offset_base = if pgb.offset_from == "page" {
                crate::page_decor::PageBorderOffsetBase::PageEdge
            } else {
                crate::page_decor::PageBorderOffsetBase::TextMargin
            };
            let display = match pgb.display.as_str() {
                "firstPage" => crate::page_decor::PageBorderDisplayScope::FirstPageOnly,
                "notFirstPage" => crate::page_decor::PageBorderDisplayScope::NotFirstPage,
                _ => crate::page_decor::PageBorderDisplayScope::AllPages,
            };
            let any_edge = pgb
                .top
                .as_ref()
                .or(pgb.bottom.as_ref())
                .or(pgb.left.as_ref())
                .or(pgb.right.as_ref());
            if let Some(sample) = any_edge {
                let bspec = styles.model_border_to_spec(sample, false);
                let col_hex = format!(
                    "{:02X}{:02X}{:02X}",
                    bspec.color_rgb[0], bspec.color_rgb[1], bspec.color_rgb[2]
                );
                let pb_spec = crate::page_decor::PageBorderSpec {
                    offset_from: offset_base,
                    display,
                    top_space_pt: pgb.top.as_ref().map(|e| e.space_pt as i32).unwrap_or(24),
                    bottom_space_pt: pgb.bottom.as_ref().map(|e| e.space_pt as i32).unwrap_or(24),
                    left_space_pt: pgb.left.as_ref().map(|e| e.space_pt as i32).unwrap_or(24),
                    right_space_pt: pgb.right.as_ref().map(|e| e.space_pt as i32).unwrap_or(24),
                    stroke_width_eighth_pt: sample.sz_eighth_pt.max(4) as u32,
                    color_hex: col_hex,
                    double_line: sample.val == "double",
                };
                if let Some(rect) = crate::page_decor::compute_page_border_rect(
                    &pb_spec,
                    page_idx == 0,
                    sect.page_width,
                    sect.page_height,
                    (
                        sect.margin_top,
                        sect.margin_bottom,
                        sect.margin_left,
                        sect.margin_right,
                    ),
                ) {
                    emit_optional_border_edge(
                        &mut page.commands,
                        styles,
                        pgb.top.as_ref(),
                        rect.min_x,
                        rect.min_y,
                        rect.max_x,
                        rect.min_y,
                    );
                    emit_optional_border_edge(
                        &mut page.commands,
                        styles,
                        pgb.bottom.as_ref(),
                        rect.min_x,
                        rect.max_y,
                        rect.max_x,
                        rect.max_y,
                    );
                    emit_optional_border_edge(
                        &mut page.commands,
                        styles,
                        pgb.left.as_ref(),
                        rect.min_x,
                        rect.min_y,
                        rect.min_x,
                        rect.max_y,
                    );
                    emit_optional_border_edge(
                        &mut page.commands,
                        styles,
                        pgb.right.as_ref(),
                        rect.max_x,
                        rect.min_y,
                        rect.max_x,
                        rect.max_y,
                    );
                }
            }
        }

        (page, eff_top, eff_bottom, chrome_dirty)
    }
}

fn compute_available_width_at_y(
    col_left: Twip,
    col_width: Twip,
    y_top: Twip,
    band_h: Twip,
    anchors: &[crate::floating_exclusion::ResolvedFloatingAnchor],
) -> Option<(Twip, Twip)> {
    if anchors.is_empty() {
        return Some((col_left, col_width));
    }
    crate::floating_exclusion::select_best_line_corridor(
        col_left,
        col_width,
        y_top,
        band_h.max(Twip(200)),
        anchors,
    )
    .filter(|(_, w)| w.0 >= 720)
}

struct LayoutFontMathOracle<'a> {
    fonts: &'a dyn FontMetricsProvider,
    has_loaded_ttf: bool,
}

impl<'a> LayoutFontMathOracle<'a> {
    fn new(fonts: &'a dyn FontMetricsProvider) -> Self {
        let has_loaded_ttf = fonts.resolve_ttf("Carlito", false, 'A').is_some();
        Self {
            fonts,
            has_loaded_ttf,
        }
    }
}

impl MathMetricsOracle for LayoutFontMathOracle<'_> {
    fn glyph_advance_twip(
        &self,
        font_family: &str,
        bold: bool,
        ch: char,
        size_hps: HalfPt,
    ) -> Twip {
        self.fonts
            .char_advance_twip(font_family, bold, ch, size_hps)
    }

    fn vertical_ascent_descent_twip(
        &self,
        font_family: &str,
        bold: bool,
        size_hps: HalfPt,
    ) -> (Twip, Twip) {
        let (asc, desc, _) = self
            .fonts
            .vertical_metrics(font_family, bold)
            .scaled_vertical_twips(size_hps);
        (asc, desc)
    }

    fn has_glyph(&self, font_family: &str, bold: bool, ch: char) -> bool {
        if let Some(ttf) = self.fonts.resolve_ttf(font_family, bold, ch) {
            ttf.glyph_id(ch) != 0
        } else if !self.has_loaded_ttf {
            ch.is_ascii()
        } else {
            false
        }
    }
}

fn translate_draw_cmd(cmd: &DrawCmd, dx: Twip, dy: Twip, clamp_min_x: bool) -> DrawCmd {
    match cmd {
        DrawCmd::FillRect {
            x,
            y,
            w,
            h,
            rgba_hex,
        } => DrawCmd::FillRect {
            x: if clamp_min_x {
                Twip((dx.0 + x.0).max(60))
            } else {
                dx + *x
            },
            y: dy + *y,
            w: *w,
            h: *h,
            rgba_hex: rgba_hex.clone(),
        },
        DrawCmd::StrokeRect {
            x,
            y,
            w,
            h,
            stroke_twip,
            rgba_hex,
        } => DrawCmd::StrokeRect {
            x: dx + *x,
            y: dy + *y,
            w: *w,
            h: *h,
            stroke_twip: *stroke_twip,
            rgba_hex: rgba_hex.clone(),
        },
        DrawCmd::FillRoundedRect {
            x,
            y,
            w,
            h,
            radius_twip,
            fill_hex,
            stroke_hex,
            stroke_twip,
        } => DrawCmd::FillRoundedRect {
            x: dx + *x,
            y: dy + *y,
            w: *w,
            h: *h,
            radius_twip: *radius_twip,
            fill_hex: fill_hex.clone(),
            stroke_hex: stroke_hex.clone(),
            stroke_twip: *stroke_twip,
        },
        DrawCmd::DrawImage { x, y, w, h, image } => DrawCmd::DrawImage {
            x: dx + *x,
            y: dy + *y,
            w: *w,
            h: *h,
            image: Arc::clone(image),
        },
        DrawCmd::DrawLine {
            x0,
            y0,
            x1,
            y1,
            stroke_twip,
            rgba_hex,
        } => DrawCmd::DrawLine {
            x0: dx + *x0,
            y0: dy + *y0,
            x1: dx + *x1,
            y1: dy + *y1,
            stroke_twip: *stroke_twip,
            rgba_hex: rgba_hex.clone(),
        },
        DrawCmd::DrawGlyphCluster {
            font_family,
            size_hps,
            bold,
            italic,
            color_hex,
            x,
            baseline_y,
            text,
        } => DrawCmd::DrawGlyphCluster {
            font_family: font_family.clone(),
            size_hps: *size_hps,
            bold: *bold,
            italic: *italic,
            color_hex: color_hex.clone(),
            x: dx + *x,
            baseline_y: dy + *baseline_y,
            text: text.clone(),
        },
        DrawCmd::FillPolygon { points, fill_hex } => DrawCmd::FillPolygon {
            points: points.iter().map(|pt| pt.translate(dx, dy)).collect(),
            fill_hex: fill_hex.clone(),
        },
        DrawCmd::StrokePolyline {
            points,
            closed,
            stroke_twip,
            dash,
            rgba_hex,
        } => DrawCmd::StrokePolyline {
            points: points.iter().map(|pt| pt.translate(dx, dy)).collect(),
            closed: *closed,
            stroke_twip: *stroke_twip,
            dash: *dash,
            rgba_hex: rgba_hex.clone(),
        },
    }
}

fn emit_math_primitives_to_cmds(
    cmds: &mut Vec<DrawCmd>,
    origin_x: Twip,
    baseline_y: Twip,
    math: &LaidOutMath,
) {
    for prim in &math.primitives {
        match prim {
            MathPrimitive::Glyph {
                ch,
                font_family,
                size_hps,
                bold,
                italic,
                color_hex,
                x,
                baseline_y: by,
                ..
            } => {
                cmds.push(DrawCmd::DrawGlyphCluster {
                    font_family: font_family.clone(),
                    size_hps: *size_hps,
                    bold: *bold,
                    italic: *italic,
                    color_hex: color_hex.clone(),
                    x: origin_x + *x,
                    baseline_y: baseline_y + *by,
                    text: ch.to_string(),
                });
            }
            MathPrimitive::RuleRect {
                x,
                y,
                w,
                h,
                color_hex,
            } => {
                cmds.push(DrawCmd::FillRect {
                    x: origin_x + *x,
                    y: baseline_y + *y,
                    w: *w,
                    h: *h,
                    rgba_hex: color_hex.clone(),
                });
            }
            MathPrimitive::Polygon { points, fill_hex } => {
                cmds.push(DrawCmd::FillPolygon {
                    points: points
                        .iter()
                        .map(|pt| pt.translate(origin_x, baseline_y))
                        .collect(),
                    fill_hex: fill_hex.clone(),
                });
            }
            MathPrimitive::Polyline {
                points,
                stroke_twip,
                color_hex,
            } => {
                cmds.push(DrawCmd::StrokePolyline {
                    points: points
                        .iter()
                        .map(|pt| pt.translate(origin_x, baseline_y))
                        .collect(),
                    closed: false,
                    stroke_twip: *stroke_twip,
                    dash: DashPatternBits::SOLID,
                    rgba_hex: color_hex.clone(),
                });
            }
        }
    }
}

fn build_chart_draw_cmds(
    compiled: &CompiledChart,
    origin_x: Twip,
    origin_y: Twip,
    styles: &StyleSheet,
    fonts: &dyn FontMetricsProvider,
) -> Vec<DrawCmd> {
    let mut out = Vec::with_capacity(compiled.primitives.len() + 16);
    let def_rs = styles.resolve_run(
        &docx4_model::ParagraphProps::default(),
        &docx4_model::RunProps::default(),
        None,
    );
    for prim in &compiled.primitives {
        match prim {
            ChartPrimitive::FillRect {
                x,
                y,
                w,
                h,
                fill_hex,
            } => {
                out.push(DrawCmd::FillRect {
                    x: origin_x + *x,
                    y: origin_y + *y,
                    w: *w,
                    h: *h,
                    rgba_hex: fill_hex.clone(),
                });
            }
            ChartPrimitive::StrokeRect {
                x,
                y,
                w,
                h,
                stroke_twip,
                stroke_hex,
            } => {
                out.push(DrawCmd::StrokeRect {
                    x: origin_x + *x,
                    y: origin_y + *y,
                    w: *w,
                    h: *h,
                    stroke_twip: *stroke_twip,
                    rgba_hex: stroke_hex.clone(),
                });
            }
            ChartPrimitive::FillPolygon { points, fill_hex } => {
                out.push(DrawCmd::FillPolygon {
                    points: points
                        .iter()
                        .map(|p| p.translate(origin_x, origin_y))
                        .collect(),
                    fill_hex: fill_hex.clone(),
                });
            }
            ChartPrimitive::StrokePolyline {
                points,
                closed,
                stroke_twip,
                dash,
                stroke_hex,
            } => {
                out.push(DrawCmd::StrokePolyline {
                    points: points
                        .iter()
                        .map(|p| p.translate(origin_x, origin_y))
                        .collect(),
                    closed: *closed,
                    stroke_twip: *stroke_twip,
                    dash: *dash,
                    rgba_hex: stroke_hex.clone(),
                });
            }
            ChartPrimitive::Text {
                x,
                baseline_y,
                align,
                size_hps,
                bold,
                color_hex,
                text,
            } => {
                if text.is_empty() {
                    continue;
                }
                let mut runs: Vec<(String, String, i32)> = Vec::new();
                let mut total_w = 0i32;
                for ch in text.chars() {
                    let ff = styles.font_for_char(&def_rs, ch);
                    let adv = fonts.char_advance_twip(&ff, *bold, ch, *size_hps).0;
                    total_w += adv;
                    if let Some(last) = runs.last_mut() {
                        if last.0 == ff {
                            last.1.push(ch);
                            last.2 += adv;
                            continue;
                        }
                    }
                    runs.push((ff, ch.to_string(), adv));
                }
                let start_x = match align {
                    ChartTextAlign::Left => origin_x.0 + x.0,
                    ChartTextAlign::Center => origin_x.0 + x.0 - total_w / 2,
                    ChartTextAlign::Right => origin_x.0 + x.0 - total_w,
                };
                let mut pen_x = start_x;
                for (ff, seg_txt, seg_w) in runs {
                    out.push(DrawCmd::DrawGlyphCluster {
                        font_family: ff,
                        size_hps: *size_hps,
                        bold: *bold,
                        italic: false,
                        color_hex: color_hex.clone(),
                        x: Twip(pen_x),
                        baseline_y: origin_y + *baseline_y,
                        text: seg_txt,
                    });
                    pen_x += seg_w;
                }
            }
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn build_drawing_scene_cmds_and_textboxes(
    block_index: usize,
    scene: &DrawingScene,
    origin_x: Twip,
    origin_y: Twip,
    styles: &StyleSheet,
    fonts: &dyn FontMetricsProvider,
    compat_mode: CompatibilityMode,
    markup_mode: MarkupViewMode,
    visual_assets: VisualAssets<'_>,
    out_cmds: &mut Vec<DrawCmd>,
    out_textbox_lines: &mut Vec<PlacedLineRef>,
) {
    let mut dummy_fctx = FieldEvalContext::new();
    for shape in &scene.shapes {
        for contour in &shape.contours {
            if contour.points.len() < 2 {
                continue;
            }
            let pts: Vec<PointTwip> = contour
                .points
                .iter()
                .map(|p| p.translate(origin_x, origin_y))
                .collect();
            if contour.closed {
                if let Some(fill_hex) = &contour.fill_hex {
                    out_cmds.push(DrawCmd::FillPolygon {
                        points: pts.clone(),
                        fill_hex: fill_hex.clone(),
                    });
                }
            }
            if let Some((stroke_hex, stroke_w, dash)) = &contour.stroke {
                out_cmds.push(DrawCmd::StrokePolyline {
                    points: pts,
                    closed: contour.closed,
                    stroke_twip: *stroke_w,
                    dash: *dash,
                    rgba_hex: stroke_hex.clone(),
                });
            }
        }
        for (poly, fill_hex) in &shape.arrowhead_polygons {
            if poly.len() >= 3 {
                out_cmds.push(DrawCmd::FillPolygon {
                    points: poly
                        .iter()
                        .map(|p| p.translate(origin_x, origin_y))
                        .collect(),
                    fill_hex: fill_hex.clone(),
                });
            }
        }
        for (pts, stroke_hex, stroke_w) in &shape.open_arrow_strokes {
            if pts.len() >= 2 {
                out_cmds.push(DrawCmd::StrokePolyline {
                    points: pts
                        .iter()
                        .map(|p| p.translate(origin_x, origin_y))
                        .collect(),
                    closed: false,
                    stroke_twip: *stroke_w,
                    dash: DashPatternBits::SOLID,
                    rgba_hex: stroke_hex.clone(),
                });
            }
        }

        if let (Some(tb_rect), Some(tb)) = (shape.textbox_rect, &shape.textbox) {
            let inner_x = origin_x + tb_rect.min_x + tb.inset_left;
            let inner_top = origin_y + tb_rect.min_y + tb.inset_top;
            let inner_w = Twip((tb_rect.width().0 - tb.inset_left.0 - tb.inset_right.0).max(160));
            let avail_h = (tb_rect.height().0 - tb.inset_top.0 - tb.inset_bottom.0).max(0);

            if shape.doc_pr_name.to_ascii_lowercase().contains("wordart") {
                if let Some(first_el) = tb.paragraph_elements.first() {
                    if let Block::Paragraph(wp) = parse_block(first_el) {
                        let txt = wp.plain_text();
                        let rs =
                            styles.resolve_run(&wp.props, &docx4_model::RunProps::default(), None);
                        if crate::paragraph_layout_passes::emit_warped_wordart_text(
                            &txt,
                            "textArchUp",
                            inner_x,
                            inner_top,
                            inner_w,
                            Twip(avail_h.max(240)),
                            &rs,
                            styles,
                            fonts,
                            out_cmds,
                        ) {
                            continue;
                        }
                    }
                }
            }

            let mut shaped_paras: Vec<(u16, CachedParagraphLayout)> = Vec::new();
            let mut total_h = 0i32;
            let mut line_heights_for_chain = Vec::new();
            for (p_idx, p_el) in tb.paragraph_elements.iter().enumerate() {
                if let Block::Paragraph(inner_p) = parse_block(p_el) {
                    let pl = layout_paragraph_full(
                        &inner_p,
                        styles,
                        fonts,
                        if tb.wrap_text { inner_w } else { Twip(20_000) },
                        None,
                        compat_mode,
                        markup_mode,
                        None,
                        visual_assets,
                        &mut dummy_fctx,
                    );
                    if !shaped_paras.is_empty() {
                        total_h += pl.space_before.0.max(0);
                    }
                    for l in &pl.lines {
                        total_h += l.height_twip.0;
                        line_heights_for_chain.push(l.height_twip);
                    }
                    total_h += pl.space_after.0.clamp(0, 120);
                    shaped_paras.push((p_idx as u16, pl));
                }
            }
            let max_frame_lines = if total_h > avail_h
                && avail_h > 0
                && !line_heights_for_chain.is_empty()
            {
                let frame = crate::textbox_chain::LinkedTextboxFrame {
                    chain_id: shape.shape_id as u32,
                    seq: 0,
                    page_index: 0,
                    content_box: AabbTwip::from_xywh(inner_x, inner_top, inner_w, Twip(avail_h)),
                };
                let alloc = crate::paragraph_layout_passes::allocate_linked_textbox_story(
                    shape.shape_id as u32,
                    &[frame],
                    &line_heights_for_chain,
                );
                alloc
                    .first()
                    .map(|a| a.2)
                    .unwrap_or(line_heights_for_chain.len())
            } else {
                line_heights_for_chain.len()
            };

            let extra_y = match tb.v_anchor {
                TextboxVAnchor::Top => 0,
                TextboxVAnchor::Middle => ((avail_h - total_h).max(0)) / 2,
                TextboxVAnchor::Bottom => (avail_h - total_h).max(0),
            };
            let mut cy = inner_top + Twip(extra_y);
            let mut emitted_tb_lines = 0usize;
            for (i, (p_idx, pl)) in shaped_paras.iter().enumerate() {
                if emitted_tb_lines >= max_frame_lines && max_frame_lines > 0 {
                    break;
                }
                if i > 0 {
                    cy += Twip(pl.space_before.0.max(0));
                }
                let tag = HitContainerTag::textbox(shape.shape_id, *p_idx, shape.group_depth);
                for (l_idx, line) in pl.lines.iter().enumerate() {
                    if emitted_tb_lines >= max_frame_lines && max_frame_lines > 0 {
                        break;
                    }
                    for cmd in &line.prebuilt_cmds {
                        out_cmds.push(translate_draw_cmd(cmd, inner_x, cy, false));
                    }
                    out_textbox_lines.push(PlacedLineRef {
                        block_index,
                        line_index: l_idx,
                        container: tag,
                        origin_x: inner_x,
                        y_top: cy,
                        line: Arc::clone(line),
                    });
                    cy += line.height_twip;
                    emitted_tb_lines += 1;
                }
                cy += Twip(pl.space_after.0.clamp(0, 120));
            }
        }
    }
}

type PaginationResumeSlice<'a> = (
    usize,
    &'a PageBoundaryCheckpoint,
    &'a [Arc<PageDisplayList>],
    &'a [Option<Arc<PageBoundaryCheckpoint>>],
    usize,
    isize,
);

type PaginationCoreResult = (
    Vec<Arc<PageDisplayList>>,
    Vec<Option<Arc<PageBoundaryCheckpoint>>>,
    FieldDirtyMask,
    FieldEvalContext,
    Option<(usize, usize, usize)>,
);

#[allow(clippy::too_many_arguments)]
fn place_floating_anchor_on_page(
    block_index: usize,
    ds: &DrawingSpec,
    sect: &SectPr,
    col_left: Twip,
    col_width: Twip,
    cur_y: Twip,
    visual_assets: VisualAssets<'_>,
    styles: &StyleSheet,
    fonts: &dyn FontMetricsProvider,
    compat_mode: CompatibilityMode,
    markup_mode: MarkupViewMode,
    cur_page: &mut PageDisplayList,
    foreground_cmds: &mut Vec<DrawCmd>,
    active_anchors: &mut Vec<crate::floating_exclusion::ResolvedFloatingAnchor>,
) {
    let resolved_anchor = crate::floating_exclusion::resolve_floating_anchor_placement(
        ds,
        sect,
        col_left,
        col_width,
        cur_y,
        cur_page.page_index % 2 == 1,
        active_anchors,
    );
    let ax = resolved_anchor.x;
    let ay = resolved_anchor.y;

    let target_cmds = if ds.behind_doc {
        &mut cur_page.commands
    } else {
        foreground_cmds
    };

    let resolved_scene: Option<Arc<DrawingScene>> = ds
        .diagram_data_rel_id
        .as_deref()
        .and_then(|drid| visual_assets.get_smartart(drid).cloned())
        .or_else(|| ds.vector_scene.as_ref().map(|s| Arc::new(s.clone())));

    if let Some(rid) = &ds.embed_rel_id {
        if let Some(img) = visual_assets.get_image(rid) {
            target_cmds.push(DrawCmd::DrawImage {
                x: ax,
                y: ay,
                w: ds.width_twip,
                h: ds.height_twip,
                image: Arc::clone(img),
            });
        } else {
            target_cmds.push(DrawCmd::FillRoundedRect {
                x: ax,
                y: ay,
                w: ds.width_twip,
                h: ds.height_twip,
                radius_twip: Twip(80),
                fill_hex: Some("EEF2F6".to_string()),
                stroke_hex: Some("94A3B8".to_string()),
                stroke_twip: Twip(16),
            });
        }
    } else if let Some(crid) = &ds.chart_rel_id {
        if let Some(cmodel) = visual_assets.get_chart(crid) {
            let compiled = Arc::new(compile_chart_layout(cmodel, ds.width_twip, ds.height_twip));
            let cmds = build_chart_draw_cmds(&compiled, ax, ay, styles, fonts);
            target_cmds.extend(cmds);
            cur_page.placed_charts.push(PlacedChartRef {
                block_index,
                origin_x: ax,
                origin_y: ay,
                page_bounds: AabbTwip::from_xywh(ax, ay, compiled.width_twip, compiled.height_twip),
                chart: compiled,
            });
        }
    } else if let Some(scene_arc) = resolved_scene.clone() {
        let mut tb_lines = Vec::new();
        build_drawing_scene_cmds_and_textboxes(
            block_index,
            &scene_arc,
            ax,
            ay,
            styles,
            fonts,
            compat_mode,
            markup_mode,
            visual_assets,
            target_cmds,
            &mut tb_lines,
        );
        cur_page.placed_lines.extend(tb_lines);
        cur_page.placed_shapes.push(PlacedVectorShapeRef {
            block_index,
            origin_x: ax,
            origin_y: ay,
            page_bounds: AabbTwip {
                min_x: ax + scene_arc.domain_bounds.min_x,
                min_y: ay + scene_arc.domain_bounds.min_y,
                max_x: ax + scene_arc.domain_bounds.max_x,
                max_y: ay + scene_arc.domain_bounds.max_y,
            },
            scene: scene_arc,
        });
    } else if ds.diagram_data_rel_id.is_some() {
        crate::paragraph_layout_passes::emit_algorithmic_smartart_fallback(
            crate::smartart_algorithms::SmartArtLayoutFamily::LinearProcess,
            &[],
            ax,
            ay,
            ds.width_twip,
            ds.height_twip,
            styles,
            fonts,
            target_cmds,
        );
    } else if (ds.shape_fill_hex.is_some() || ds.shape_stroke_hex.is_some())
        && !crate::paragraph_layout_passes::emit_parametric_preset_shape(
            "roundRect",
            ax,
            ay,
            ds.width_twip,
            ds.height_twip,
            &[16_667],
            ds.shape_fill_hex.as_deref(),
            ds.shape_stroke_hex.as_deref(),
            Twip(20),
            target_cmds,
        )
    {
        target_cmds.push(DrawCmd::FillRoundedRect {
            x: ax,
            y: ay,
            w: ds.width_twip,
            h: ds.height_twip,
            radius_twip: Twip(120),
            fill_hex: ds.shape_fill_hex.clone(),
            stroke_hex: ds.shape_stroke_hex.clone(),
            stroke_twip: Twip(20),
        });
    }

    if resolved_scene.is_none() && ds.chart_rel_id.is_none() {
        if let Some(cap) = &ds.caption_text {
            let mut fake_p = Paragraph::default();
            fake_p.inlines.push(InlineNode::Run(Run {
                attrs: Vec::new(),
                props: Default::default(),
                items: vec![RunItem::Text(cap.clone())],
            }));
            let mut dummy_fctx = FieldEvalContext::new();
            let cap_layout = layout_paragraph_full(
                &fake_p,
                styles,
                fonts,
                Twip((ds.width_twip.0 - 240).max(360)),
                None,
                compat_mode,
                MarkupViewMode::FinalAccepted,
                None,
                visual_assets,
                &mut dummy_fctx,
            );
            let mut cy = ay + Twip(120);
            for line in &cap_layout.lines {
                for cmd in &line.prebuilt_cmds {
                    target_cmds.push(translate_draw_cmd(cmd, ax + Twip(120), cy, false));
                }
                cy += line.height_twip;
            }
        }
    }

    active_anchors.push(resolved_anchor);
}

fn detect_heading_outline_level(p: &Paragraph) -> Option<u8> {
    if let Some(ol) = p.props.outline_lvl {
        if ol < 9 {
            return Some(ol + 1);
        }
    }
    if let Some(sid) = &p.props.style_id {
        let low = sid.to_ascii_lowercase();
        if let Some(rest) = low.strip_prefix("heading") {
            if let Ok(n) = rest.trim().parse::<u8>() {
                if (1..=9).contains(&n) {
                    return Some(n);
                }
            }
        }
    }
    None
}

fn select_header_or_footer<'a>(
    sect: &SectPr,
    page_idx: usize,
    want_footer: bool,
    even_and_odd: bool,
    map: &'a HashMap<String, HeaderFooterStory>,
) -> Option<&'a HeaderFooterStory> {
    let target_slot = if page_idx == 0 && sect.title_pg {
        HeaderFooterSlot::First
    } else if even_and_odd && (page_idx % 2 == 1) {
        HeaderFooterSlot::Even
    } else {
        HeaderFooterSlot::Default
    };

    let find_slot = |slot: HeaderFooterSlot| -> Option<&'a HeaderFooterStory> {
        for r in &sect.header_footer_refs {
            if r.is_footer == want_footer && r.slot == slot {
                if let Some(story) = map.get(&r.rel_id) {
                    return Some(story);
                }
            }
        }
        None
    };

    find_slot(target_slot).or_else(|| find_slot(HeaderFooterSlot::Default))
}

#[allow(clippy::too_many_arguments)]
fn measure_new_footnotes_height(
    line_fn_ids: &[i32],
    already_on_page: &[i32],
    footnotes: Option<&NotesStory>,
    styles: &StyleSheet,
    fonts: &dyn FontMetricsProvider,
    body_width: Twip,
    compat_mode: CompatibilityMode,
) -> i32 {
    if line_fn_ids.is_empty() {
        return 0;
    }
    let notes_story = match footnotes {
        Some(ns) => ns,
        None => return 0,
    };
    let mut added = if already_on_page.is_empty() { 180 } else { 0 };
    let mut fctx = FieldEvalContext::new();
    for &id in line_fn_ids {
        if already_on_page.contains(&id) {
            continue;
        }
        if let Some(entry) = notes_story.notes.get(&id) {
            for b in &entry.blocks {
                if let Block::Paragraph(p) = b {
                    let pl = layout_paragraph_full(
                        p,
                        styles,
                        fonts,
                        body_width,
                        None,
                        compat_mode,
                        MarkupViewMode::FinalAccepted,
                        None,
                        VisualAssets::default(),
                        &mut fctx,
                    );
                    added += pl.lines.iter().map(|l| l.height_twip.0).sum::<i32>();
                }
            }
        }
    }
    added
}

fn emit_optional_border_edge(
    cmds: &mut Vec<DrawCmd>,
    styles: &StyleSheet,
    edge_opt: Option<&ModelBorderEdge>,
    x0: Twip,
    y0: Twip,
    x1: Twip,
    y1: Twip,
) {
    let edge = match edge_opt {
        Some(e) if !e.is_none_or_nil() => e,
        _ => return,
    };
    let spec = styles.model_border_to_spec(edge, false);
    if spec.style_rank == 0 {
        return;
    }
    emit_resolved_border_segment(cmds, &spec, &edge.val, x0, y0, x1, y1);
}

fn emit_resolved_border_segment(
    cmds: &mut Vec<DrawCmd>,
    spec: &BorderSpec,
    val_name: &str,
    x0: Twip,
    y0: Twip,
    x1: Twip,
    y1: Twip,
) {
    if spec.style_rank == 0 {
        return;
    }
    let hex = format!(
        "{:02X}{:02X}{:02X}",
        spec.color_rgb[0], spec.color_rgb[1], spec.color_rgb[2]
    );
    let stroke = Twip(((spec.size_eighth_pt.0 * 20) / 8).max(10));
    if val_name == "double" || spec.style_rank == 5 {
        let thin = Twip((stroke.0 / 2).max(10));
        let off = Twip((thin.0 + 16).max(20));
        if y0 == y1 {
            cmds.push(DrawCmd::DrawLine {
                x0,
                y0: y0 - Twip(off.0 / 2),
                x1,
                y1: y1 - Twip(off.0 / 2),
                stroke_twip: thin,
                rgba_hex: hex.clone(),
            });
            cmds.push(DrawCmd::DrawLine {
                x0,
                y0: y0 + Twip(off.0 / 2),
                x1,
                y1: y1 + Twip(off.0 / 2),
                stroke_twip: thin,
                rgba_hex: hex,
            });
        } else {
            cmds.push(DrawCmd::DrawLine {
                x0: x0 - Twip(off.0 / 2),
                y0,
                x1: x1 - Twip(off.0 / 2),
                y1,
                stroke_twip: thin,
                rgba_hex: hex.clone(),
            });
            cmds.push(DrawCmd::DrawLine {
                x0: x0 + Twip(off.0 / 2),
                y0,
                x1: x1 + Twip(off.0 / 2),
                y1,
                stroke_twip: thin,
                rgba_hex: hex,
            });
        }
    } else if matches!(
        val_name,
        "dotted" | "dashed" | "dashSmallGap" | "dotDash" | "dotDotDash"
    ) {
        let dash = if val_name == "dotted" {
            DashPatternBits::DOT
        } else {
            DashPatternBits::DASH
        };
        cmds.push(DrawCmd::StrokePolyline {
            points: vec![PointTwip { x: x0, y: y0 }, PointTwip { x: x1, y: y1 }],
            closed: false,
            stroke_twip: stroke,
            dash,
            rgba_hex: hex,
        });
    } else {
        cmds.push(DrawCmd::DrawLine {
            x0,
            y0,
            x1,
            y1,
            stroke_twip: stroke,
            rgba_hex: hex,
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_paragraph_line_box_decorations(
    cmds: &mut Vec<DrawCmd>,
    styles: &StyleSheet,
    p_style: &ResolvedParagraphStyle,
    origin_x: Twip,
    y_top: Twip,
    avail_w: Twip,
    line_h: Twip,
    is_first_line: bool,
    is_last_line: bool,
) {
    let box_x = origin_x + p_style.indent_left;
    let box_w = Twip((avail_w.0 - p_style.indent_left.0 - p_style.indent_right.0).max(120));
    if let Some(shd) = &p_style.shading_fill_hex {
        cmds.push(DrawCmd::FillRect {
            x: box_x,
            y: y_top,
            w: box_w,
            h: line_h,
            rgba_hex: shd.clone(),
        });
    }
    if let Some(pb) = &p_style.borders {
        if is_first_line {
            emit_optional_border_edge(
                cmds,
                styles,
                pb.top.as_ref(),
                box_x,
                y_top,
                box_x + box_w,
                y_top,
            );
        }
        if is_last_line {
            let yb = y_top + line_h;
            emit_optional_border_edge(
                cmds,
                styles,
                pb.bottom.as_ref(),
                box_x,
                yb,
                box_x + box_w,
                yb,
            );
        } else if pb.between.is_some() {
            let yb = y_top + line_h;
            emit_optional_border_edge(
                cmds,
                styles,
                pb.between.as_ref(),
                box_x,
                yb,
                box_x + box_w,
                yb,
            );
        }
        emit_optional_border_edge(
            cmds,
            styles,
            pb.left.as_ref(),
            box_x,
            y_top,
            box_x,
            y_top + line_h,
        );
        emit_optional_border_edge(
            cmds,
            styles,
            pb.right.as_ref(),
            box_x + box_w,
            y_top,
            box_x + box_w,
            y_top + line_h,
        );
        if pb.bar.is_some() {
            let bx = Twip((box_x.0 - 120).max(40));
            emit_optional_border_edge(cmds, styles, pb.bar.as_ref(), bx, y_top, bx, y_top + line_h);
        }
    }
}

fn collect_note_lines(
    id: i32,
    notes_story: &NotesStory,
    styles: &StyleSheet,
    fonts: &dyn FontMetricsProvider,
    body_width: Twip,
    compat_mode: CompatibilityMode,
) -> Vec<Arc<LaidOutLine>> {
    let mut out = Vec::new();
    let mut fctx = FieldEvalContext::new();
    if let Some(entry) = notes_story.notes.get(&id) {
        for b in &entry.blocks {
            if let Block::Paragraph(p) = b {
                let pl = layout_paragraph_full(
                    p,
                    styles,
                    fonts,
                    body_width,
                    None,
                    compat_mode,
                    MarkupViewMode::FinalAccepted,
                    None,
                    VisualAssets::default(),
                    &mut fctx,
                );
                out.extend(pl.lines);
            }
        }
    }
    out
}

fn measure_carry_footnotes_height(
    carry: &[(i32, usize)],
    footnotes: Option<&NotesStory>,
    styles: &StyleSheet,
    fonts: &dyn FontMetricsProvider,
    body_width: Twip,
    compat_mode: CompatibilityMode,
    max_cap: i32,
) -> i32 {
    if carry.is_empty() {
        return 0;
    }
    let ns = match footnotes {
        Some(n) => n,
        None => return 0,
    };
    let mut h = 180i32;
    for &(id, start_line) in carry {
        let lines = collect_note_lines(id, ns, styles, fonts, body_width, compat_mode);
        for l in lines.iter().skip(start_line) {
            h += l.height_twip.0;
        }
    }
    h.min(max_cap.max(360))
}

#[allow(clippy::too_many_arguments)]
fn emit_footnotes_on_page_with_split(
    page: &mut PageDisplayList,
    fn_ids: &[i32],
    carry_in: &[(i32, usize)],
    footnotes: Option<&NotesStory>,
    styles: &StyleSheet,
    fonts: &dyn FontMetricsProvider,
    body_left: Twip,
    body_width: Twip,
    body_bottom: Twip,
    reserved_h: i32,
    compat_mode: CompatibilityMode,
) -> Vec<(i32, usize)> {
    let notes_story = match footnotes {
        Some(ns) => ns,
        None => return Vec::new(),
    };
    let is_continuation = !carry_in.is_empty();
    let sep_kind = if is_continuation {
        crate::footnote_flow::FootnoteSeparatorKind::ContinuationSeparator
    } else {
        crate::footnote_flow::FootnoteSeparatorKind::NormalSeparator
    };
    let mut fy = Twip((body_bottom.0 - reserved_h).max(720));
    let sep_w = match sep_kind {
        crate::footnote_flow::FootnoteSeparatorKind::ContinuationSeparator => body_width,
        crate::footnote_flow::FootnoteSeparatorKind::NormalSeparator => {
            Twip(2880.min(body_width.0))
        }
    };
    page.commands.push(DrawCmd::DrawLine {
        x0: body_left,
        y0: fy + Twip(60),
        x1: body_left + sep_w,
        y1: fy + Twip(60),
        stroke_twip: Twip(10),
        rgba_hex: "555555".to_string(),
    });
    fy += Twip(140);

    let mut queue: Vec<(i32, usize)> = carry_in.to_vec();
    for &id in fn_ids {
        if !queue.iter().any(|(qid, _)| *qid == id) {
            queue.push((id, 0));
        }
    }

    let mut carry_out = Vec::new();
    for (q_idx, &(id, start_l)) in queue.iter().enumerate() {
        let lines = collect_note_lines(id, notes_story, styles, fonts, body_width, compat_mode);
        let mut l_i = start_l;
        while l_i < lines.len() {
            let line = &lines[l_i];
            if fy.0 + line.height_twip.0 > body_bottom.0 && (l_i > start_l || q_idx > 0) {
                carry_out.push((id, l_i));
                for &(rem_id, rem_start) in &queue[(q_idx + 1)..] {
                    carry_out.push((rem_id, rem_start));
                }
                return carry_out;
            }
            emit_line_commands_only(page, body_left, fy, line);
            fy += line.height_twip;
            l_i += 1;
        }
    }
    carry_out
}

fn emit_margin_comments_on_page(
    page: &mut PageDisplayList,
    page_comments: &[(String, Twip)],
    comments_opt: Option<&CommentsStory>,
    sect: &SectPr,
    styles: &StyleSheet,
    fonts: &dyn FontMetricsProvider,
) {
    let comments = match comments_opt {
        Some(c) => c,
        None => return,
    };
    let card_w = Twip((sect.margin_right.0 - 160).clamp(1080, 2600));
    let card_x = Twip((sect.page_width.0 - card_w.0 - 80).max(720));
    let mut min_next_y = sect.margin_top;
    let mut fctx = FieldEvalContext::new();

    for (cid, anchor_y) in page_comments {
        let entry = match comments.comments.get(cid) {
            Some(e) => e,
            None => continue,
        };
        let mut comment_text = String::new();
        for b in &entry.blocks {
            if let Block::Paragraph(cp) = b {
                let t = cp.plain_text();
                if !t.is_empty() {
                    if !comment_text.is_empty() {
                        comment_text.push(' ');
                    }
                    comment_text.push_str(&t);
                }
            }
        }
        let header_author = if entry.author.is_empty() {
            format!("#{}", cid)
        } else {
            entry.author.clone()
        };
        let mut card_p = Paragraph::default();
        let mut r_auth = Run::default();
        r_auth.props.bold = Some(true);
        r_auth.props.size_hps = Some(HalfPt(16));
        r_auth.props.color_hex = Some("92400E".to_string());
        r_auth
            .items
            .push(RunItem::Text(format!("{}: ", header_author)));
        let mut r_body = Run::default();
        r_body.props.size_hps = Some(HalfPt(16));
        r_body.props.color_hex = Some("334155".to_string());
        r_body.items.push(RunItem::Text(comment_text));
        card_p.inlines.push(InlineNode::Run(r_auth));
        card_p.inlines.push(InlineNode::Run(r_body));

        let inner_w = Twip((card_w.0 - 160).max(360));
        let pl = layout_paragraph_full(
            &card_p,
            styles,
            fonts,
            inner_w,
            None,
            CompatibilityMode::Word2013PlusMode15,
            MarkupViewMode::FinalAccepted,
            None,
            VisualAssets::default(),
            &mut fctx,
        );
        let text_h: i32 = pl.lines.iter().map(|l| l.height_twip.0).sum();
        let card_h = Twip(text_h + 120);
        let cy = (*anchor_y).max(min_next_y);
        page.commands.push(DrawCmd::FillRoundedRect {
            x: card_x,
            y: cy,
            w: card_w,
            h: card_h,
            radius_twip: Twip(60),
            fill_hex: Some("FFFBEB".to_string()),
            stroke_hex: Some("F59E0B".to_string()),
            stroke_twip: Twip(12),
        });
        let mut ly = cy + Twip(60);
        for line in &pl.lines {
            emit_line_commands_only(page, card_x + Twip(80), ly, line);
            ly += line.height_twip;
        }
        min_next_y = cy + card_h + Twip(80);
    }
}

fn new_blank_page(page_index: usize, sect: &SectPr) -> PageDisplayList {
    PageDisplayList {
        page_index,
        width_twip: sect.page_width,
        height_twip: sect.page_height,
        commands: vec![DrawCmd::FillRect {
            x: Twip::ZERO,
            y: Twip::ZERO,
            w: sect.page_width,
            h: sect.page_height,
            rgba_hex: "FFFFFF".to_string(),
        }],
        placed_lines: Vec::new(),
        placed_shapes: Vec::new(),
        placed_charts: Vec::new(),
        placed_math_boxes: Vec::new(),
    }
}

#[derive(Clone)]
enum InlineVisualPayload {
    None,
    Image {
        w: Twip,
        h: Twip,
        img: Arc<DecodedImage>,
    },
    Shape {
        w: Twip,
        h: Twip,
        fill_hex: Option<String>,
        stroke_hex: Option<String>,
    },
    VectorScene {
        h: Twip,
        scene: Arc<DrawingScene>,
        local_cmds: Vec<DrawCmd>,
        local_textbox_lines: Vec<PlacedLineRef>,
    },
    Chart {
        h: Twip,
        chart: Arc<CompiledChart>,
        local_cmds: Vec<DrawCmd>,
    },
    Math {
        math: Arc<LaidOutMath>,
    },
    InlineCommands {
        local_cmds: Vec<DrawCmd>,
    },
}

#[allow(clippy::too_many_arguments)]
fn prebuild_coalesced_line_commands(
    line_x: Twip,
    line_h: Twip,
    baseline_off: Twip,
    has_revision: bool,
    clusters: &[PositionedCluster],
    inline_visuals: &[(Twip, InlineVisualPayload)],
    list_marker_cmd: Option<&DrawCmd>,
    inline_math_out: &mut Vec<(Twip, Twip, Arc<LaidOutMath>)>,
    inline_scenes_out: &mut Vec<(Twip, Twip, Arc<DrawingScene>, Vec<PlacedLineRef>)>,
    inline_charts_out: &mut Vec<(Twip, Twip, Arc<CompiledChart>)>,
) -> Vec<DrawCmd> {
    let mut cmds = Vec::new();
    if has_revision {
        cmds.push(DrawCmd::FillRect {
            x: Twip(-180),
            y: Twip::ZERO,
            w: Twip(24),
            h: line_h,
            rgba_hex: "C62828".to_string(),
        });
    }
    if let Some(mcmd) = list_marker_cmd {
        cmds.push(mcmd.clone());
    }
    for (vx, vis) in inline_visuals {
        match vis {
            InlineVisualPayload::Image { w, h, img } => {
                cmds.push(DrawCmd::DrawImage {
                    x: line_x + *vx,
                    y: (baseline_off - *h).max(Twip::ZERO),
                    w: *w,
                    h: *h,
                    image: Arc::clone(img),
                });
            }
            InlineVisualPayload::Shape {
                w,
                h,
                fill_hex,
                stroke_hex,
            } => {
                cmds.push(DrawCmd::FillRoundedRect {
                    x: line_x + *vx,
                    y: (baseline_off - *h).max(Twip::ZERO),
                    w: *w,
                    h: *h,
                    radius_twip: Twip(80),
                    fill_hex: fill_hex.clone(),
                    stroke_hex: stroke_hex.clone(),
                    stroke_twip: Twip(16),
                });
            }
            InlineVisualPayload::VectorScene {
                h,
                scene,
                local_cmds,
                local_textbox_lines,
            } => {
                let sx = line_x + *vx;
                let sy = (baseline_off - *h).max(Twip::ZERO);
                for c in local_cmds {
                    cmds.push(translate_draw_cmd(c, sx, sy, false));
                }
                inline_scenes_out.push((sx, sy, Arc::clone(scene), local_textbox_lines.clone()));
            }
            InlineVisualPayload::Chart {
                h,
                chart,
                local_cmds,
            } => {
                let cx = line_x + *vx;
                let cy = (baseline_off - *h).max(Twip::ZERO);
                for c in local_cmds {
                    cmds.push(translate_draw_cmd(c, cx, cy, false));
                }
                inline_charts_out.push((cx, cy, Arc::clone(chart)));
            }
            InlineVisualPayload::Math { math } => {
                let mx = line_x + *vx;
                emit_math_primitives_to_cmds(&mut cmds, mx, baseline_off, math);
                inline_math_out.push((mx, baseline_off, Arc::clone(math)));
            }
            InlineVisualPayload::InlineCommands { local_cmds } => {
                let rx = line_x + *vx;
                for c in local_cmds {
                    cmds.push(translate_draw_cmd(c, rx, baseline_off, false));
                }
            }
            InlineVisualPayload::None => {}
        }
    }

    for cl in clusters {
        if cl.is_trailing_space || cl.advance_twip.0 <= 0 {
            continue;
        }
        if let Some(bg_hex) = cl.highlight_hex.as_ref().or(cl.shading_fill_hex.as_ref()) {
            cmds.push(DrawCmd::FillRect {
                x: line_x + cl.x_twip,
                y: Twip::ZERO,
                w: cl.advance_twip,
                h: line_h,
                rgba_hex: bg_hex.clone(),
            });
        }
    }

    let mut idx = 0usize;
    while idx < clusters.len() {
        let cl = &clusters[idx];
        let gx = line_x + cl.x_twip;
        let base_y = baseline_off + cl.baseline_shift_twip;

        if !cl.text.trim().is_empty() {
            let mut merged_text = cl.text.clone();
            let mut expected_next_x = cl.x_twip + cl.advance_twip;
            let mut scan = idx + 1;
            while scan < clusters.len() {
                let nxt = &clusters[scan];
                if nxt.text.trim().is_empty()
                    || nxt.x_twip != expected_next_x
                    || nxt.size_hps != cl.size_hps
                    || nxt.bold != cl.bold
                    || nxt.italic != cl.italic
                    || nxt.baseline_shift_twip != cl.baseline_shift_twip
                    || nxt.font_family != cl.font_family
                    || nxt.color_hex != cl.color_hex
                {
                    break;
                }
                merged_text.push_str(&nxt.text);
                expected_next_x = nxt.x_twip + nxt.advance_twip;
                scan += 1;
            }
            cmds.push(DrawCmd::DrawGlyphCluster {
                font_family: cl.font_family.clone(),
                size_hps: cl.size_hps,
                bold: cl.bold,
                italic: cl.italic,
                color_hex: cl.color_hex.clone(),
                x: gx,
                baseline_y: base_y,
                text: merged_text,
            });
            for d_cl in &clusters[idx..scan] {
                emit_cluster_decoration(&mut cmds, line_x, baseline_off, d_cl);
            }
            idx = scan;
        } else {
            emit_cluster_decoration(&mut cmds, line_x, baseline_off, cl);
            idx += 1;
        }
    }
    cmds
}

fn emit_cluster_decoration(
    cmds: &mut Vec<DrawCmd>,
    line_x: Twip,
    baseline_off: Twip,
    cl: &PositionedCluster,
) {
    let gx = line_x + cl.x_twip;
    let base_y = baseline_off + cl.baseline_shift_twip;

    if let Some((leader, span_w)) = cl.tab_leader {
        if leader != TabLeaderKind::None && span_w.0 > 40 {
            let x0 = gx + Twip(20);
            let x1 = gx + span_w - Twip(20);
            match leader {
                TabLeaderKind::Dot | TabLeaderKind::MiddleDot => {
                    let y = if leader == TabLeaderKind::MiddleDot {
                        base_y - Twip((cl.size_hps.to_twip().0 * 25) / 100)
                    } else {
                        base_y - Twip(10)
                    };
                    cmds.push(DrawCmd::StrokePolyline {
                        points: vec![PointTwip { x: x0, y }, PointTwip { x: x1, y }],
                        closed: false,
                        stroke_twip: Twip(14),
                        dash: DashPatternBits::DOT,
                        rgba_hex: cl.color_hex.clone(),
                    });
                }
                TabLeaderKind::Hyphen => {
                    let y = base_y - Twip((cl.size_hps.to_twip().0 * 25) / 100);
                    cmds.push(DrawCmd::StrokePolyline {
                        points: vec![PointTwip { x: x0, y }, PointTwip { x: x1, y }],
                        closed: false,
                        stroke_twip: Twip(12),
                        dash: DashPatternBits::DASH,
                        rgba_hex: cl.color_hex.clone(),
                    });
                }
                TabLeaderKind::Underscore | TabLeaderKind::Heavy => {
                    let st = if leader == TabLeaderKind::Heavy {
                        Twip(24)
                    } else {
                        Twip(12)
                    };
                    cmds.push(DrawCmd::DrawLine {
                        x0,
                        y0: base_y + Twip(16),
                        x1,
                        y1: base_y + Twip(16),
                        stroke_twip: st,
                        rgba_hex: cl.color_hex.clone(),
                    });
                }
                TabLeaderKind::None => {}
            }
        }
    }

    if cl.is_trailing_space {
        return;
    }

    match cl.rev_decoration {
        RevisionDecoration::InsertedUnderline | RevisionDecoration::HyperlinkUnderline => {
            cmds.push(DrawCmd::DrawLine {
                x0: gx,
                y0: base_y + Twip(24),
                x1: gx + cl.advance_twip,
                y1: base_y + Twip(24),
                stroke_twip: Twip(14),
                rgba_hex: cl.color_hex.clone(),
            });
        }
        RevisionDecoration::DeletedStrikethrough => {
            let strike_y = base_y - Twip((cl.size_hps.to_twip().0 * 30) / 100);
            cmds.push(DrawCmd::DrawLine {
                x0: gx,
                y0: strike_y,
                x1: gx + cl.advance_twip,
                y1: strike_y,
                stroke_twip: Twip(14),
                rgba_hex: cl.color_hex.clone(),
            });
        }
        RevisionDecoration::None => {
            if cl.dstrike {
                let sy = base_y - Twip((cl.size_hps.to_twip().0 * 30) / 100);
                cmds.push(DrawCmd::DrawLine {
                    x0: gx,
                    y0: sy - Twip(14),
                    x1: gx + cl.advance_twip,
                    y1: sy - Twip(14),
                    stroke_twip: Twip(10),
                    rgba_hex: cl.color_hex.clone(),
                });
                cmds.push(DrawCmd::DrawLine {
                    x0: gx,
                    y0: sy + Twip(14),
                    x1: gx + cl.advance_twip,
                    y1: sy + Twip(14),
                    stroke_twip: Twip(10),
                    rgba_hex: cl.color_hex.clone(),
                });
            } else if cl.strike {
                let strike_y = base_y - Twip((cl.size_hps.to_twip().0 * 30) / 100);
                cmds.push(DrawCmd::DrawLine {
                    x0: gx,
                    y0: strike_y,
                    x1: gx + cl.advance_twip,
                    y1: strike_y,
                    stroke_twip: Twip(12),
                    rgba_hex: cl.color_hex.clone(),
                });
            }
            if let Some(ustyle) = &cl.underline_style {
                if !(ustyle == "words" && cl.text.trim().is_empty()) && cl.advance_twip.0 > 0 {
                    let ucol = cl
                        .underline_color_hex
                        .clone()
                        .unwrap_or_else(|| cl.color_hex.clone());
                    let uy = base_y + Twip(24);
                    match ustyle.as_str() {
                        "double" => {
                            cmds.push(DrawCmd::DrawLine {
                                x0: gx,
                                y0: uy,
                                x1: gx + cl.advance_twip,
                                y1: uy,
                                stroke_twip: Twip(10),
                                rgba_hex: ucol.clone(),
                            });
                            cmds.push(DrawCmd::DrawLine {
                                x0: gx,
                                y0: uy + Twip(24),
                                x1: gx + cl.advance_twip,
                                y1: uy + Twip(24),
                                stroke_twip: Twip(10),
                                rgba_hex: ucol,
                            });
                        }
                        "thick" => {
                            cmds.push(DrawCmd::DrawLine {
                                x0: gx,
                                y0: uy,
                                x1: gx + cl.advance_twip,
                                y1: uy,
                                stroke_twip: Twip(24),
                                rgba_hex: ucol,
                            });
                        }
                        "dotted" => {
                            cmds.push(DrawCmd::StrokePolyline {
                                points: vec![
                                    PointTwip { x: gx, y: uy },
                                    PointTwip {
                                        x: gx + cl.advance_twip,
                                        y: uy,
                                    },
                                ],
                                closed: false,
                                stroke_twip: Twip(12),
                                dash: DashPatternBits::DOT,
                                rgba_hex: ucol,
                            });
                        }
                        "dash" | "dashed" | "dotDash" | "dotDotDash" => {
                            cmds.push(DrawCmd::StrokePolyline {
                                points: vec![
                                    PointTwip { x: gx, y: uy },
                                    PointTwip {
                                        x: gx + cl.advance_twip,
                                        y: uy,
                                    },
                                ],
                                closed: false,
                                stroke_twip: Twip(12),
                                dash: DashPatternBits::DASH,
                                rgba_hex: ucol,
                            });
                        }
                        "wave" => {
                            let mut pts = Vec::new();
                            let step = 40i32;
                            let mut x = gx.0;
                            let end_x = gx.0 + cl.advance_twip.0;
                            let mut up = true;
                            while x < end_x {
                                let dy = if up { -12 } else { 12 };
                                pts.push(PointTwip {
                                    x: Twip(x),
                                    y: Twip(uy.0 + dy),
                                });
                                x += step;
                                up = !up;
                            }
                            pts.push(PointTwip {
                                x: Twip(end_x),
                                y: uy,
                            });
                            cmds.push(DrawCmd::StrokePolyline {
                                points: pts,
                                closed: false,
                                stroke_twip: Twip(10),
                                dash: DashPatternBits::SOLID,
                                rgba_hex: ucol,
                            });
                        }
                        _ => {
                            cmds.push(DrawCmd::DrawLine {
                                x0: gx,
                                y0: uy,
                                x1: gx + cl.advance_twip,
                                y1: uy,
                                stroke_twip: Twip(12),
                                rgba_hex: ucol,
                            });
                        }
                    }
                }
            }
        }
    }
}

fn emit_line_commands_only(
    page: &mut PageDisplayList,
    origin_x: Twip,
    y_top: Twip,
    line: &LaidOutLine,
) {
    page.commands.reserve(line.prebuilt_cmds.len());
    for cmd in &line.prebuilt_cmds {
        page.commands
            .push(translate_draw_cmd(cmd, origin_x, y_top, true));
    }
}

fn emit_line_to_page(
    page: &mut PageDisplayList,
    block_index: usize,
    line_index: usize,
    origin_x: Twip,
    y_top: Twip,
    line: &Arc<LaidOutLine>,
) {
    emit_line_to_page_tagged(
        page,
        block_index,
        line_index,
        HitContainerTag::BODY,
        origin_x,
        y_top,
        line,
    );
}

fn emit_line_to_page_tagged(
    page: &mut PageDisplayList,
    block_index: usize,
    line_index: usize,
    container: HitContainerTag,
    origin_x: Twip,
    y_top: Twip,
    line: &Arc<LaidOutLine>,
) {
    emit_line_commands_only(page, origin_x, y_top, line);
    page.placed_lines.push(PlacedLineRef {
        block_index,
        line_index,
        container,
        origin_x,
        y_top,
        line: Arc::clone(line),
    });
    for (rx, by, math) in &line.inline_math_boxes {
        let mx = origin_x + *rx;
        let mbase = y_top + *by;
        let mtop = mbase - math.ascent;
        let expr_idx = page.placed_math_boxes.len() as u16;
        page.placed_math_boxes.push(PlacedMathBoxRef {
            block_index,
            math_expr_index: expr_idx,
            origin_x: mx,
            baseline_y: mbase,
            page_bounds: AabbTwip {
                min_x: mx + math.domain_bounds.min_x,
                min_y: mtop + math.domain_bounds.min_y,
                max_x: mx + math.domain_bounds.max_x,
                max_y: mtop + math.domain_bounds.max_y,
            },
            math: Arc::clone(math),
        });
    }
    for (rx, ry, scene, local_tb_lines) in &line.inline_vector_scenes {
        let sx = origin_x + *rx;
        let sy = y_top + *ry;
        page.placed_shapes.push(PlacedVectorShapeRef {
            block_index,
            origin_x: sx,
            origin_y: sy,
            page_bounds: AabbTwip {
                min_x: sx + scene.domain_bounds.min_x,
                min_y: sy + scene.domain_bounds.min_y,
                max_x: sx + scene.domain_bounds.max_x,
                max_y: sy + scene.domain_bounds.max_y,
            },
            scene: Arc::clone(scene),
        });
        for ltl in local_tb_lines {
            page.placed_lines.push(PlacedLineRef {
                block_index,
                line_index: ltl.line_index,
                container: ltl.container,
                origin_x: sx + ltl.origin_x,
                y_top: sy + ltl.y_top,
                line: Arc::clone(&ltl.line),
            });
        }
    }
    for (rx, ry, chart) in &line.inline_charts {
        let cx = origin_x + *rx;
        let cy = y_top + *ry;
        page.placed_charts.push(PlacedChartRef {
            block_index,
            origin_x: cx,
            origin_y: cy,
            page_bounds: AabbTwip::from_xywh(cx, cy, chart.width_twip, chart.height_twip),
            chart: Arc::clone(chart),
        });
    }
}

enum CellBlockItem {
    Line(u16, Arc<LaidOutLine>),
    NestedTable(ShapedTable),
}

#[derive(Clone)]
struct ResolvedCellEdge {
    spec: BorderSpec,
    val_name: String,
    explicit_none: bool,
}

impl ResolvedCellEdge {
    fn none_default() -> Self {
        Self {
            spec: BorderSpec::NONE,
            val_name: "none".to_string(),
            explicit_none: false,
        }
    }
}

struct ShapedMergedCell {
    col_start: usize,
    col_span: usize,
    v_merge: Option<VMergeState>,
    v_align: CellVAlign,
    fill_hex: Option<String>,
    pad_top: Twip,
    pad_bottom: Twip,
    pad_left: Twip,
    top_bdr: ResolvedCellEdge,
    bottom_bdr: ResolvedCellEdge,
    left_bdr: ResolvedCellEdge,
    right_bdr: ResolvedCellEdge,
    items: Vec<CellBlockItem>,
    content_h: Twip,
}

struct ShapedMergedRow {
    is_header: bool,
    cant_split: bool,
    height: Twip,
    cells: Vec<ShapedMergedCell>,
}

struct ShapedTable {
    col_widths: Vec<Twip>,
    col_x_offsets: Vec<Twip>,
    indent_left: Twip,
    rows: Vec<ShapedMergedRow>,
    dirty_mask: FieldDirtyMask,
}

fn resolve_cell_edge_candidate(
    styles: &StyleSheet,
    cell_edge: Option<&ModelBorderEdge>,
    tbl_edge: Option<&ModelBorderEdge>,
) -> ResolvedCellEdge {
    if let Some(ce) = cell_edge {
        if ce.is_none_or_nil() {
            return ResolvedCellEdge {
                spec: BorderSpec {
                    is_explicit_cell: true,
                    style_rank: 0,
                    size_eighth_pt: docx4_units::EighthPt(0),
                    color_rgb: [0, 0, 0],
                },
                val_name: ce.val.clone(),
                explicit_none: true,
            };
        }
        return ResolvedCellEdge {
            spec: styles.model_border_to_spec(ce, true),
            val_name: ce.val.clone(),
            explicit_none: false,
        };
    }
    if let Some(te) = tbl_edge {
        if te.is_none_or_nil() {
            return ResolvedCellEdge {
                spec: BorderSpec::NONE,
                val_name: te.val.clone(),
                explicit_none: true,
            };
        }
        return ResolvedCellEdge {
            spec: styles.model_border_to_spec(te, false),
            val_name: te.val.clone(),
            explicit_none: false,
        };
    }
    ResolvedCellEdge::none_default()
}

fn arbitrate_shared_edge<'a>(
    a: &'a ResolvedCellEdge,
    b: &'a ResolvedCellEdge,
) -> &'a ResolvedCellEdge {
    if a.explicit_none && a.spec.is_explicit_cell && !b.spec.is_explicit_cell {
        return a;
    }
    if b.explicit_none && b.spec.is_explicit_cell && !a.spec.is_explicit_cell {
        return b;
    }
    let winner = resolve_tc_border_conflict(&a.spec, &b.spec);
    if std::ptr::eq(winner, &a.spec) {
        a
    } else {
        b
    }
}

#[allow(clippy::too_many_arguments)]
fn layout_table_with_merges(
    table: &Table,
    styles: &StyleSheet,
    fonts: &dyn FontMetricsProvider,
    avail_width: Twip,
    tbl_pitch: Option<Twip>,
    compat_mode: CompatibilityMode,
    markup_mode: MarkupViewMode,
    visual_assets: VisualAssets<'_>,
    field_ctx: &mut FieldEvalContext,
) -> ShapedTable {
    layout_table_with_merges_depth(
        table,
        styles,
        fonts,
        avail_width,
        tbl_pitch,
        compat_mode,
        markup_mode,
        visual_assets,
        field_ctx,
        0,
    )
}

#[allow(clippy::too_many_arguments)]
fn layout_table_with_merges_depth(
    table: &Table,
    styles: &StyleSheet,
    fonts: &dyn FontMetricsProvider,
    avail_width: Twip,
    tbl_pitch: Option<Twip>,
    compat_mode: CompatibilityMode,
    markup_mode: MarkupViewMode,
    visual_assets: VisualAssets<'_>,
    field_ctx: &mut FieldEvalContext,
    depth: u8,
) -> ShapedTable {
    let tp = table.extract_props();
    let n_cols = crate::pagination_solver::compute_effective_table_grid_cols(table);
    let cell_spacing = crate::pagination_solver::parse_table_cell_spacing_twip(table);
    let tbl_align = crate::table_split_engine::parse_table_horizontal_align(table);

    let col_widths = if table.tbl_grid.len() == n_cols {
        table.tbl_grid.clone()
    } else {
        let mut af_metrics = Vec::new();
        for row in &table.rows {
            let mut c_cur = 0usize;
            for cell in &row.cells {
                let span = (cell.grid_span as usize).max(1);
                let pref = match cell.width_twip {
                    Some(w) if w.0 > 0 => crate::table_autofit::CellWidthPreference::FixedDxa(w),
                    _ => crate::table_autofit::CellWidthPreference::Auto,
                };
                let mut max_line = 240i32;
                let mut min_word = 120i32;
                for cb in &cell.blocks {
                    if let Block::Paragraph(cp) = cb {
                        let txt = cp.plain_text();
                        let approx_w = (txt.chars().count() as i32) * 110;
                        max_line = max_line.max(approx_w);
                        for w_tok in txt.split_whitespace() {
                            min_word = min_word.max((w_tok.chars().count() as i32) * 110);
                        }
                    }
                }
                af_metrics.push(crate::table_autofit::AutoFitCellMetric {
                    col_start: c_cur,
                    grid_span: span,
                    pref,
                    min_word_twip: Twip(min_word),
                    max_line_twip: Twip(max_line),
                    h_padding_twip: Twip(216),
                });
                c_cur += span;
            }
        }
        let solved = crate::table_autofit::solve_table_autofit_widths(
            n_cols,
            &table.tbl_grid,
            &af_metrics,
            avail_width,
            tp.layout_fixed,
        );
        if solved.len() == n_cols {
            solved
        } else {
            vec![Twip(avail_width.0 / (n_cols as i32)); n_cols]
        }
    };

    let col_x_offsets = crate::bidi_layout::compute_visual_table_column_x_offsets(
        &col_widths,
        Twip::ZERO,
        tp.bidi_visual,
    );

    let def_top = tp.cell_margins.top.unwrap_or(Twip(72));
    let def_bottom = tp.cell_margins.bottom.unwrap_or(Twip(72));
    let def_left = tp.cell_margins.left.unwrap_or(Twip(108));
    let def_right = tp.cell_margins.right.unwrap_or(Twip(108));

    let n_rows = table.rows.len();
    let mut dirty = FieldDirtyMask::empty();
    let mut rows_out = Vec::with_capacity(n_rows);

    for (r_idx, row) in table.rows.iter().enumerate() {
        let row_props = crate::pagination_solver::parse_row_layout_props(row);
        let mut max_h = Twip(240);
        let mut cells_out = Vec::with_capacity(row.cells.len());
        let mut col_cursor = row_props.grid_before;

        for cell in &row.cells {
            let cp_props = cell.extract_props();
            let pad_top = cp_props.margins.top.unwrap_or(def_top);
            let pad_bottom = cp_props.margins.bottom.unwrap_or(def_bottom);
            let pad_left = cp_props.margins.left.unwrap_or(def_left);
            let pad_right = cp_props.margins.right.unwrap_or(def_right);

            let span = (cell.grid_span as usize).max(1);
            let span_w: i32 = col_widths
                .iter()
                .skip(col_cursor)
                .take(span)
                .map(|w| w.0)
                .sum();
            let inner_w = Twip((span_w - pad_left.0 - pad_right.0).max(160));
            let mut items_in_cell = Vec::new();
            let mut text_h = 0i32;

            if cell.v_merge != Some(VMergeState::Continue) {
                let mut prev_cell_after = Twip::ZERO;
                let mut prev_cell_ctx = false;
                let mut prev_cell_sid: Option<String> = None;
                for (cb_idx, cb) in cell.blocks.iter().enumerate() {
                    match cb {
                        Block::Paragraph(cp) => {
                            let pl = layout_paragraph_full(
                                cp,
                                styles,
                                fonts,
                                inner_w,
                                tbl_pitch,
                                compat_mode,
                                markup_mode,
                                None,
                                visual_assets,
                                field_ctx,
                            );
                            if cb_idx > 0 {
                                let gap = crate::table_split_engine::compute_cell_paragraph_gap(
                                    prev_cell_after,
                                    pl.space_before,
                                    prev_cell_ctx,
                                    prev_cell_sid.is_some() && prev_cell_sid == pl.style_id,
                                );
                                text_h += gap.0;
                            }
                            prev_cell_after = pl.space_after;
                            prev_cell_ctx = pl.p_style.contextual_spacing;
                            prev_cell_sid = pl.style_id.clone();
                            dirty = dirty.union(pl.field_dirty_mask);
                            for l in pl.lines {
                                text_h += l.height_twip.0;
                                items_in_cell.push(CellBlockItem::Line(cb_idx as u16, l));
                            }
                        }
                        Block::Table(nested_t) if depth < 6 => {
                            let nt = layout_table_with_merges_depth(
                                nested_t,
                                styles,
                                fonts,
                                inner_w,
                                tbl_pitch,
                                compat_mode,
                                markup_mode,
                                visual_assets,
                                field_ctx,
                                depth + 1,
                            );
                            dirty = dirty.union(nt.dirty_mask);
                            let nh: i32 = nt.rows.iter().map(|nr| nr.height.0).sum();
                            text_h += nh;
                            items_in_cell.push(CellBlockItem::NestedTable(nt));
                        }
                        _ => {}
                    }
                }
            }

            let tbl_top = if r_idx == 0 {
                tp.borders.top.as_ref()
            } else {
                tp.borders.inside_h.as_ref()
            };
            let tbl_bottom = if r_idx + 1 == n_rows {
                tp.borders.bottom.as_ref()
            } else {
                tp.borders.inside_h.as_ref()
            };
            let tbl_left = if col_cursor == 0 {
                tp.borders.left.as_ref()
            } else {
                tp.borders.inside_v.as_ref()
            };
            let tbl_right = if col_cursor + span >= n_cols {
                tp.borders.right.as_ref()
            } else {
                tp.borders.inside_v.as_ref()
            };

            let top_bdr =
                resolve_cell_edge_candidate(styles, cp_props.borders.top.as_ref(), tbl_top);
            let bottom_bdr =
                resolve_cell_edge_candidate(styles, cp_props.borders.bottom.as_ref(), tbl_bottom);
            let left_bdr =
                resolve_cell_edge_candidate(styles, cp_props.borders.left.as_ref(), tbl_left);
            let right_bdr =
                resolve_cell_edge_candidate(styles, cp_props.borders.right.as_ref(), tbl_right);

            let total_cell_h = text_h + pad_top.0 + pad_bottom.0 + cell_spacing.0 * 2;
            if cell.v_merge.is_none() && total_cell_h > max_h.0 {
                max_h = Twip(total_cell_h);
            }
            cells_out.push(ShapedMergedCell {
                col_start: col_cursor,
                col_span: span,
                v_merge: cell.v_merge,
                v_align: cell.v_align,
                fill_hex: cell.shading_fill_hex.clone(),
                pad_top,
                pad_bottom,
                pad_left,
                top_bdr,
                bottom_bdr,
                left_bdr,
                right_bdr,
                items: items_in_cell,
                content_h: Twip(text_h),
            });
            col_cursor += span;
        }

        let resolved_row_h = crate::pagination_solver::resolve_row_height_twip(max_h, &row_props);
        rows_out.push(ShapedMergedRow {
            is_header: row_props.is_header,
            cant_split: row_props.cant_split,
            height: resolved_row_h,
            cells: cells_out,
        });
    }

    let mut row_heights_raw: Vec<i32> = rows_out.iter().map(|r| r.height.0).collect();
    for r_idx in 0..rows_out.len() {
        for c_idx in 0..rows_out[r_idx].cells.len() {
            let cell = &rows_out[r_idx].cells[c_idx];
            if cell.v_merge == Some(VMergeState::Restart) {
                let req_h = cell.content_h.0 + cell.pad_top.0 + cell.pad_bottom.0;
                let mut end_r = r_idx;
                while end_r + 1 < rows_out.len() {
                    let cont = rows_out[end_r + 1].cells.iter().any(|nc| {
                        nc.col_start == cell.col_start && nc.v_merge == Some(VMergeState::Continue)
                    });
                    if cont {
                        end_r += 1;
                    } else {
                        break;
                    }
                }
                crate::table_border_grid_solver::distribute_vmerge_heights(
                    &mut row_heights_raw,
                    r_idx,
                    end_r,
                    req_h,
                );
            }
        }
    }
    for (r_idx, h_val) in row_heights_raw.into_iter().enumerate() {
        rows_out[r_idx].height = Twip(h_val);
    }

    let total_tbl_w = Twip(col_widths.iter().map(|w| w.0).sum());
    let eff_indent = crate::table_split_engine::compute_table_origin_offset(
        tbl_align,
        tp.indent_left,
        total_tbl_w,
        avail_width,
    );

    ShapedTable {
        col_widths,
        col_x_offsets,
        indent_left: eff_indent,
        rows: rows_out,
        dirty_mask: dirty,
    }
}

fn emit_merged_table_row(
    page: &mut PageDisplayList,
    block_index: usize,
    origin_x: Twip,
    y_top: Twip,
    tbl: &ShapedTable,
    r_idx: usize,
) {
    let base_x = origin_x + tbl.indent_left;
    let row = &tbl.rows[r_idx];
    for (cell_pos, cell) in row.cells.iter().enumerate() {
        if cell.v_merge == Some(VMergeState::Continue) {
            continue;
        }
        let cw: i32 = tbl
            .col_widths
            .iter()
            .skip(cell.col_start)
            .take(cell.col_span)
            .map(|w| w.0)
            .sum();
        let cx_off = if cell.col_start < tbl.col_x_offsets.len() {
            let first_x = tbl.col_x_offsets[cell.col_start].0;
            let last_col = (cell.col_start + cell.col_span - 1).min(tbl.col_x_offsets.len() - 1);
            first_x.min(tbl.col_x_offsets[last_col].0)
        } else {
            tbl.col_widths
                .iter()
                .take(cell.col_start)
                .map(|w| w.0)
                .sum()
        };
        let cell_x = base_x + Twip(cx_off);

        let mut merged_h = row.height.0;
        let mut end_r = r_idx;
        if cell.v_merge == Some(VMergeState::Restart) {
            let mut next_r = r_idx + 1;
            while next_r < tbl.rows.len() {
                let nr = &tbl.rows[next_r];
                let continues = nr.cells.iter().any(|nc| {
                    nc.col_start == cell.col_start && nc.v_merge == Some(VMergeState::Continue)
                });
                if continues {
                    merged_h += nr.height.0;
                    end_r = next_r;
                    next_r += 1;
                } else {
                    break;
                }
            }
        }

        if let Some(fill_hex) = &cell.fill_hex {
            page.commands.push(DrawCmd::FillRect {
                x: cell_x,
                y: y_top,
                w: Twip(cw),
                h: Twip(merged_h),
                rgba_hex: fill_hex.clone(),
            });
        }

        let top_win = if r_idx > 0 {
            if let Some(above) = tbl.rows[r_idx - 1]
                .cells
                .iter()
                .find(|ac| ac.col_start == cell.col_start)
            {
                arbitrate_shared_edge(&above.bottom_bdr, &cell.top_bdr)
            } else {
                &cell.top_bdr
            }
        } else {
            &cell.top_bdr
        };

        let bottom_src = if end_r > r_idx {
            tbl.rows[end_r]
                .cells
                .iter()
                .find(|ec| ec.col_start == cell.col_start)
                .map(|ec| &ec.bottom_bdr)
                .unwrap_or(&cell.bottom_bdr)
        } else {
            &cell.bottom_bdr
        };
        let bottom_win = if end_r + 1 < tbl.rows.len() {
            if let Some(below) = tbl.rows[end_r + 1]
                .cells
                .iter()
                .find(|bc| bc.col_start == cell.col_start)
            {
                arbitrate_shared_edge(bottom_src, &below.top_bdr)
            } else {
                bottom_src
            }
        } else {
            bottom_src
        };

        let left_win = if cell_pos > 0 {
            arbitrate_shared_edge(&row.cells[cell_pos - 1].right_bdr, &cell.left_bdr)
        } else {
            &cell.left_bdr
        };
        let right_win = if cell_pos + 1 < row.cells.len() {
            arbitrate_shared_edge(&cell.right_bdr, &row.cells[cell_pos + 1].left_bdr)
        } else {
            &cell.right_bdr
        };

        let x0 = cell_x;
        let x1 = cell_x + Twip(cw);
        let y0 = y_top;
        let y1 = y_top + Twip(merged_h);
        emit_resolved_border_segment(
            &mut page.commands,
            &top_win.spec,
            &top_win.val_name,
            x0,
            y0,
            x1,
            y0,
        );
        if end_r + 1 == tbl.rows.len() {
            emit_resolved_border_segment(
                &mut page.commands,
                &bottom_win.spec,
                &bottom_win.val_name,
                x0,
                y1,
                x1,
                y1,
            );
        }
        emit_resolved_border_segment(
            &mut page.commands,
            &left_win.spec,
            &left_win.val_name,
            x0,
            y0,
            x0,
            y1,
        );
        if cell_pos + 1 == row.cells.len() {
            emit_resolved_border_segment(
                &mut page.commands,
                &right_win.spec,
                &right_win.val_name,
                x1,
                y0,
                x1,
                y1,
            );
        }

        let avail_inner_h = (merged_h - cell.pad_top.0 - cell.pad_bottom.0).max(0);
        let extra_y = match cell.v_align {
            CellVAlign::Top => 0,
            CellVAlign::Center => ((avail_inner_h - cell.content_h.0).max(0)) / 2,
            CellVAlign::Bottom => (avail_inner_h - cell.content_h.0).max(0),
        };

        let mut cy = y_top + cell.pad_top + Twip(extra_y);
        let mut line_counter = 0usize;
        for item in &cell.items {
            match item {
                CellBlockItem::Line(cb_idx, line) => {
                    let tag =
                        HitContainerTag::table_cell(r_idx as u16, cell.col_start as u8, *cb_idx);
                    emit_line_to_page_tagged(
                        page,
                        block_index,
                        line_counter,
                        tag,
                        cell_x + cell.pad_left,
                        cy,
                        line,
                    );
                    cy += line.height_twip;
                    line_counter += 1;
                }
                CellBlockItem::NestedTable(nt) => {
                    for nr_i in 0..nt.rows.len() {
                        emit_merged_table_row(
                            page,
                            block_index,
                            cell_x + cell.pad_left,
                            cy,
                            nt,
                            nr_i,
                        );
                        cy += nt.rows[nr_i].height;
                    }
                }
            }
        }
    }
}

/// 64-band `u64` occupancy bitboard + CSR directory accelerating 2D pixel/Twip hit-testing.
/// Uses single-cycle `leading_zeros` (`LZCNT`) and `trailing_zeros` (`TZCNT`) to jump across empty
/// vertical bands in `O(1)` and binary search (`partition_point`) over monotonic cluster midpoints.
#[derive(Debug, Clone)]
pub struct PageHitIndex {
    pub page_height_twip: i32,
    pub occupied_bands_mask: u64,
    band_offsets: [u32; 65],
    band_entries: Vec<u32>,
    pub math_bands_mask: u64,
    math_band_offsets: [u32; 65],
    math_band_entries: Vec<u32>,
    pub shape_bands_mask: u64,
    shape_band_offsets: [u32; 65],
    shape_band_entries: Vec<u32>,
    pub chart_bands_mask: u64,
    chart_band_offsets: [u32; 65],
    chart_band_entries: Vec<u32>,
}

fn build_64band_csr<F>(count: usize, page_h: i32, mut y_range_of: F) -> (u64, [u32; 65], Vec<u32>)
where
    F: FnMut(usize) -> (i32, i32),
{
    let mut counts = [0u32; 64];
    let mut mask = 0u64;
    for i in 0..count {
        let (raw_y0, raw_y1) = y_range_of(i);
        let y0 = raw_y0.clamp(0, page_h - 1);
        let y1 = raw_y1.clamp(y0, page_h - 1);
        let b0 = (((y0 as i64) * 64) / (page_h as i64)).clamp(0, 63) as usize;
        let b1 = (((y1 as i64) * 64) / (page_h as i64)).clamp(b0 as i64, 63) as usize;
        for (offset, slot) in counts[b0..=b1].iter_mut().enumerate() {
            *slot += 1;
            mask |= 1u64 << (b0 + offset);
        }
    }
    let mut offsets = [0u32; 65];
    for b in 0..64 {
        offsets[b + 1] = offsets[b] + counts[b];
    }
    let mut entries = vec![0u32; offsets[64] as usize];
    let mut cursors = [0u32; 64];
    cursors.copy_from_slice(&offsets[..64]);
    for i in 0..count {
        let (raw_y0, raw_y1) = y_range_of(i);
        let y0 = raw_y0.clamp(0, page_h - 1);
        let y1 = raw_y1.clamp(y0, page_h - 1);
        let b0 = (((y0 as i64) * 64) / (page_h as i64)).clamp(0, 63) as usize;
        let b1 = (((y1 as i64) * 64) / (page_h as i64)).clamp(b0 as i64, 63) as usize;
        for cursor in &mut cursors[b0..=b1] {
            let pos = *cursor as usize;
            entries[pos] = i as u32;
            *cursor += 1;
        }
    }
    (mask, offsets, entries)
}

impl PageHitIndex {
    pub fn build(page: &PageDisplayList) -> Self {
        let page_h = page.height_twip.0.max(1);
        let (occupied_bands_mask, band_offsets, band_entries) =
            build_64band_csr(page.placed_lines.len(), page_h, |i| {
                let pl = &page.placed_lines[i];
                (pl.y_top.0, pl.y_top.0 + pl.line.height_twip.0.max(1) - 1)
            });
        let (math_bands_mask, math_band_offsets, math_band_entries) =
            build_64band_csr(page.placed_math_boxes.len(), page_h, |i| {
                let mb = &page.placed_math_boxes[i];
                (mb.page_bounds.min_y.0 - 30, mb.page_bounds.max_y.0 + 30)
            });
        let (shape_bands_mask, shape_band_offsets, shape_band_entries) =
            build_64band_csr(page.placed_shapes.len(), page_h, |i| {
                let sh = &page.placed_shapes[i];
                (sh.page_bounds.min_y.0 - 60, sh.page_bounds.max_y.0 + 60)
            });
        let (chart_bands_mask, chart_band_offsets, chart_band_entries) =
            build_64band_csr(page.placed_charts.len(), page_h, |i| {
                let ch = &page.placed_charts[i];
                (ch.page_bounds.min_y.0 - 30, ch.page_bounds.max_y.0 + 30)
            });

        Self {
            page_height_twip: page_h,
            occupied_bands_mask,
            band_offsets,
            band_entries,
            math_bands_mask,
            math_band_offsets,
            math_band_entries,
            shape_bands_mask,
            shape_band_offsets,
            shape_band_entries,
            chart_bands_mask,
            chart_band_offsets,
            chart_band_entries,
        }
    }

    #[inline]
    pub fn hit_test_pixel(
        &self,
        page: &PageDisplayList,
        px_x: f64,
        px_y: f64,
        dpi: u32,
    ) -> Option<LayoutCaretHit> {
        let scale = 1440.0 / (dpi.max(1) as f64);
        let x_twip = Twip((px_x * scale).round() as i32);
        let y_twip = Twip((px_y * scale).round() as i32);
        self.hit_test_twip(page, x_twip, y_twip)
    }

    #[inline]
    pub fn hit_test_shape_pixel(
        &self,
        page: &PageDisplayList,
        px_x: f64,
        px_y: f64,
        dpi: u32,
    ) -> Option<PlacedShapeHit> {
        let scale = 1440.0 / (dpi.max(1) as f64);
        let x_twip = Twip((px_x * scale).round() as i32);
        let y_twip = Twip((px_y * scale).round() as i32);
        self.hit_test_shape_twip(page, x_twip, y_twip)
    }

    pub fn hit_test_shape_twip(
        &self,
        page: &PageDisplayList,
        x_twip: Twip,
        y_twip: Twip,
    ) -> Option<PlacedShapeHit> {
        if self.shape_bands_mask == 0 || page.placed_shapes.is_empty() {
            return None;
        }
        let page_h = self.page_height_twip.max(1);
        let target_b =
            (((y_twip.0.clamp(0, page_h - 1) as i64) * 64) / (page_h as i64)).clamp(0, 63) as usize;
        if (self.shape_bands_mask & (1u64 << target_b)) == 0 {
            return None;
        }
        let start = self.shape_band_offsets[target_b] as usize;
        let end = self.shape_band_offsets[target_b + 1] as usize;
        for &sh_idx in self.shape_band_entries[start..end].iter().rev() {
            let ps = &page.placed_shapes[sh_idx as usize];
            if !ps.page_bounds.inflate(Twip(60)).contains(PointTwip {
                x: x_twip,
                y: y_twip,
            }) {
                continue;
            }
            let local_pt = PointTwip {
                x: x_twip - ps.origin_x,
                y: y_twip - ps.origin_y,
            };
            if let Some(hit) = ps.scene.hit_test_local(local_pt) {
                return Some(PlacedShapeHit {
                    block_index: ps.block_index,
                    shape_id: hit.shape_id,
                    shape_name: hit.shape_name,
                    group_depth: hit.group_depth,
                    in_textbox_area: hit.in_textbox_area,
                    distance_twip: hit.distance_twip,
                });
            }
        }
        None
    }

    #[inline]
    pub fn hit_test_chart_pixel(
        &self,
        page: &PageDisplayList,
        px_x: f64,
        px_y: f64,
        dpi: u32,
    ) -> Option<PlacedChartHit> {
        let scale = 1440.0 / (dpi.max(1) as f64);
        let x_twip = Twip((px_x * scale).round() as i32);
        let y_twip = Twip((px_y * scale).round() as i32);
        self.hit_test_chart_twip(page, x_twip, y_twip)
    }

    pub fn hit_test_chart_twip(
        &self,
        page: &PageDisplayList,
        x_twip: Twip,
        y_twip: Twip,
    ) -> Option<PlacedChartHit> {
        if self.chart_bands_mask == 0 || page.placed_charts.is_empty() {
            return None;
        }
        let page_h = self.page_height_twip.max(1);
        let target_b =
            (((y_twip.0.clamp(0, page_h - 1) as i64) * 64) / (page_h as i64)).clamp(0, 63) as usize;
        if (self.chart_bands_mask & (1u64 << target_b)) == 0 {
            return None;
        }
        let start = self.chart_band_offsets[target_b] as usize;
        let end = self.chart_band_offsets[target_b + 1] as usize;
        for &ch_idx in self.chart_band_entries[start..end].iter().rev() {
            let pc = &page.placed_charts[ch_idx as usize];
            if !pc.page_bounds.inflate(Twip(36)).contains(PointTwip {
                x: x_twip,
                y: y_twip,
            }) {
                continue;
            }
            let local_pt = PointTwip {
                x: x_twip - pc.origin_x,
                y: y_twip - pc.origin_y,
            };
            if let Some(hit) = pc.chart.hit_test_local(local_pt) {
                return Some(PlacedChartHit {
                    block_index: pc.block_index,
                    series_index: hit.series_index,
                    point_index: hit.point_index,
                    series_name: hit.series_name,
                    label: hit.label,
                    x_value: hit.x_value,
                    y_value: hit.y_value,
                    page_bounds: AabbTwip {
                        min_x: pc.origin_x + hit.bounds.min_x,
                        min_y: pc.origin_y + hit.bounds.min_y,
                        max_x: pc.origin_x + hit.bounds.max_x,
                        max_y: pc.origin_y + hit.bounds.max_y,
                    },
                });
            }
        }
        None
    }

    pub fn hit_test_twip(
        &self,
        page: &PageDisplayList,
        x_twip: Twip,
        y_twip: Twip,
    ) -> Option<LayoutCaretHit> {
        let page_h = self.page_height_twip.max(1);
        let target_b =
            (((y_twip.0.clamp(0, page_h - 1) as i64) * 64) / (page_h as i64)).clamp(0, 63) as u32;

        if (self.math_bands_mask & (1u64 << target_b)) != 0 {
            let start = self.math_band_offsets[target_b as usize] as usize;
            let end = self.math_band_offsets[(target_b as usize) + 1] as usize;
            let probe_pt = PointTwip {
                x: x_twip,
                y: y_twip,
            };
            for &mb_idx in self.math_band_entries[start..end].iter().rev() {
                let mb = &page.placed_math_boxes[mb_idx as usize];
                if !mb.page_bounds.inflate(Twip(24)).contains(probe_pt) {
                    continue;
                }
                let mtop = mb.top_y();
                let local_pt = PointTwip {
                    x: x_twip - mb.origin_x,
                    y: y_twip - mtop,
                };
                if let Some(sub) = mb.math.hit_test_local_fast(local_pt) {
                    return Some(LayoutCaretHit {
                        block_index: mb.block_index,
                        line_index: mb.math_expr_index as usize,
                        container: HitContainerTag::omath_atom(
                            mb.math_expr_index,
                            sub.atom_id,
                            sub.role,
                        ),
                        utf8_offset: sub.utf8_offset,
                        affinity: CaretAffinity::Downstream,
                        caret_x_twip: mb.origin_x + sub.caret_local_x,
                        line_y_top_twip: mtop + sub.atom_bounds.min_y,
                        line_height_twip: sub.atom_bounds.height().max(Twip(120)),
                    });
                }
            }
        }

        if self.occupied_bands_mask == 0 || page.placed_lines.is_empty() {
            return None;
        }
        let mask = self.occupied_bands_mask;

        let mut cand_bands = [0u8; 3];
        let mut n_cands = 0usize;

        if (mask & (1u64 << target_b)) != 0 {
            cand_bands[n_cands] = target_b as u8;
            n_cands += 1;
        }
        let below_mask = if target_b > 0 {
            mask & ((1u64 << target_b) - 1)
        } else {
            0
        };
        if below_mask != 0 {
            let prev_b = (63 - below_mask.leading_zeros()) as u8;
            cand_bands[n_cands] = prev_b;
            n_cands += 1;
        }
        let above_mask = if target_b < 63 {
            mask & (!0u64 << (target_b + 1))
        } else {
            0
        };
        if above_mask != 0 {
            let next_b = above_mask.trailing_zeros() as u8;
            cand_bands[n_cands] = next_b;
            n_cands += 1;
        }

        let mut best_line: Option<&PlacedLineRef> = None;
        let mut best_score = (i32::MAX, i32::MAX, i32::MAX, usize::MAX);

        for &b in &cand_bands[..n_cands] {
            let start = self.band_offsets[b as usize] as usize;
            let end = self.band_offsets[(b as usize) + 1] as usize;
            for &pl_idx in &self.band_entries[start..end] {
                let idx = pl_idx as usize;
                let pl = &page.placed_lines[idx];
                let (yd, xd) = line_2d_distance(pl, x_twip, y_twip);
                let score = (yd, xd, pl.container.layer_priority(), idx);
                if score < best_score {
                    best_score = score;
                    best_line = Some(pl);
                }
            }
        }

        best_line.map(|pl| binary_search_cluster_on_line(pl, x_twip))
    }
}

/// Multi-page viewport hit-test accelerator pairing `FenwickIndex` `O(log P)` vertical page
/// lookup with per-page 64-band `u64` bitboard `PageHitIndex` tables.
#[derive(Debug, Clone)]
pub struct ViewportHitIndex {
    pub page_y_fenwick: FenwickIndex,
    pub page_indices: Vec<PageHitIndex>,
}

impl ViewportHitIndex {
    pub fn build(pages: &[PageDisplayList], page_y_fenwick: FenwickIndex) -> Self {
        let page_indices = pages.iter().map(PageHitIndex::build).collect();
        Self {
            page_y_fenwick,
            page_indices,
        }
    }

    pub fn hit_test_viewport_pixel(
        &self,
        pages: &[PageDisplayList],
        px_x: f64,
        viewport_scroll_px_y: f64,
        dpi: u32,
    ) -> Option<(usize, LayoutCaretHit)> {
        if pages.is_empty() {
            return None;
        }
        let scale = 1440.0 / (dpi.max(1) as f64);
        let global_y_twip = (viewport_scroll_px_y * scale).round() as i64;
        let (p_idx, page_top_twip) = self.page_y_fenwick.find_bucket(global_y_twip.max(0));
        let clamped_p = p_idx.min(pages.len() - 1);
        let local_y = Twip((global_y_twip - page_top_twip) as i32);
        let local_x = Twip((px_x * scale).round() as i32);
        let hit =
            self.page_indices[clamped_p].hit_test_twip(&pages[clamped_p], local_x, local_y)?;
        Some((clamped_p, hit))
    }
}

#[inline]
fn line_2d_distance(pl: &PlacedLineRef, x_twip: Twip, y_twip: Twip) -> (i32, i32) {
    let top = pl.y_top.0;
    let bot = top + pl.line.height_twip.0;
    let y_dist = if y_twip.0 < top {
        top - y_twip.0
    } else if y_twip.0 > bot {
        y_twip.0 - bot
    } else {
        0
    };
    let left = pl.origin_x.0 + pl.line.x_twip.0;
    let right = left + pl.line.width_twip.0;
    let x_dist = if x_twip.0 < left {
        left - x_twip.0
    } else if x_twip.0 > right {
        x_twip.0 - right
    } else {
        0
    };
    (y_dist, x_dist)
}

#[inline]
fn binary_search_cluster_on_line(best: &PlacedLineRef, x_twip: Twip) -> LayoutCaretHit {
    let line_left = best.origin_x.0 + best.line.x_twip.0;
    let rel_x = x_twip.0 - line_left;
    let clusters = &best.line.clusters;
    if clusters.is_empty() || rel_x <= 0 {
        return LayoutCaretHit {
            block_index: best.block_index,
            line_index: best.line_index,
            container: best.container,
            utf8_offset: best.line.utf8_start,
            affinity: CaretAffinity::Downstream,
            caret_x_twip: Twip(line_left),
            line_y_top_twip: best.y_top,
            line_height_twip: best.line.height_twip,
        };
    }

    let idx = clusters.partition_point(|cl| (cl.x_twip.0 + cl.advance_twip.0 / 2) <= rel_x);
    if idx < clusters.len() {
        let cl = &clusters[idx];
        LayoutCaretHit {
            block_index: best.block_index,
            line_index: best.line_index,
            container: best.container,
            utf8_offset: cl.utf8_start,
            affinity: CaretAffinity::Downstream,
            caret_x_twip: Twip(line_left + cl.x_twip.0),
            line_y_top_twip: best.y_top,
            line_height_twip: best.line.height_twip,
        }
    } else {
        let end_x = clusters
            .iter()
            .rev()
            .find(|c| !c.is_trailing_space)
            .map(|c| line_left + c.x_twip.0 + c.advance_twip.0)
            .unwrap_or(line_left);
        LayoutCaretHit {
            block_index: best.block_index,
            line_index: best.line_index,
            container: best.container,
            utf8_offset: best.line.utf8_end,
            affinity: CaretAffinity::Upstream,
            caret_x_twip: Twip(end_x),
            line_y_top_twip: best.y_top,
            line_height_twip: best.line.height_twip,
        }
    }
}

/// Unindexed `O(L + C)` linear baseline kept for differential correctness & benchmark comparison.
pub fn hit_test_page_linear_baseline(
    page: &PageDisplayList,
    x_twip: Twip,
    y_twip: Twip,
) -> Option<LayoutCaretHit> {
    let probe_pt = PointTwip {
        x: x_twip,
        y: y_twip,
    };
    for mb in page.placed_math_boxes.iter().rev() {
        if mb.page_bounds.inflate(Twip(24)).contains(probe_pt) {
            let mtop = mb.top_y();
            let local_pt = PointTwip {
                x: x_twip - mb.origin_x,
                y: y_twip - mtop,
            };
            if let Some(sub) = mb.math.hit_test_local_fast(local_pt) {
                return Some(LayoutCaretHit {
                    block_index: mb.block_index,
                    line_index: mb.math_expr_index as usize,
                    container: HitContainerTag::omath_atom(
                        mb.math_expr_index,
                        sub.atom_id,
                        sub.role,
                    ),
                    utf8_offset: sub.utf8_offset,
                    affinity: CaretAffinity::Downstream,
                    caret_x_twip: mb.origin_x + sub.caret_local_x,
                    line_y_top_twip: mtop + sub.atom_bounds.min_y,
                    line_height_twip: sub.atom_bounds.height().max(Twip(120)),
                });
            }
        }
    }
    if page.placed_lines.is_empty() {
        return None;
    }
    let mut best = &page.placed_lines[0];
    let mut best_score = (i32::MAX, i32::MAX, i32::MAX, usize::MAX);
    for (idx, pl) in page.placed_lines.iter().enumerate() {
        let (yd, xd) = line_2d_distance(pl, x_twip, y_twip);
        let score = (yd, xd, pl.container.layer_priority(), idx);
        if score < best_score {
            best_score = score;
            best = pl;
        }
    }
    let line_left = best.origin_x.0 + best.line.x_twip.0;
    let rel_x = x_twip.0 - line_left;
    if best.line.clusters.is_empty() || rel_x <= 0 {
        return Some(LayoutCaretHit {
            block_index: best.block_index,
            line_index: best.line_index,
            container: best.container,
            utf8_offset: best.line.utf8_start,
            affinity: CaretAffinity::Downstream,
            caret_x_twip: Twip(line_left),
            line_y_top_twip: best.y_top,
            line_height_twip: best.line.height_twip,
        });
    }
    for cl in &best.line.clusters {
        let mid = cl.x_twip.0 + cl.advance_twip.0 / 2;
        if rel_x < mid {
            return Some(LayoutCaretHit {
                block_index: best.block_index,
                line_index: best.line_index,
                container: best.container,
                utf8_offset: cl.utf8_start,
                affinity: CaretAffinity::Downstream,
                caret_x_twip: Twip(line_left + cl.x_twip.0),
                line_y_top_twip: best.y_top,
                line_height_twip: best.line.height_twip,
            });
        }
    }
    let end_x = best
        .line
        .clusters
        .iter()
        .rev()
        .find(|c| !c.is_trailing_space)
        .map(|c| line_left + c.x_twip.0 + c.advance_twip.0)
        .unwrap_or(line_left);
    Some(LayoutCaretHit {
        block_index: best.block_index,
        line_index: best.line_index,
        container: best.container,
        utf8_offset: best.line.utf8_end,
        affinity: CaretAffinity::Upstream,
        caret_x_twip: Twip(end_x),
        line_y_top_twip: best.y_top,
        line_height_twip: best.line.height_twip,
    })
}

pub fn hit_test_page(page: &PageDisplayList, x_twip: Twip, y_twip: Twip) -> Option<LayoutCaretHit> {
    PageHitIndex::build(page).hit_test_twip(page, x_twip, y_twip)
}

pub fn selection_visual_rects(
    pages: &[PageDisplayList],
    start_block: usize,
    start_utf8: usize,
    end_block: usize,
    end_utf8: usize,
) -> Vec<SelectionHighlightRect> {
    let ((sb, so), (eb, eo)) = if (start_block, start_utf8) <= (end_block, end_utf8) {
        ((start_block, start_utf8), (end_block, end_utf8))
    } else {
        ((end_block, end_utf8), (start_block, start_utf8))
    };
    if (sb, so) == (eb, eo) {
        return Vec::new();
    }
    let mut rects = Vec::new();
    for page in pages {
        for pl in &page.placed_lines {
            if pl.container.is_table_cell() || pl.block_index < sb || pl.block_index > eb {
                continue;
            }
            let seg_start = if pl.block_index == sb {
                so.max(pl.line.utf8_start)
            } else {
                pl.line.utf8_start
            };
            let seg_end = if pl.block_index == eb {
                eo.min(pl.line.utf8_end)
            } else {
                pl.line.utf8_end
            };
            if seg_start >= seg_end
                && !(pl.line.clusters.is_empty() && pl.block_index > sb && pl.block_index < eb)
            {
                continue;
            }
            let line_left = pl.origin_x.0 + pl.line.x_twip.0;
            let mut min_x = i32::MAX;
            let mut max_x = i32::MIN;
            for cl in &pl.line.clusters {
                if cl.utf8_end > seg_start && cl.utf8_start < seg_end {
                    min_x = min_x.min(line_left + cl.x_twip.0);
                    max_x = max_x.max(line_left + cl.x_twip.0 + cl.advance_twip.0);
                }
            }
            if min_x <= max_x {
                rects.push(SelectionHighlightRect {
                    page_index: page.page_index,
                    x_twip: Twip(min_x),
                    y_top_twip: pl.y_top,
                    width_twip: Twip((max_x - min_x).max(40)),
                    height_twip: pl.line.height_twip,
                });
            } else if pl.line.clusters.is_empty() {
                rects.push(SelectionHighlightRect {
                    page_index: page.page_index,
                    x_twip: Twip(line_left),
                    y_top_twip: pl.y_top,
                    width_twip: Twip(120),
                    height_twip: pl.line.height_twip,
                });
            }
        }
    }
    rects
}

pub fn caret_visual_rect(
    pages: &[PageDisplayList],
    block_index: usize,
    utf8_offset: usize,
    affinity: CaretAffinity,
) -> Option<CaretVisualRect> {
    for page in pages {
        for pl in &page.placed_lines {
            if pl.block_index != block_index {
                continue;
            }
            let at_end = utf8_offset == pl.line.utf8_end;
            let inside = utf8_offset >= pl.line.utf8_start && utf8_offset < pl.line.utf8_end;
            if inside || (at_end && affinity == CaretAffinity::Upstream) {
                let line_left = pl.origin_x + pl.line.x_twip;
                let mut cx = line_left;
                for cl in &pl.line.clusters {
                    if cl.utf8_end <= utf8_offset && !cl.is_trailing_space {
                        cx = line_left + cl.x_twip + cl.advance_twip;
                    }
                }
                return Some(CaretVisualRect {
                    page_index: page.page_index,
                    x_twip: cx,
                    y_top_twip: pl.y_top,
                    height_twip: pl.line.height_twip,
                });
            }
        }
    }
    for page in pages.iter().rev() {
        for pl in page.placed_lines.iter().rev() {
            if pl.block_index == block_index && utf8_offset >= pl.line.utf8_start {
                let end_x = pl
                    .line
                    .clusters
                    .iter()
                    .rfind(|c| !c.is_trailing_space)
                    .map(|c| pl.origin_x + pl.line.x_twip + c.x_twip + c.advance_twip)
                    .unwrap_or(pl.origin_x + pl.line.x_twip);
                return Some(CaretVisualRect {
                    page_index: page.page_index,
                    x_twip: end_x,
                    y_top_twip: pl.y_top,
                    height_twip: pl.line.height_twip,
                });
            }
        }
    }
    None
}

pub fn layout_paragraph(
    para: &Paragraph,
    styles: &StyleSheet,
    fonts: &dyn FontMetricsProvider,
    avail_width: Twip,
    doc_grid_pitch: Option<Twip>,
    compat_mode: CompatibilityMode,
) -> CachedParagraphLayout {
    layout_paragraph_ex(
        para,
        styles,
        fonts,
        avail_width,
        doc_grid_pitch,
        compat_mode,
        MarkupViewMode::AllMarkup,
    )
}

pub fn layout_paragraph_ex(
    para: &Paragraph,
    styles: &StyleSheet,
    fonts: &dyn FontMetricsProvider,
    avail_width: Twip,
    doc_grid_pitch: Option<Twip>,
    compat_mode: CompatibilityMode,
    markup_mode: MarkupViewMode,
) -> CachedParagraphLayout {
    let mut fctx = FieldEvalContext::new();
    layout_paragraph_full(
        para,
        styles,
        fonts,
        avail_width,
        doc_grid_pitch,
        compat_mode,
        markup_mode,
        None,
        VisualAssets::default(),
        &mut fctx,
    )
}

#[allow(clippy::too_many_arguments)]
fn layout_paragraph_full(
    para: &Paragraph,
    styles: &StyleSheet,
    fonts: &dyn FontMetricsProvider,
    avail_width: Twip,
    doc_grid_pitch: Option<Twip>,
    compat_mode: CompatibilityMode,
    markup_mode: MarkupViewMode,
    list_marker: Option<&ResolvedListMarker>,
    visual_assets: VisualAssets<'_>,
    field_ctx: &mut FieldEvalContext,
) -> CachedParagraphLayout {
    let mut p_style = styles.resolve_paragraph(&para.props, None);
    if let Some(lm) = list_marker {
        if para.props.indent_left.is_none() {
            if let Some(il) = lm.indent_left {
                p_style.indent_left = il;
            }
        }
        if para.props.indent_hanging.is_none() && para.props.indent_first_line.is_none() {
            if let Some(ih) = lm.indent_hanging {
                p_style.indent_hanging = ih;
            }
        }
    }

    struct Atom {
        utf8_start: usize,
        utf8_end: usize,
        ch: char,
        font_family: String,
        r_style: ResolvedRunStyle,
        rev_decoration: RevisionDecoration,
        footnote_ref: Option<i32>,
        endnote_ref: Option<i32>,
        comment_ref: Option<String>,
        baseline_shift: Twip,
        advance: Twip,
        asc: Twip,
        desc: Twip,
        single_h: Twip,
        visual: InlineVisualPayload,
        break_after: LineAfterBreak,
    }

    let mut atoms: Vec<Atom> = Vec::new();
    let mut floating_anchors: Vec<DrawingSpec> = Vec::new();
    let mut field_dirty = FieldDirtyMask::empty();
    let mut byte_cursor = 0usize;

    #[derive(Default)]
    struct ComplexFieldAcc {
        in_instr: bool,
        instr_buf: String,
        cached_buf: String,
        style_run: Option<Run>,
    }
    let mut cf_stack: Vec<ComplexFieldAcc> = Vec::new();

    let push_text_chars = |text: &str,
                           mut rs: ResolvedRunStyle,
                           rev_dec: RevisionDecoration,
                           atoms_out: &mut Vec<Atom>,
                           cursor: &mut usize| {
        match rev_dec {
            RevisionDecoration::InsertedUnderline => rs.color_hex = "1565C0".to_string(),
            RevisionDecoration::DeletedStrikethrough => rs.color_hex = "C62828".to_string(),
            RevisionDecoration::HyperlinkUnderline => rs.color_hex = "0563C1".to_string(),
            RevisionDecoration::None => {}
        }
        for ch in text.chars() {
            if ch == '\n' {
                let ff = styles.font_for_char(&rs, ' ');
                let (asc, desc, sh) = fonts
                    .vertical_metrics(&ff, rs.bold)
                    .scaled_vertical_twips(rs.size_hps);
                atoms_out.push(Atom {
                    utf8_start: *cursor,
                    utf8_end: *cursor + 1,
                    ch: '\n',
                    font_family: ff,
                    r_style: rs.clone(),
                    rev_decoration: rev_dec,
                    footnote_ref: None,
                    endnote_ref: None,
                    comment_ref: None,
                    baseline_shift: Twip::ZERO,
                    advance: Twip::ZERO,
                    asc,
                    desc,
                    single_h: sh,
                    visual: InlineVisualPayload::None,
                    break_after: LineAfterBreak::None,
                });
                *cursor += 1;
                continue;
            }
            let disp_ch = if rs.caps { ch.to_ascii_uppercase() } else { ch };
            let mut eff_hps = if rs.small_caps && ch.is_ascii_lowercase() {
                rs.size_hps.scaled_small_caps_size()
            } else {
                rs.size_hps
            };
            let base_shift = match rs.vert_align {
                VertAlignRun::Superscript => {
                    eff_hps = eff_hps.scaled_script_size();
                    Twip(-((rs.size_hps.to_twip().0 * 36) / 100))
                }
                VertAlignRun::Subscript => {
                    eff_hps = eff_hps.scaled_script_size();
                    Twip((rs.size_hps.to_twip().0 * 18) / 100)
                }
                VertAlignRun::Baseline => Twip::ZERO,
            };
            let c_len = ch.len_utf8();
            let ff = styles.font_for_char(&rs, disp_ch);
            let mut adv = fonts.char_advance_styled_twip(&ff, rs.bold, rs.italic, disp_ch, eff_hps);
            if rs.char_scale_pct != 100 {
                adv = Twip(((adv.0 as i64 * rs.char_scale_pct as i64 + 50) / 100) as i32);
            }
            if rs.char_spacing_twip.0 != 0 {
                adv = Twip((adv.0 + rs.char_spacing_twip.0).max(0));
            }
            if let Some(prev) = atoms_out.last() {
                let kin_pol = crate::kinsoku::KinsokuPolicy {
                    auto_space_cjk_latin: p_style.auto_space_de,
                    auto_space_cjk_digits: p_style.auto_space_dn,
                    ..crate::kinsoku::KinsokuPolicy::default()
                };
                if is_han_ideograph(prev.ch) || is_han_ideograph(disp_ch) {
                    let ea_em = if is_han_ideograph(disp_ch) {
                        rs.size_hps.to_twip()
                    } else {
                        prev.r_style.size_hps.to_twip()
                    };
                    adv +=
                        crate::kinsoku::cjk_autospace_gap_twip(prev.ch, disp_ch, ea_em, &kin_pol);
                }
            }
            let (asc, desc, sh) = fonts
                .vertical_metrics(&ff, rs.bold)
                .scaled_vertical_twips(rs.size_hps);
            let mut atom_rs = rs.clone();
            atom_rs.size_hps = eff_hps;
            atoms_out.push(Atom {
                utf8_start: *cursor,
                utf8_end: *cursor + c_len,
                ch: disp_ch,
                font_family: ff,
                r_style: atom_rs,
                rev_decoration: rev_dec,
                footnote_ref: None,
                endnote_ref: None,
                comment_ref: None,
                baseline_shift: base_shift,
                advance: adv,
                asc,
                desc,
                single_h: sh,
                visual: InlineVisualPayload::None,
                break_after: LineAfterBreak::None,
            });
            *cursor += c_len;
        }
    };

    let process_run = |r: &Run,
                       rev_dec: RevisionDecoration,
                       include_del: bool,
                       cf_stack: &mut Vec<ComplexFieldAcc>,
                       atoms: &mut Vec<Atom>,
                       floating_anchors: &mut Vec<DrawingSpec>,
                       field_dirty: &mut FieldDirtyMask,
                       byte_cursor: &mut usize,
                       field_ctx: &mut FieldEvalContext| {
        let rs = styles.resolve_run(&para.props, &r.props, None);
        if rs.vanish {
            return;
        }

        for item in &r.items {
            match item {
                RunItem::Opaque(el) if el.qname == "w:fldChar" => {
                    match el.attr("w:fldCharType") {
                        Some("begin") => {
                            cf_stack.push(ComplexFieldAcc {
                                in_instr: true,
                                instr_buf: String::new(),
                                cached_buf: String::new(),
                                style_run: Some(r.clone()),
                            });
                        }
                        Some("separate") => {
                            if let Some(top) = cf_stack.last_mut() {
                                top.in_instr = false;
                            }
                        }
                        Some("end") => {
                            if let Some(fin) = cf_stack.pop() {
                                let pf = ParsedField::parse(&fin.instr_buf);
                                *field_dirty = field_dirty.union(pf.dirty_mask);
                                let eval_str = field_ctx.evaluate(&pf, Some(&fin.cached_buf));
                                let sr = fin.style_run.as_ref().unwrap_or(r);
                                let s_res = styles.resolve_run(&para.props, &sr.props, None);
                                push_text_chars(&eval_str, s_res, rev_dec, atoms, byte_cursor);
                            }
                        }
                        _ => {}
                    }
                    continue;
                }
                RunItem::Opaque(el) if el.qname == "w:instrText" => {
                    if let Some(top) = cf_stack.last_mut() {
                        if top.in_instr {
                            top.instr_buf.push_str(&el.text_concat());
                        }
                    }
                    continue;
                }
                _ => {}
            }

            if let Some(top) = cf_stack.last_mut() {
                if !top.in_instr {
                    if top.style_run.is_none() {
                        top.style_run = Some(r.clone());
                    }
                    if let RunItem::Text(t) = item {
                        top.cached_buf.push_str(t);
                    }
                }
                continue;
            }

            match item {
                RunItem::Text(t) => {
                    push_text_chars(t, rs.clone(), rev_dec, atoms, byte_cursor);
                }
                RunItem::DeletedText(dt) if include_del => {
                    push_text_chars(dt, rs.clone(), rev_dec, atoms, byte_cursor);
                }
                RunItem::FootnoteReference { id, .. } => {
                    let sup_hps = rs.size_hps.scaled_script_size();
                    let label = format!("{}", id);
                    let mut first = true;
                    for ch in label.chars() {
                        let ff = styles.font_for_char(&rs, ch);
                        let adv = fonts.char_advance_twip(&ff, rs.bold, ch, sup_hps);
                        let (asc, desc, sh) = fonts
                            .vertical_metrics(&ff, rs.bold)
                            .scaled_vertical_twips(rs.size_hps);
                        let mut sup_rs = rs.clone();
                        sup_rs.size_hps = sup_hps;
                        let sup_shift = Twip(-((rs.size_hps.to_twip().0 * 36) / 100));
                        atoms.push(Atom {
                            utf8_start: *byte_cursor,
                            utf8_end: *byte_cursor + 1,
                            ch,
                            font_family: ff,
                            r_style: sup_rs,
                            rev_decoration: rev_dec,
                            footnote_ref: if first { Some(*id) } else { None },
                            endnote_ref: None,
                            comment_ref: None,
                            baseline_shift: sup_shift,
                            advance: adv,
                            asc,
                            desc,
                            single_h: sh,
                            visual: InlineVisualPayload::None,
                            break_after: LineAfterBreak::None,
                        });
                        *byte_cursor += 1;
                        first = false;
                    }
                }
                RunItem::EndnoteReference { id, .. } => {
                    let sup_hps = rs.size_hps.scaled_script_size();
                    let label = crate::footnote_endnote_engine::FootnoteOverflowTracker::format_endnote_marker(
                        *id,
                        None,
                    );
                    let mut first = true;
                    for ch in label.chars() {
                        let ff = styles.font_for_char(&rs, ch);
                        let adv = fonts.char_advance_twip(&ff, rs.bold, ch, sup_hps);
                        let (asc, desc, sh) = fonts
                            .vertical_metrics(&ff, rs.bold)
                            .scaled_vertical_twips(rs.size_hps);
                        let mut sup_rs = rs.clone();
                        sup_rs.size_hps = sup_hps;
                        let sup_shift = Twip(-((rs.size_hps.to_twip().0 * 36) / 100));
                        atoms.push(Atom {
                            utf8_start: *byte_cursor,
                            utf8_end: *byte_cursor + 1,
                            ch,
                            font_family: ff,
                            r_style: sup_rs,
                            rev_decoration: rev_dec,
                            footnote_ref: None,
                            endnote_ref: if first { Some(*id) } else { None },
                            comment_ref: None,
                            baseline_shift: sup_shift,
                            advance: adv,
                            asc,
                            desc,
                            single_h: sh,
                            visual: InlineVisualPayload::None,
                            break_after: LineAfterBreak::None,
                        });
                        *byte_cursor += 1;
                        first = false;
                    }
                }
                RunItem::CommentReference { id, .. } => {
                    if markup_mode == MarkupViewMode::AllMarkup {
                        let ff = styles.font_for_char(&rs, 'C');
                        let sup_hps = HalfPt(14);
                        let (asc, desc, sh) = fonts
                            .vertical_metrics(&ff, rs.bold)
                            .scaled_vertical_twips(rs.size_hps);
                        let mut crs = rs.clone();
                        crs.size_hps = sup_hps;
                        crs.color_hex = "B45309".to_string();
                        crs.shading_fill_hex = Some("FEF3C7".to_string());
                        atoms.push(Atom {
                            utf8_start: *byte_cursor,
                            utf8_end: *byte_cursor + 1,
                            ch: '\u{203B}',
                            font_family: ff,
                            r_style: crs,
                            rev_decoration: RevisionDecoration::None,
                            footnote_ref: None,
                            endnote_ref: None,
                            comment_ref: Some(id.clone()),
                            baseline_shift: Twip(-40),
                            advance: fonts.char_advance_twip("Carlito", false, '*', sup_hps)
                                + Twip(30),
                            asc,
                            desc,
                            single_h: sh,
                            visual: InlineVisualPayload::None,
                            break_after: LineAfterBreak::None,
                        });
                        *byte_cursor += 1;
                    }
                }
                RunItem::Tab => {
                    let ff = styles.font_for_char(&rs, ' ');
                    let (asc, desc, sh) = fonts
                        .vertical_metrics(&ff, rs.bold)
                        .scaled_vertical_twips(rs.size_hps);
                    atoms.push(Atom {
                        utf8_start: *byte_cursor,
                        utf8_end: *byte_cursor + 1,
                        ch: '\t',
                        font_family: ff,
                        r_style: rs.clone(),
                        rev_decoration: rev_dec,
                        footnote_ref: None,
                        endnote_ref: None,
                        comment_ref: None,
                        baseline_shift: Twip::ZERO,
                        advance: Twip(720),
                        asc,
                        desc,
                        single_h: sh,
                        visual: InlineVisualPayload::None,
                        break_after: LineAfterBreak::None,
                    });
                    *byte_cursor += 1;
                }
                RunItem::Break(kind) => {
                    let ff = styles.font_for_char(&rs, ' ');
                    let (asc, desc, sh) = fonts
                        .vertical_metrics(&ff, rs.bold)
                        .scaled_vertical_twips(rs.size_hps);
                    let bk = match kind.as_deref() {
                        Some("column") => LineAfterBreak::Column,
                        Some("page") => LineAfterBreak::Page,
                        _ => LineAfterBreak::None,
                    };
                    atoms.push(Atom {
                        utf8_start: *byte_cursor,
                        utf8_end: *byte_cursor + 1,
                        ch: '\n',
                        font_family: ff,
                        r_style: rs.clone(),
                        rev_decoration: rev_dec,
                        footnote_ref: None,
                        endnote_ref: None,
                        comment_ref: None,
                        baseline_shift: Twip::ZERO,
                        advance: Twip::ZERO,
                        asc,
                        desc,
                        single_h: sh,
                        visual: InlineVisualPayload::None,
                        break_after: bk,
                    });
                    *byte_cursor += 1;
                }
                RunItem::Opaque(el)
                    if el.qname == "w:drawing" || el.qname == "mc:AlternateContent" =>
                {
                    if let Some(ds) = extract_drawing_spec(el) {
                        if ds.is_anchor {
                            floating_anchors.push(ds);
                        } else {
                            let resolved_scene: Option<Arc<DrawingScene>> = ds
                                .diagram_data_rel_id
                                .as_deref()
                                .and_then(|drid| visual_assets.get_smartart(drid).cloned())
                                .or_else(|| {
                                    ds.vector_scene.as_ref().map(|sc| Arc::new(sc.clone()))
                                });
                            let vis = if let Some(rid) = &ds.embed_rel_id {
                                if let Some(img) = visual_assets.get_image(rid) {
                                    InlineVisualPayload::Image {
                                        w: ds.width_twip,
                                        h: ds.height_twip,
                                        img: Arc::clone(img),
                                    }
                                } else {
                                    InlineVisualPayload::Shape {
                                        w: ds.width_twip,
                                        h: ds.height_twip,
                                        fill_hex: Some("EEF2F6".to_string()),
                                        stroke_hex: Some("94A3B8".to_string()),
                                    }
                                }
                            } else if let Some(crid) = &ds.chart_rel_id {
                                if let Some(cmodel) = visual_assets.get_chart(crid) {
                                    let compiled = Arc::new(compile_chart_layout(
                                        cmodel,
                                        ds.width_twip,
                                        ds.height_twip,
                                    ));
                                    let local_cmds = build_chart_draw_cmds(
                                        &compiled,
                                        Twip::ZERO,
                                        Twip::ZERO,
                                        styles,
                                        fonts,
                                    );
                                    InlineVisualPayload::Chart {
                                        h: ds.height_twip,
                                        chart: compiled,
                                        local_cmds,
                                    }
                                } else {
                                    InlineVisualPayload::Shape {
                                        w: ds.width_twip,
                                        h: ds.height_twip,
                                        fill_hex: Some("F8FAFC".to_string()),
                                        stroke_hex: Some("CBD5E1".to_string()),
                                    }
                                }
                            } else if let Some(scene_arc) = resolved_scene {
                                let mut local_cmds = Vec::new();
                                let mut local_textbox_lines = Vec::new();
                                build_drawing_scene_cmds_and_textboxes(
                                    0,
                                    &scene_arc,
                                    Twip::ZERO,
                                    Twip::ZERO,
                                    styles,
                                    fonts,
                                    compat_mode,
                                    markup_mode,
                                    visual_assets,
                                    &mut local_cmds,
                                    &mut local_textbox_lines,
                                );
                                InlineVisualPayload::VectorScene {
                                    h: ds.height_twip,
                                    scene: scene_arc,
                                    local_cmds,
                                    local_textbox_lines,
                                }
                            } else if ds.diagram_data_rel_id.is_some() {
                                let mut local_cmds = Vec::new();
                                crate::paragraph_layout_passes::emit_algorithmic_smartart_fallback(
                                    crate::smartart_algorithms::SmartArtLayoutFamily::LinearProcess,
                                    &[],
                                    Twip::ZERO,
                                    Twip(-ds.height_twip.0),
                                    ds.width_twip,
                                    ds.height_twip,
                                    styles,
                                    fonts,
                                    &mut local_cmds,
                                );
                                InlineVisualPayload::InlineCommands { local_cmds }
                            } else {
                                InlineVisualPayload::Shape {
                                    w: ds.width_twip,
                                    h: ds.height_twip,
                                    fill_hex: ds.shape_fill_hex.clone(),
                                    stroke_hex: ds.shape_stroke_hex.clone(),
                                }
                            };
                            let ff = styles.font_for_char(&rs, 'A');
                            let (_, desc, font_sh) = fonts
                                .vertical_metrics(&ff, rs.bold)
                                .scaled_vertical_twips(rs.size_hps);
                            atoms.push(Atom {
                                utf8_start: *byte_cursor,
                                utf8_end: *byte_cursor + 1,
                                ch: '\u{FFFC}',
                                font_family: ff,
                                r_style: rs.clone(),
                                rev_decoration: RevisionDecoration::None,
                                footnote_ref: None,
                                endnote_ref: None,
                                comment_ref: None,
                                baseline_shift: Twip::ZERO,
                                advance: ds.width_twip,
                                asc: ds.height_twip,
                                desc,
                                single_h: font_sh,
                                visual: vis,
                                break_after: LineAfterBreak::None,
                            });
                            *byte_cursor += 1;
                        }
                    }
                }
                _ => {}
            }
        }
    };

    let show_markup = markup_mode == MarkupViewMode::AllMarkup;
    for node in &para.inlines {
        match node {
            InlineNode::Run(r) => process_run(
                r,
                RevisionDecoration::None,
                false,
                &mut cf_stack,
                &mut atoms,
                &mut floating_anchors,
                &mut field_dirty,
                &mut byte_cursor,
                field_ctx,
            ),
            InlineNode::Inserted { runs, .. } | InlineNode::MovedTo { runs, .. } => {
                let dec = if show_markup {
                    RevisionDecoration::InsertedUnderline
                } else {
                    RevisionDecoration::None
                };
                for r in runs {
                    process_run(
                        r,
                        dec,
                        false,
                        &mut cf_stack,
                        &mut atoms,
                        &mut floating_anchors,
                        &mut field_dirty,
                        &mut byte_cursor,
                        field_ctx,
                    );
                }
            }
            InlineNode::Deleted { runs, .. } | InlineNode::MovedFrom { runs, .. } => {
                if show_markup {
                    for r in runs {
                        process_run(
                            r,
                            RevisionDecoration::DeletedStrikethrough,
                            true,
                            &mut cf_stack,
                            &mut atoms,
                            &mut floating_anchors,
                            &mut field_dirty,
                            &mut byte_cursor,
                            field_ctx,
                        );
                    }
                }
            }
            InlineNode::Opaque(el) if el.local_name() == "ruby" => {
                let rs = styles.resolve_run(&para.props, &docx4_model::RunProps::default(), None);
                if let Some(rb) = crate::paragraph_layout_passes::layout_ooxml_ruby_element(
                    el, &rs, styles, fonts,
                ) {
                    let ff = styles.font_for_char(&rs, '漢');
                    let (_, _, sh) = fonts
                        .vertical_metrics(&ff, rs.bold)
                        .scaled_vertical_twips(rs.size_hps);
                    atoms.push(Atom {
                        utf8_start: byte_cursor,
                        utf8_end: byte_cursor + rb.base_text.len().max(1),
                        ch: '\u{FFFC}',
                        font_family: ff,
                        r_style: rs,
                        rev_decoration: RevisionDecoration::None,
                        footnote_ref: None,
                        endnote_ref: None,
                        comment_ref: None,
                        baseline_shift: Twip::ZERO,
                        advance: rb.total_width,
                        asc: rb.total_ascent,
                        desc: rb.total_descent,
                        single_h: sh,
                        visual: InlineVisualPayload::InlineCommands {
                            local_cmds: rb.local_cmds,
                        },
                        break_after: LineAfterBreak::None,
                    });
                    byte_cursor += rb.base_text.len().max(1);
                }
            }
            InlineNode::Opaque(el) if el.qname == "w:hyperlink" => {
                for r in extract_child_runs_from_element(el) {
                    process_run(
                        &r,
                        RevisionDecoration::HyperlinkUnderline,
                        false,
                        &mut cf_stack,
                        &mut atoms,
                        &mut floating_anchors,
                        &mut field_dirty,
                        &mut byte_cursor,
                        field_ctx,
                    );
                }
            }
            InlineNode::Opaque(el) if el.qname == "w:fldSimple" => {
                let instr = el.attr("w:instr").unwrap_or("");
                let pf = ParsedField::parse(instr);
                field_dirty = field_dirty.union(pf.dirty_mask);
                let child_runs = extract_child_runs_from_element(el);
                let cached: String = child_runs
                    .iter()
                    .flat_map(|r| r.items.iter())
                    .filter_map(|it| match it {
                        RunItem::Text(t) => Some(t.as_str()),
                        _ => None,
                    })
                    .collect();
                let eval_str = field_ctx.evaluate(&pf, Some(&cached));
                let sample_rpr = child_runs
                    .first()
                    .map(|r| &r.props)
                    .cloned()
                    .unwrap_or_default();
                let rs = styles.resolve_run(&para.props, &sample_rpr, None);
                push_text_chars(
                    &eval_str,
                    rs,
                    RevisionDecoration::None,
                    &mut atoms,
                    &mut byte_cursor,
                );
            }
            InlineNode::Opaque(el)
                if el.qname == "m:oMathPara" || el.local_name() == "oMathPara" =>
            {
                if let Some(mp) = parse_omath_para(el) {
                    if para.props.justification.is_none() {
                        p_style.justification = match mp.justification {
                            MathJustification::Left => Justification::Start,
                            MathJustification::Right => Justification::End,
                            MathJustification::Center | MathJustification::CenterGroup => {
                                Justification::Center
                            }
                        };
                    }
                    let def_rs =
                        styles.resolve_run(&para.props, &docx4_model::RunProps::default(), None);
                    let base_ff = styles.font_for_char(&def_rs, 'x');
                    let ea_ff = styles.font_for_char(&def_rs, '한');
                    let oracle = LayoutFontMathOracle::new(fonts);
                    for (eq_i, expr) in mp.expressions.iter().enumerate() {
                        if eq_i > 0 {
                            atoms.push(Atom {
                                utf8_start: byte_cursor,
                                utf8_end: byte_cursor + 1,
                                ch: '\n',
                                font_family: base_ff.clone(),
                                r_style: def_rs.clone(),
                                rev_decoration: RevisionDecoration::None,
                                footnote_ref: None,
                                endnote_ref: None,
                                comment_ref: None,
                                baseline_shift: Twip::ZERO,
                                advance: Twip::ZERO,
                                asc: Twip(200),
                                desc: Twip(60),
                                single_h: Twip(260),
                                visual: InlineVisualPayload::None,
                                break_after: LineAfterBreak::None,
                            });
                            byte_cursor += 1;
                        }
                        let laid = Arc::new(layout_math_expr(
                            expr,
                            true,
                            def_rs.size_hps,
                            &base_ff,
                            &ea_ff,
                            &def_rs.color_hex,
                            &oracle,
                        ));
                        let pad = Twip(70);
                        let asc = laid.ascent + pad;
                        let desc = laid.descent + pad;
                        atoms.push(Atom {
                            utf8_start: byte_cursor,
                            utf8_end: byte_cursor + 1,
                            ch: '\u{FFFC}',
                            font_family: base_ff.clone(),
                            r_style: def_rs.clone(),
                            rev_decoration: RevisionDecoration::None,
                            footnote_ref: None,
                            endnote_ref: None,
                            comment_ref: None,
                            baseline_shift: Twip::ZERO,
                            advance: laid.width,
                            asc,
                            desc,
                            single_h: asc + desc,
                            visual: InlineVisualPayload::Math { math: laid },
                            break_after: LineAfterBreak::None,
                        });
                        byte_cursor += 1;
                    }
                }
            }
            InlineNode::Opaque(el) if el.qname == "m:oMath" || el.local_name() == "oMath" => {
                if let Some(expr) = parse_omath_expr(el) {
                    let is_standalone = para.inlines.iter().all(|n| {
                        matches!(
                            n,
                            InlineNode::BookmarkStart { .. } | InlineNode::BookmarkEnd { .. }
                        ) || matches!(n, InlineNode::Opaque(e) if e.qname == "m:oMath" || e.local_name() == "oMath")
                    });
                    if is_standalone && para.props.justification.is_none() {
                        p_style.justification = Justification::Center;
                    }
                    let def_rs =
                        styles.resolve_run(&para.props, &docx4_model::RunProps::default(), None);
                    let base_ff = styles.font_for_char(&def_rs, 'x');
                    let ea_ff = styles.font_for_char(&def_rs, '한');
                    let oracle = LayoutFontMathOracle::new(fonts);
                    let laid = Arc::new(layout_math_expr(
                        &expr,
                        is_standalone,
                        def_rs.size_hps,
                        &base_ff,
                        &ea_ff,
                        &def_rs.color_hex,
                        &oracle,
                    ));
                    let pad = if is_standalone { Twip(60) } else { Twip(16) };
                    let asc = laid.ascent + pad;
                    let desc = laid.descent + pad;
                    atoms.push(Atom {
                        utf8_start: byte_cursor,
                        utf8_end: byte_cursor + 1,
                        ch: '\u{FFFC}',
                        font_family: base_ff,
                        r_style: def_rs,
                        rev_decoration: RevisionDecoration::None,
                        footnote_ref: None,
                        endnote_ref: None,
                        comment_ref: None,
                        baseline_shift: Twip::ZERO,
                        advance: laid.width,
                        asc,
                        desc,
                        single_h: asc + desc,
                        visual: InlineVisualPayload::Math { math: laid },
                        break_after: LineAfterBreak::None,
                    });
                    byte_cursor += 1;
                }
            }
            InlineNode::CommentRangeStart { id, .. } if show_markup => {
                let def_rs =
                    styles.resolve_run(&para.props, &docx4_model::RunProps::default(), None);
                let ff = styles.font_for_char(&def_rs, ' ');
                let (asc, desc, sh) = fonts
                    .vertical_metrics(&ff, false)
                    .scaled_vertical_twips(def_rs.size_hps);
                atoms.push(Atom {
                    utf8_start: byte_cursor,
                    utf8_end: byte_cursor,
                    ch: '\u{200B}',
                    font_family: ff,
                    r_style: def_rs,
                    rev_decoration: RevisionDecoration::None,
                    footnote_ref: None,
                    endnote_ref: None,
                    comment_ref: Some(id.clone()),
                    baseline_shift: Twip::ZERO,
                    advance: Twip::ZERO,
                    asc,
                    desc,
                    single_h: sh,
                    visual: InlineVisualPayload::None,
                    break_after: LineAfterBreak::None,
                });
            }
            _ => {}
        }
    }

    let def_r = styles.resolve_run(&para.props, &docx4_model::RunProps::default(), None);
    let build_marker_cmd = |base_off: Twip| -> Option<DrawCmd> {
        let lm = list_marker?;
        if lm.text.is_empty() {
            return None;
        }
        let marker_x = Twip((p_style.indent_left.0 - p_style.indent_hanging.0).max(0));
        let ff = lm
            .font_family
            .clone()
            .unwrap_or_else(|| styles.font_for_char(&def_r, lm.text.chars().next().unwrap_or('1')));
        let col = lm
            .color_hex
            .clone()
            .unwrap_or_else(|| def_r.color_hex.clone());
        Some(DrawCmd::DrawGlyphCluster {
            font_family: ff,
            size_hps: def_r.size_hps,
            bold: def_r.bold,
            italic: false,
            color_hex: col,
            x: marker_x,
            baseline_y: base_off,
            text: lm.text.clone(),
        })
    };

    if atoms.is_empty() {
        let ff = styles.font_for_char(&def_r, 'A');
        let (asc, _desc, sh) = fonts
            .vertical_metrics(&ff, def_r.bold)
            .scaled_vertical_twips(def_r.size_hps);
        let (line_h, base_off) = compute_word_line_box(&p_style, asc, sh, sh, doc_grid_pitch);
        let mcmd = build_marker_cmd(base_off);
        let mut pre = Vec::new();
        if let Some(c) = mcmd {
            pre.push(c);
        }
        return CachedParagraphLayout {
            lines: vec![Arc::new(LaidOutLine {
                after_break: LineAfterBreak::None,
                utf8_start: 0,
                utf8_end: 0,
                x_twip: p_style.indent_left + p_style.indent_first_line - p_style.indent_hanging,
                width_twip: avail_width,
                height_twip: line_h,
                baseline_offset_twip: base_off,
                has_revision: false,
                referenced_footnotes: Vec::new(),
                referenced_endnotes: Vec::new(),
                referenced_comments: Vec::new(),
                clusters: Vec::new(),
                prebuilt_cmds: pre,
                inline_math_boxes: Vec::new(),
                inline_vector_scenes: Vec::new(),
                inline_charts: Vec::new(),
            })],
            floating_anchors,
            field_dirty_mask: field_dirty,
            space_before: p_style.space_before,
            space_after: p_style.space_after,
            style_id: para.props.style_id.clone(),
            p_style,
        };
    }

    let mut drop_cap_solved: Option<(
        crate::drop_cap::SolvedDropCapBox,
        String,
        String,
        bool,
        bool,
        String,
    )> = None;
    let mut start_idx = 0usize;
    if let Some(fp) = &p_style.frame_pr {
        if let Some(dc_raw) = &fp.drop_cap {
            let placement = crate::drop_cap::DropCapPlacement::from_ooxml(dc_raw);
            if placement != crate::drop_cap::DropCapPlacement::None
                && !atoms.is_empty()
                && atoms[0].ch != '\n'
            {
                let first_a = &atoms[0];
                let init_str = first_a.ch.to_string();
                let dc_spec = crate::drop_cap::DropCapSpec {
                    placement,
                    span_lines: fp.lines.unwrap_or(3).max(1) as usize,
                    h_space_twip: fp.h_space.unwrap_or(Twip(120)),
                    v_space_twip: fp.v_space.unwrap_or(Twip::ZERO),
                    initial_text: init_str.clone(),
                    body_line_height_twip: first_a.single_h.max(Twip(240)),
                    cap_height_ratio_permille: 720,
                };
                let solved = crate::drop_cap::solve_drop_cap_box(
                    &dc_spec,
                    p_style.indent_left,
                    Twip::ZERO,
                    |txt, hps| {
                        txt.chars()
                            .map(|c| {
                                fonts.char_advance_styled_twip(
                                    &first_a.font_family,
                                    first_a.r_style.bold,
                                    first_a.r_style.italic,
                                    c,
                                    hps,
                                )
                            })
                            .fold(Twip::ZERO, |acc, w| acc + w)
                    },
                );
                drop_cap_solved = Some((
                    solved,
                    init_str,
                    first_a.font_family.clone(),
                    first_a.r_style.bold,
                    first_a.r_style.italic,
                    first_a.r_style.color_hex.clone(),
                ));
                start_idx = 1;
            }
        }
    }

    let tab_table = crate::tab_leader_solver::ResolvedTabTable::build(
        &p_style.tabs,
        Twip(720),
        p_style.indent_left,
        p_style.indent_hanging,
    );
    let resolve_next_tab = |x_pos: i32| -> (i32, TabStopKind, TabLeaderKind) {
        let r = tab_table.resolve_next(Twip(x_pos), Twip::ZERO, None);
        (r.tab_stop_pos.0, r.kind, r.leader)
    };

    let mut lines = Vec::new();
    let total = atoms.len();

    let mut kp_planned_breaks: Option<Vec<usize>> = None;
    let mut kp_break_cursor = 0usize;
    if p_style.justification == Justification::Both
        && drop_cap_solved.is_none()
        && !atoms
            .iter()
            .any(|a| matches!(a.ch, '\t' | '\n' | '\u{FFFC}'))
    {
        let mut word_spans = Vec::new();
        let mut wi = start_idx;
        while wi < atoms.len() {
            while wi < atoms.len() && atoms[wi].ch == ' ' {
                wi += 1;
            }
            if wi >= atoms.len() {
                break;
            }
            let w_start = wi;
            let mut w_w = 0i32;
            while wi < atoms.len() && atoms[wi].ch != ' ' {
                w_w += atoms[wi].advance.0;
                wi += 1;
            }
            let mut sp_w = 0i32;
            while wi < atoms.len() && atoms[wi].ch == ' ' {
                sp_w += atoms[wi].advance.0;
                wi += 1;
            }
            word_spans.push(crate::paragraph_layout_passes::ParagraphWordSpan {
                atom_start: w_start,
                atom_end: wi,
                width_twip: w_w,
                trailing_space_twip: sp_w,
                ends_with_hyphen_penalty: None,
            });
        }
        let first_x = p_style.indent_left + p_style.indent_first_line - p_style.indent_hanging;
        let first_w = Twip((avail_width.0 - first_x.0 - p_style.indent_right.0).max(360));
        let sub_w = Twip((avail_width.0 - p_style.indent_left.0 - p_style.indent_right.0).max(360));
        kp_planned_breaks = crate::paragraph_layout_passes::compute_knuth_plass_atom_breaks(
            &word_spans,
            first_w,
            sub_w,
            1_000,
        );
    }

    while start_idx < total {
        let line_num_in_para = lines.len();
        let is_first_line = line_num_in_para == 0;
        let dc_indent = drop_cap_solved
            .as_ref()
            .and_then(|(dc, _, _, _, _, _)| {
                if line_num_in_para < dc.affected_lines {
                    dc.exclusion_aabb
                        .map(|b| (b.max_x.0 - p_style.indent_left.0).max(0))
                } else {
                    None
                }
            })
            .unwrap_or(0);
        let base_line_x = if is_first_line && list_marker.is_none() && dc_indent == 0 {
            Twip(
                (p_style.indent_left.0 + p_style.indent_first_line.0 - p_style.indent_hanging.0)
                    .max(0),
            )
        } else {
            p_style.indent_left + Twip(dc_indent)
        };
        let line_x = base_line_x;
        let max_w = (avail_width.0 - line_x.0 - p_style.indent_right.0).max(240);

        let mut cur_w = 0i32;
        let mut last_break_end: Option<usize> = None;
        let mut idx = start_idx;
        let mut forced_newline = false;
        let mut injected_hyphen = false;

        if let Some(ref kp_breaks) = kp_planned_breaks {
            if kp_break_cursor < kp_breaks.len() {
                let target_end = kp_breaks[kp_break_cursor].min(total);
                if target_end > start_idx {
                    idx = target_end;
                    kp_break_cursor += 1;
                }
            }
        }

        if idx == start_idx && p_style.top_line_punct && idx < total {
            let kin_pol = crate::kinsoku::KinsokuPolicy {
                compress_top_line_punct: true,
                ..crate::kinsoku::KinsokuPolicy::default()
            };
            let comp = crate::kinsoku::top_line_opening_punct_compression_twip(
                atoms[idx].ch,
                atoms[idx].advance,
                &kin_pol,
            );
            cur_w -= (atoms[idx].advance.0 - comp.0).max(0);
        }

        while (kp_planned_breaks.is_none() || idx == start_idx) && idx < total {
            let a = &atoms[idx];
            if a.ch == '\n' {
                idx += 1;
                forced_newline = true;
                break;
            }
            if a.ch == '\u{200B}' {
                idx += 1;
                continue;
            }
            if a.ch == '\t' {
                let (target_x, _, _) = resolve_next_tab(line_x.0 + cur_w);
                let tab_adv = (target_x - (line_x.0 + cur_w)).max(40);
                cur_w += tab_adv;
                last_break_end = Some(idx + 1);
                idx += 1;
                continue;
            }
            if a.ch == ' ' {
                cur_w += a.advance.0;
                last_break_end = Some(idx + 1);
                idx += 1;
                continue;
            }

            if cur_w + a.advance.0 > max_w && idx > start_idx {
                let mut shrunk_fit = false;
                if compat_mode == CompatibilityMode::Word2013PlusMode15
                    && p_style.justification == Justification::Both
                {
                    let spaces_cnt = atoms[start_idx..idx].iter().filter(|x| x.ch == ' ').count();
                    let nom_space = atoms[start_idx..idx]
                        .iter()
                        .find(|x| x.ch == ' ')
                        .map(|x| x.advance)
                        .unwrap_or(Twip(50));
                    let mut word_end = idx;
                    let mut word_w = 0i32;
                    while word_end < total
                        && atoms[word_end].ch != ' '
                        && atoms[word_end].ch != '\n'
                        && atoms[word_end].ch != '\t'
                    {
                        word_w += atoms[word_end].advance.0;
                        word_end += 1;
                    }
                    let non_sp_w =
                        Twip((cur_w + word_w - (spaces_cnt as i32) * nom_space.0).max(0));
                    if crate::linebreak_uax14::can_fit_with_word2013_space_shrink(
                        non_sp_w,
                        nom_space,
                        spaces_cnt,
                        Twip(max_w),
                    )
                    .is_some()
                    {
                        idx = word_end;
                        shrunk_fit = true;
                    }
                }

                if !shrunk_fit && visual_assets.auto_hyphenation && !p_style.suppress_auto_hyphens {
                    let word_start = last_break_end.unwrap_or(start_idx);
                    let mut word_end = idx;
                    while word_end < total && atoms[word_end].ch.is_ascii_alphabetic() {
                        word_end += 1;
                    }
                    if word_end > word_start + 4
                        && atoms[word_start..word_end]
                            .iter()
                            .all(|x| x.ch.is_ascii_alphabetic())
                    {
                        let word_str: String =
                            atoms[word_start..word_end].iter().map(|x| x.ch).collect();
                        let pre_word_w: i32 = atoms[start_idx..word_start]
                            .iter()
                            .map(|x| x.advance.0)
                            .sum();
                        let rem_for_word = Twip((max_w - pre_word_w).max(0));
                        let sample_a = &atoms[word_start];
                        let hyph_w = fonts.char_advance_styled_twip(
                            &sample_a.font_family,
                            sample_a.r_style.bold,
                            sample_a.r_style.italic,
                            '-',
                            sample_a.r_style.size_hps,
                        );
                        let hcfg = crate::hyphen_wrap::HyphenationConfig {
                            auto_hyphenation: true,
                            ..crate::hyphen_wrap::HyphenationConfig::default()
                        };
                        let hyph_engine = docx4_proof::hyphen_liang::Hyphenator::default();
                        if let Some(choice) = crate::hyphen_wrap::find_best_hyphen_split(
                            &word_str,
                            rem_for_word,
                            hyph_w,
                            0,
                            &hcfg,
                            &hyph_engine,
                            |prefix| {
                                Twip(
                                    atoms[word_start..(word_start + prefix.len())]
                                        .iter()
                                        .map(|x| x.advance.0)
                                        .sum(),
                                )
                            },
                        ) {
                            let split_idx = word_start + choice.split_byte_offset;
                            if split_idx > start_idx && split_idx < word_end {
                                idx = split_idx;
                                injected_hyphen = true;
                                shrunk_fit = true;
                            }
                        }
                    }
                }

                if !shrunk_fit {
                    if let Some(brk) = last_break_end {
                        if brk > start_idx {
                            idx = brk;
                        }
                    }
                }
                break;
            }

            cur_w += a.advance.0;
            if is_break_opportunity_with_policies(
                a.ch,
                atoms.get(idx + 1).map(|n| n.ch),
                p_style.word_wrap,
                p_style.kinsoku,
                compat_mode != CompatibilityMode::Word2007Mode12,
            ) {
                last_break_end = Some(idx + 1);
            }
            idx += 1;
        }

        let slice = &atoms[start_idx..idx];
        let mut last_non_space = slice.len();
        while last_non_space > 0
            && (slice[last_non_space - 1].ch == ' ' || slice[last_non_space - 1].ch == '\n')
        {
            last_non_space -= 1;
        }

        let has_tab_on_line = slice[..last_non_space].iter().any(|a| a.ch == '\t');
        let mut measured_vis_w = 0i32;
        for (si, a) in slice[..last_non_space].iter().enumerate() {
            if a.ch == '\t' {
                let (tx, tkind, _) = resolve_next_tab(line_x.0 + measured_vis_w);
                let mut seg_w = 0i32;
                let mut dec_w = None;
                for nxt in &slice[(si + 1)..last_non_space] {
                    if nxt.ch == '\t' {
                        break;
                    }
                    if nxt.ch == '.' && dec_w.is_none() {
                        dec_w = Some(seg_w);
                    }
                    seg_w += nxt.advance.0;
                }
                let shifted_target = match tkind {
                    TabStopKind::Center => tx - seg_w / 2,
                    TabStopKind::Right => tx - seg_w,
                    TabStopKind::Decimal => tx - dec_w.unwrap_or(seg_w),
                    _ => tx,
                };
                measured_vis_w = (shifted_target - line_x.0).max(measured_vis_w + 40);
            } else {
                measured_vis_w += a.advance.0;
            }
        }
        if injected_hyphen {
            if let Some(last_a) = slice[..last_non_space].last() {
                measured_vis_w += fonts
                    .char_advance_styled_twip(
                        &last_a.font_family,
                        last_a.r_style.bold,
                        last_a.r_style.italic,
                        '-',
                        last_a.r_style.size_hps,
                    )
                    .0;
            }
        }

        let visible_w = measured_vis_w;
        let is_last_para_line = idx == total || forced_newline;
        let inter_word_spaces = slice[..last_non_space]
            .iter()
            .filter(|a| a.ch == ' ')
            .count() as i32;

        let line_chars: Vec<char> = slice[..last_non_space].iter().map(|a| a.ch).collect();
        let just_strategy = crate::line_justification_kashida::select_justification_strategy(
            p_style.justification,
            &line_chars,
            is_last_para_line,
            has_tab_on_line,
        );
        let just_deltas = if just_strategy
            != crate::line_justification_kashida::JustificationStrategy::None
            && max_w > visible_w
        {
            crate::line_justification_kashida::compute_line_justification_deltas(
                just_strategy,
                &line_chars,
                max_w - visible_w,
                120,
            )
        } else {
            Vec::new()
        };
        let space_delta = if p_style.justification == Justification::Both
            && !is_last_para_line
            && !has_tab_on_line
            && inter_word_spaces > 0
            && just_deltas.is_empty()
        {
            (max_w - visible_w) / inter_word_spaces
        } else {
            0
        };

        let align_shift = if has_tab_on_line {
            0
        } else {
            match p_style.justification {
                Justification::Center => ((max_w - visible_w).max(0)) / 2,
                Justification::End => (max_w - visible_w).max(0),
                _ => {
                    if p_style.bidi && p_style.justification == Justification::Start {
                        (max_w - visible_w).max(0)
                    } else {
                        0
                    }
                }
            }
        };

        let mut max_asc = Twip::ZERO;
        let mut max_desc = Twip::ZERO;
        let mut tallest_single_run_h = Twip::ZERO;
        for a in slice {
            if a.ch != ' ' && a.ch != '\t' && a.ch != '\u{3000}' && a.ch != '\u{200B}' {
                if a.asc > max_asc {
                    max_asc = a.asc;
                }
                if a.desc > max_desc {
                    max_desc = a.desc;
                }
                if a.single_h > tallest_single_run_h {
                    tallest_single_run_h = a.single_h;
                }
            }
        }
        if tallest_single_run_h == Twip::ZERO {
            max_asc = slice[0].asc;
            max_desc = slice[0].desc;
            tallest_single_run_h = slice[0].single_h;
        }
        let combined_h = max_asc + max_desc;
        let (line_h, baseline_off) = compute_word_line_box(
            &p_style,
            max_asc,
            combined_h,
            tallest_single_run_h,
            doc_grid_pitch,
        );

        let has_rtl_char = p_style.bidi || slice.iter().any(|a| is_rtl_bidi_char(a.ch));
        let shaped_rtl_map: Option<Vec<char>> = if has_rtl_char {
            let raw_line: String = slice.iter().map(|a| a.ch).collect();
            let dir = if p_style.bidi {
                docx4_shaping::bidi_uax9::ParagraphDirection::RightToLeft
            } else {
                docx4_shaping::bidi_uax9::ParagraphDirection::LeftToRight
            };
            let base_ff = styles.font_for_char(&def_r, 'A');
            let shaped = docx4_shaping::shape_line_visual(
                &raw_line,
                &base_ff,
                def_r.size_hps,
                def_r.bold,
                dir,
                fonts.resolve_ttf(&base_ff, def_r.bold, 'A'),
            );
            let chars: Vec<char> = shaped.visual_text.chars().collect();
            if chars.len() == slice.len() {
                Some(chars)
            } else {
                None
            }
        } else {
            None
        };

        let mut clusters = Vec::with_capacity(slice.len() + 1);
        let mut inline_visuals = Vec::new();
        let mut x_cursor = Twip(align_shift);
        let mut has_revision = false;
        let mut referenced_footnotes = Vec::new();
        let mut referenced_endnotes = Vec::new();
        let mut referenced_comments = Vec::new();

        for (s_i, a) in slice.iter().enumerate() {
            if let Some(fid) = a.footnote_ref {
                referenced_footnotes.push(fid);
            }
            if let Some(eid) = a.endnote_ref {
                referenced_endnotes.push(eid);
            }
            if let Some(cid) = &a.comment_ref {
                if !referenced_comments.contains(cid) {
                    referenced_comments.push(cid.clone());
                }
            }
            if a.ch == '\u{200B}' {
                continue;
            }
            let is_trailing = s_i >= last_non_space;
            let mut adv = a.advance;
            let mut tab_leader_info = None;
            if a.ch == '\t' {
                let (tx, tkind, tleader) = resolve_next_tab(line_x.0 + x_cursor.0);
                let mut seg_w = 0i32;
                let mut dec_w = None;
                for nxt in &slice[(s_i + 1)..last_non_space] {
                    if nxt.ch == '\t' {
                        break;
                    }
                    if nxt.ch == '.' && dec_w.is_none() {
                        dec_w = Some(seg_w);
                    }
                    seg_w += nxt.advance.0;
                }
                let shifted_target = match tkind {
                    TabStopKind::Center => tx - seg_w / 2,
                    TabStopKind::Right => tx - seg_w,
                    TabStopKind::Decimal => tx - dec_w.unwrap_or(seg_w),
                    _ => tx,
                };
                let span_w = Twip((shifted_target - (line_x.0 + x_cursor.0)).max(40));
                adv = span_w;
                if tleader != TabLeaderKind::None {
                    tab_leader_info = Some((tleader, span_w));
                }
            } else if !is_trailing {
                if let Some(jd) = just_deltas.get(s_i) {
                    if jd.extra_advance_twip != 0 {
                        adv = Twip((adv.0 + jd.extra_advance_twip).max(20));
                    }
                } else if a.ch == ' ' && space_delta != 0 {
                    adv = Twip((adv.0 + space_delta).max(20));
                }
            }
            if matches!(
                a.rev_decoration,
                RevisionDecoration::InsertedUnderline | RevisionDecoration::DeletedStrikethrough
            ) {
                has_revision = true;
            }
            if !matches!(a.visual, InlineVisualPayload::None) {
                inline_visuals.push((x_cursor, a.visual.clone()));
            }
            let txt = if a.ch == '\u{FFFC}' || a.ch == '\n' || a.ch == '\t' {
                String::new()
            } else {
                a.ch.to_string()
            };
            clusters.push(PositionedCluster {
                utf8_start: a.utf8_start,
                utf8_end: a.utf8_end,
                text: txt,
                font_family: a.font_family.clone(),
                size_hps: a.r_style.size_hps,
                color_hex: a.r_style.color_hex.clone(),
                bold: a.r_style.bold,
                italic: a.r_style.italic,
                strike: a.r_style.strike,
                dstrike: a.r_style.dstrike,
                underline_style: a.r_style.underline_style.clone(),
                underline_color_hex: a.r_style.underline_color_hex.clone(),
                highlight_hex: a.r_style.highlight_hex.clone(),
                shading_fill_hex: a.r_style.shading_fill_hex.clone(),
                tab_leader: tab_leader_info,
                rev_decoration: a.rev_decoration,
                x_twip: x_cursor,
                advance_twip: adv,
                baseline_shift_twip: a.baseline_shift,
                is_trailing_space: is_trailing,
            });
            x_cursor += adv;
        }

        if injected_hyphen {
            if let Some(last_cl) = clusters.last().cloned() {
                let hw = fonts.char_advance_styled_twip(
                    &last_cl.font_family,
                    last_cl.bold,
                    last_cl.italic,
                    '-',
                    last_cl.size_hps,
                );
                clusters.push(PositionedCluster {
                    utf8_start: last_cl.utf8_end,
                    utf8_end: last_cl.utf8_end,
                    text: "-".to_string(),
                    advance_twip: hw,
                    x_twip: x_cursor,
                    is_trailing_space: false,
                    ..last_cl
                });
            }
        }

        if has_rtl_char && !clusters.is_empty() && inline_visuals.is_empty() {
            let logical_inputs: Vec<(String, Twip)> = clusters
                .iter()
                .map(|c| (c.text.clone(), c.advance_twip))
                .collect();
            let vis_clusters = crate::bidi_layout::layout_bidi_visual_line(
                &logical_inputs,
                Some(p_style.bidi),
                Twip(align_shift),
                None,
                crate::bidi_layout::KashidaScale::None,
            );
            if vis_clusters.len() == clusters.len() {
                let orig = clusters.clone();
                let mut reordered = Vec::with_capacity(orig.len());
                for (v_pos, vc) in vis_clusters.into_iter().enumerate() {
                    let mut cl = orig[vc.logical_index].clone();
                    cl.x_twip = vc.visual_x_twip;
                    cl.advance_twip = vc.width_twip;
                    if let Some(ref vchars) = shaped_rtl_map {
                        if v_pos < vchars.len() && !cl.text.is_empty() {
                            cl.text = vchars[v_pos].to_string();
                        }
                    } else {
                        cl.text = vc.text;
                    }
                    reordered.push(cl);
                }
                clusters = reordered;
            }
        }

        let marker_cmd = if is_first_line {
            build_marker_cmd(baseline_off)
        } else {
            None
        };
        let mut inline_math_boxes = Vec::new();
        let mut inline_vector_scenes = Vec::new();
        let mut inline_charts = Vec::new();
        let mut prebuilt_cmds = prebuild_coalesced_line_commands(
            line_x,
            line_h,
            baseline_off,
            has_revision,
            &clusters,
            &inline_visuals,
            marker_cmd.as_ref(),
            &mut inline_math_boxes,
            &mut inline_vector_scenes,
            &mut inline_charts,
        );
        if is_first_line {
            if let Some((ref dc, ref init_txt, ref ff, b, it, ref col)) = drop_cap_solved {
                prebuilt_cmds.insert(
                    0,
                    DrawCmd::DrawGlyphCluster {
                        font_family: ff.clone(),
                        size_hps: dc.glyph_font_size_hps,
                        bold: b,
                        italic: it,
                        color_hex: col.clone(),
                        x: dc.glyph_x_twip,
                        baseline_y: dc.glyph_baseline_y_twip,
                        text: init_txt.clone(),
                    },
                );
            }
        }
        for ts in &p_style.tabs {
            if ts.kind == TabStopKind::Bar {
                prebuilt_cmds.push(DrawCmd::DrawLine {
                    x0: ts.pos,
                    y0: Twip::ZERO,
                    x1: ts.pos,
                    y1: line_h,
                    stroke_twip: Twip(12),
                    rgba_hex: def_r.color_hex.clone(),
                });
            }
        }
        let line_bk = slice
            .last()
            .map(|a| a.break_after)
            .unwrap_or(LineAfterBreak::None);
        lines.push(Arc::new(LaidOutLine {
            after_break: line_bk,
            utf8_start: slice.first().map(|a| a.utf8_start).unwrap_or(0),
            utf8_end: slice.last().map(|a| a.utf8_end).unwrap_or(0),
            x_twip: line_x,
            width_twip: Twip(max_w),
            height_twip: line_h,
            baseline_offset_twip: baseline_off,
            has_revision,
            referenced_footnotes,
            referenced_endnotes,
            referenced_comments,
            clusters,
            prebuilt_cmds,
            inline_math_boxes,
            inline_vector_scenes,
            inline_charts,
        }));

        start_idx = idx;
    }

    CachedParagraphLayout {
        lines,
        floating_anchors,
        field_dirty_mask: field_dirty,
        space_before: p_style.space_before,
        space_after: p_style.space_after,
        style_id: para.props.style_id.clone(),
        p_style,
    }
}

fn compute_word_line_box(
    p_style: &ResolvedParagraphStyle,
    max_asc: Twip,
    combined_h: Twip,
    tallest_single_run_h: Twip,
    doc_grid_pitch: Option<Twip>,
) -> (Twip, Twip) {
    match p_style.line_rule {
        LineRule::Exact => {
            let h = p_style.line_twip.0.max(20);
            let base = ((h * max_asc.0) / combined_h.0.max(1)).min(h);
            (Twip(h), Twip(base))
        }
        LineRule::AtLeast => {
            let raw = combined_h.0.max(p_style.line_twip.0);
            let snapped = if p_style.snap_to_grid {
                match doc_grid_pitch {
                    Some(pitch) => Twip(raw).snap_up_to_grid(pitch).0,
                    None => raw,
                }
            } else {
                raw
            };
            let extra = (snapped - combined_h.0).max(0);
            (Twip(snapped), Twip(max_asc.0 + extra / 2))
        }
        LineRule::Auto => {
            let extra_mult =
                ((tallest_single_run_h.0 as i64) * ((p_style.line_auto.0 - 240) as i64)) / 240;
            let raw = (combined_h.0 + (extra_mult as i32)).max(20);
            let snapped = if p_style.snap_to_grid {
                match doc_grid_pitch {
                    Some(pitch) => Twip(raw).snap_up_to_grid(pitch).0,
                    None => raw,
                }
            } else {
                raw
            };
            let grid_pad = (snapped - raw).max(0);
            (Twip(snapped), Twip(max_asc.0 + grid_pad / 2))
        }
    }
}

fn is_rtl_bidi_char(ch: char) -> bool {
    let u = ch as u32;
    (0x0590..=0x08FF).contains(&u) || (0xFB1D..=0xFEFF).contains(&u)
}

fn is_break_opportunity_with_policies(
    cur: char,
    next: Option<char>,
    korean_word_wrap: bool,
    kinsoku_enabled: bool,
    word_compat_slash: bool,
) -> bool {
    if cur == '\u{FFFC}' {
        return true;
    }
    let kin_pol = crate::kinsoku::KinsokuPolicy {
        enabled: kinsoku_enabled,
        ..crate::kinsoku::KinsokuPolicy::default()
    };
    if let Some(n) = next {
        if kinsoku_enabled
            && (crate::kinsoku::is_leading_prohibited(n, &kin_pol)
                || crate::kinsoku::is_trailing_prohibited(cur, &kin_pol)
                || is_kinsoku_non_starter(n)
                || is_kinsoku_non_ender(cur))
        {
            return false;
        }
        if cur == '/' || (cur == '.' && n == '(') {
            return false;
        }
        if cur == '-' && (n.is_ascii_digit() || n == '-') {
            return true;
        }
        if is_hangul_syllable(cur) {
            return !korean_word_wrap;
        }
        let c1 = crate::linebreak_uax14::classify_uax14_char(cur);
        let c2 = crate::linebreak_uax14::classify_uax14_char(n);
        if matches!(
            crate::linebreak_uax14::pair_break_rule(c1, c2, word_compat_slash),
            crate::linebreak_uax14::BreakAction::Mandatory
                | crate::linebreak_uax14::BreakAction::DirectAllowed
                | crate::linebreak_uax14::BreakAction::IndirectOnlyAfterSpace
        ) {
            return true;
        }
    }
    if cur == '\t' {
        return true;
    }
    if is_han_ideograph(cur) || is_japanese_kana(cur) {
        return true;
    }
    if is_hangul_syllable(cur) {
        return !korean_word_wrap;
    }
    false
}

fn is_hangul_syllable(ch: char) -> bool {
    let u = ch as u32;
    (0xAC00..=0xD7AF).contains(&u) || (0x1100..=0x11FF).contains(&u)
}

fn is_han_ideograph(ch: char) -> bool {
    let u = ch as u32;
    (0x4E00..=0x9FFF).contains(&u) || (0x3400..=0x4DBF).contains(&u)
}

fn is_japanese_kana(ch: char) -> bool {
    let u = ch as u32;
    (0x3040..=0x30FF).contains(&u)
}

fn is_fullwidth_cjk_or_hangul(ch: char) -> bool {
    is_hangul_syllable(ch) || is_han_ideograph(ch) || is_japanese_kana(ch)
}

fn is_kinsoku_non_starter(ch: char) -> bool {
    matches!(
        ch,
        ')' | ']'
            | '}'
            | ','
            | '.'
            | '!'
            | '?'
            | ':'
            | ';'
            | '。'
            | '、'
            | '」'
            | '』'
            | '】'
            | 'ー'
    )
}

fn is_kinsoku_non_ender(ch: char) -> bool {
    matches!(ch, '(' | '[' | '{' | '「' | '『' | '【')
}

struct FxHasher64(u64);

impl FxHasher64 {
    #[inline]
    fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }
}

impl Hasher for FxHasher64 {
    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }

    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        let mut h = self.0;
        let (chunks, remainder) = bytes.as_chunks::<8>();
        for &c in chunks {
            let w = u64::from_le_bytes(c);
            h = (h.rotate_left(5) ^ w).wrapping_mul(0x517c_c1b7_2722_0a95);
        }
        for &b in remainder {
            h = (h.rotate_left(5) ^ (b as u64)).wrapping_mul(0x517c_c1b7_2722_0a95);
        }
        self.0 = h;
    }

    #[inline]
    fn write_u64(&mut self, i: u64) {
        self.0 = (self.0.rotate_left(5) ^ i).wrapping_mul(0x517c_c1b7_2722_0a95);
    }

    #[inline]
    fn write_usize(&mut self, i: usize) {
        self.write_u64(i as u64);
    }

    #[inline]
    fn write_i32(&mut self, i: i32) {
        self.write_u64(i as u32 as u64);
    }

    #[inline]
    fn write_u8(&mut self, i: u8) {
        self.write_u64(i as u64);
    }
}

fn hash_xml_element(el: &XmlElement, h: &mut impl Hasher) {
    el.qname.hash(h);
    el.attrs.len().hash(h);
    for (k, v) in &el.attrs {
        k.hash(h);
        v.hash(h);
    }
    el.children.len().hash(h);
    for ch in &el.children {
        match ch {
            XmlNode::Element(sub) => {
                0u8.hash(h);
                hash_xml_element(sub, h);
            }
            XmlNode::Text(t) => {
                1u8.hash(h);
                t.hash(h);
            }
        }
    }
}

fn hash_run_items(runs: &[Run], h: &mut impl Hasher) {
    runs.len().hash(h);
    for r in runs {
        r.props.style_id.hash(h);
        r.props.toggles.0.hash(h);
        r.props.size_hps.map(|x| x.0).hash(h);
        r.props.size_cs_hps.map(|x| x.0).hash(h);
        r.props.color_hex.hash(h);
        r.props.theme_color.hash(h);
        if let Some(f) = &r.props.fonts {
            f.ascii.hash(h);
            f.east_asia.hash(h);
        }
        r.items.len().hash(h);
        for item in &r.items {
            match item {
                RunItem::Text(t) => {
                    0u8.hash(h);
                    t.hash(h);
                }
                RunItem::DeletedText(t) => {
                    1u8.hash(h);
                    t.hash(h);
                }
                RunItem::FootnoteReference { id, .. } => {
                    2u8.hash(h);
                    id.hash(h);
                }
                RunItem::EndnoteReference { id, .. } => {
                    3u8.hash(h);
                    id.hash(h);
                }
                RunItem::CommentReference { id, .. } => {
                    4u8.hash(h);
                    id.hash(h);
                }
                RunItem::Tab => 5u8.hash(h),
                RunItem::Break(k) => {
                    6u8.hash(h);
                    k.hash(h);
                }
                RunItem::Opaque(el) => {
                    7u8.hash(h);
                    hash_xml_element(el, h);
                }
            }
        }
    }
}

fn hash_paragraph_into(p: &Paragraph, pitch: Option<Twip>, h: &mut impl Hasher) {
    p.summary_mask.0.hash(h);
    p.props.style_id.hash(h);
    p.props.keep_next.hash(h);
    p.props.keep_lines.hash(h);
    p.props.page_break_before.hash(h);
    p.props.widow_control.hash(h);
    p.props.word_wrap.hash(h);
    p.props.snap_to_grid.hash(h);
    p.props.contextual_spacing.hash(h);
    p.props.num_id.hash(h);
    p.props.num_ilvl.hash(h);
    p.props.outline_lvl.hash(h);
    p.props.space_before.map(|x| x.0).hash(h);
    p.props.space_after.map(|x| x.0).hash(h);
    p.props.line_spacing_auto.map(|x| x.0).hash(h);
    p.props.line_spacing_twip.map(|x| x.0).hash(h);
    (p.props.line_rule.map(|r| r as u8)).hash(h);
    p.props.indent_left.map(|x| x.0).hash(h);
    p.props.indent_right.map(|x| x.0).hash(h);
    p.props.indent_first_line.map(|x| x.0).hash(h);
    p.props.indent_hanging.map(|x| x.0).hash(h);
    (p.props.justification.map(|j| j as u8)).hash(h);
    pitch.map(|x| x.0).hash(h);

    p.inlines.len().hash(h);
    for node in &p.inlines {
        match node {
            InlineNode::Run(r) => {
                0u8.hash(h);
                hash_run_items(std::slice::from_ref(r), h);
            }
            InlineNode::Inserted { meta, runs, .. } => {
                1u8.hash(h);
                meta.author.hash(h);
                hash_run_items(runs, h);
            }
            InlineNode::Deleted { meta, runs, .. } => {
                2u8.hash(h);
                meta.author.hash(h);
                hash_run_items(runs, h);
            }
            InlineNode::MovedFrom { meta, runs, .. } => {
                3u8.hash(h);
                meta.author.hash(h);
                hash_run_items(runs, h);
            }
            InlineNode::MovedTo { meta, runs, .. } => {
                4u8.hash(h);
                meta.author.hash(h);
                hash_run_items(runs, h);
            }
            InlineNode::BookmarkStart { id, name, .. } => {
                5u8.hash(h);
                id.hash(h);
                name.hash(h);
            }
            InlineNode::BookmarkEnd { id, .. } => {
                6u8.hash(h);
                id.hash(h);
            }
            InlineNode::CommentRangeStart { id, .. } => {
                7u8.hash(h);
                id.hash(h);
            }
            InlineNode::CommentRangeEnd { id, .. } => {
                8u8.hash(h);
                id.hash(h);
            }
            InlineNode::Opaque(el) => {
                9u8.hash(h);
                hash_xml_element(el, h);
            }
        }
    }
}

fn hash_block_into(b: &Block, pitch: Option<Twip>, h: &mut impl Hasher) {
    match b {
        Block::Paragraph(p) => {
            1u8.hash(h);
            hash_paragraph_into(p, pitch, h);
        }
        Block::Table(t) => {
            2u8.hash(h);
            t.summary_mask.0.hash(h);
            for w in &t.tbl_grid {
                w.0.hash(h);
            }
            t.rows.len().hash(h);
            for r in &t.rows {
                r.is_header.hash(h);
                r.cant_split.hash(h);
                r.cells.len().hash(h);
                for c in &r.cells {
                    c.width_twip.map(|x| x.0).hash(h);
                    c.shading_fill_hex.hash(h);
                    c.grid_span.hash(h);
                    (c.v_merge.map(|v| v as u8)).hash(h);
                    (c.v_align as u8).hash(h);
                    for cb in &c.blocks {
                        hash_block_into(cb, pitch, h);
                    }
                }
            }
        }
        Block::Opaque(el) => {
            3u8.hash(h);
            hash_xml_element(el, h);
        }
    }
}

#[inline]
fn mix_cached_block_hash(base_hash: u64, pitch: Option<Twip>) -> u64 {
    let p_bits = match pitch {
        Some(t) => (t.0 as u32 as u64) | (1u64 << 32),
        None => 0,
    };
    (base_hash.rotate_left(5) ^ p_bits).wrapping_mul(0x517c_c1b7_2722_0a95)
}

#[inline]
fn hash_block_fast(b: &Block, pitch: Option<Twip>) -> u64 {
    match b {
        Block::Paragraph(p) if p.content_hash != 0 => mix_cached_block_hash(p.content_hash, pitch),
        Block::Table(t) if t.content_hash != 0 => mix_cached_block_hash(t.content_hash, pitch),
        _ => {
            let mut h = FxHasher64::new();
            hash_block_into(b, pitch, &mut h);
            h.finish()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use docx4_xml::XmlLimits;

    #[test]
    fn trailing_spaces_hang_past_right_margin_without_wrapping() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>
  <w:p><w:r><w:t>Hello                         </w:t></w:r></w:p>
  <w:sectPr><w:pgSz w:w="3000" w:h="5000"/><w:pgMar w:top="500" w:bottom="500" w:left="1000" w:right="1000"/></w:sectPr>
</w:body></w:document>"#
            .as_bytes();
        let doc = docx4_model::parse_document_xml(xml, &XmlLimits::default()).unwrap();
        let mut engine = LayoutEngine::default();
        let pages = engine.layout_document(&doc, &StyleSheet::default(), &DeterministicFontOracle);
        assert_eq!(pages.len(), 1);
        assert_eq!(pages[0].placed_lines.len(), 1);
    }

    #[test]
    fn widow_control_moves_three_line_paragraph_whole_instead_of_splitting_two_plus_one() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>
  <w:p><w:r><w:t>문단1-1줄</w:t><w:br/><w:t>문단1-2줄</w:t></w:r></w:p>
  <w:p><w:r><w:t>문단2-1줄</w:t><w:br/><w:t>문단2-2줄</w:t><w:br/><w:t>문단2-3줄</w:t></w:r></w:p>
  <w:sectPr><w:pgSz w:w="5200" w:h="2050"/><w:pgMar w:top="500" w:bottom="500" w:left="1000" w:right="1000"/></w:sectPr>
</w:body></w:document>"#
            .as_bytes();
        let doc = docx4_model::parse_document_xml(xml, &XmlLimits::default()).unwrap();
        let mut engine = LayoutEngine::default();
        let pages = engine.layout_document(&doc, &StyleSheet::default(), &DeterministicFontOracle);
        assert_eq!(pages.len(), 2);
        assert!(pages[0].placed_lines.iter().all(|pl| pl.block_index == 0));
        assert!(pages[1].placed_lines.iter().all(|pl| pl.block_index == 1));
    }

    #[test]
    fn two_column_section_and_two_pass_numpages_fields_converge() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>
  <w:p><w:fldSimple w:instr="PAGE"/><w:r><w:t> / </w:t></w:r><w:fldSimple w:instr="NUMPAGES"/></w:p>
  <w:p><w:r><w:t>1단 텍스트 줄</w:t><w:br/><w:t>2번째 줄</w:t><w:br/><w:t>3번째 줄</w:t></w:r></w:p>
  <w:p><w:pPr><w:pageBreakBefore/></w:pPr><w:r><w:t>2페이지 텍스트</w:t></w:r></w:p>
  <w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:bottom="1440" w:left="1440" w:right="1440"/><w:cols w:num="2" w:space="720" w:sep="1"/></w:sectPr>
</w:body></w:document>"#
            .as_bytes();
        let doc = docx4_model::parse_document_xml(xml, &XmlLimits::default()).unwrap();
        let mut engine = LayoutEngine::default();
        let res = engine.layout_document_with_stories(
            &doc,
            &StyleSheet::default(),
            &DeterministicFontOracle,
            &MultiStoryContext::default(),
        );
        assert_eq!(res.layout_passes_executed, 2);
        assert_eq!(res.pages.len(), 1);
    }

    #[test]
    fn phase4_hit_test_routes_into_group_textbox_paragraphs_and_omath_subatoms() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document><w:body>
  <w:p>
    <w:r>
      <w:drawing>
        <wp:inline distT="0" distB="0" distL="0" distR="0">
          <wp:extent cx="4572000" cy="1524000"/>
          <wp:docPr id="1" name="DiagramGroup"/>
          <a:graphic>
            <a:graphicData>
              <wpg:wgp>
                <wpg:grpSpPr>
                  <a:xfrm>
                    <a:off x="0" y="0"/><a:ext cx="4572000" cy="1524000"/>
                    <a:chOff x="0" y="0"/><a:chExt cx="4572000" cy="1524000"/>
                  </a:xfrm>
                </wpg:grpSpPr>
                <wps:wsp>
                  <wps:cNvPr id="77" name="ParserBox"/>
                  <wps:spPr>
                    <a:xfrm><a:off x="0" y="0"/><a:ext cx="2057400" cy="1143000"/></a:xfrm>
                    <a:prstGeom prst="roundRect"><a:avLst/></a:prstGeom>
                    <a:solidFill><a:srgbClr val="E8F0FE"/></a:solidFill>
                    <a:ln w="19050"><a:solidFill><a:srgbClr val="1F4E79"/></a:solidFill></a:ln>
                  </wps:spPr>
                  <wps:txbx>
                    <w:txbxContent>
                      <w:p><w:r><w:t>벡터상자A</w:t></w:r></w:p>
                      <w:p><w:r><w:t>두번째문단</w:t></w:r></w:p>
                    </w:txbxContent>
                  </wps:txbx>
                  <wps:bodyPr anchor="t" lIns="91440" tIns="45720" rIns="91440" bIns="45720"/>
                </wps:wsp>
                <wps:wsp>
                  <wps:cNvPr id="88" name="FlowArrow"/>
                  <wps:spPr>
                    <a:xfrm><a:off x="2171700" y="342900"/><a:ext cx="1943100" cy="457200"/></a:xfrm>
                    <a:prstGeom prst="rightArrow"><a:avLst/></a:prstGeom>
                    <a:solidFill><a:srgbClr val="2F5597"/></a:solidFill>
                  </wps:spPr>
                </wps:wsp>
              </wpg:wgp>
            </a:graphicData>
          </a:graphic>
        </wp:inline>
      </w:drawing>
    </w:r>
  </w:p>
  <w:p>
    <m:oMathPara>
      <m:oMath>
        <m:r><m:t>f(x)=</m:t></m:r>
        <m:f>
          <m:num><m:sSup><m:e><m:r><m:t>x</m:t></m:r></m:e><m:sup><m:r><m:t>2</m:t></m:r></m:sup></m:sSup></m:num>
          <m:den><m:rad><m:deg><m:r><m:t>3</m:t></m:r></m:deg><m:e><m:r><m:t>y+1</m:t></m:r></m:e></m:rad></m:den>
        </m:f>
      </m:oMath>
    </m:oMathPara>
  </w:p>
  <w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:bottom="1440" w:left="1440" w:right="1440"/></w:sectPr>
</w:body></w:document>"#
            .as_bytes();
        let doc = docx4_model::parse_document_xml(xml, &XmlLimits::default()).unwrap();
        let mut engine = LayoutEngine::default();
        let pages = engine.layout_document(&doc, &StyleSheet::default(), &DeterministicFontOracle);
        assert_eq!(pages.len(), 1);
        let p0 = &pages[0];
        assert_eq!(p0.placed_shapes.len(), 1);
        assert_eq!(p0.placed_math_boxes.len(), 1);

        let hit_idx = PageHitIndex::build(p0);

        let tb_line_p1 = p0
            .placed_lines
            .iter()
            .find(|pl| pl.container.textbox_coords() == Some((77, 1, 1)))
            .expect("expected second paragraph inside shape 77 textbox");
        let probe_tb_x = tb_line_p1.origin_x + Twip(220);
        let probe_tb_y = tb_line_p1.y_top + Twip(80);
        let tb_hit = hit_idx.hit_test_twip(p0, probe_tb_x, probe_tb_y).unwrap();
        assert_eq!(tb_hit.container.textbox_coords(), Some((77, 1, 1)));
        assert_eq!(
            Some(tb_hit.clone()),
            hit_test_page_linear_baseline(p0, probe_tb_x, probe_tb_y)
        );

        let sh = &p0.placed_shapes[0];
        let arrow_hit = hit_idx
            .hit_test_shape_twip(p0, sh.origin_x + Twip(4100), sh.origin_y + Twip(850))
            .expect("expected hit on FlowArrow shape 88");
        assert_eq!(arrow_hit.shape_id, 88);
        assert_eq!(arrow_hit.group_depth, 1);

        let mb = &p0.placed_math_boxes[0];
        let sup_atom = mb
            .math
            .hit_atoms
            .iter()
            .find(|a| a.role == MathAtomRole::Superscript)
            .expect("expected Superscript atom");
        let sup_pt_x = mb.origin_x + Twip((sup_atom.bounds.min_x.0 + sup_atom.bounds.max_x.0) / 2);
        let sup_pt_y = mb.top_y() + Twip((sup_atom.bounds.min_y.0 + sup_atom.bounds.max_y.0) / 2);
        let sup_hit = hit_idx.hit_test_twip(p0, sup_pt_x, sup_pt_y).unwrap();
        assert!(sup_hit.container.is_omath_atom());
        let (expr_i, _, role) = sup_hit.container.omath_coords().unwrap();
        assert_eq!(expr_i, 0);
        assert_eq!(role, MathAtomRole::Superscript);
        assert_eq!(
            Some(sup_hit),
            hit_test_page_linear_baseline(p0, sup_pt_x, sup_pt_y)
        );

        let rad_atom = mb
            .math
            .hit_atoms
            .iter()
            .find(|a| a.role == MathAtomRole::Radicand)
            .expect("expected Radicand atom");
        let rad_pt_x = mb.origin_x + Twip((rad_atom.bounds.min_x.0 + rad_atom.bounds.max_x.0) / 2);
        let rad_pt_y = mb.top_y() + Twip((rad_atom.bounds.min_y.0 + rad_atom.bounds.max_y.0) / 2);
        let rad_hit = hit_idx.hit_test_twip(p0, rad_pt_x, rad_pt_y).unwrap();
        assert_eq!(
            rad_hit.container.omath_coords().map(|c| c.2),
            Some(MathAtomRole::Radicand)
        );
    }

    #[test]
    fn incremental_188_page_relayout_matches_cold_layout_bit_for_bit() {
        let mut xml = String::with_capacity(420_000);
        xml.push_str(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?><w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:body>",
        );
        for i in 0..3760 {
            xml.push_str(&format!(
                "<w:p><w:pPr><w:spacing w:after=\"140\" w:line=\"276\" w:lineRule=\"auto\"/></w:pPr><w:r><w:t>Clause {:04}: Deterministic multi-story incremental layout checkpoint verification across 188-page legal contract paragraphs with Korean 한글 조판 검증 and widow control invariants.</w:t></w:r></w:p>",
                i
            ));
        }
        xml.push_str(
            "<w:sectPr><w:pgSz w:w=\"11906\" w:h=\"16838\"/><w:pgMar w:top=\"1440\" w:bottom=\"1440\" w:left=\"1440\" w:right=\"1440\"/></w:sectPr></w:body></w:document>",
        );
        let mut doc =
            docx4_model::parse_document_xml(xml.as_bytes(), &XmlLimits::default()).unwrap();
        let styles = StyleSheet::default();
        let stories = MultiStoryContext::default();

        let mut warm_engine = LayoutEngine::default();
        let initial = warm_engine.layout_document_incremental(
            &doc,
            &styles,
            &DeterministicFontOracle,
            &stories,
        );
        assert!(
            initial.pages.len() >= 180,
            "expected ~188 pages, got {}",
            initial.pages.len()
        );

        for &target_idx in &[5usize, 1880, 3755] {
            if let Block::Paragraph(p) = &mut doc.body.blocks[target_idx] {
                if let Some(InlineNode::Run(r)) = p.inlines.first_mut() {
                    r.items = vec![RunItem::Text(format!(
                        "Edited Clause {:04}: Updated real-time keystroke payload verifying 100% bit-for-bit cold vs incremental page output equivalence!",
                        target_idx
                    ))];
                }
                p.recompute_summary_mask();
            }

            let inc = warm_engine.layout_document_incremental(
                &doc,
                &styles,
                &DeterministicFontOracle,
                &stories,
            );
            assert!(
                inc.recomputed_pages <= 3,
                "expected <= 3 recomputed pages on single edit at {}, got {}",
                target_idx,
                inc.recomputed_pages
            );
            assert_eq!(
                inc.reused_prefix_pages + inc.recomputed_pages + inc.reused_suffix_pages,
                inc.pages.len()
            );

            let mut cold_engine = LayoutEngine::default();
            let cold = cold_engine.layout_document_with_stories(
                &doc,
                &styles,
                &DeterministicFontOracle,
                &stories,
            );
            assert_eq!(inc.pages.len(), cold.pages.len());
            for (p_i, (inc_p, cold_p)) in inc.pages.iter().zip(cold.pages.iter()).enumerate() {
                assert_eq!(
                    inc_p.as_ref(),
                    cold_p,
                    "bit-for-bit mismatch on page {} after editing block {}",
                    p_i,
                    target_idx
                );
            }
        }
    }

    #[test]
    fn section_start_applies_space_before_and_chart_hit_testing_resolves_series_points() {
        let chart_xml =
            br#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart">
          <c:chart>
            <c:title><c:tx><c:v>Quarterly Sales</c:v></c:tx></c:title>
            <c:plotArea>
              <c:barChart>
                <c:barDir val="col"/><c:grouping val="clustered"/>
                <c:ser>
                  <c:tx><c:v>APAC</c:v></c:tx>
                  <c:cat><c:strRef><c:strCache>
                    <c:pt idx="0"><c:v>Q1</c:v></c:pt><c:pt idx="1"><c:v>Q2</c:v></c:pt>
                  </c:strCache></c:strRef></c:cat>
                  <c:val><c:numRef><c:numCache>
                    <c:pt idx="0"><c:v>120</c:v></c:pt><c:pt idx="1"><c:v>180</c:v></c:pt>
                  </c:numCache></c:numRef></c:val>
                </c:ser>
              </c:barChart>
            </c:plotArea>
          </c:chart>
        </c:chartSpace>"#;
        let cmodel = docx4_chart::parse_chart_space_xml(chart_xml, &XmlLimits::default()).unwrap();

        let doc_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"
            xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"
            xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"
            xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"
            xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><w:body>
  <w:p><w:pPr><w:spacing w:before="220" w:after="100"/></w:pPr><w:r><w:t>First Section Heading</w:t></w:r></w:p>
  <w:p><w:r><w:drawing><wp:inline><wp:extent cx="3429000" cy="2286000"/><a:graphic><a:graphicData><c:chart r:id="rIdChart1"/></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>
  <w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:bottom="1440" w:left="1440" w:right="1440"/></w:sectPr>
</w:body></w:document>"#
            .as_bytes();
        let doc = docx4_model::parse_document_xml(doc_xml, &XmlLimits::default()).unwrap();
        let mut stories = MultiStoryContext::default();
        stories
            .charts
            .insert("rIdChart1".to_string(), Arc::new(cmodel));

        let mut eng = LayoutEngine::default();
        let res = eng.layout_document_with_stories(
            &doc,
            &StyleSheet::default(),
            &DeterministicFontOracle,
            &stories,
        );
        let p0 = &res.pages[0];
        assert_eq!(p0.placed_lines[0].y_top, Twip(1440 + 220));
        assert_eq!(p0.placed_charts.len(), 1);

        let pc = &p0.placed_charts[0];
        let hb1 = &pc.chart.hit_points[1];
        let probe_x = pc.origin_x + Twip((hb1.bounds.min_x.0 + hb1.bounds.max_x.0) / 2);
        let probe_y = pc.origin_y + Twip((hb1.bounds.min_y.0 + hb1.bounds.max_y.0) / 2);
        let hit_idx = PageHitIndex::build(p0);
        let ch_hit = hit_idx
            .hit_test_chart_twip(p0, probe_x, probe_y)
            .expect("expected hit on APAC Q2 bar");
        assert_eq!(ch_hit.series_name, "APAC");
        assert_eq!(ch_hit.label, "Q2");
        assert_eq!(ch_hit.y_value, 180.0);
    }
}
