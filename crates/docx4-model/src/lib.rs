// SPDX-License-Identifier: MIT OR Apache-2.0
//! Phase 1 Multi-Story Lossless WordprocessingML AST (`document.xml`, `header*.xml`, `footer*.xml`,
//! `footnotes.xml`, `endnotes.xml`, `comments.xml`, `settings.xml`) with automatic 64-bit
//! `BlockSummaryMask` Zone-Map + 32-bit inline Bloom signature computation.

#![forbid(unsafe_code)]

mod builders;
mod cow_diff;
mod opc_ext;
pub mod prop_bits;
mod sdt_binding;
mod vml_forms_glossary;

pub use builders::{
    DocumentBuilder, ParagraphBuilder, RunBuilder, SectionBuilder, TableBuilder, TableCellBuilder,
    TableRowBuilder,
};
pub use cow_diff::{
    diff_block_fingerprints, BlockDiffOp, BlockDiffPlan, BlockFingerprint, CowDocumentSnapshot,
};
pub use opc_ext::OpcPackageModelExt;
pub use prop_bits::{
    cascade_run_props, ParagraphPropsBits, ParagraphPropsDelta, RunPropsBits, RunPropsDelta,
};

pub use sdt_binding::{
    apply_custom_xml_bindings_to_document_tree, evaluate_custom_xml_xpath,
    extract_all_sdt_controls, parse_sdt_element, serialize_sdt_control, update_custom_xml_xpath,
    SdtControl, SdtDataBinding, SdtKind, SdtListItem, SdtLockPolicy, SdtPrChildSlot,
};
pub use vml_forms_glossary::{
    convert_vml_shape_to_drawing_scene, extract_all_legacy_form_fields, extract_all_vml_shapes,
    parse_css_length_to_twip, parse_custom_xml_entries, parse_ffdata_element,
    parse_glossary_document_xml, parse_vml_shape_element, serialize_ffdata_element,
    BuildingBlockEntry, CustomXmlItem, GlossaryCatalog, LegacyFormField, LegacyFormKind,
    VmlPrimitiveKind, VmlShapeModel,
};

use std::hash::{Hash, Hasher};

use docx4_drawing::DrawingScene;
use docx4_omml::extract_omml_plain_tokens;
use docx4_units::{BlockSummaryMask, HalfPt, Line240, ToggleBitset16, Twip};
#[cfg(test)]
use docx4_xml::XmlLimits;
use docx4_xml::{NamespaceRegistry, XmlElement, XmlNode};
use parser::parse_run;

