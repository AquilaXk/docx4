// SPDX-License-Identifier: MIT OR Apache-2.0
//! Phase 2 Multi-Story, Multi-Section, Multi-Column, 2-Pass Field, List Numbering, and Floating
//! ECMA-376 Fixed-Point Layout & Pagination Engine.

#![forbid(unsafe_code)]

pub mod bidi_layout;
mod calibrated_font_metrics;
pub mod columns_balance;
mod drawing_anchor_flow;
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
mod preset_shapes_parametric;
pub mod ruby;
pub mod smartart_algorithms;
pub mod spatial_hit_index;
pub mod tab_leader_solver;
pub mod table_autofit;
mod table_border_grid_solver;
pub mod table_split_engine;
pub mod textbox_chain;
pub mod typography_engine;
pub mod vertical_tbrl;
pub mod view_modes;
mod wordart_warp;
pub mod wrap_polygon;

use std::collections::HashMap;
use std::sync::Arc;

use docx4_chart::{ChartSpaceModel, CompiledChart};
use docx4_drawing::DrawingScene;
use docx4_image::DecodedImage;
use docx4_model::{CommentsStory, DrawingSpec, HeaderFooterStory, NotesStory, TabLeaderKind};
use docx4_numbering::NumberingSheet;
use docx4_omml::{LaidOutMath, MathAtomRole};
use docx4_style::ResolvedParagraphStyle;
use docx4_ttf::TrueTypeFont;
use docx4_units::{
    AabbTwip, DashPatternBits, FenwickIndex, FieldDirtyMask, HalfPt, PointTwip, Twip,
};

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
    pub default_tab_stop_twip: i32,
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
        let total_h = (((asc_u + desc_u + gap_u) * size_twip) + upem / 2) / upem;
        let baseline_asc_u = if self.use_typo_metrics && self.s_typo_ascender > 0 {
            self.s_typo_ascender as i64
        } else {
            asc_u
        };
        let baseline_asc = (((baseline_asc_u * size_twip) + upem / 2) / upem).min(total_h);
        let raw_desc = ((desc_u * size_twip) + upem / 2) / upem;
        let eff_desc = (total_h - baseline_asc).max(raw_desc);
        (
            Twip(baseline_asc as i32),
            Twip(eff_desc as i32),
            Twip(total_h.max(20) as i32),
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

mod engine_cache;
mod floating_stories;
pub mod font_registry;
mod hit_test;
mod line_break_hash;
mod line_emit;
mod pagination_core;
mod paragraph_layout;
mod table_layout;

pub use engine_cache::{
    IncrementalLayoutResult, LayoutEngine, SelectionHighlightRect, PARA_CACHE_MAX_ENTRIES,
};
pub use font_registry::{
    DeterministicFontOracle, EmbeddedFontSlot, SharedFontDb, SharedFontFace, TrueTypeFontRegistry,
    MAX_SHARED_FONT_FAMILIES,
};
pub use hit_test::{
    caret_visual_rect, hit_test_page, hit_test_page_linear_baseline, selection_visual_rects,
    PageHitIndex, ViewportHitIndex,
};
pub use paragraph_layout::{layout_paragraph, layout_paragraph_ex};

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

#[cfg(test)]
mod tests {
    use super::*;
    use docx4_model::*;
    use docx4_style::*;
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

    #[test]
    fn opentype_vertical_metrics_uses_win_ascent_when_use_typo_false_and_typo_when_true() {
        let carlito = OpenTypeVerticalMetrics::default_calibri_like();
        let (asc_win, _desc_win, total_win) = carlito.scaled_vertical_twips(HalfPt(22));
        // When use_typo_metrics == false, baseline uses us_win_ascent (1950), not s_typo_ascender (1536).
        // (1950 * 220 + 1024) / 2048 = 209; (2500 * 220 + 1024) / 2048 = 269.
        assert_eq!(asc_win, Twip(209));
        assert_eq!(total_win, Twip(269));

        let mut typo = carlito;
        typo.use_typo_metrics = true;
        let (asc_typo, _desc_typo, _total_typo) = typo.scaled_vertical_twips(HalfPt(22));
        assert!(asc_typo < asc_win);
    }

    #[test]
    fn empty_paragraph_uses_ppr_rpr_size_and_floating_table_honors_tblp_pr() {
        let doc_xml = br#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>
  <w:p><w:pPr><w:rPr><w:sz w:val="16"/></w:rPr></w:pPr></w:p>
  <w:p><w:r><w:t>Before</w:t><w:br w:clear="all"/><w:t>After</w:t></w:r></w:p>
  <w:tbl>
    <w:tblPr><w:tblpPr w:horzAnchor="margin" w:vertAnchor="margin" w:tblpX="120" w:tblpY="1000"/></w:tblPr>
    <w:tblGrid><w:gridCol w:w="1440"/></w:tblGrid>
    <w:tr><w:tc><w:p><w:r><w:t>Cell</w:t></w:r></w:p></w:tc></w:tr>
  </w:tbl>
  <w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:bottom="1440" w:left="1440" w:right="1440"/></w:sectPr>
</w:body></w:document>"#;
        let doc = docx4_model::parse_document_xml(doc_xml, &XmlLimits::default()).unwrap();
        let mut eng = LayoutEngine::default();
        let res = eng.layout_document_with_stories(
            &doc,
            &StyleSheet::default(),
            &DeterministicFontOracle,
            &MultiStoryContext::default(),
        );
        let p0 = &res.pages[0];
        // Empty paragraph with sz=16 (8pt) is strictly shorter than default 11pt (~269 twips).
        assert!(p0.placed_lines[0].line.height_twip.0 < 230);
        // <w:br w:clear="all"/> broke "Before" and "After" onto 2 separate lines.
        assert!(p0.placed_lines.len() >= 3);
        // Floating table honors tblpY=1000 relative to top margin 1440 -> y >= 2440.
        let cell_y = p0.commands.iter().find_map(|c| match c {
            DrawCmd::DrawGlyphCluster {
                text, baseline_y, ..
            } if text.contains("Cell") => Some(baseline_y.0),
            _ => None,
        });
        assert!(cell_y.unwrap_or(0) >= 2440);
    }
}
