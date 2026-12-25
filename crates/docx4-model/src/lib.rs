// SPDX-License-Identifier: MIT OR Apache-2.0
//! Phase 1 Multi-Story Lossless WordprocessingML AST (`document.xml`, `header*.xml`, `footer*.xml`,
//! `footnotes.xml`, `endnotes.xml`, `comments.xml`, `settings.xml`) with automatic 64-bit
//! `BlockSummaryMask` Zone-Map + 32-bit inline Bloom signature computation.

#![forbid(unsafe_code)]

pub mod builders;
pub mod cow_diff;
pub mod prop_bits;
pub mod sdt_binding;
pub mod vml_forms_glossary;

pub use builders::{
    DocumentBuilder, ParagraphBuilder, RunBuilder, SectionBuilder, TableBuilder, TableCellBuilder,
    TableRowBuilder,
};
pub use cow_diff::{
    diff_block_fingerprints, BlockDiffOp, BlockDiffPlan, BlockFingerprint, CowDocumentSnapshot,
};
pub use prop_bits::{
    cascade_run_props, ParagraphPropsBits, ParagraphPropsDelta, RunPropsBits, RunPropsDelta,
};

pub use sdt_binding::{
    apply_custom_xml_bindings_to_document_tree, evaluate_custom_xml_xpath,
    extract_all_sdt_controls, parse_sdt_element, serialize_sdt_control, update_custom_xml_xpath,
    SdtControl, SdtDataBinding, SdtKind, SdtListItem, SdtLockPolicy,
};
pub use vml_forms_glossary::{
    convert_vml_shape_to_drawing_scene, extract_all_legacy_form_fields, extract_all_vml_shapes,
    parse_css_length_to_twip, parse_custom_xml_entries, parse_ffdata_element,
    parse_glossary_document_xml, parse_vml_shape_element, serialize_ffdata_element,
    BuildingBlockEntry, CustomXmlItem, GlossaryCatalog, LegacyFormField, LegacyFormKind,
    VmlPrimitiveKind, VmlShapeModel,
};

use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};