mod parser;
mod serializer;
mod stories;
pub use parser::{parse_block, parse_document_xml, parse_on_off, parse_p_pr, parse_r_pr};
pub use serializer::{
    extract_child_runs_from_element, extract_drawing_spec, serialize_block, serialize_document_xml,
    serialize_p_pr, serialize_r_pr,
};
pub use stories::{
    CommentEntry, CommentsStory, DocumentSettings, HeaderFooterRef, HeaderFooterSlot,
    HeaderFooterStory, NoteEntry, NotesStory, StoryKind,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WordDocument {
    pub declaration: Option<String>,
    pub root_qname: String,
    pub root_attrs: Vec<(String, String)>,
    pub namespaces: NamespaceRegistry,
    pub pre_body_elements: Vec<XmlElement>,
    pub body: Body,
    pub post_body_elements: Vec<XmlElement>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Body {
    pub attrs: Vec<(String, String)>,
    pub blocks: Vec<Block>,
    pub final_sect_pr: Option<SectPr>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(clippy::large_enum_variant)]
pub enum Block {
    Paragraph(Paragraph),
    Table(Table),
    Sdt(BlockSdt),
    Opaque(XmlElement),
}

impl Block {
    #[inline]
    pub fn summary_mask(&self) -> BlockSummaryMask {
        match self {
            Block::Paragraph(p) => p.summary_mask,
            Block::Table(t) => t.summary_mask,
            Block::Sdt(s) => s.summary_mask,
            Block::Opaque(el) => {
                let mut m = BlockSummaryMask::new();
                if el.local_name() == "oMathPara" || el.local_name() == "oMath" {
                    let flags = if el.local_name() == "oMathPara" {
                        BlockSummaryMask::HAS_OMATH | BlockSummaryMask::HAS_OMATH_PARA
                    } else {
                        BlockSummaryMask::HAS_OMATH
                    };
                    m.insert_flag(flags);
                    let mt = extract_omml_plain_tokens(el);
                    m.insert_bloom_text(&mt);
                    if mt.chars().any(|c| ('\u{AC00}'..='\u{D7AF}').contains(&c)) {
                        m.insert_flag(BlockSummaryMask::HAS_HANGUL);
                    }
                }
                m
            }
        }
    }

    pub fn recompute_summary_mask(&mut self) {
        match self {
            Block::Paragraph(p) => p.recompute_summary_mask(),
            Block::Table(t) => t.recompute_summary_mask(),
            Block::Sdt(s) => s.recompute_summary_mask(),
            Block::Opaque(_) => {}
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Paragraph {
    pub attrs: Vec<(String, String)>,
    pub props: ParagraphProps,
    pub inlines: Vec<InlineNode>,
    pub summary_mask: BlockSummaryMask,
    pub content_hash: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineRule {
    Auto,
    Exact,
    AtLeast,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ModelBorderEdge {
    pub val: String,
    pub sz_eighth_pt: u16,
    pub space_pt: u16,
    pub color_hex: Option<String>,
    pub theme_color: Option<String>,
    pub theme_tint: Option<u8>,
    pub theme_shade: Option<u8>,
}

impl ModelBorderEdge {
    pub fn is_none_or_nil(&self) -> bool {
        matches!(self.val.as_str(), "none" | "nil" | "")
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Hash)]
pub struct ParagraphBorders {
    pub top: Option<ModelBorderEdge>,
    pub bottom: Option<ModelBorderEdge>,
    pub left: Option<ModelBorderEdge>,
    pub right: Option<ModelBorderEdge>,
    pub between: Option<ModelBorderEdge>,
    pub bar: Option<ModelBorderEdge>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TabStopKind {
    Clear,
    Left,
    Center,
    Right,
    Decimal,
    Bar,
    Num,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TabLeaderKind {
    None,
    Dot,
    Hyphen,
    Underscore,
    Heavy,
    MiddleDot,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TabStopSpec {
    pub pos: Twip,
    pub kind: TabStopKind,
    pub leader: TabLeaderKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Hash)]
pub struct FrameProps {
    pub drop_cap: Option<String>,
    pub lines: Option<u8>,
    pub w: Option<Twip>,
    pub h: Option<Twip>,
    pub h_space: Option<Twip>,
    pub v_space: Option<Twip>,
    pub wrap: Option<String>,
    pub x: Option<Twip>,
    pub y: Option<Twip>,
    pub x_align: Option<String>,
    pub y_align: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct UnderlineSpec {
    pub val: String,
    pub color_hex: Option<String>,
    pub theme_color: Option<String>,
    pub theme_tint: Option<u8>,
    pub theme_shade: Option<u8>,
}

impl UnderlineSpec {
    pub fn is_active(&self) -> bool {
        !matches!(self.val.as_str(), "none" | "nil" | "")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VertAlignRun {
    Baseline,
    Superscript,
    Subscript,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SectionLineNumberSpec {
    pub count_by: u16,
    pub start: u16,
    pub distance: Option<Twip>,
    pub restart: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Hash)]
pub struct SectionPageBorders {
    pub offset_from: String,
    pub display: String,
    pub top: Option<ModelBorderEdge>,
    pub bottom: Option<ModelBorderEdge>,
    pub left: Option<ModelBorderEdge>,
    pub right: Option<ModelBorderEdge>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TableBordersSpec {
    pub top: Option<ModelBorderEdge>,
    pub bottom: Option<ModelBorderEdge>,
    pub left: Option<ModelBorderEdge>,
    pub right: Option<ModelBorderEdge>,
    pub inside_h: Option<ModelBorderEdge>,
    pub inside_v: Option<ModelBorderEdge>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CellBordersSpec {
    pub top: Option<ModelBorderEdge>,
    pub bottom: Option<ModelBorderEdge>,
    pub left: Option<ModelBorderEdge>,
    pub right: Option<ModelBorderEdge>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CellMarginsSpec {
    pub top: Option<Twip>,
    pub bottom: Option<Twip>,
    pub left: Option<Twip>,
    pub right: Option<Twip>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedTableProps {
    pub style_id: Option<String>,
    pub borders: TableBordersSpec,
    pub cell_margins: CellMarginsSpec,
    pub layout_fixed: bool,
    pub bidi_visual: bool,
    pub indent_left: Twip,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ParsedCellProps {
    pub borders: CellBordersSpec,
    pub margins: CellMarginsSpec,
}

pub fn word_highlight_name_to_hex(name: &str) -> Option<&'static str> {
    match name {
        "yellow" => Some("FFFF00"),
        "green" => Some("00FF00"),
        "cyan" => Some("00FFFF"),
        "magenta" => Some("FF00FF"),
        "blue" => Some("0000FF"),
        "red" => Some("FF0000"),
        "darkBlue" => Some("000080"),
        "darkCyan" => Some("008080"),
        "darkGreen" => Some("008000"),
        "darkMagenta" => Some("800080"),
        "darkRed" => Some("800000"),
        "darkYellow" => Some("808000"),
        "darkGray" => Some("808080"),
        "lightGray" => Some("C0C0C0"),
        "black" => Some("000000"),
        "white" => Some("FFFFFF"),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Justification {
    Start,
    Center,
    End,
    Both,
    Distribute,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ParagraphProps {
    pub present: bool,
    pub attrs: Vec<(String, String)>,
    pub style_id: Option<String>,
    pub keep_next: Option<bool>,
    pub keep_lines: Option<bool>,
    pub page_break_before: Option<bool>,
    pub widow_control: Option<bool>,
    pub word_wrap: Option<bool>,
    pub snap_to_grid: Option<bool>,
    pub contextual_spacing: Option<bool>,
    pub num_id: Option<i32>,
    pub num_ilvl: Option<u8>,
    pub outline_lvl: Option<u8>,
    pub space_before: Option<Twip>,
    pub space_after: Option<Twip>,
    pub line_spacing_twip: Option<Twip>,
    pub line_spacing_auto: Option<Line240>,
    pub line_rule: Option<LineRule>,
    pub indent_left: Option<Twip>,
    pub indent_right: Option<Twip>,
    pub indent_first_line: Option<Twip>,
    pub indent_hanging: Option<Twip>,
    pub justification: Option<Justification>,
    pub borders: Option<ParagraphBorders>,
    pub shading_fill_hex: Option<String>,
    pub tabs: Vec<TabStopSpec>,
    pub frame_pr: Option<FrameProps>,
    pub suppress_line_numbers: Option<bool>,
    pub suppress_auto_hyphens: Option<bool>,
    pub bidi: Option<bool>,
    pub kinsoku: Option<bool>,
    pub overflow_punct: Option<bool>,
    pub top_line_punct: Option<bool>,
    pub auto_space_de: Option<bool>,
    pub auto_space_dn: Option<bool>,
    pub sect_pr: Option<SectPr>,
    pub residual_children: Vec<XmlElement>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FontSlots {
    pub ascii: Option<String>,
    pub h_ansi: Option<String>,
    pub east_asia: Option<String>,
    pub cs: Option<String>,
    pub ascii_theme: Option<String>,
    pub h_ansi_theme: Option<String>,
    pub east_asia_theme: Option<String>,
    pub cs_theme: Option<String>,
    pub hint: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RunProps {
    pub present: bool,
    pub attrs: Vec<(String, String)>,
    pub style_id: Option<String>,
    pub fonts: Option<FontSlots>,
    /// Bit-packed tri-state ECMA-376 §17.7.3 toggle properties!
    pub toggles: ToggleBitset16,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub caps: Option<bool>,
    pub small_caps: Option<bool>,
    pub strike: Option<bool>,
    pub vanish: Option<bool>,
    pub size_hps: Option<HalfPt>,
    pub size_cs_hps: Option<HalfPt>,
    pub color_hex: Option<String>,
    pub theme_color: Option<String>,
    pub theme_tint: Option<u8>,
    pub theme_shade: Option<u8>,
    pub underline: Option<UnderlineSpec>,
    pub vert_align: Option<VertAlignRun>,
    pub highlight: Option<String>,
    pub shading_fill_hex: Option<String>,
    pub char_spacing_twip: Option<Twip>,
    pub char_scale_pct: Option<u16>,
    pub dstrike: Option<bool>,
    pub residual_children: Vec<XmlElement>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Run {
    pub attrs: Vec<(String, String)>,
    pub props: RunProps,
    pub items: Vec<RunItem>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunItem {
    Text(String),
    DeletedText(String),
    Tab,
    Break(Option<String>),
    FootnoteReference {
        id: i32,
        extra_attrs: Vec<(String, String)>,
    },
    EndnoteReference {
        id: i32,
        extra_attrs: Vec<(String, String)>,
    },
    CommentReference {
        id: String,
        extra_attrs: Vec<(String, String)>,
    },
    Opaque(XmlElement),
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RevisionMeta {
    pub id: String,
    pub author: String,
    pub date: Option<String>,
    pub extra_attrs: Vec<(String, String)>,
    /// Exact interleaved child order (`true` = `w:r` from `runs`, `false` = element from `residual`).
    /// Empty means standard order (all `runs` followed by all `residual`).
    pub child_order: Vec<bool>,
}

/// Typed `<w:hyperlink>` inline container preserving exact child order and residual attributes.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HyperlinkInline {
    pub r_id: Option<String>,
    pub anchor: Option<String>,
    pub tooltip: Option<String>,
    pub tgt_frame: Option<String>,
    pub history: Option<bool>,
    pub extra_attrs: Vec<(String, String)>,
    pub children: Vec<InlineNode>,
}

impl HyperlinkInline {
    pub fn new_external(r_id: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            r_id: Some(r_id.into()),
            children: vec![InlineNode::Run(Run {
                attrs: Vec::new(),
                props: RunProps::default(),
                items: vec![RunItem::Text(text.into())],
            })],
            ..Self::default()
        }
    }

    pub fn new_anchor(anchor: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            anchor: Some(anchor.into()),
            children: vec![InlineNode::Run(Run {
                attrs: Vec::new(),
                props: RunProps::default(),
                items: vec![RunItem::Text(text.into())],
            })],
            ..Self::default()
        }
    }

    pub fn plain_text(&self) -> String {
        let mut s = String::new();
        append_inlines_visible_text(&self.children, &mut s);
        s
    }

    pub fn set_r_id(&mut self, r_id: Option<String>) {
        self.r_id = r_id;
    }

    pub fn set_anchor(&mut self, anchor: Option<String>) {
        self.anchor = anchor;
    }

    pub fn set_tooltip(&mut self, tooltip: Option<String>) {
        self.tooltip = tooltip;
    }

    /// Replaces the displayed text of the hyperlink while preserving non-run inline markers
    /// (such as bookmarks/comments) and the first run's formatting when available.
    pub fn set_plain_text(&mut self, text: impl Into<String>) {
        replace_inline_container_text(&mut self.children, text.into());
    }
}

/// Typed `<w:fldSimple>` inline container preserving exact child order and attributes.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SimpleFieldInline {
    pub instr: String,
    pub fld_lock: Option<bool>,
    pub dirty: Option<bool>,
    pub extra_attrs: Vec<(String, String)>,
    pub children: Vec<InlineNode>,
}

impl SimpleFieldInline {
    pub fn new(instr: impl Into<String>, cached_text: impl Into<String>) -> Self {
        Self {
            instr: instr.into(),
            children: vec![InlineNode::Run(Run {
                attrs: Vec::new(),
                props: RunProps::default(),
                items: vec![RunItem::Text(cached_text.into())],
            })],
            ..Self::default()
        }
    }

    pub fn plain_text(&self) -> String {
        let mut s = String::new();
        append_inlines_visible_text(&self.children, &mut s);
        s
    }

    pub fn set_instr(&mut self, instr: impl Into<String>) {
        self.instr = instr.into();
    }

    pub fn set_cached_text(&mut self, text: impl Into<String>) {
        replace_inline_container_text(&mut self.children, text.into());
    }
}

/// Typed `<w:smartTag>` inline container preserving `<w:smartTagPr>` and exact child order.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SmartTagInline {
    pub uri: Option<String>,
    pub element: String,
    pub extra_attrs: Vec<(String, String)>,
    pub smart_tag_pr: Option<XmlElement>,
    pub children: Vec<InlineNode>,
}

impl SmartTagInline {
    pub fn new(uri: Option<String>, element: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            uri,
            element: element.into(),
            children: vec![InlineNode::Run(Run {
                attrs: Vec::new(),
                props: RunProps::default(),
                items: vec![RunItem::Text(text.into())],
            })],
            ..Self::default()
        }
    }

    pub fn plain_text(&self) -> String {
        let mut s = String::new();
        append_inlines_visible_text(&self.children, &mut s);
        s
    }

    pub fn set_element(&mut self, element: impl Into<String>) {
        self.element = element.into();
    }

    pub fn set_uri(&mut self, uri: Option<String>) {
        self.uri = uri;
    }

    pub fn set_plain_text(&mut self, text: impl Into<String>) {
        replace_inline_container_text(&mut self.children, text.into());
    }
}

/// Exact child slot order inside `<w:sdt>`, preserving unknown/extension children losslessly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SdtChildSlot {
    SdtPr,
    SdtEndPr,
    SdtContent,
    Unknown(XmlElement),
}

/// Typed inline `<w:sdt>` structured document tag preserving `<w:sdtPr>`, `<w:sdtEndPr>`,
/// unknown direct `<w:sdt>` children, and exact `<w:sdtContent>` inline child order.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InlineSdt {
    pub attrs: Vec<(String, String)>,
    pub sdt_pr: Option<XmlElement>,
    pub sdt_end_pr: Option<XmlElement>,
    pub content_attrs: Vec<(String, String)>,
    pub children: Vec<InlineNode>,
    pub child_slots: Vec<SdtChildSlot>,
}

impl InlineSdt {
    pub fn new(alias: Option<&str>, tag: Option<&str>, text: impl Into<String>) -> Self {
        let mut sdt = Self {
            children: vec![InlineNode::Run(Run {
                attrs: Vec::new(),
                props: RunProps::default(),
                items: vec![RunItem::Text(text.into())],
            })],
            ..Self::default()
        };
        if let Some(a) = alias {
            sdt.set_alias(Some(a));
        }
        if let Some(t) = tag {
            sdt.set_tag(Some(t));
        }
        sdt
    }

    pub fn alias(&self) -> Option<&str> {
        sdt_pr_val_attr(self.sdt_pr.as_ref(), "alias")
    }

    pub fn tag(&self) -> Option<&str> {
        sdt_pr_val_attr(self.sdt_pr.as_ref(), "tag")
    }

    pub fn set_alias(&mut self, alias: Option<&str>) {
        set_sdt_pr_val_attr(&mut self.sdt_pr, "w:alias", alias);
    }

    pub fn set_tag(&mut self, tag: Option<&str>) {
        set_sdt_pr_val_attr(&mut self.sdt_pr, "w:tag", tag);
    }

    pub fn plain_text(&self) -> String {
        let mut s = String::new();
        append_inlines_visible_text(&self.children, &mut s);
        s
    }

    pub fn set_plain_text(&mut self, text: impl Into<String>) {
        replace_inline_container_text(&mut self.children, text.into());
    }
}

/// Typed block-level `<w:sdt>` structured document tag preserving `<w:sdtPr>`, `<w:sdtEndPr>`,
/// unknown direct `<w:sdt>` children, and exact `<w:sdtContent>` block order.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BlockSdt {
    pub attrs: Vec<(String, String)>,
    pub sdt_pr: Option<XmlElement>,
    pub sdt_end_pr: Option<XmlElement>,
    pub content_attrs: Vec<(String, String)>,
    pub blocks: Vec<Block>,
    pub child_slots: Vec<SdtChildSlot>,
    pub summary_mask: BlockSummaryMask,
    pub content_hash: u64,
}

impl BlockSdt {
    pub fn new(alias: Option<&str>, tag: Option<&str>, blocks: Vec<Block>) -> Self {
        let mut sdt = Self {
            blocks,
            ..Self::default()
        };
        if let Some(a) = alias {
            sdt.set_alias(Some(a));
        }
        if let Some(t) = tag {
            sdt.set_tag(Some(t));
        }
        sdt.recompute_summary_mask();
        sdt
    }

    pub fn alias(&self) -> Option<&str> {
        sdt_pr_val_attr(self.sdt_pr.as_ref(), "alias")
    }

    pub fn tag(&self) -> Option<&str> {
        sdt_pr_val_attr(self.sdt_pr.as_ref(), "tag")
    }

    pub fn set_alias(&mut self, alias: Option<&str>) {
        set_sdt_pr_val_attr(&mut self.sdt_pr, "w:alias", alias);
    }

    pub fn set_tag(&mut self, tag: Option<&str>) {
        set_sdt_pr_val_attr(&mut self.sdt_pr, "w:tag", tag);
    }

    pub fn plain_text(&self) -> String {
        let mut out = String::new();
        for blk in &self.blocks {
            match blk {
                Block::Paragraph(p) => {
                    let t = p.plain_text();
                    if !t.is_empty() {
                        if !out.is_empty() {
                            out.push('\n');
                        }
                        out.push_str(&t);
                    }
                }
                Block::Table(tbl) => {
                    for row in &tbl.rows {
                        for cell in &row.cells {
                            for cb in &cell.blocks {
                                if let Block::Paragraph(cp) = cb {
                                    let t = cp.plain_text();
                                    if !t.is_empty() {
                                        if !out.is_empty() {
                                            out.push('\t');
                                        }
                                        out.push_str(&t);
                                    }
                                }
                            }
                        }
                    }
                }
                Block::Sdt(inner) => {
                    let t = inner.plain_text();
                    if !t.is_empty() {
                        if !out.is_empty() {
                            out.push('\n');
                        }
                        out.push_str(&t);
                    }
                }
                Block::Opaque(_) => {}
            }
        }
        out
    }

    pub fn recompute_summary_mask(&mut self) {
        let mut mask = BlockSummaryMask::new();
        if let Some(t) = self.tag() {
            mask.insert_bloom_token(t);
        }
        if let Some(a) = self.alias() {
            mask.insert_bloom_token(a);
        }
        for b in &mut self.blocks {
            b.recompute_summary_mask();
            mask = mask.union(b.summary_mask());
        }
        self.summary_mask = mask;
        self.content_hash = compute_block_sdt_fast_hash(self);
    }
}

fn sdt_pr_val_attr<'a>(sdt_pr: Option<&'a XmlElement>, local: &str) -> Option<&'a str> {
    let pr = sdt_pr?;
    for c in pr.child_elements() {
        if c.local_name() == local {
            return c.attr("w:val").or_else(|| c.attr("val"));
        }
    }
    None
}

fn set_sdt_pr_val_attr(sdt_pr: &mut Option<XmlElement>, qname: &str, value: Option<&str>) {
    let local = qname.split_once(':').map(|x| x.1).unwrap_or(qname);
    match value {
        Some(v) => {
            let pr = sdt_pr.get_or_insert_with(|| XmlElement::new("w:sdtPr"));
            for node in &mut pr.children {
                if let XmlNode::Element(el) = node {
                    if el.local_name() == local {
                        el.set_attr("w:val", v);
                        return;
                    }
                }
            }
            let mut el = XmlElement::new(qname);
            el.set_attr("w:val", v);
            pr.children.push(XmlNode::Element(el));
        }
        None => {
            if let Some(pr) = sdt_pr.as_mut() {
                pr.children
                    .retain(|n| !matches!(n, XmlNode::Element(el) if el.local_name() == local));
            }
        }
    }
}

fn replace_inline_container_text(children: &mut Vec<InlineNode>, new_text: String) {
    let mut updated = false;
    let mut out = Vec::with_capacity(children.len().max(1));
    for node in children.drain(..) {
        match node {
            InlineNode::Run(mut r) => {
                if !updated {
                    r.items = vec![RunItem::Text(new_text.clone())];
                    out.push(InlineNode::Run(r));
                    updated = true;
                }
            }
            other => out.push(other),
        }
    }
    if !updated {
        out.push(InlineNode::Run(Run {
            attrs: Vec::new(),
            props: RunProps::default(),
            items: vec![RunItem::Text(new_text)],
        }));
    }
    *children = out;
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(clippy::large_enum_variant)]
pub enum InlineNode {
    Run(Run),
    Inserted {
        meta: RevisionMeta,
        runs: Vec<Run>,
        residual: Vec<XmlElement>,
    },
    Deleted {
        meta: RevisionMeta,
        runs: Vec<Run>,
        residual: Vec<XmlElement>,
    },
    MovedFrom {
        meta: RevisionMeta,
        runs: Vec<Run>,
        residual: Vec<XmlElement>,
    },
    MovedTo {
        meta: RevisionMeta,
        runs: Vec<Run>,
        residual: Vec<XmlElement>,
    },
    BookmarkStart {
        id: String,
        name: String,
        extra_attrs: Vec<(String, String)>,
    },
    BookmarkEnd {
        id: String,
        extra_attrs: Vec<(String, String)>,
    },
    CommentRangeStart {
        id: String,
        extra_attrs: Vec<(String, String)>,
    },
    CommentRangeEnd {
        id: String,
        extra_attrs: Vec<(String, String)>,
    },
    Hyperlink(HyperlinkInline),
    SimpleField(SimpleFieldInline),
    Sdt(InlineSdt),
    SmartTag(SmartTagInline),
    Opaque(XmlElement),
}

/// Exact child slot order inside `<w:tbl>`, preserving interleaved markers (e.g. bookmarks) losslessly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TableChildSlot {
    TblPr,
    TblGrid,
    Row(usize),
    Extra(usize),
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Table {
    pub tbl_pr: Option<XmlElement>,
    pub tbl_grid: Vec<Twip>,
    pub tbl_grid_raw: Option<XmlElement>,
    pub rows: Vec<TableRow>,
    pub extra_children: Vec<XmlElement>,
    pub child_slots: Vec<TableChildSlot>,
    pub summary_mask: BlockSummaryMask,
    pub content_hash: u64,
}

impl Table {
    pub fn recompute_summary_mask(&mut self) {
        let mut mask = BlockSummaryMask::new();
        mask.insert_flag(BlockSummaryMask::HAS_TABLE);
        for row in &mut self.rows {
            for cell in &mut row.cells {
                if cell.v_merge.is_some() {
                    mask.insert_flag(BlockSummaryMask::HAS_VMERGE);
                }
                for b in &mut cell.blocks {
                    b.recompute_summary_mask();
                    mask = mask.union(b.summary_mask());
                }
            }
        }
        self.summary_mask = mask;
        self.content_hash = compute_table_fast_hash(self);
    }

    pub fn extract_props(&self) -> ParsedTableProps {
        let mut out = ParsedTableProps {
            style_id: None,
            borders: TableBordersSpec::default(),
            cell_margins: CellMarginsSpec::default(),
            layout_fixed: false,
            bidi_visual: false,
            indent_left: Twip::ZERO,
        };
        if let Some(pr) = &self.tbl_pr {
            for c in pr.child_elements() {
                match c.qname.as_str() {
                    "w:tblStyle" => out.style_id = c.attr("w:val").map(str::to_string),
                    "w:bidiVisual" => out.bidi_visual = parse_on_off(c),
                    "w:tblLayout" => out.layout_fixed = c.attr("w:type") == Some("fixed"),
                    "w:tblInd" => {
                        if c.attr("w:type").map(|t| t == "dxa").unwrap_or(true) {
                            if let Some(w) = c.attr("w:w").and_then(|v| v.parse::<i32>().ok()) {
                                out.indent_left = Twip(w);
                            }
                        }
                    }
                    "w:tblBorders" => {
                        for bc in c.child_elements() {
                            let edge = parse_border_edge_el(bc);
                            match bc.local_name() {
                                "top" => out.borders.top = Some(edge),
                                "bottom" => out.borders.bottom = Some(edge),
                                "left" | "start" => out.borders.left = Some(edge),
                                "right" | "end" => out.borders.right = Some(edge),
                                "insideH" => out.borders.inside_h = Some(edge),
                                "insideV" => out.borders.inside_v = Some(edge),
                                _ => {}
                            }
                        }
                    }
                    "w:tblCellMar" => {
                        out.cell_margins = parse_cell_margins_el(c);
                    }
                    _ => {}
                }
            }
        }
        out
    }
}

impl TableCell {
    pub fn extract_props(&self) -> ParsedCellProps {
        let mut out = ParsedCellProps::default();
        if let Some(pr) = &self.tc_pr {
            for c in pr.child_elements() {
                match c.qname.as_str() {
                    "w:tcBorders" => {
                        for bc in c.child_elements() {
                            let edge = parse_border_edge_el(bc);
                            match bc.local_name() {
                                "top" => out.borders.top = Some(edge),
                                "bottom" => out.borders.bottom = Some(edge),
                                "left" | "start" => out.borders.left = Some(edge),
                                "right" | "end" => out.borders.right = Some(edge),
                                _ => {}
                            }
                        }
                    }
                    "w:tcMar" => {
                        out.margins = parse_cell_margins_el(c);
                    }
                    _ => {}
                }
            }
        }
        out
    }
}

fn parse_border_edge_el(el: &XmlElement) -> ModelBorderEdge {
    ModelBorderEdge {
        val: el.attr("w:val").unwrap_or("none").to_string(),
        sz_eighth_pt: el
            .attr("w:sz")
            .and_then(|v| v.parse::<u16>().ok())
            .unwrap_or(0),
        space_pt: el
            .attr("w:space")
            .and_then(|v| v.parse::<u16>().ok())
            .unwrap_or(0),
        color_hex: el
            .attr("w:color")
            .filter(|c| *c != "auto")
            .map(str::to_string),
        theme_color: el.attr("w:themeColor").map(str::to_string),
        theme_tint: el
            .attr("w:themeTint")
            .and_then(|v| u8::from_str_radix(v, 16).ok()),
        theme_shade: el
            .attr("w:themeShade")
            .and_then(|v| u8::from_str_radix(v, 16).ok()),
    }
}

fn serialize_border_edge_el(tag: &str, edge: &ModelBorderEdge) -> XmlElement {
    let mut el = XmlElement::new(tag);
    el.set_attr("w:val", &edge.val);
    if edge.sz_eighth_pt > 0 {
        el.set_attr("w:sz", edge.sz_eighth_pt.to_string());
    }
    if edge.space_pt > 0 {
        el.set_attr("w:space", edge.space_pt.to_string());
    }
    if let Some(c) = &edge.color_hex {
        el.set_attr("w:color", c);
    } else if edge.theme_color.is_none() && !edge.is_none_or_nil() {
        el.set_attr("w:color", "auto");
    }
    if let Some(tc) = &edge.theme_color {
        el.set_attr("w:themeColor", tc);
    }
    if let Some(tt) = edge.theme_tint {
        el.set_attr("w:themeTint", format!("{:02X}", tt));
    }
    if let Some(ts) = edge.theme_shade {
        el.set_attr("w:themeShade", format!("{:02X}", ts));
    }
    el
}

fn parse_cell_margins_el(el: &XmlElement) -> CellMarginsSpec {
    let mut m = CellMarginsSpec::default();
    for mc in el.child_elements() {
        if mc.attr("w:type").map(|t| t == "dxa").unwrap_or(true) {
            if let Some(w) = mc.attr("w:w").and_then(|v| v.parse::<i32>().ok()) {
                match mc.local_name() {
                    "top" => m.top = Some(Twip(w)),
                    "bottom" => m.bottom = Some(Twip(w)),
                    "left" | "start" => m.left = Some(Twip(w)),
                    "right" | "end" => m.right = Some(Twip(w)),
                    _ => {}
                }
            }
        }
    }
    m
}

/// Exact child slot order inside `<w:tr>`, preserving `<w:tblPrEx>`, `<w:sdt>`, and other unmodeled children.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TableRowChildSlot {
    TrPr,
    Cell(usize),
    Unknown(XmlElement),
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TableRow {
    pub attrs: Vec<(String, String)>,
    pub tr_pr: Option<XmlElement>,
    pub is_header: bool,
    pub cant_split: bool,
    pub cells: Vec<TableCell>,
    pub child_slots: Vec<TableRowChildSlot>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VMergeState {
    Restart,
    Continue,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CellVAlign {
    #[default]
    Top,
    Center,
    Bottom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SectionBreakKind {
    #[default]
    NextPage,
    Continuous,
    EvenPage,
    OddPage,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnLayoutSpec {
    pub num_cols: usize,
    pub equal_width: bool,
    pub space: Twip,
    pub draw_separator: bool,
    /// `(width_twip, space_after_twip)` when `equal_width == false`.
    pub custom_cols: Vec<(Twip, Twip)>,
}

impl Default for ColumnLayoutSpec {
    fn default() -> Self {
        Self {
            num_cols: 1,
            equal_width: true,
            space: Twip(720),
            draw_separator: false,
            custom_cols: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrawingWrapMode {
    Inline,
    WrapSquare,
    WrapTight,
    WrapTopAndBottom,
    WrapNone,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrawingHAlign {
    Offset(Twip),
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrawingSpec {
    pub is_anchor: bool,
    pub wrap_mode: DrawingWrapMode,
    pub behind_doc: bool,
    pub width_twip: Twip,
    pub height_twip: Twip,
    pub h_align: DrawingHAlign,
    pub h_rel_page: bool,
    pub v_offset_twip: Twip,
    pub v_rel_page: bool,
    pub dist_top: Twip,
    pub dist_bottom: Twip,
    pub dist_left: Twip,
    pub dist_right: Twip,
    pub embed_rel_id: Option<String>,
    pub chart_rel_id: Option<String>,
    pub diagram_data_rel_id: Option<String>,
    pub diagram_layout_rel_id: Option<String>,
    pub shape_fill_hex: Option<String>,
    pub shape_stroke_hex: Option<String>,
    pub caption_text: Option<String>,
    pub vector_scene: Option<DrawingScene>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TableCell {
    pub attrs: Vec<(String, String)>,
    pub tc_pr: Option<XmlElement>,
    pub width_twip: Option<Twip>,
    pub shading_fill_hex: Option<String>,
    pub grid_span: u32,
    pub v_merge: Option<VMergeState>,
    pub v_align: CellVAlign,
    pub blocks: Vec<Block>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SectPr {
    pub break_kind: SectionBreakKind,
    pub page_width: Twip,
    pub page_height: Twip,
    pub margin_top: Twip,
    pub margin_bottom: Twip,
    pub margin_left: Twip,
    pub margin_right: Twip,
    pub header_margin: Twip,
    pub footer_margin: Twip,
    pub title_pg: bool,
    pub cols: ColumnLayoutSpec,
    pub header_footer_refs: Vec<HeaderFooterRef>,
    pub line_pitch: Option<Twip>,
    pub ln_num_type: Option<SectionLineNumberSpec>,
    pub pg_borders: Option<SectionPageBorders>,
    pub no_endnote: bool,
    pub raw: XmlElement,
}

impl Default for SectPr {
    fn default() -> Self {
        let mut raw = XmlElement::new("w:sectPr");
        let mut pg_sz = XmlElement::new("w:pgSz");
        pg_sz.set_attr("w:w", "11906");
        pg_sz.set_attr("w:h", "16838");
        let mut pg_mar = XmlElement::new("w:pgMar");
        pg_mar.set_attr("w:top", "1440");
        pg_mar.set_attr("w:right", "1440");
        pg_mar.set_attr("w:bottom", "1440");
        pg_mar.set_attr("w:left", "1440");
        pg_mar.set_attr("w:header", "720");
        pg_mar.set_attr("w:footer", "720");
        raw.children.push(XmlNode::Element(pg_sz));
        raw.children.push(XmlNode::Element(pg_mar));
        Self {
            break_kind: SectionBreakKind::NextPage,
            page_width: Twip(11906),
            page_height: Twip(16838),
            margin_top: Twip(1440),
            margin_bottom: Twip(1440),
            margin_left: Twip(1440),
            margin_right: Twip(1440),
            header_margin: Twip(720),
            footer_margin: Twip(720),
            title_pg: false,
            cols: ColumnLayoutSpec::default(),
            header_footer_refs: Vec::new(),
            line_pitch: None,
            ln_num_type: None,
            pg_borders: None,
            no_endnote: false,
            raw,
        }
    }
}

impl Paragraph {
    pub fn plain_text(&self) -> String {
        let mut s = String::new();
        append_inlines_visible_text(&self.inlines, &mut s);
        s
    }

    /// Rebuilds the 64-bit Zone-Map flags + 32-bit inline Bloom signature for `O(1)` query pruning.
    pub fn recompute_summary_mask(&mut self) {
        let mut mask = BlockSummaryMask::new();
        if let Some(sid) = &self.props.style_id {
            mask.insert_flag(BlockSummaryMask::HAS_CUSTOM_STYLE);
            mask.insert_bloom_token(sid);
            let low = sid.to_ascii_lowercase();
            if low.starts_with("heading") || low.starts_with("제목") {
                mask.insert_flag(BlockSummaryMask::HAS_OUTLINE_HEADING);
            }
        }
        if self.props.num_id.unwrap_or(0) > 0 {
            mask.insert_flag(BlockSummaryMask::HAS_NUMBERING);
        }
        if self.props.outline_lvl.is_some() {
            mask.insert_flag(BlockSummaryMask::HAS_OUTLINE_HEADING);
        }
        if let Some(sp) = &self.props.sect_pr {
            if sp.cols.num_cols > 1 {
                mask.insert_flag(BlockSummaryMask::HAS_MULTI_COLUMN);
            }
        }
        if self.props.page_break_before == Some(true) {
            mask.insert_flag(BlockSummaryMask::HAS_PAGE_BREAK);
        }
        if self.props.keep_next == Some(true) {
            mask.insert_flag(BlockSummaryMask::HAS_KEEP_NEXT);
        }
        if self.props.keep_lines == Some(true) {
            mask.insert_flag(BlockSummaryMask::HAS_KEEP_LINES);
        }
        if self.props.sect_pr.is_some() {
            mask.insert_flag(BlockSummaryMask::HAS_SECT_BREAK);
        }

        index_inlines_into_mask(&self.inlines, &mut mask);
        self.summary_mask = mask;
        self.content_hash = compute_paragraph_fast_hash(self);
    }
}

fn append_inlines_visible_text(inlines: &[InlineNode], s: &mut String) {
    for node in inlines {
        match node {
            InlineNode::Run(r) => append_run_visible_text(r, s),
            InlineNode::Inserted { runs, .. } | InlineNode::MovedTo { runs, .. } => {
                for r in runs {
                    append_run_visible_text(r, s);
                }
            }
            InlineNode::Hyperlink(hl) => append_inlines_visible_text(&hl.children, s),
            InlineNode::SimpleField(fld) => append_inlines_visible_text(&fld.children, s),
            InlineNode::Sdt(sdt) => append_inlines_visible_text(&sdt.children, s),
            InlineNode::SmartTag(st) => append_inlines_visible_text(&st.children, s),
            InlineNode::Opaque(el) if el.qname == "w:hyperlink" || el.qname == "w:fldSimple" => {
                for c in el.child_elements() {
                    if c.qname == "w:r" {
                        let r = parse_run(c, false);
                        append_run_visible_text(&r, s);
                    }
                }
            }
            InlineNode::Opaque(el)
                if el.local_name() == "oMath" || el.local_name() == "oMathPara" =>
            {
                let mt = extract_omml_plain_tokens(el);
                if !mt.is_empty() {
                    if !s.is_empty() && !s.ends_with(' ') {
                        s.push(' ');
                    }
                    s.push_str(&mt);
                }
            }
            _ => {}
        }
    }
}

fn index_inlines_into_mask(inlines: &[InlineNode], mask: &mut BlockSummaryMask) {
    for node in inlines {
        match node {
            InlineNode::Run(r) => index_run_into_mask(r, mask),
            InlineNode::Inserted { meta, runs, .. } => {
                mask.insert_flag(BlockSummaryMask::HAS_INS);
                mask.insert_bloom_token(&meta.author);
                for r in runs {
                    index_run_into_mask(r, mask);
                }
            }
            InlineNode::Deleted { meta, runs, .. } => {
                mask.insert_flag(BlockSummaryMask::HAS_DEL);
                mask.insert_bloom_token(&meta.author);
                for r in runs {
                    index_run_into_mask(r, mask);
                }
            }
            InlineNode::MovedFrom { meta, runs, .. } | InlineNode::MovedTo { meta, runs, .. } => {
                mask.insert_flag(BlockSummaryMask::HAS_MOVE);
                mask.insert_bloom_token(&meta.author);
                for r in runs {
                    index_run_into_mask(r, mask);
                }
            }
            InlineNode::BookmarkStart { name, .. } => {
                mask.insert_flag(BlockSummaryMask::HAS_BOOKMARK);
                mask.insert_bloom_token(name);
            }
            InlineNode::BookmarkEnd { .. } => {
                mask.insert_flag(BlockSummaryMask::HAS_BOOKMARK);
            }
            InlineNode::CommentRangeStart { id, .. } | InlineNode::CommentRangeEnd { id, .. } => {
                mask.insert_flag(BlockSummaryMask::HAS_COMMENT);
                mask.insert_bloom_token(id);
            }
            InlineNode::Hyperlink(hl) => {
                mask.insert_flag(BlockSummaryMask::HAS_HYPERLINK);
                if let Some(a) = &hl.anchor {
                    mask.insert_bloom_token(a);
                }
                index_inlines_into_mask(&hl.children, mask);
            }
            InlineNode::SimpleField(fld) => {
                mask.insert_flag(BlockSummaryMask::HAS_FIELD);
                mask.insert_bloom_text(&fld.instr);
                index_inlines_into_mask(&fld.children, mask);
            }
            InlineNode::Sdt(sdt) => {
                if let Some(t) = sdt.tag() {
                    mask.insert_bloom_token(t);
                }
                if let Some(a) = sdt.alias() {
                    mask.insert_bloom_token(a);
                }
                index_inlines_into_mask(&sdt.children, mask);
            }
            InlineNode::SmartTag(st) => {
                mask.insert_bloom_token(&st.element);
                index_inlines_into_mask(&st.children, mask);
            }
            InlineNode::Opaque(el) => {
                if el.qname == "w:hyperlink" {
                    mask.insert_flag(BlockSummaryMask::HAS_HYPERLINK);
                    for c in el.child_elements() {
                        if c.qname == "w:r" {
                            index_run_into_mask(&parse_run(c, false), mask);
                        }
                    }
                } else if el.qname == "w:fldSimple" {
                    mask.insert_flag(BlockSummaryMask::HAS_FIELD);
                    for c in el.child_elements() {
                        if c.qname == "w:r" {
                            index_run_into_mask(&parse_run(c, false), mask);
                        }
                    }
                } else if el.local_name() == "oMathPara" || el.local_name() == "oMath" {
                    let flags = if el.local_name() == "oMathPara" {
                        BlockSummaryMask::HAS_OMATH | BlockSummaryMask::HAS_OMATH_PARA
                    } else {
                        BlockSummaryMask::HAS_OMATH
                    };
                    mask.insert_flag(flags);
                    let mt = extract_omml_plain_tokens(el);
                    mask.insert_bloom_text(&mt);
                    if mt.chars().any(|c| ('\u{AC00}'..='\u{D7AF}').contains(&c)) {
                        mask.insert_flag(BlockSummaryMask::HAS_HANGUL);
                    }
                }
            }
        }
    }
}

fn index_run_into_mask(r: &Run, mask: &mut BlockSummaryMask) {
    if let Some(rs) = &r.props.style_id {
        mask.insert_bloom_token(rs);
    }
    for item in &r.items {
        match item {
            RunItem::Text(t) | RunItem::DeletedText(t) => {
                mask.insert_bloom_text(t);
                if t.chars().any(|c| ('\u{AC00}'..='\u{D7AF}').contains(&c)) {
                    mask.insert_flag(BlockSummaryMask::HAS_HANGUL);
                }
            }
            RunItem::Break(Some(b)) if b == "page" => {
                mask.insert_flag(BlockSummaryMask::HAS_PAGE_BREAK);
            }
            RunItem::FootnoteReference { .. } => {
                mask.insert_flag(BlockSummaryMask::HAS_FOOTNOTE_REF);
            }
            RunItem::EndnoteReference { .. } => {
                mask.insert_flag(BlockSummaryMask::HAS_ENDNOTE_REF);
            }
            RunItem::CommentReference { id, .. } => {
                mask.insert_flag(BlockSummaryMask::HAS_COMMENT);
                mask.insert_bloom_token(id);
            }
            RunItem::Opaque(el) => {
                if el.qname == "w:drawing"
                    || el.qname == "mc:AlternateContent"
                    || el.qname == "w:pict"
                {
                    mask.insert_flag(BlockSummaryMask::HAS_DRAWING);
                    if let Some(ds) = extract_drawing_spec(el) {
                        if ds.is_anchor {
                            mask.insert_flag(BlockSummaryMask::HAS_FLOATING_ANCHOR);
                        }
                        if ds.chart_rel_id.is_some() {
                            mask.insert_flag(BlockSummaryMask::HAS_CHART);
                        }
                        if ds.diagram_data_rel_id.is_some() {
                            mask.insert_flag(BlockSummaryMask::HAS_SMARTART);
                        }
                        if let Some(vs) = &ds.vector_scene {
                            mask.insert_flag(vs.summary_flags);
                            for sh in &vs.shapes {
                                if let Some(tb) = &sh.textbox {
                                    for pel in &tb.paragraph_elements {
                                        let inner_b = parse_block(pel);
                                        *mask = mask.union(inner_b.summary_mask());
                                    }
                                }
                            }
                        }
                    }
                } else if el.qname == "w:fldChar" || el.qname == "w:instrText" {
                    mask.insert_flag(BlockSummaryMask::HAS_FIELD);
                }
            }
            _ => {}
        }
    }
}

fn append_run_visible_text(r: &Run, out: &mut String) {
    for item in &r.items {
        match item {
            RunItem::Text(t) => out.push_str(t),
            RunItem::Tab => out.push('\t'),
            RunItem::Break(_) => out.push('\n'),
            RunItem::FootnoteReference { id, .. } => {
                out.push_str(&format!("[{}]", id));
            }
            RunItem::Opaque(el) if el.qname == "w:drawing" || el.qname == "mc:AlternateContent" => {
                if let Some(ds) = extract_drawing_spec(el) {
                    if let Some(vs) = &ds.vector_scene {
                        for sh in &vs.shapes {
                            if let Some(tb) = &sh.textbox {
                                for pel in &tb.paragraph_elements {
                                    if let Block::Paragraph(tp) = parse_block(pel) {
                                        let t = tp.plain_text();
                                        if !t.is_empty() {
                                            if !out.is_empty() && !out.ends_with(' ') {
                                                out.push(' ');
                                            }
                                            out.push_str(&t);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

struct ModelFxHasher64(u64);

impl ModelFxHasher64 {
    #[inline]
    fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }
}

impl Hasher for ModelFxHasher64 {
    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }

    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        let mut h = self.0;
        let (chunks, rem) = bytes.as_chunks::<8>();
        for &c in chunks {
            let w = u64::from_le_bytes(c);
            h = (h.rotate_left(5) ^ w).wrapping_mul(0x517c_c1b7_2722_0a95);
        }
        for &b in rem {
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

fn hash_model_xml_el(el: &XmlElement, h: &mut ModelFxHasher64) {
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
                hash_model_xml_el(sub, h);
            }
            XmlNode::Text(t) => {
                1u8.hash(h);
                t.hash(h);
            }
        }
    }
}

fn hash_model_runs(runs: &[Run], h: &mut ModelFxHasher64) {
    runs.len().hash(h);
    for r in runs {
        r.props.style_id.hash(h);
        r.props.toggles.0.hash(h);
        r.props.size_hps.map(|x| x.0).hash(h);
        r.props.size_cs_hps.map(|x| x.0).hash(h);
        r.props.color_hex.hash(h);
        r.props.theme_color.hash(h);
        r.props.underline.hash(h);
        r.props.vert_align.hash(h);
        r.props.highlight.hash(h);
        r.props.shading_fill_hex.hash(h);
        r.props.char_spacing_twip.map(|x| x.0).hash(h);
        r.props.char_scale_pct.hash(h);
        r.props.dstrike.hash(h);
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
                    hash_model_xml_el(el, h);
                }
            }
        }
    }
}

fn compute_paragraph_fast_hash(p: &Paragraph) -> u64 {
    let mut h = ModelFxHasher64::new();
    1u8.hash(&mut h);
    p.summary_mask.0.hash(&mut h);
    p.props.style_id.hash(&mut h);
    p.props.keep_next.hash(&mut h);
    p.props.keep_lines.hash(&mut h);
    p.props.page_break_before.hash(&mut h);
    p.props.widow_control.hash(&mut h);
    p.props.word_wrap.hash(&mut h);
    p.props.snap_to_grid.hash(&mut h);
    p.props.contextual_spacing.hash(&mut h);
    p.props.num_id.hash(&mut h);
    p.props.num_ilvl.hash(&mut h);
    p.props.outline_lvl.hash(&mut h);
    p.props.space_before.map(|x| x.0).hash(&mut h);
    p.props.space_after.map(|x| x.0).hash(&mut h);
    p.props.line_spacing_auto.map(|x| x.0).hash(&mut h);
    p.props.line_spacing_twip.map(|x| x.0).hash(&mut h);
    (p.props.line_rule.map(|r| r as u8)).hash(&mut h);
    p.props.indent_left.map(|x| x.0).hash(&mut h);
    p.props.indent_right.map(|x| x.0).hash(&mut h);
    p.props.indent_first_line.map(|x| x.0).hash(&mut h);
    p.props.indent_hanging.map(|x| x.0).hash(&mut h);
    (p.props.justification.map(|j| j as u8)).hash(&mut h);
    p.props.borders.hash(&mut h);
    p.props.shading_fill_hex.hash(&mut h);
    for t in &p.props.tabs {
        t.pos.0.hash(&mut h);
        (t.kind as u8).hash(&mut h);
        (t.leader as u8).hash(&mut h);
    }
    p.props.frame_pr.hash(&mut h);
    p.props.suppress_line_numbers.hash(&mut h);
    p.props.suppress_auto_hyphens.hash(&mut h);
    p.props.bidi.hash(&mut h);
    p.props.kinsoku.hash(&mut h);
    p.props.overflow_punct.hash(&mut h);
    p.props.top_line_punct.hash(&mut h);
    p.props.auto_space_de.hash(&mut h);
    p.props.auto_space_dn.hash(&mut h);
    p.inlines.len().hash(&mut h);
    for node in &p.inlines {
        match node {
            InlineNode::Run(r) => {
                0u8.hash(&mut h);
                hash_model_runs(std::slice::from_ref(r), &mut h);
            }
            InlineNode::Inserted { meta, runs, .. } => {
                1u8.hash(&mut h);
                meta.author.hash(&mut h);
                hash_model_runs(runs, &mut h);
            }
            InlineNode::Deleted { meta, runs, .. } => {
                2u8.hash(&mut h);
                meta.author.hash(&mut h);
                hash_model_runs(runs, &mut h);
            }
            InlineNode::MovedFrom { meta, runs, .. } => {
                3u8.hash(&mut h);
                meta.author.hash(&mut h);
                hash_model_runs(runs, &mut h);
            }
            InlineNode::MovedTo { meta, runs, .. } => {
                4u8.hash(&mut h);
                meta.author.hash(&mut h);
                hash_model_runs(runs, &mut h);
            }
            InlineNode::BookmarkStart { id, name, .. } => {
                6u8.hash(&mut h);
                id.hash(&mut h);
                name.hash(&mut h);
            }
            InlineNode::BookmarkEnd { id, .. } => {
                7u8.hash(&mut h);
                id.hash(&mut h);
            }
            InlineNode::CommentRangeStart { id, .. } => {
                8u8.hash(&mut h);
                id.hash(&mut h);
            }
            InlineNode::CommentRangeEnd { id, .. } => {
                9u8.hash(&mut h);
                id.hash(&mut h);
            }
            InlineNode::Hyperlink(hl) => {
                13u8.hash(&mut h);
                hl.r_id.hash(&mut h);
                hl.anchor.hash(&mut h);
                hl.tooltip.hash(&mut h);
                hash_model_inlines(&hl.children, &mut h);
            }
            InlineNode::SimpleField(fld) => {
                14u8.hash(&mut h);
                fld.instr.hash(&mut h);
                fld.fld_lock.hash(&mut h);
                fld.dirty.hash(&mut h);
                hash_model_inlines(&fld.children, &mut h);
            }
            InlineNode::Sdt(sdt) => {
                15u8.hash(&mut h);
                if let Some(pr) = &sdt.sdt_pr {
                    hash_model_xml_el(pr, &mut h);
                }
                hash_model_inlines(&sdt.children, &mut h);
            }
            InlineNode::SmartTag(st) => {
                16u8.hash(&mut h);
                st.uri.hash(&mut h);
                st.element.hash(&mut h);
                hash_model_inlines(&st.children, &mut h);
            }
            InlineNode::Opaque(el) => {
                12u8.hash(&mut h);
                hash_model_xml_el(el, &mut h);
            }
        }
    }
    let out = h.finish();
    if out == 0 {
        1
    } else {
        out
    }
}

fn hash_model_inlines(inlines: &[InlineNode], h: &mut ModelFxHasher64) {
    inlines.len().hash(h);
    for node in inlines {
        match node {
            InlineNode::Run(r) => {
                0u8.hash(h);
                hash_model_runs(std::slice::from_ref(r), h);
            }
            InlineNode::Inserted { meta, runs, .. } => {
                1u8.hash(h);
                meta.author.hash(h);
                hash_model_runs(runs, h);
            }
            InlineNode::Deleted { meta, runs, .. } => {
                2u8.hash(h);
                meta.author.hash(h);
                hash_model_runs(runs, h);
            }
            InlineNode::MovedFrom { meta, runs, .. } => {
                3u8.hash(h);
                meta.author.hash(h);
                hash_model_runs(runs, h);
            }
            InlineNode::MovedTo { meta, runs, .. } => {
                4u8.hash(h);
                meta.author.hash(h);
                hash_model_runs(runs, h);
            }
            InlineNode::BookmarkStart { id, name, .. } => {
                6u8.hash(h);
                id.hash(h);
                name.hash(h);
            }
            InlineNode::BookmarkEnd { id, .. } => {
                7u8.hash(h);
                id.hash(h);
            }
            InlineNode::CommentRangeStart { id, .. } => {
                8u8.hash(h);
                id.hash(h);
            }
            InlineNode::CommentRangeEnd { id, .. } => {
                9u8.hash(h);
                id.hash(h);
            }
            InlineNode::Hyperlink(hl) => {
                13u8.hash(h);
                hl.r_id.hash(h);
                hl.anchor.hash(h);
                hash_model_inlines(&hl.children, h);
            }
            InlineNode::SimpleField(fld) => {
                14u8.hash(h);
                fld.instr.hash(h);
                hash_model_inlines(&fld.children, h);
            }
            InlineNode::Sdt(sdt) => {
                15u8.hash(h);
                if let Some(pr) = &sdt.sdt_pr {
                    hash_model_xml_el(pr, h);
                }
                hash_model_inlines(&sdt.children, h);
            }
            InlineNode::SmartTag(st) => {
                16u8.hash(h);
                st.element.hash(h);
                hash_model_inlines(&st.children, h);
            }
            InlineNode::Opaque(el) => {
                12u8.hash(h);
                hash_model_xml_el(el, h);
            }
        }
    }
}

fn compute_block_sdt_fast_hash(sdt: &BlockSdt) -> u64 {
    let mut h = ModelFxHasher64::new();
    4u8.hash(&mut h);
    sdt.summary_mask.0.hash(&mut h);
    if let Some(pr) = &sdt.sdt_pr {
        hash_model_xml_el(pr, &mut h);
    }
    sdt.blocks.len().hash(&mut h);
    for b in &sdt.blocks {
        match b {
            Block::Paragraph(p) => p.content_hash.hash(&mut h),
            Block::Table(t) => t.content_hash.hash(&mut h),
            Block::Sdt(inner) => inner.content_hash.hash(&mut h),
            Block::Opaque(el) => hash_model_xml_el(el, &mut h),
        }
    }
    let out = h.finish();
    if out == 0 {
        1
    } else {
        out
    }
}

fn compute_table_fast_hash(t: &Table) -> u64 {
    let mut h = ModelFxHasher64::new();
    2u8.hash(&mut h);
    t.summary_mask.0.hash(&mut h);
    if let Some(tp) = &t.tbl_pr {
        hash_model_xml_el(tp, &mut h);
    }
    for w in &t.tbl_grid {
        w.0.hash(&mut h);
    }
    t.rows.len().hash(&mut h);
    for r in &t.rows {
        r.is_header.hash(&mut h);
        r.cant_split.hash(&mut h);
        r.cells.len().hash(&mut h);
        for c in &r.cells {
            c.grid_span.hash(&mut h);
            (c.v_merge.map(|v| v as u8)).hash(&mut h);
            c.width_twip.map(|x| x.0).hash(&mut h);
            if let Some(tc_pr) = &c.tc_pr {
                hash_model_xml_el(tc_pr, &mut h);
            }
            for cb in &c.blocks {
                match cb {
                    Block::Paragraph(cp) => cp.content_hash.hash(&mut h),
                    Block::Table(ct) => ct.content_hash.hash(&mut h),
                    Block::Sdt(cs) => cs.content_hash.hash(&mut h),
                    Block::Opaque(el) => hash_model_xml_el(el, &mut h),
                }
            }
        }
    }
    let out = h.finish();
    if out == 0 {
        1
    } else {
        out
    }
}

impl WordDocument {
    pub fn plain_text(&self) -> String {
        let mut out = String::new();
        for blk in &self.body.blocks {
            match blk {
                Block::Paragraph(p) => {
                    if !out.is_empty() {
                        out.push('\n');
                    }
                    out.push_str(&p.plain_text());
                }
                Block::Table(tbl) => {
                    for row in &tbl.rows {
                        for cell in &row.cells {
                            for cb in &cell.blocks {
                                if let Block::Paragraph(cp) = cb {
                                    if !out.is_empty() {
                                        out.push('\t');
                                    }
                                    out.push_str(&cp.plain_text());
                                }
                            }
                        }
                        out.push('\n');
                    }
                }
                Block::Sdt(sdt) => {
                    let t = sdt.plain_text();
                    if !t.is_empty() {
                        if !out.is_empty() {
                            out.push('\n');
                        }
                        out.push_str(&t);
                    }
                }
                Block::Opaque(_) => {}
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn move_from_always_emits_w_t_and_populates_block_summary_bitmask() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:w14="http://schemas.microsoft.com/office/word/2010/wordml"><w:body><w:p w14:paraId="00AA11BB"><w:bookmarkStart w:id="0" w:name="Clause1"/><w:ins w:id="1" w:author="Alice"><w:r><w:t>추가됨</w:t></w:r></w:ins><w:del w:id="2" w:author="Alice"><w:r><w:delText>삭제됨</w:delText></w:r></w:del><w:moveFrom w:id="3" w:author="Alice"><w:r><w:t>이동원본</w:t></w:r></w:moveFrom><w:bookmarkEnd w:id="0"/></w:p><w:sectPr><w:pgSz w:w="11906" w:h="16838"/></w:sectPr></w:body></w:document>"#.as_bytes();
        let doc = parse_document_xml(xml, &XmlLimits::default()).unwrap();
        let mask = doc.body.blocks[0].summary_mask();
        assert!(mask.may_match(
            BlockSummaryMask::HAS_INS
                | BlockSummaryMask::HAS_DEL
                | BlockSummaryMask::HAS_MOVE
                | BlockSummaryMask::HAS_BOOKMARK
                | BlockSummaryMask::HAS_HANGUL,
            BlockSummaryMask::bloom_signature_for_token("Alice")
                | BlockSummaryMask::bloom_signature_for_token("Clause1")
        ));

        let out1 = serialize_document_xml(&doc);
        let doc2 = parse_document_xml(&out1, &XmlLimits::default()).unwrap();
        let out2 = serialize_document_xml(&doc2);
        assert_eq!(out1, out2);
    }

    #[test]
    fn parses_multi_story_headers_footnotes_comments_and_rejects_compat_mode_13() {
        let bad_settings = r#"<w:settings xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:compat><w:compatSetting w:name="compatibilityMode" w:val="13"/></w:compat></w:settings>"#.as_bytes();
        assert!(DocumentSettings::parse_settings_xml(bad_settings, &XmlLimits::default()).is_err());

        let fn_xml = r#"<?xml version="1.0" encoding="UTF-8"?><w:footnotes xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:footnote w:type="separator" w:id="-1"><w:p/></w:footnote><w:footnote w:id="1"><w:p><w:r><w:t>각주 본문입니다</w:t></w:r></w:p></w:footnote></w:footnotes>"#.as_bytes();
        let notes = NotesStory::parse_xml(fn_xml, &XmlLimits::default()).unwrap();
        assert_eq!(notes.notes.len(), 2);
        assert_eq!(
            notes.serialize_xml(),
            NotesStory::parse_xml(&notes.serialize_xml(), &XmlLimits::default())
                .unwrap()
                .serialize_xml()
        );
    }
}

#[cfg(test)]
mod p1_props_roundtrip_tests {
    use super::*;

    #[test]
    fn roundtrips_rich_run_para_sect_and_table_props_losslessly() {
        let xml = br#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p>
      <w:pPr>
        <w:pBdr>
          <w:top w:val="single" w:sz="8" w:space="2" w:color="112233"/>
          <w:bottom w:val="double" w:sz="12" w:space="4" w:color="445566"/>
        </w:pBdr>
        <w:shd w:val="clear" w:color="auto" w:fill="EFEFEF"/>
        <w:tabs>
          <w:tab w:val="right" w:leader="dot" w:pos="7200"/>
        </w:tabs>
        <w:framePr w:dropCap="drop" w:lines="3" w:hSpace="120"/>
        <w:suppressLineNumbers/>
      </w:pPr>
      <w:r>
        <w:rPr>
          <w:dstrike/>
          <w:spacing w:val="24"/>
          <w:w w:val="125"/>
          <w:highlight w:val="yellow"/>
          <w:u w:val="wave" w:color="FF0000"/>
          <w:shd w:val="clear" w:color="auto" w:fill="DDEEFF"/>
          <w:vertAlign w:val="superscript"/>
        </w:rPr>
        <w:t>X2</w:t>
      </w:r>
    </w:p>
    <w:tbl>
      <w:tblPr>
        <w:tblBorders>
          <w:top w:val="none"/>
          <w:insideH w:val="single" w:sz="6" w:color="224466"/>
        </w:tblBorders>
        <w:tblCellMar>
          <w:top w:w="80" w:type="dxa"/>
          <w:left w:w="160" w:type="dxa"/>
        </w:tblCellMar>
      </w:tblPr>
      <w:tblGrid><w:gridCol w:w="4000"/></w:tblGrid>
      <w:tr>
        <w:tc>
          <w:tcPr>
            <w:tcBorders><w:bottom w:val="thick" w:sz="16" w:color="AA0000"/></w:tcBorders>
            <w:tcMar><w:left w:w="200" w:type="dxa"/></w:tcMar>
          </w:tcPr>
          <w:p><w:r><w:t>Cell</w:t></w:r></w:p>
        </w:tc>
      </w:tr>
    </w:tbl>
    <w:sectPr>
      <w:pgSz w:w="11906" w:h="16838"/>
      <w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440"/>
      <w:lnNumType w:countBy="5" w:start="1" w:distance="360" w:restart="newPage"/>
    </w:sectPr>
  </w:body>
</w:document>"#;
        let doc = parse_document_xml(xml, &XmlLimits::default()).unwrap();
        let ser = serialize_document_xml(&doc);
        let doc2 = parse_document_xml(&ser, &XmlLimits::default()).unwrap();
        assert_eq!(
            doc.body
                .final_sect_pr
                .as_ref()
                .unwrap()
                .ln_num_type
                .as_ref()
                .unwrap()
                .count_by,
            5
        );
        match &doc2.body.blocks[0] {
            Block::Paragraph(p) => {
                assert_eq!(p.props.shading_fill_hex.as_deref(), Some("EFEFEF"));
                assert_eq!(p.props.tabs.len(), 1);
                assert_eq!(p.props.tabs[0].pos, Twip(7200));
                assert_eq!(p.props.frame_pr.as_ref().unwrap().lines, Some(3));
                assert_eq!(p.props.suppress_line_numbers, Some(true));
                if let InlineNode::Run(r) = &p.inlines[0] {
                    assert_eq!(r.props.dstrike, Some(true));
                    assert_eq!(r.props.char_spacing_twip, Some(Twip(24)));
                    assert_eq!(r.props.char_scale_pct, Some(125));
                    assert_eq!(r.props.highlight.as_deref(), Some("yellow"));
                    assert_eq!(r.props.underline.as_ref().unwrap().val, "wave");
                    assert_eq!(r.props.shading_fill_hex.as_deref(), Some("DDEEFF"));
                    assert_eq!(r.props.vert_align, Some(VertAlignRun::Superscript));
                } else {
                    panic!("expected run");
                }
            }
            _ => panic!("expected paragraph"),
        }
        match &doc2.body.blocks[1] {
            Block::Table(t) => {
                let tp = t.extract_props();
                assert!(tp.borders.top.as_ref().unwrap().is_none_or_nil());
                assert_eq!(tp.cell_margins.left, Some(Twip(160)));
                let cp = t.rows[0].cells[0].extract_props();
                assert_eq!(cp.borders.bottom.as_ref().unwrap().sz_eighth_pt, 16);
                assert_eq!(cp.margins.left, Some(Twip(200)));
            }
            _ => panic!("expected table"),
        }
    }
}