use docx4_drawing::{parse_drawing_scene, DrawingScene};
use docx4_omml::extract_omml_plain_tokens;
use docx4_units::{BlockSummaryMask, Emu, HalfPt, Line240, ToggleBitset16, Twip};
use docx4_xml::{NamespaceRegistry, XmlDocument, XmlElement, XmlError, XmlLimits, XmlNode};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum StoryKind {
    MainDocument,
    Header,
    Footer,
    Footnotes,
    Endnotes,
    Comments,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum HeaderFooterSlot {
    Default,
    First,
    Even,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeaderFooterRef {
    pub is_footer: bool,
    pub slot: HeaderFooterSlot,
    pub rel_id: String,
}

/// Parsed `word/settings.xml` preserving compatibilityMode (11/12/14/15; rejecting invalid 13),
/// document grid/table switches, and all residual `CT_Settings` children for lossless round-trip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentSettings {
    pub declaration: Option<String>,
    pub root_qname: String,
    pub root_attrs: Vec<(String, String)>,
    pub namespaces: NamespaceRegistry,
    pub compatibility_mode: u16,
    pub default_tab_stop: Twip,
    pub even_and_odd_headers: bool,
    pub adjust_line_height_in_table: bool,
    pub auto_space_de: bool,
    pub auto_space_dn: bool,
    pub theme_lang_latin: Option<String>,
    pub theme_lang_east_asia: Option<String>,
    pub theme_lang_bidi: Option<String>,
    pub raw_root: XmlElement,
}

impl Default for DocumentSettings {
    fn default() -> Self {
        Self {
            declaration: None,
            root_qname: "w:settings".to_string(),
            root_attrs: Vec::new(),
            namespaces: NamespaceRegistry::default(),
            compatibility_mode: 15,
            default_tab_stop: Twip(720),
            even_and_odd_headers: false,
            adjust_line_height_in_table: false,
            auto_space_de: true,
            auto_space_dn: true,
            theme_lang_latin: Some("en-US".to_string()),
            theme_lang_east_asia: Some("ko-KR".to_string()),
            theme_lang_bidi: None,
            raw_root: XmlElement::new("w:settings"),
        }
    }
}

impl DocumentSettings {
    pub fn parse_settings_xml(bytes: &[u8], limits: &XmlLimits) -> Result<Self, XmlError> {
        let xml = docx4_xml::parse_xml_bytes(bytes, limits)?;
        let mut s = Self {
            declaration: xml.declaration,
            root_qname: xml.root.qname.clone(),
            root_attrs: xml.root.attrs.clone(),
            namespaces: xml.root_namespaces,
            raw_root: xml.root.clone(),
            ..Self::default()
        };
        s.compatibility_mode = 12; // ECMA-376 default when compatibilityMode setting is absent

        for c in xml.root.child_elements() {
            match c.qname.as_str() {
                "w:defaultTabStop" => {
                    if let Some(v) = c.attr("w:val").and_then(|x| x.parse::<i32>().ok()) {
                        s.default_tab_stop = Twip(v.max(20));
                    }
                }
                "w:evenAndOddHeaders" => s.even_and_odd_headers = parse_on_off(c),
                "w:adjustLineHeightInTable" => s.adjust_line_height_in_table = parse_on_off(c),
                "w:autoSpaceDE" => s.auto_space_de = parse_on_off(c),
                "w:autoSpaceDN" => s.auto_space_dn = parse_on_off(c),
                "w:themeFontLang" => {
                    s.theme_lang_latin = c.attr("w:val").map(str::to_string);
                    s.theme_lang_east_asia = c.attr("w:eastAsia").map(str::to_string);
                    s.theme_lang_bidi = c.attr("w:bidi").map(str::to_string);
                }
                "w:compat" => {
                    for cs in c.child_elements() {
                        if cs.qname == "w:compatSetting"
                            && cs.attr("w:name") == Some("compatibilityMode")
                        {
                            if let Some(m) = cs.attr("w:val").and_then(|v| v.parse::<u16>().ok()) {
                                if m == 13 {
                                    return Err(XmlError::MalformedSyntax(
                                        "invalid compatibilityMode 13 rejected per [MS-DOCX]",
                                    ));
                                }
                                s.compatibility_mode = m;
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(s)
    }

    pub fn serialize_settings_xml(&self) -> Vec<u8> {
        docx4_xml::serialize_xml_document(&XmlDocument {
            declaration: self.declaration.clone(),
            root_namespaces: self.namespaces.clone(),
            root: self.raw_root.clone(),
        })
    }
}

/// Header or footer story (`word/header*.xml`, `word/footer*.xml`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeaderFooterStory {
    pub declaration: Option<String>,
    pub root_qname: String,
    pub root_attrs: Vec<(String, String)>,
    pub namespaces: NamespaceRegistry,
    pub blocks: Vec<Block>,
    pub summary_mask: BlockSummaryMask,
}

impl HeaderFooterStory {
    pub fn parse_xml(bytes: &[u8], limits: &XmlLimits) -> Result<Self, XmlError> {
        let xml = docx4_xml::parse_xml_bytes(bytes, limits)?;
        let mut blocks = Vec::new();
        let mut mask = BlockSummaryMask::new();
        for c in xml.root.child_elements() {
            let b = parse_block(c);
            mask = mask.union(b.summary_mask());
            blocks.push(b);
        }
        Ok(Self {
            declaration: xml.declaration,
            root_qname: xml.root.qname,
            root_attrs: xml.root.attrs,
            namespaces: xml.root_namespaces,
            blocks,
            summary_mask: mask,
        })
    }

    pub fn serialize_xml(&self) -> Vec<u8> {
        let mut root = XmlElement {
            qname: self.root_qname.clone(),
            attrs: self.root_attrs.clone(),
            children: Vec::new(),
        };
        for b in &self.blocks {
            root.children.push(XmlNode::Element(serialize_block(b)));
        }
        docx4_xml::serialize_xml_document(&XmlDocument {
            declaration: self.declaration.clone(),
            root_namespaces: self.namespaces.clone(),
            root,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteEntry {
    pub id: i32,
    pub note_type: Option<String>, // e.g., "separator", "continuationSeparator"
    pub extra_attrs: Vec<(String, String)>,
    pub blocks: Vec<Block>,
    pub summary_mask: BlockSummaryMask,
}

/// Lossless `word/footnotes.xml` or `word/endnotes.xml` story part.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotesStory {
    pub declaration: Option<String>,
    pub root_qname: String,
    pub item_qname: String,
    pub root_attrs: Vec<(String, String)>,
    pub namespaces: NamespaceRegistry,
    pub notes: BTreeMap<i32, NoteEntry>,
    pub order: Vec<i32>,
}

impl NotesStory {
    pub fn parse_xml(bytes: &[u8], limits: &XmlLimits) -> Result<Self, XmlError> {
        let xml = docx4_xml::parse_xml_bytes(bytes, limits)?;
        let item_qname = if xml.root.local_name() == "endnotes" {
            "w:endnote".to_string()
        } else {
            "w:footnote".to_string()
        };
        let mut notes = BTreeMap::new();
        let mut order = Vec::new();

        for c in xml.root.child_elements() {
            if c.local_name() != "footnote" && c.local_name() != "endnote" {
                continue;
            }
            let id = c
                .attr("w:id")
                .and_then(|v| v.parse::<i32>().ok())
                .unwrap_or(0);
            let note_type = c.attr("w:type").map(str::to_string);
            let extra_attrs: Vec<(String, String)> = c
                .attrs
                .iter()
                .filter(|(k, _)| k != "w:id" && k != "w:type")
                .cloned()
                .collect();
            let mut blocks = Vec::new();
            let mut mask = BlockSummaryMask::new();
            for bc in c.child_elements() {
                let b = parse_block(bc);
                mask = mask.union(b.summary_mask());
                blocks.push(b);
            }
            order.push(id);
            notes.insert(
                id,
                NoteEntry {
                    id,
                    note_type,
                    extra_attrs,
                    blocks,
                    summary_mask: mask,
                },
            );
        }

        Ok(Self {
            declaration: xml.declaration,
            root_qname: xml.root.qname,
            item_qname,
            root_attrs: xml.root.attrs,
            namespaces: xml.root_namespaces,
            notes,
            order,
        })
    }

    pub fn serialize_xml(&self) -> Vec<u8> {
        let mut root = XmlElement {
            qname: self.root_qname.clone(),
            attrs: self.root_attrs.clone(),
            children: Vec::new(),
        };
        for id in &self.order {
            if let Some(entry) = self.notes.get(id) {
                let mut el = XmlElement::new(self.item_qname.clone());
                if let Some(nt) = &entry.note_type {
                    el.set_attr("w:type", nt);
                }
                el.set_attr("w:id", entry.id.to_string());
                for (k, v) in &entry.extra_attrs {
                    el.set_attr(k, v);
                }
                for b in &entry.blocks {
                    el.children.push(XmlNode::Element(serialize_block(b)));
                }
                root.children.push(XmlNode::Element(el));
            }
        }
        docx4_xml::serialize_xml_document(&XmlDocument {
            declaration: self.declaration.clone(),
            root_namespaces: self.namespaces.clone(),
            root,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommentEntry {
    pub id: String,
    pub author: String,
    pub date: Option<String>,
    pub initials: Option<String>,
    pub extra_attrs: Vec<(String, String)>,
    pub blocks: Vec<Block>,
    pub summary_mask: BlockSummaryMask,
}

/// Lossless `word/comments.xml` story part.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommentsStory {
    pub declaration: Option<String>,
    pub root_qname: String,
    pub root_attrs: Vec<(String, String)>,
    pub namespaces: NamespaceRegistry,
    pub comments: BTreeMap<String, CommentEntry>,
    pub order: Vec<String>,
}

impl CommentsStory {
    pub fn parse_xml(bytes: &[u8], limits: &XmlLimits) -> Result<Self, XmlError> {
        let xml = docx4_xml::parse_xml_bytes(bytes, limits)?;
        let mut comments = BTreeMap::new();
        let mut order = Vec::new();

        for c in xml.root.child_elements() {
            if c.local_name() != "comment" {
                continue;
            }
            let id = c.attr("w:id").unwrap_or("0").to_string();
            let author = c.attr("w:author").unwrap_or("").to_string();
            let date = c.attr("w:date").map(str::to_string);
            let initials = c.attr("w:initials").map(str::to_string);
            let extra_attrs = c
                .attrs
                .iter()
                .filter(|(k, _)| {
                    !matches!(k.as_str(), "w:id" | "w:author" | "w:date" | "w:initials")
                })
                .cloned()
                .collect();
            let mut blocks = Vec::new();
            let mut mask = BlockSummaryMask::new();
            mask.insert_flag(BlockSummaryMask::HAS_COMMENT);
            mask.insert_bloom_token(&author);
            for bc in c.child_elements() {
                let b = parse_block(bc);
                mask = mask.union(b.summary_mask());
                blocks.push(b);
            }
            order.push(id.clone());
            comments.insert(
                id.clone(),
                CommentEntry {
                    id,
                    author,
                    date,
                    initials,
                    extra_attrs,
                    blocks,
                    summary_mask: mask,
                },
            );
        }

        Ok(Self {
            declaration: xml.declaration,
            root_qname: xml.root.qname,
            root_attrs: xml.root.attrs,
            namespaces: xml.root_namespaces,
            comments,
            order,
        })
    }

    pub fn serialize_xml(&self) -> Vec<u8> {
        let mut root = XmlElement {
            qname: self.root_qname.clone(),
            attrs: self.root_attrs.clone(),
            children: Vec::new(),
        };
        for id in &self.order {
            if let Some(cm) = self.comments.get(id) {
                let mut el = XmlElement::new("w:comment");
                el.set_attr("w:id", &cm.id);
                el.set_attr("w:author", &cm.author);
                if let Some(d) = &cm.date {
                    el.set_attr("w:date", d);
                }
                if let Some(ini) = &cm.initials {
                    el.set_attr("w:initials", ini);
                }
                for (k, v) in &cm.extra_attrs {
                    el.set_attr(k, v);
                }
                for b in &cm.blocks {
                    el.children.push(XmlNode::Element(serialize_block(b)));
                }
                root.children.push(XmlNode::Element(el));
            }
        }
        docx4_xml::serialize_xml_document(&XmlDocument {
            declaration: self.declaration.clone(),
            root_namespaces: self.namespaces.clone(),
            root,
        })
    }
}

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
    Opaque(XmlElement),
}

impl Block {
    #[inline]
    pub fn summary_mask(&self) -> BlockSummaryMask {
        match self {
            Block::Paragraph(p) => p.summary_mask,
            Block::Table(t) => t.summary_mask,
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RevisionMeta {
    pub id: String,
    pub author: String,
    pub date: Option<String>,
    pub extra_attrs: Vec<(String, String)>,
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
    Opaque(XmlElement),
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Table {
    pub tbl_pr: Option<XmlElement>,
    pub tbl_grid: Vec<Twip>,
    pub tbl_grid_raw: Option<XmlElement>,
    pub rows: Vec<TableRow>,
    pub extra_children: Vec<XmlElement>,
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

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TableRow {
    pub attrs: Vec<(String, String)>,
    pub tr_pr: Option<XmlElement>,
    pub is_header: bool,
    pub cant_split: bool,
    pub cells: Vec<TableCell>,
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
        for node in &self.inlines {
            match node {
                InlineNode::Run(r) => append_run_visible_text(r, &mut s),
                InlineNode::Inserted { runs, .. } | InlineNode::MovedTo { runs, .. } => {
                    for r in runs {
                        append_run_visible_text(r, &mut s);
                    }
                }
                InlineNode::Opaque(el)
                    if el.qname == "w:hyperlink" || el.qname == "w:fldSimple" =>
                {
                    for c in el.child_elements() {
                        if c.qname == "w:r" {
                            let r = parse_run(c, false);
                            append_run_visible_text(&r, &mut s);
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

        for node in &self.inlines {
            match node {
                InlineNode::Run(r) => index_run_into_mask(r, &mut mask),
                InlineNode::Inserted { meta, runs, .. } => {
                    mask.insert_flag(BlockSummaryMask::HAS_INS);
                    mask.insert_bloom_token(&meta.author);
                    for r in runs {
                        index_run_into_mask(r, &mut mask);
                    }
                }
                InlineNode::Deleted { meta, runs, .. } => {
                    mask.insert_flag(BlockSummaryMask::HAS_DEL);
                    mask.insert_bloom_token(&meta.author);
                    for r in runs {
                        index_run_into_mask(r, &mut mask);
                    }
                }
                InlineNode::MovedFrom { meta, runs, .. }
                | InlineNode::MovedTo { meta, runs, .. } => {
                    mask.insert_flag(BlockSummaryMask::HAS_MOVE);
                    mask.insert_bloom_token(&meta.author);
                    for r in runs {
                        index_run_into_mask(r, &mut mask);
                    }
                }
                InlineNode::BookmarkStart { name, .. } => {
                    mask.insert_flag(BlockSummaryMask::HAS_BOOKMARK);
                    mask.insert_bloom_token(name);
                }
                InlineNode::BookmarkEnd { .. } => {
                    mask.insert_flag(BlockSummaryMask::HAS_BOOKMARK);
                }
                InlineNode::CommentRangeStart { id, .. }
                | InlineNode::CommentRangeEnd { id, .. } => {
                    mask.insert_flag(BlockSummaryMask::HAS_COMMENT);
                    mask.insert_bloom_token(id);
                }
                InlineNode::Opaque(el) => {
                    if el.qname == "w:hyperlink" {
                        mask.insert_flag(BlockSummaryMask::HAS_HYPERLINK);
                        for c in el.child_elements() {
                            if c.qname == "w:r" {
                                index_run_into_mask(&parse_run(c, false), &mut mask);
                            }
                        }
                    } else if el.qname == "w:fldSimple" {
                        mask.insert_flag(BlockSummaryMask::HAS_FIELD);
                        for c in el.child_elements() {
                            if c.qname == "w:r" {
                                index_run_into_mask(&parse_run(c, false), &mut mask);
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
        self.summary_mask = mask;
        self.content_hash = compute_paragraph_fast_hash(self);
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

pub fn parse_document_xml(bytes: &[u8], limits: &XmlLimits) -> Result<WordDocument, XmlError> {
    let xml = docx4_xml::parse_xml_bytes(bytes, limits)?;
    let mut pre_body = Vec::new();
    let mut post_body = Vec::new();
    let mut parsed_body: Option<Body> = None;

    for child in xml.root.child_elements() {
        if child.qname == "w:body" {
            parsed_body = Some(parse_body(child));
        } else if parsed_body.is_none() {
            pre_body.push(child.clone());
        } else {
            post_body.push(child.clone());
        }
    }

    Ok(WordDocument {
        declaration: xml.declaration,
        root_qname: xml.root.qname,
        root_attrs: xml.root.attrs,
        namespaces: xml.root_namespaces,
        pre_body_elements: pre_body,
        body: parsed_body.unwrap_or_default(),
        post_body_elements: post_body,
    })
}

fn parse_body(body_el: &XmlElement) -> Body {
    let mut blocks = Vec::new();
    let mut final_sect_pr = None;
    let elem_children: Vec<&XmlElement> = body_el.child_elements().collect();
    for (idx, el) in elem_children.iter().enumerate() {
        if el.qname == "w:sectPr" && idx + 1 == elem_children.len() {
            final_sect_pr = Some(parse_sect_pr(el));
        } else {
            blocks.push(parse_block(el));
        }
    }
    Body {
        attrs: body_el.attrs.clone(),
        blocks,
        final_sect_pr,
    }
}

pub fn parse_block(el: &XmlElement) -> Block {
    match el.qname.as_str() {
        "w:p" => Block::Paragraph(parse_paragraph(el)),
        "w:tbl" => Block::Table(parse_table(el)),
        _ => Block::Opaque(el.clone()),
    }
}

fn parse_paragraph(el: &XmlElement) -> Paragraph {
    let mut props = ParagraphProps::default();
    let mut inlines = Vec::new();

    for child in el.child_elements() {
        if child.qname == "w:pPr" {
            props = parse_p_pr(child);
        } else {
            inlines.push(parse_inline(child));
        }
    }

    let mut p = Paragraph {
        attrs: el.attrs.clone(),
        props,
        inlines,
        summary_mask: BlockSummaryMask::new(),
        content_hash: 0,
    };
    p.recompute_summary_mask();
    p
}

pub fn parse_p_pr(el: &XmlElement) -> ParagraphProps {
    let mut p = ParagraphProps {
        present: true,
        attrs: el.attrs.clone(),
        ..ParagraphProps::default()
    };

    for c in el.child_elements() {
        match c.qname.as_str() {
            "w:pStyle" => p.style_id = c.attr("w:val").map(str::to_string),
            "w:keepNext" => p.keep_next = Some(parse_on_off(c)),
            "w:keepLines" => p.keep_lines = Some(parse_on_off(c)),
            "w:pageBreakBefore" => p.page_break_before = Some(parse_on_off(c)),
            "w:widowControl" => p.widow_control = Some(parse_on_off(c)),
            "w:wordWrap" => p.word_wrap = Some(parse_on_off(c)),
            "w:snapToGrid" => p.snap_to_grid = Some(parse_on_off(c)),
            "w:contextualSpacing" => p.contextual_spacing = Some(parse_on_off(c)),
            "w:outlineLvl" => {
                p.outline_lvl = c.attr("w:val").and_then(|v| v.parse::<u8>().ok());
                p.residual_children.push(c.clone());
            }
            "w:numPr" => {
                for nc in c.child_elements() {
                    if nc.qname == "w:ilvl" {
                        p.num_ilvl = nc.attr("w:val").and_then(|v| v.parse::<u8>().ok());
                    } else if nc.qname == "w:numId" {
                        p.num_id = nc.attr("w:val").and_then(|v| v.parse::<i32>().ok());
                    }
                }
            }
            "w:spacing" => {
                p.space_before = c
                    .attr("w:before")
                    .and_then(|v| v.parse::<i32>().ok())
                    .map(Twip);
                p.space_after = c
                    .attr("w:after")
                    .and_then(|v| v.parse::<i32>().ok())
                    .map(Twip);
                let rule = match c.attr("w:lineRule") {
                    Some("exact") => LineRule::Exact,
                    Some("atLeast") => LineRule::AtLeast,
                    _ => LineRule::Auto,
                };
                if c.attr("w:lineRule").is_some() || c.attr("w:line").is_some() {
                    p.line_rule = Some(rule);
                }
                if let Some(line_val) = c.attr("w:line").and_then(|v| v.parse::<i32>().ok()) {
                    match rule {
                        LineRule::Auto => p.line_spacing_auto = Some(Line240(line_val)),
                        LineRule::Exact | LineRule::AtLeast => {
                            p.line_spacing_twip = Some(Twip(line_val))
                        }
                    }
                }
            }
            "w:ind" => {
                p.indent_left = c
                    .attr("w:left")
                    .or_else(|| c.attr("w:start"))
                    .and_then(|v| v.parse::<i32>().ok())
                    .map(Twip);
                p.indent_right = c
                    .attr("w:right")
                    .or_else(|| c.attr("w:end"))
                    .and_then(|v| v.parse::<i32>().ok())
                    .map(Twip);
                p.indent_first_line = c
                    .attr("w:firstLine")
                    .and_then(|v| v.parse::<i32>().ok())
                    .map(Twip);
                p.indent_hanging = c
                    .attr("w:hanging")
                    .and_then(|v| v.parse::<i32>().ok())
                    .map(Twip);
            }
            "w:jc" => {
                p.justification = match c.attr("w:val") {
                    Some("center") => Some(Justification::Center),
                    Some("right") | Some("end") => Some(Justification::End),
                    Some("both") => Some(Justification::Both),
                    Some("distribute") | Some("thaiDistribute") => Some(Justification::Distribute),
                    Some("left") | Some("start") => Some(Justification::Start),
                    _ => None,
                };
            }
            "w:pBdr" => {
                let mut pb = ParagraphBorders::default();
                for bc in c.child_elements() {
                    let edge = parse_border_edge_el(bc);
                    match bc.local_name() {
                        "top" => pb.top = Some(edge),
                        "bottom" => pb.bottom = Some(edge),
                        "left" | "start" => pb.left = Some(edge),
                        "right" | "end" => pb.right = Some(edge),
                        "between" => pb.between = Some(edge),
                        "bar" => pb.bar = Some(edge),
                        _ => {}
                    }
                }
                p.borders = Some(pb);
            }
            "w:shd" => {
                if let Some(fill) = c.attr("w:fill") {
                    if fill != "auto" && fill.len() == 6 {
                        p.shading_fill_hex = Some(fill.to_ascii_uppercase());
                    }
                }
            }
            "w:tabs" => {
                for tc in c.child_elements() {
                    if tc.qname == "w:tab" {
                        if let Some(pos) = tc.attr("w:pos").and_then(|v| v.parse::<i32>().ok()) {
                            let kind = match tc.attr("w:val").unwrap_or("left") {
                                "clear" => TabStopKind::Clear,
                                "center" => TabStopKind::Center,
                                "right" | "end" => TabStopKind::Right,
                                "decimal" => TabStopKind::Decimal,
                                "bar" => TabStopKind::Bar,
                                "num" => TabStopKind::Num,
                                _ => TabStopKind::Left,
                            };
                            let leader = match tc.attr("w:leader").unwrap_or("none") {
                                "dot" => TabLeaderKind::Dot,
                                "hyphen" => TabLeaderKind::Hyphen,
                                "underscore" => TabLeaderKind::Underscore,
                                "heavy" => TabLeaderKind::Heavy,
                                "middleDot" => TabLeaderKind::MiddleDot,
                                _ => TabLeaderKind::None,
                            };
                            p.tabs.push(TabStopSpec {
                                pos: Twip(pos),
                                kind,
                                leader,
                            });
                        }
                    }
                }
            }
            "w:framePr" => {
                p.frame_pr = Some(FrameProps {
                    drop_cap: c.attr("w:dropCap").map(str::to_string),
                    lines: c.attr("w:lines").and_then(|v| v.parse::<u8>().ok()),
                    w: c.attr("w:w").and_then(|v| v.parse::<i32>().ok()).map(Twip),
                    h: c.attr("w:h").and_then(|v| v.parse::<i32>().ok()).map(Twip),
                    h_space: c
                        .attr("w:hSpace")
                        .and_then(|v| v.parse::<i32>().ok())
                        .map(Twip),
                    v_space: c
                        .attr("w:vSpace")
                        .and_then(|v| v.parse::<i32>().ok())
                        .map(Twip),
                    wrap: c.attr("w:wrap").map(str::to_string),
                    x: c.attr("w:x").and_then(|v| v.parse::<i32>().ok()).map(Twip),
                    y: c.attr("w:y").and_then(|v| v.parse::<i32>().ok()).map(Twip),
                    x_align: c.attr("w:xAlign").map(str::to_string),
                    y_align: c.attr("w:yAlign").map(str::to_string),
                });
            }
            "w:suppressLineNumbers" => p.suppress_line_numbers = Some(parse_on_off(c)),
            "w:suppressAutoHyphens" => p.suppress_auto_hyphens = Some(parse_on_off(c)),
            "w:bidi" => p.bidi = Some(parse_on_off(c)),
            "w:kinsoku" => p.kinsoku = Some(parse_on_off(c)),
            "w:overflowPunct" => p.overflow_punct = Some(parse_on_off(c)),
            "w:topLinePunct" => p.top_line_punct = Some(parse_on_off(c)),
            "w:autoSpaceDE" => p.auto_space_de = Some(parse_on_off(c)),
            "w:autoSpaceDN" => p.auto_space_dn = Some(parse_on_off(c)),
            "w:sectPr" => p.sect_pr = Some(parse_sect_pr(c)),
            _ => p.residual_children.push(c.clone()),
        }
    }
    p
}

pub fn parse_r_pr(el: &XmlElement) -> RunProps {
    let mut r = RunProps {
        present: true,
        attrs: el.attrs.clone(),
        ..RunProps::default()
    };

    for c in el.child_elements() {
        match c.qname.as_str() {
            "w:rStyle" => r.style_id = c.attr("w:val").map(str::to_string),
            "w:rFonts" => {
                r.fonts = Some(FontSlots {
                    ascii: c.attr("w:ascii").map(str::to_string),
                    h_ansi: c.attr("w:hAnsi").map(str::to_string),
                    east_asia: c.attr("w:eastAsia").map(str::to_string),
                    cs: c.attr("w:cs").map(str::to_string),
                    ascii_theme: c.attr("w:asciiTheme").map(str::to_string),
                    h_ansi_theme: c.attr("w:hAnsiTheme").map(str::to_string),
                    east_asia_theme: c.attr("w:eastAsiaTheme").map(str::to_string),
                    cs_theme: c.attr("w:cstheme").map(str::to_string),
                    hint: c.attr("w:hint").map(str::to_string),
                });
            }
            "w:b" => {
                let v = parse_on_off(c);
                r.bold = Some(v);
                r.toggles.set(ToggleBitset16::BOLD, Some(v));
            }
            "w:bCs" => {
                let v = parse_on_off(c);
                r.toggles.set(ToggleBitset16::BOLD_CS, Some(v));
                r.residual_children.push(c.clone());
            }
            "w:i" => {
                let v = parse_on_off(c);
                r.italic = Some(v);
                r.toggles.set(ToggleBitset16::ITALIC, Some(v));
            }
            "w:iCs" => {
                let v = parse_on_off(c);
                r.toggles.set(ToggleBitset16::ITALIC_CS, Some(v));
                r.residual_children.push(c.clone());
            }
            "w:caps" => {
                let v = parse_on_off(c);
                r.caps = Some(v);
                r.toggles.set(ToggleBitset16::CAPS, Some(v));
            }
            "w:smallCaps" => {
                let v = parse_on_off(c);
                r.small_caps = Some(v);
                r.toggles.set(ToggleBitset16::SMALL_CAPS, Some(v));
            }
            "w:strike" => {
                let v = parse_on_off(c);
                r.strike = Some(v);
                r.toggles.set(ToggleBitset16::STRIKE, Some(v));
            }
            "w:vanish" => {
                let v = parse_on_off(c);
                r.vanish = Some(v);
                r.toggles.set(ToggleBitset16::VANISH, Some(v));
            }
            "w:sz" => {
                r.size_hps = c
                    .attr("w:val")
                    .and_then(|v| v.parse::<i32>().ok())
                    .map(HalfPt)
            }
            "w:szCs" => {
                r.size_cs_hps = c
                    .attr("w:val")
                    .and_then(|v| v.parse::<i32>().ok())
                    .map(HalfPt)
            }
            "w:color" => {
                r.color_hex = c.attr("w:val").map(str::to_string);
                r.theme_color = c.attr("w:themeColor").map(str::to_string);
                r.theme_tint = c
                    .attr("w:themeTint")
                    .and_then(|v| u8::from_str_radix(v, 16).ok());
                r.theme_shade = c
                    .attr("w:themeShade")
                    .and_then(|v| u8::from_str_radix(v, 16).ok());
            }
            "w:dstrike" => {
                let v = parse_on_off(c);
                r.dstrike = Some(v);
                r.toggles.set(ToggleBitset16::DSTRIKE, Some(v));
            }
            "w:u" => {
                r.underline = Some(UnderlineSpec {
                    val: c.attr("w:val").unwrap_or("single").to_string(),
                    color_hex: c
                        .attr("w:color")
                        .filter(|v| *v != "auto")
                        .map(str::to_string),
                    theme_color: c.attr("w:themeColor").map(str::to_string),
                    theme_tint: c
                        .attr("w:themeTint")
                        .and_then(|v| u8::from_str_radix(v, 16).ok()),
                    theme_shade: c
                        .attr("w:themeShade")
                        .and_then(|v| u8::from_str_radix(v, 16).ok()),
                });
            }
            "w:vertAlign" => {
                r.vert_align = match c.attr("w:val") {
                    Some("superscript") => Some(VertAlignRun::Superscript),
                    Some("subscript") => Some(VertAlignRun::Subscript),
                    Some("baseline") => Some(VertAlignRun::Baseline),
                    _ => None,
                };
            }
            "w:highlight" => {
                r.highlight = c.attr("w:val").filter(|v| *v != "none").map(str::to_string);
            }
            "w:shd" => {
                if let Some(fill) = c.attr("w:fill") {
                    if fill != "auto" && fill.len() == 6 {
                        r.shading_fill_hex = Some(fill.to_ascii_uppercase());
                    }
                }
            }
            "w:spacing" => {
                r.char_spacing_twip = c
                    .attr("w:val")
                    .and_then(|v| v.parse::<i32>().ok())
                    .map(Twip);
            }
            "w:w" => {
                r.char_scale_pct = c
                    .attr("w:val")
                    .and_then(|v| v.parse::<u16>().ok())
                    .map(|v| v.clamp(1, 600));
            }
            _ => r.residual_children.push(c.clone()),
        }
    }
    r
}

fn parse_inline(el: &XmlElement) -> InlineNode {
    match el.qname.as_str() {
        "w:r" => InlineNode::Run(parse_run(el, false)),
        "w:ins" => {
            let (meta, runs, residual) = parse_revision_container(el, false);
            InlineNode::Inserted {
                meta,
                runs,
                residual,
            }
        }
        "w:del" => {
            let (meta, runs, residual) = parse_revision_container(el, true);
            InlineNode::Deleted {
                meta,
                runs,
                residual,
            }
        }
        "w:moveFrom" => {
            let (meta, runs, residual) = parse_revision_container(el, false);
            InlineNode::MovedFrom {
                meta,
                runs,
                residual,
            }
        }
        "w:moveTo" => {
            let (meta, runs, residual) = parse_revision_container(el, false);
            InlineNode::MovedTo {
                meta,
                runs,
                residual,
            }
        }
        "w:bookmarkStart" => InlineNode::BookmarkStart {
            id: el.attr("w:id").unwrap_or("0").to_string(),
            name: el.attr("w:name").unwrap_or("").to_string(),
            extra_attrs: el
                .attrs
                .iter()
                .filter(|(k, _)| k != "w:id" && k != "w:name")
                .cloned()
                .collect(),
        },
        "w:bookmarkEnd" => InlineNode::BookmarkEnd {
            id: el.attr("w:id").unwrap_or("0").to_string(),
            extra_attrs: el
                .attrs
                .iter()
                .filter(|(k, _)| k != "w:id")
                .cloned()
                .collect(),
        },
        "w:commentRangeStart" => InlineNode::CommentRangeStart {
            id: el.attr("w:id").unwrap_or("0").to_string(),
            extra_attrs: el
                .attrs
                .iter()
                .filter(|(k, _)| k != "w:id")
                .cloned()
                .collect(),
        },
        "w:commentRangeEnd" => InlineNode::CommentRangeEnd {
            id: el.attr("w:id").unwrap_or("0").to_string(),
            extra_attrs: el
                .attrs
                .iter()
                .filter(|(k, _)| k != "w:id")
                .cloned()
                .collect(),
        },
        _ => InlineNode::Opaque(el.clone()),
    }
}

fn parse_revision_container(
    el: &XmlElement,
    is_deletion: bool,
) -> (RevisionMeta, Vec<Run>, Vec<XmlElement>) {
    let mut id = String::new();
    let mut author = String::new();
    let mut date = None;
    let mut extra_attrs = Vec::new();
    for (k, v) in &el.attrs {
        match k.as_str() {
            "w:id" => id = v.clone(),
            "w:author" => author = v.clone(),
            "w:date" => date = Some(v.clone()),
            _ => extra_attrs.push((k.clone(), v.clone())),
        }
    }
    let mut runs = Vec::new();
    let mut residual = Vec::new();
    for c in el.child_elements() {
        if c.qname == "w:r" {
            runs.push(parse_run(c, is_deletion));
        } else {
            residual.push(c.clone());
        }
    }
    (
        RevisionMeta {
            id,
            author,
            date,
            extra_attrs,
        },
        runs,
        residual,
    )
}

fn parse_run(el: &XmlElement, expect_deleted_text: bool) -> Run {
    let mut props = RunProps::default();
    let mut items = Vec::new();
    for c in el.child_elements() {
        match c.qname.as_str() {
            "w:rPr" => props = parse_r_pr(c),
            "w:t" => items.push(RunItem::Text(c.text_concat())),
            "w:delText" => {
                if expect_deleted_text {
                    items.push(RunItem::DeletedText(c.text_concat()));
                } else {
                    items.push(RunItem::Text(c.text_concat()));
                }
            }
            "w:tab" => items.push(RunItem::Tab),
            "w:br" => items.push(RunItem::Break(c.attr("w:type").map(str::to_string))),
            "w:footnoteReference" => {
                let id = c
                    .attr("w:id")
                    .and_then(|v| v.parse::<i32>().ok())
                    .unwrap_or(1);
                let extra_attrs = c
                    .attrs
                    .iter()
                    .filter(|(k, _)| k != "w:id")
                    .cloned()
                    .collect();
                items.push(RunItem::FootnoteReference { id, extra_attrs });
            }
            "w:endnoteReference" => {
                let id = c
                    .attr("w:id")
                    .and_then(|v| v.parse::<i32>().ok())
                    .unwrap_or(1);
                let extra_attrs = c
                    .attrs
                    .iter()
                    .filter(|(k, _)| k != "w:id")
                    .cloned()
                    .collect();
                items.push(RunItem::EndnoteReference { id, extra_attrs });
            }
            "w:commentReference" => {
                let id = c.attr("w:id").unwrap_or("0").to_string();
                let extra_attrs = c
                    .attrs
                    .iter()
                    .filter(|(k, _)| k != "w:id")
                    .cloned()
                    .collect();
                items.push(RunItem::CommentReference { id, extra_attrs });
            }
            _ => items.push(RunItem::Opaque(c.clone())),
        }
    }
    Run {
        attrs: el.attrs.clone(),
        props,
        items,
    }
}

fn parse_table(el: &XmlElement) -> Table {
    let mut tbl_pr = None;
    let mut tbl_grid = Vec::new();
    let mut tbl_grid_raw = None;
    let mut rows = Vec::new();
    let mut extra_children = Vec::new();

    for c in el.child_elements() {
        match c.qname.as_str() {
            "w:tblPr" => tbl_pr = Some(c.clone()),
            "w:tblGrid" => {
                tbl_grid_raw = Some(c.clone());
                for gc in c.child_elements() {
                    if gc.qname == "w:gridCol" {
                        if let Some(w) = gc.attr("w:w").and_then(|v| v.parse::<i32>().ok()) {
                            tbl_grid.push(Twip(w));
                        }
                    }
                }
            }
            "w:tr" => rows.push(parse_table_row(c)),
            _ => extra_children.push(c.clone()),
        }
    }

    let mut tbl = Table {
        tbl_pr,
        tbl_grid,
        tbl_grid_raw,
        rows,
        extra_children,
        summary_mask: BlockSummaryMask::new(),
        content_hash: 0,
    };
    tbl.recompute_summary_mask();
    tbl
}

fn parse_table_row(el: &XmlElement) -> TableRow {
    let mut tr_pr = None;
    let mut is_header = false;
    let mut cant_split = false;
    let mut cells = Vec::new();

    for c in el.child_elements() {
        if c.qname == "w:trPr" {
            for p in c.child_elements() {
                if p.qname == "w:tblHeader" && parse_on_off(p) {
                    is_header = true;
                } else if p.qname == "w:cantSplit" && parse_on_off(p) {
                    cant_split = true;
                }
            }
            tr_pr = Some(c.clone());
        } else if c.qname == "w:tc" {
            cells.push(parse_table_cell(c));
        }
    }

    TableRow {
        attrs: el.attrs.clone(),
        tr_pr,
        is_header,
        cant_split,
        cells,
    }
}

fn parse_table_cell(el: &XmlElement) -> TableCell {
    let mut tc_pr = None;
    let mut width_twip = None;
    let mut shading_fill_hex = None;
    let mut grid_span = 1u32;
    let mut v_merge = None;
    let mut v_align = CellVAlign::Top;
    let mut blocks = Vec::new();

    for c in el.child_elements() {
        if c.qname == "w:tcPr" {
            for p in c.child_elements() {
                if p.qname == "w:tcW" {
                    let is_dxa = p.attr("w:type").map(|t| t == "dxa").unwrap_or(true);
                    if is_dxa {
                        width_twip = p.attr("w:w").and_then(|v| v.parse::<i32>().ok()).map(Twip);
                    }
                } else if p.qname == "w:gridSpan" {
                    grid_span = p
                        .attr("w:val")
                        .and_then(|v| v.parse::<u32>().ok())
                        .unwrap_or(1)
                        .clamp(1, 63);
                } else if p.qname == "w:vMerge" {
                    v_merge = match p.attr("w:val") {
                        Some("restart") => Some(VMergeState::Restart),
                        _ => Some(VMergeState::Continue),
                    };
                } else if p.qname == "w:vAlign" {
                    v_align = match p.attr("w:val") {
                        Some("center") => CellVAlign::Center,
                        Some("bottom") => CellVAlign::Bottom,
                        _ => CellVAlign::Top,
                    };
                } else if p.qname == "w:shd" {
                    if let Some(fill) = p.attr("w:fill") {
                        if fill != "auto" && fill.len() == 6 {
                            shading_fill_hex = Some(fill.to_string());
                        }
                    }
                }
            }
            tc_pr = Some(c.clone());
        } else {
            blocks.push(parse_block(c));
        }
    }

    TableCell {
        attrs: el.attrs.clone(),
        tc_pr,
        width_twip,
        shading_fill_hex,
        grid_span,
        v_merge,
        v_align,
        blocks,
    }
}

fn parse_sect_pr(el: &XmlElement) -> SectPr {
    let mut page_width = Twip(11906);
    let mut page_height = Twip(16838);
    let mut margin_top = Twip(1440);
    let mut margin_bottom = Twip(1440);
    let mut margin_left = Twip(1440);
    let mut margin_right = Twip(1440);
    let mut header_margin = Twip(720);
    let mut footer_margin = Twip(720);
    let mut break_kind = SectionBreakKind::NextPage;
    let mut title_pg = false;
    let mut cols = ColumnLayoutSpec::default();
    let mut header_footer_refs = Vec::new();
    let mut line_pitch = None;
    let mut ln_num_type = None;
    let mut pg_borders = None;
    let mut no_endnote = false;

    for c in el.child_elements() {
        match c.qname.as_str() {
            "w:type" => {
                break_kind = match c.attr("w:val") {
                    Some("continuous") => SectionBreakKind::Continuous,
                    Some("evenPage") => SectionBreakKind::EvenPage,
                    Some("oddPage") => SectionBreakKind::OddPage,
                    _ => SectionBreakKind::NextPage,
                };
            }
            "w:cols" => {
                let num = c
                    .attr("w:num")
                    .and_then(|v| v.parse::<usize>().ok())
                    .unwrap_or(1)
                    .clamp(1, 12);
                let space = c
                    .attr("w:space")
                    .and_then(|v| v.parse::<i32>().ok())
                    .map(Twip)
                    .unwrap_or(Twip(720));
                let equal_width = c
                    .attr("w:equalWidth")
                    .map(|v| !matches!(v, "0" | "false" | "off"))
                    .unwrap_or(true);
                let draw_separator = c
                    .attr("w:sep")
                    .map(|v| !matches!(v, "0" | "false" | "off"))
                    .unwrap_or(false);
                let mut custom_cols = Vec::new();
                for cc in c.child_elements() {
                    if cc.qname == "w:col" {
                        let cw = cc
                            .attr("w:w")
                            .and_then(|v| v.parse::<i32>().ok())
                            .map(Twip)
                            .unwrap_or(Twip(2880));
                        let cs = cc
                            .attr("w:space")
                            .and_then(|v| v.parse::<i32>().ok())
                            .map(Twip)
                            .unwrap_or(space);
                        custom_cols.push((cw, cs));
                    }
                }
                let final_num = if !equal_width && !custom_cols.is_empty() {
                    custom_cols.len()
                } else {
                    num
                };
                cols = ColumnLayoutSpec {
                    num_cols: final_num,
                    equal_width,
                    space,
                    draw_separator,
                    custom_cols,
                };
            }
            "w:pgSz" => {
                if let Some(w) = c.attr("w:w").and_then(|v| v.parse::<i32>().ok()) {
                    page_width = Twip(w);
                }
                if let Some(h) = c.attr("w:h").and_then(|v| v.parse::<i32>().ok()) {
                    page_height = Twip(h);
                }
            }
            "w:pgMar" => {
                if let Some(v) = c.attr("w:top").and_then(|v| v.parse::<i32>().ok()) {
                    margin_top = Twip(v);
                }
                if let Some(v) = c.attr("w:bottom").and_then(|v| v.parse::<i32>().ok()) {
                    margin_bottom = Twip(v);
                }
                if let Some(v) = c.attr("w:left").and_then(|v| v.parse::<i32>().ok()) {
                    margin_left = Twip(v);
                }
                if let Some(v) = c.attr("w:right").and_then(|v| v.parse::<i32>().ok()) {
                    margin_right = Twip(v);
                }
                if let Some(v) = c.attr("w:header").and_then(|v| v.parse::<i32>().ok()) {
                    header_margin = Twip(v);
                }
                if let Some(v) = c.attr("w:footer").and_then(|v| v.parse::<i32>().ok()) {
                    footer_margin = Twip(v);
                }
            }
            "w:titlePg" => title_pg = parse_on_off(c),
            "w:headerReference" | "w:footerReference" => {
                if let Some(rid) = c.attr("r:id") {
                    let slot = match c.attr("w:type") {
                        Some("first") => HeaderFooterSlot::First,
                        Some("even") => HeaderFooterSlot::Even,
                        _ => HeaderFooterSlot::Default,
                    };
                    header_footer_refs.push(HeaderFooterRef {
                        is_footer: c.qname == "w:footerReference",
                        slot,
                        rel_id: rid.to_string(),
                    });
                }
            }
            "w:docGrid" => {
                line_pitch = c
                    .attr("w:linePitch")
                    .and_then(|v| v.parse::<i32>().ok())
                    .map(Twip);
            }
            "w:lnNumType" => {
                ln_num_type = Some(SectionLineNumberSpec {
                    count_by: c
                        .attr("w:countBy")
                        .and_then(|v| v.parse::<u16>().ok())
                        .unwrap_or(1)
                        .max(1),
                    start: c
                        .attr("w:start")
                        .and_then(|v| v.parse::<u16>().ok())
                        .unwrap_or(1),
                    distance: c
                        .attr("w:distance")
                        .and_then(|v| v.parse::<i32>().ok())
                        .map(Twip),
                    restart: c.attr("w:restart").unwrap_or("newPage").to_string(),
                });
            }
            "w:pgBorders" => {
                let mut pgb = SectionPageBorders {
                    offset_from: c.attr("w:offsetFrom").unwrap_or("text").to_string(),
                    display: c.attr("w:display").unwrap_or("allPages").to_string(),
                    ..SectionPageBorders::default()
                };
                for bc in c.child_elements() {
                    let edge = parse_border_edge_el(bc);
                    match bc.local_name() {
                        "top" => pgb.top = Some(edge),
                        "bottom" => pgb.bottom = Some(edge),
                        "left" | "start" => pgb.left = Some(edge),
                        "right" | "end" => pgb.right = Some(edge),
                        _ => {}
                    }
                }
                pg_borders = Some(pgb);
            }
            "w:noEndnote" => no_endnote = parse_on_off(c),
            _ => {}
        }
    }

    SectPr {
        break_kind,
        page_width,
        page_height,
        margin_top,
        margin_bottom,
        margin_left,
        margin_right,
        header_margin,
        footer_margin,
        title_pg,
        cols,
        header_footer_refs,
        line_pitch,
        ln_num_type,
        pg_borders,
        no_endnote,
        raw: el.clone(),
    }
}

pub fn parse_on_off(el: &XmlElement) -> bool {
    match el.attr("w:val") {
        None => true,
        Some("false") | Some("0") | Some("off") => false,
        Some(_) => true,
    }
}

pub fn serialize_document_xml(doc: &WordDocument) -> Vec<u8> {
    let mut root = XmlElement {
        qname: doc.root_qname.clone(),
        attrs: doc.root_attrs.clone(),
        children: Vec::new(),
    };
    for pre in &doc.pre_body_elements {
        root.children.push(XmlNode::Element(pre.clone()));
    }
    let mut body_el = XmlElement {
        qname: "w:body".to_string(),
        attrs: doc.body.attrs.clone(),
        children: Vec::new(),
    };
    for block in &doc.body.blocks {
        body_el
            .children
            .push(XmlNode::Element(serialize_block(block)));
    }
    if let Some(sect) = &doc.body.final_sect_pr {
        body_el.children.push(XmlNode::Element(sect.raw.clone()));
    }
    root.children.push(XmlNode::Element(body_el));
    for post in &doc.post_body_elements {
        root.children.push(XmlNode::Element(post.clone()));
    }

    let xml_doc = XmlDocument {
        declaration: doc.declaration.clone(),
        root_namespaces: doc.namespaces.clone(),
        root,
    };
    docx4_xml::serialize_xml_document(&xml_doc)
}

pub fn serialize_block(block: &Block) -> XmlElement {
    match block {
        Block::Paragraph(p) => serialize_paragraph(p),
        Block::Table(t) => serialize_table(t),
        Block::Opaque(el) => el.clone(),
    }
}

fn serialize_paragraph(p: &Paragraph) -> XmlElement {
    let mut el = XmlElement {
        qname: "w:p".to_string(),
        attrs: p.attrs.clone(),
        children: Vec::new(),
    };
    if let Some(ppr) = serialize_p_pr(&p.props) {
        el.children.push(XmlNode::Element(ppr));
    }
    for inline in &p.inlines {
        el.children.push(XmlNode::Element(serialize_inline(inline)));
    }
    el
}

pub fn serialize_p_pr(p: &ParagraphProps) -> Option<XmlElement> {
    let has_data = p.present
        || p.style_id.is_some()
        || p.keep_next.is_some()
        || p.keep_lines.is_some()
        || p.page_break_before.is_some()
        || p.widow_control.is_some()
        || p.num_id.is_some()
        || p.space_before.is_some()
        || p.space_after.is_some()
        || p.line_rule.is_some()
        || p.indent_left.is_some()
        || p.indent_right.is_some()
        || p.indent_first_line.is_some()
        || p.indent_hanging.is_some()
        || p.contextual_spacing.is_some()
        || p.justification.is_some()
        || p.word_wrap.is_some()
        || p.snap_to_grid.is_some()
        || p.borders.is_some()
        || p.shading_fill_hex.is_some()
        || !p.tabs.is_empty()
        || p.frame_pr.is_some()
        || p.suppress_line_numbers.is_some()
        || p.suppress_auto_hyphens.is_some()
        || p.bidi.is_some()
        || p.kinsoku.is_some()
        || p.overflow_punct.is_some()
        || p.top_line_punct.is_some()
        || p.auto_space_de.is_some()
        || p.auto_space_dn.is_some()
        || p.sect_pr.is_some()
        || !p.residual_children.is_empty();
    if !has_data {
        return None;
    }

    let mut el = XmlElement {
        qname: "w:pPr".to_string(),
        attrs: p.attrs.clone(),
        children: Vec::new(),
    };

    if let Some(sid) = &p.style_id {
        push_val_tag(&mut el, "w:pStyle", sid);
    }
    push_opt_on_off(&mut el, "w:keepNext", p.keep_next);
    push_opt_on_off(&mut el, "w:keepLines", p.keep_lines);
    push_opt_on_off(&mut el, "w:pageBreakBefore", p.page_break_before);
    push_opt_on_off(&mut el, "w:widowControl", p.widow_control);

    if p.num_id.is_some() || p.num_ilvl.is_some() {
        let mut num_pr = XmlElement::new("w:numPr");
        if let Some(ilvl) = p.num_ilvl {
            push_val_tag(&mut num_pr, "w:ilvl", &ilvl.to_string());
        }
        if let Some(nid) = p.num_id {
            push_val_tag(&mut num_pr, "w:numId", &nid.to_string());
        }
        el.children.push(XmlNode::Element(num_pr));
    }

    let mut deferred_tail: Vec<&XmlElement> = Vec::new();
    for res in &p.residual_children {
        if matches!(res.qname.as_str(), "w:rPr" | "w:pPrChange") {
            deferred_tail.push(res);
        } else {
            el.children.push(XmlNode::Element(res.clone()));
        }
    }

    if let Some(pb) = &p.borders {
        let mut p_bdr = XmlElement::new("w:pBdr");
        if let Some(e) = &pb.top {
            p_bdr
                .children
                .push(XmlNode::Element(serialize_border_edge_el("w:top", e)));
        }
        if let Some(e) = &pb.left {
            p_bdr
                .children
                .push(XmlNode::Element(serialize_border_edge_el("w:left", e)));
        }
        if let Some(e) = &pb.bottom {
            p_bdr
                .children
                .push(XmlNode::Element(serialize_border_edge_el("w:bottom", e)));
        }
        if let Some(e) = &pb.right {
            p_bdr
                .children
                .push(XmlNode::Element(serialize_border_edge_el("w:right", e)));
        }
        if let Some(e) = &pb.between {
            p_bdr
                .children
                .push(XmlNode::Element(serialize_border_edge_el("w:between", e)));
        }
        if let Some(e) = &pb.bar {
            p_bdr
                .children
                .push(XmlNode::Element(serialize_border_edge_el("w:bar", e)));
        }
        if !p_bdr.children.is_empty() {
            el.children.push(XmlNode::Element(p_bdr));
        }
    }
    if let Some(shd_hex) = &p.shading_fill_hex {
        let mut shd = XmlElement::new("w:shd");
        shd.set_attr("w:val", "clear");
        shd.set_attr("w:color", "auto");
        shd.set_attr("w:fill", shd_hex);
        el.children.push(XmlNode::Element(shd));
    }
    if !p.tabs.is_empty() {
        let mut tabs_el = XmlElement::new("w:tabs");
        for ts in &p.tabs {
            let mut t = XmlElement::new("w:tab");
            let kv = match ts.kind {
                TabStopKind::Clear => "clear",
                TabStopKind::Left => "left",
                TabStopKind::Center => "center",
                TabStopKind::Right => "right",
                TabStopKind::Decimal => "decimal",
                TabStopKind::Bar => "bar",
                TabStopKind::Num => "num",
            };
            t.set_attr("w:val", kv);
            if ts.leader != TabLeaderKind::None {
                let lv = match ts.leader {
                    TabLeaderKind::Dot => "dot",
                    TabLeaderKind::Hyphen => "hyphen",
                    TabLeaderKind::Underscore => "underscore",
                    TabLeaderKind::Heavy => "heavy",
                    TabLeaderKind::MiddleDot => "middleDot",
                    TabLeaderKind::None => "none",
                };
                t.set_attr("w:leader", lv);
            }
            t.set_attr("w:pos", ts.pos.0.to_string());
            tabs_el.children.push(XmlNode::Element(t));
        }
        el.children.push(XmlNode::Element(tabs_el));
    }
    push_opt_on_off(&mut el, "w:suppressAutoHyphens", p.suppress_auto_hyphens);
    push_opt_on_off(&mut el, "w:kinsoku", p.kinsoku);
    push_opt_on_off(&mut el, "w:wordWrap", p.word_wrap);
    push_opt_on_off(&mut el, "w:overflowPunct", p.overflow_punct);
    push_opt_on_off(&mut el, "w:topLinePunct", p.top_line_punct);
    push_opt_on_off(&mut el, "w:autoSpaceDE", p.auto_space_de);
    push_opt_on_off(&mut el, "w:autoSpaceDN", p.auto_space_dn);
    push_opt_on_off(&mut el, "w:bidi", p.bidi);
    if let Some(fp) = &p.frame_pr {
        let mut fel = XmlElement::new("w:framePr");
        if let Some(dc) = &fp.drop_cap {
            fel.set_attr("w:dropCap", dc);
        }
        if let Some(ln) = fp.lines {
            fel.set_attr("w:lines", ln.to_string());
        }
        if let Some(w) = fp.w {
            fel.set_attr("w:w", w.0.to_string());
        }
        if let Some(h) = fp.h {
            fel.set_attr("w:h", h.0.to_string());
        }
        if let Some(hs) = fp.h_space {
            fel.set_attr("w:hSpace", hs.0.to_string());
        }
        if let Some(vs) = fp.v_space {
            fel.set_attr("w:vSpace", vs.0.to_string());
        }
        if let Some(wr) = &fp.wrap {
            fel.set_attr("w:wrap", wr);
        }
        if let Some(x) = fp.x {
            fel.set_attr("w:x", x.0.to_string());
        }
        if let Some(y) = fp.y {
            fel.set_attr("w:y", y.0.to_string());
        }
        if let Some(xa) = &fp.x_align {
            fel.set_attr("w:xAlign", xa);
        }
        if let Some(ya) = &fp.y_align {
            fel.set_attr("w:yAlign", ya);
        }
        el.children.push(XmlNode::Element(fel));
    }
    push_opt_on_off(&mut el, "w:snapToGrid", p.snap_to_grid);
    push_opt_on_off(&mut el, "w:suppressLineNumbers", p.suppress_line_numbers);

    if p.space_before.is_some()
        || p.space_after.is_some()
        || p.line_spacing_twip.is_some()
        || p.line_spacing_auto.is_some()
        || p.line_rule.is_some()
    {
        let mut sp = XmlElement::new("w:spacing");
        if let Some(b) = p.space_before {
            sp.set_attr("w:before", b.0.to_string());
        }
        if let Some(a) = p.space_after {
            sp.set_attr("w:after", a.0.to_string());
        }
        if let Some(la) = p.line_spacing_auto {
            sp.set_attr("w:line", la.0.to_string());
        } else if let Some(lt) = p.line_spacing_twip {
            sp.set_attr("w:line", lt.0.to_string());
        }
        if let Some(rule) = p.line_rule {
            let s = match rule {
                LineRule::Auto => "auto",
                LineRule::Exact => "exact",
                LineRule::AtLeast => "atLeast",
            };
            sp.set_attr("w:lineRule", s);
        }
        el.children.push(XmlNode::Element(sp));
    }

    if p.indent_left.is_some()
        || p.indent_right.is_some()
        || p.indent_first_line.is_some()
        || p.indent_hanging.is_some()
    {
        let mut ind = XmlElement::new("w:ind");
        if let Some(l) = p.indent_left {
            ind.set_attr("w:left", l.0.to_string());
        }
        if let Some(r) = p.indent_right {
            ind.set_attr("w:right", r.0.to_string());
        }
        if let Some(fl) = p.indent_first_line {
            ind.set_attr("w:firstLine", fl.0.to_string());
        }
        if let Some(h) = p.indent_hanging {
            ind.set_attr("w:hanging", h.0.to_string());
        }
        el.children.push(XmlNode::Element(ind));
    }

    push_opt_on_off(&mut el, "w:contextualSpacing", p.contextual_spacing);

    if let Some(jc) = p.justification {
        let s = match jc {
            Justification::Start => "left",
            Justification::Center => "center",
            Justification::End => "right",
            Justification::Both => "both",
            Justification::Distribute => "distribute",
        };
        push_val_tag(&mut el, "w:jc", s);
    }

    for tail in &deferred_tail {
        if tail.qname == "w:rPr" {
            el.children.push(XmlNode::Element((*tail).clone()));
        }
    }
    if let Some(sect) = &p.sect_pr {
        el.children.push(XmlNode::Element(sect.raw.clone()));
    }
    for tail in &deferred_tail {
        if tail.qname == "w:pPrChange" {
            el.children.push(XmlNode::Element((*tail).clone()));
        }
    }

    Some(el)
}

pub fn serialize_r_pr(r: &RunProps) -> Option<XmlElement> {
    let has_data = r.present
        || r.style_id.is_some()
        || r.fonts.is_some()
        || r.bold.is_some()
        || r.italic.is_some()
        || r.caps.is_some()
        || r.small_caps.is_some()
        || r.strike.is_some()
        || r.vanish.is_some()
        || r.color_hex.is_some()
        || r.theme_color.is_some()
        || r.size_hps.is_some()
        || r.size_cs_hps.is_some()
        || r.underline.is_some()
        || r.vert_align.is_some()
        || r.highlight.is_some()
        || r.shading_fill_hex.is_some()
        || r.char_spacing_twip.is_some()
        || r.char_scale_pct.is_some()
        || r.dstrike.is_some()
        || !r.residual_children.is_empty();
    if !has_data {
        return None;
    }

    let mut el = XmlElement {
        qname: "w:rPr".to_string(),
        attrs: r.attrs.clone(),
        children: Vec::new(),
    };

    if let Some(sid) = &r.style_id {
        push_val_tag(&mut el, "w:rStyle", sid);
    }
    if let Some(f) = &r.fonts {
        let mut rf = XmlElement::new("w:rFonts");
        if let Some(v) = &f.ascii {
            rf.set_attr("w:ascii", v);
        }
        if let Some(v) = &f.h_ansi {
            rf.set_attr("w:hAnsi", v);
        }
        if let Some(v) = &f.east_asia {
            rf.set_attr("w:eastAsia", v);
        }
        if let Some(v) = &f.cs {
            rf.set_attr("w:cs", v);
        }
        if let Some(v) = &f.ascii_theme {
            rf.set_attr("w:asciiTheme", v);
        }
        if let Some(v) = &f.h_ansi_theme {
            rf.set_attr("w:hAnsiTheme", v);
        }
        if let Some(v) = &f.east_asia_theme {
            rf.set_attr("w:eastAsiaTheme", v);
        }
        if let Some(v) = &f.cs_theme {
            rf.set_attr("w:cstheme", v);
        }
        if let Some(v) = &f.hint {
            rf.set_attr("w:hint", v);
        }
        el.children.push(XmlNode::Element(rf));
    }

    push_opt_on_off(&mut el, "w:b", r.bold);
    push_opt_on_off(&mut el, "w:i", r.italic);
    push_opt_on_off(&mut el, "w:caps", r.caps);
    push_opt_on_off(&mut el, "w:smallCaps", r.small_caps);
    push_opt_on_off(&mut el, "w:strike", r.strike);
    push_opt_on_off(&mut el, "w:dstrike", r.dstrike);
    push_opt_on_off(&mut el, "w:vanish", r.vanish);

    if r.color_hex.is_some() || r.theme_color.is_some() {
        let mut col = XmlElement::new("w:color");
        if let Some(c) = &r.color_hex {
            col.set_attr("w:val", c);
        }
        if let Some(tc) = &r.theme_color {
            col.set_attr("w:themeColor", tc);
        }
        if let Some(tt) = r.theme_tint {
            col.set_attr("w:themeTint", format!("{:02X}", tt));
        }
        if let Some(ts) = r.theme_shade {
            col.set_attr("w:themeShade", format!("{:02X}", ts));
        }
        el.children.push(XmlNode::Element(col));
    }
    if let Some(sz) = r.size_hps {
        push_val_tag(&mut el, "w:sz", &sz.0.to_string());
    }
    if let Some(sz_cs) = r.size_cs_hps {
        push_val_tag(&mut el, "w:szCs", &sz_cs.0.to_string());
    }
    if let Some(sp) = r.char_spacing_twip {
        push_val_tag(&mut el, "w:spacing", &sp.0.to_string());
    }
    if let Some(sc) = r.char_scale_pct {
        push_val_tag(&mut el, "w:w", &sc.to_string());
    }
    if let Some(hl) = &r.highlight {
        push_val_tag(&mut el, "w:highlight", hl);
    }
    if let Some(u) = &r.underline {
        let mut u_el = XmlElement::new("w:u");
        u_el.set_attr("w:val", &u.val);
        if let Some(c) = &u.color_hex {
            u_el.set_attr("w:color", c);
        }
        if let Some(tc) = &u.theme_color {
            u_el.set_attr("w:themeColor", tc);
        }
        if let Some(tt) = u.theme_tint {
            u_el.set_attr("w:themeTint", format!("{:02X}", tt));
        }
        if let Some(ts) = u.theme_shade {
            u_el.set_attr("w:themeShade", format!("{:02X}", ts));
        }
        el.children.push(XmlNode::Element(u_el));
    }
    if let Some(shd_hex) = &r.shading_fill_hex {
        let mut shd = XmlElement::new("w:shd");
        shd.set_attr("w:val", "clear");
        shd.set_attr("w:color", "auto");
        shd.set_attr("w:fill", shd_hex);
        el.children.push(XmlNode::Element(shd));
    }
    if let Some(va) = r.vert_align {
        let vs = match va {
            VertAlignRun::Baseline => "baseline",
            VertAlignRun::Superscript => "superscript",
            VertAlignRun::Subscript => "subscript",
        };
        push_val_tag(&mut el, "w:vertAlign", vs);
    }
    for res in &r.residual_children {
        el.children.push(XmlNode::Element(res.clone()));
    }

    Some(el)
}

fn serialize_inline(node: &InlineNode) -> XmlElement {
    match node {
        InlineNode::Run(r) => serialize_run(r, false),
        InlineNode::Inserted {
            meta,
            runs,
            residual,
        } => serialize_revision("w:ins", meta, runs, residual, false),
        InlineNode::Deleted {
            meta,
            runs,
            residual,
        } => serialize_revision("w:del", meta, runs, residual, true),
        InlineNode::MovedFrom {
            meta,
            runs,
            residual,
        } => serialize_revision("w:moveFrom", meta, runs, residual, false),
        InlineNode::MovedTo {
            meta,
            runs,
            residual,
        } => serialize_revision("w:moveTo", meta, runs, residual, false),
        InlineNode::BookmarkStart {
            id,
            name,
            extra_attrs,
        } => {
            let mut el = XmlElement::new("w:bookmarkStart");
            el.set_attr("w:id", id);
            el.set_attr("w:name", name);
            for (k, v) in extra_attrs {
                el.set_attr(k, v);
            }
            el
        }
        InlineNode::BookmarkEnd { id, extra_attrs } => {
            let mut el = XmlElement::new("w:bookmarkEnd");
            el.set_attr("w:id", id);
            for (k, v) in extra_attrs {
                el.set_attr(k, v);
            }
            el
        }
        InlineNode::CommentRangeStart { id, extra_attrs } => {
            let mut el = XmlElement::new("w:commentRangeStart");
            el.set_attr("w:id", id);
            for (k, v) in extra_attrs {
                el.set_attr(k, v);
            }
            el
        }
        InlineNode::CommentRangeEnd { id, extra_attrs } => {
            let mut el = XmlElement::new("w:commentRangeEnd");
            el.set_attr("w:id", id);
            for (k, v) in extra_attrs {
                el.set_attr(k, v);
            }
            el
        }
        InlineNode::Opaque(el) => el.clone(),
    }
}

fn serialize_revision(
    tag: &str,
    meta: &RevisionMeta,
    runs: &[Run],
    residual: &[XmlElement],
    use_del_text: bool,
) -> XmlElement {
    let mut el = XmlElement::new(tag);
    el.set_attr("w:id", &meta.id);
    el.set_attr("w:author", &meta.author);
    if let Some(d) = &meta.date {
        el.set_attr("w:date", d);
    }
    for (k, v) in &meta.extra_attrs {
        el.set_attr(k, v);
    }
    for r in runs {
        el.children
            .push(XmlNode::Element(serialize_run(r, use_del_text)));
    }
    for res in residual {
        el.children.push(XmlNode::Element(res.clone()));
    }
    el
}

fn serialize_run(r: &Run, force_del_text: bool) -> XmlElement {
    let mut el = XmlElement {
        qname: "w:r".to_string(),
        attrs: r.attrs.clone(),
        children: Vec::new(),
    };
    if let Some(rpr) = serialize_r_pr(&r.props) {
        el.children.push(XmlNode::Element(rpr));
    }
    for item in &r.items {
        match item {
            RunItem::Text(t) | RunItem::DeletedText(t) => {
                let tag = if force_del_text { "w:delText" } else { "w:t" };
                let mut tel = XmlElement::new(tag);
                tel.children.push(XmlNode::Text(t.clone()));
                el.children.push(XmlNode::Element(tel));
            }
            RunItem::Tab => el.children.push(XmlNode::Element(XmlElement::new("w:tab"))),
            RunItem::Break(kind) => {
                let mut br = XmlElement::new("w:br");
                if let Some(k) = kind {
                    br.set_attr("w:type", k);
                }
                el.children.push(XmlNode::Element(br));
            }
            RunItem::FootnoteReference { id, extra_attrs } => {
                let mut fref = XmlElement::new("w:footnoteReference");
                for (k, v) in extra_attrs {
                    fref.set_attr(k, v);
                }
                fref.set_attr("w:id", id.to_string());
                el.children.push(XmlNode::Element(fref));
            }
            RunItem::EndnoteReference { id, extra_attrs } => {
                let mut eref = XmlElement::new("w:endnoteReference");
                for (k, v) in extra_attrs {
                    eref.set_attr(k, v);
                }
                eref.set_attr("w:id", id.to_string());
                el.children.push(XmlNode::Element(eref));
            }
            RunItem::CommentReference { id, extra_attrs } => {
                let mut cref = XmlElement::new("w:commentReference");
                for (k, v) in extra_attrs {
                    cref.set_attr(k, v);
                }
                cref.set_attr("w:id", id);
                el.children.push(XmlNode::Element(cref));
            }
            RunItem::Opaque(o) => el.children.push(XmlNode::Element(o.clone())),
        }
    }
    el
}

fn serialize_table(t: &Table) -> XmlElement {
    let mut el = XmlElement::new("w:tbl");
    if let Some(pr) = &t.tbl_pr {
        el.children.push(XmlNode::Element(pr.clone()));
    }
    if let Some(raw_grid) = &t.tbl_grid_raw {
        el.children.push(XmlNode::Element(raw_grid.clone()));
    } else if !t.tbl_grid.is_empty() {
        let mut grid = XmlElement::new("w:tblGrid");
        for w in &t.tbl_grid {
            let mut col = XmlElement::new("w:gridCol");
            col.set_attr("w:w", w.0.to_string());
            grid.children.push(XmlNode::Element(col));
        }
        el.children.push(XmlNode::Element(grid));
    }
    for row in &t.rows {
        let mut tr = XmlElement {
            qname: "w:tr".to_string(),
            attrs: row.attrs.clone(),
            children: Vec::new(),
        };
        if let Some(tr_pr) = &row.tr_pr {
            tr.children.push(XmlNode::Element(tr_pr.clone()));
        }
        for cell in &row.cells {
            let mut tc = XmlElement {
                qname: "w:tc".to_string(),
                attrs: cell.attrs.clone(),
                children: Vec::new(),
            };
            if let Some(tc_pr) = &cell.tc_pr {
                tc.children.push(XmlNode::Element(tc_pr.clone()));
            }
            for b in &cell.blocks {
                tc.children.push(XmlNode::Element(serialize_block(b)));
            }
            tr.children.push(XmlNode::Element(tc));
        }
        el.children.push(XmlNode::Element(tr));
    }
    for extra in &t.extra_children {
        el.children.push(XmlNode::Element(extra.clone()));
    }
    el
}

fn push_val_tag(parent: &mut XmlElement, tag: &str, val: &str) {
    let mut el = XmlElement::new(tag);
    el.set_attr("w:val", val);
    parent.children.push(XmlNode::Element(el));
}

fn push_opt_on_off(parent: &mut XmlElement, tag: &str, val: Option<bool>) {
    if let Some(b) = val {
        let mut el = XmlElement::new(tag);
        if !b {
            el.set_attr("w:val", "0");
        }
        parent.children.push(XmlNode::Element(el));
    }
}

/// Extracts normalized fixed-point `DrawingSpec` from `<w:drawing>` or active `<mc:AlternateContent>` choice.
pub fn extract_drawing_spec(el: &XmlElement) -> Option<DrawingSpec> {
    if el.qname == "mc:AlternateContent" {
        for c in el.child_elements() {
            if c.local_name() == "Choice" {
                for sub in c.child_elements() {
                    if let Some(d) = extract_drawing_spec(sub) {
                        return Some(d);
                    }
                }
            }
        }
        for c in el.child_elements() {
            if c.local_name() == "Fallback" {
                for sub in c.child_elements() {
                    if let Some(d) = extract_drawing_spec(sub) {
                        return Some(d);
                    }
                }
            }
        }
        return None;
    }
    if el.qname != "w:drawing" {
        return None;
    }
    let container = el
        .child_elements()
        .find(|c| c.local_name() == "inline" || c.local_name() == "anchor")?;
    let is_anchor = container.local_name() == "anchor";
    let behind_doc = container
        .attr("behindDoc")
        .map(|v| v == "1" || v == "true")
        .unwrap_or(false);

    let parse_dist = |attr_name: &str| -> Twip {
        container
            .attr(attr_name)
            .and_then(|v| v.parse::<i64>().ok())
            .map(|emu| Emu(emu).round_to_twip())
            .unwrap_or(Twip::ZERO)
    };
    let dist_top = parse_dist("distT");
    let dist_bottom = parse_dist("distB");
    let dist_left = parse_dist("distL");
    let dist_right = parse_dist("distR");

    let mut width_twip = Twip(1440);
    let mut height_twip = Twip(1440);
    let mut wrap_mode = if is_anchor {
        DrawingWrapMode::WrapSquare
    } else {
        DrawingWrapMode::Inline
    };
    let mut h_align = DrawingHAlign::Offset(Twip::ZERO);
    let mut h_rel_page = false;
    let mut v_offset_twip = Twip::ZERO;
    let mut v_rel_page = false;

    for c in container.child_elements() {
        match c.local_name() {
            "extent" => {
                if let Some(cx) = c.attr("cx").and_then(|v| v.parse::<i64>().ok()) {
                    width_twip = Emu(cx).truncate_to_twip().max(Twip(20));
                }
                if let Some(cy) = c.attr("cy").and_then(|v| v.parse::<i64>().ok()) {
                    height_twip = Emu(cy).truncate_to_twip().max(Twip(20));
                }
            }
            "wrapNone" => wrap_mode = DrawingWrapMode::WrapNone,
            "wrapSquare" => wrap_mode = DrawingWrapMode::WrapSquare,
            "wrapTight" | "wrapThrough" => wrap_mode = DrawingWrapMode::WrapTight,
            "wrapTopAndBottom" => wrap_mode = DrawingWrapMode::WrapTopAndBottom,
            "positionH" => {
                h_rel_page = c.attr("relativeFrom") == Some("page");
                for pc in c.child_elements() {
                    if pc.local_name() == "posOffset" {
                        if let Ok(emu) = pc.text_concat().trim().parse::<i64>() {
                            h_align = DrawingHAlign::Offset(Emu(emu).round_to_twip());
                        }
                    } else if pc.local_name() == "align" {
                        h_align = match pc.text_concat().trim() {
                            "center" => DrawingHAlign::Center,
                            "right" | "outside" => DrawingHAlign::Right,
                            "left" | "inside" => DrawingHAlign::Left,
                            _ => DrawingHAlign::Offset(Twip::ZERO),
                        };
                    }
                }
            }
            "positionV" => {
                v_rel_page = c.attr("relativeFrom") == Some("page");
                for pc in c.child_elements() {
                    if pc.local_name() == "posOffset" {
                        if let Ok(emu) = pc.text_concat().trim().parse::<i64>() {
                            v_offset_twip = Emu(emu).round_to_twip();
                        }
                    }
                }
            }
            _ => {}
        }
    }

    let mut embed_rel_id = None;
    let mut chart_rel_id = None;
    let mut diagram_data_rel_id = None;
    let mut diagram_layout_rel_id = None;
    let mut shape_fill_hex = None;
    let mut shape_stroke_hex = None;
    let mut caption_parts = Vec::new();
    let mut stack = vec![container];
    while let Some(node) = stack.pop() {
        match node.local_name() {
            "blip" => {
                if let Some(rid) = node.attr("r:embed").or_else(|| node.attr("embed")) {
                    embed_rel_id = Some(rid.to_string());
                }
            }
            "chart" => {
                if let Some(rid) = node.attr("r:id").or_else(|| node.attr("id")) {
                    if !rid.is_empty() {
                        chart_rel_id = Some(rid.to_string());
                    }
                }
            }
            "relIds" => {
                if let Some(dm) = node.attr("r:dm").or_else(|| node.attr("dm")) {
                    if !dm.is_empty() {
                        diagram_data_rel_id = Some(dm.to_string());
                    }
                }
                if let Some(lo) = node.attr("r:lo").or_else(|| node.attr("lo")) {
                    if !lo.is_empty() {
                        diagram_layout_rel_id = Some(lo.to_string());
                    }
                }
            }
            "solidFill" if shape_fill_hex.is_none() => {
                for sc in node.child_elements() {
                    if sc.local_name() == "srgbClr" {
                        if let Some(val) = sc.attr("val") {
                            shape_fill_hex = Some(val.to_string());
                        }
                    }
                }
            }
            "ln" => {
                for lc in node.child_elements() {
                    if lc.local_name() == "solidFill" {
                        for sc in lc.child_elements() {
                            if sc.local_name() == "srgbClr" {
                                if let Some(val) = sc.attr("val") {
                                    shape_stroke_hex = Some(val.to_string());
                                }
                            }
                        }
                    }
                }
            }
            "t" if node.qname == "w:t" => {
                let txt = node.text_concat();
                if !txt.is_empty() {
                    caption_parts.push(txt);
                }
            }
            _ => {}
        }
        let ch: Vec<&XmlElement> = node.child_elements().collect();
        for sub in ch.into_iter().rev() {
            stack.push(sub);
        }
    }

    let vector_scene =
        if embed_rel_id.is_none() && chart_rel_id.is_none() && diagram_data_rel_id.is_none() {
            parse_drawing_scene(el)
        } else {
            None
        };
    let has_rich_textbox = vector_scene
        .as_ref()
        .map(|vs| (vs.summary_flags & BlockSummaryMask::HAS_TEXTBOX) != 0)
        .unwrap_or(false);
    let caption_text = if caption_parts.is_empty() || has_rich_textbox {
        None
    } else {
        Some(caption_parts.join(""))
    };

    Some(DrawingSpec {
        is_anchor,
        wrap_mode,
        behind_doc,
        width_twip,
        height_twip,
        h_align,
        h_rel_page,
        v_offset_twip,
        v_rel_page,
        dist_top,
        dist_bottom,
        dist_left,
        dist_right,
        embed_rel_id,
        chart_rel_id,
        diagram_data_rel_id,
        diagram_layout_rel_id,
        shape_fill_hex,
        shape_stroke_hex,
        caption_text,
        vector_scene,
    })
}

/// Parses child `<w:r>` runs inside `<w:hyperlink>` or `<w:fldSimple>` Opaque inline elements on demand.
pub fn extract_child_runs_from_element(el: &XmlElement) -> Vec<Run> {
    el.child_elements()
        .filter(|c| c.qname == "w:r")
        .map(|c| parse_run(c, false))
        .collect()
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
                Block::Opaque(_) => {}
            }
        }
        out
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
