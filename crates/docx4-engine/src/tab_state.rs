// SPDX-License-Identifier: MIT OR Apache-2.0
//! Stateful document tab subsystems backing headless command execution in `docx4-engine`.

use docx4_formats::TabularSheet;
use docx4_model::RunProps;
use std::collections::{BTreeMap, BTreeSet};

/// A threaded review comment attached to a document block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommentEntry {
    pub id: String,
    pub author: String,
    pub text: String,
    pub block_index: usize,
    pub resolved: bool,
    pub date_iso: String,
}

/// A footnote or endnote record linked to a document block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FootnoteEntry {
    pub id: i32,
    pub is_endnote: bool,
    pub block_index: usize,
    pub text: String,
}

/// Wrapping mode for floating drawing objects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WrapMode {
    InLine,
    Square,
    Tight,
    Through,
    TopAndBottom,
    BehindText,
    InFrontOfText,
}

impl WrapMode {
    /// Returns the canonical OOXML wrap name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::InLine => "inLine",
            Self::Square => "square",
            Self::Tight => "tight",
            Self::Through => "through",
            Self::TopAndBottom => "topAndBottom",
            Self::BehindText => "behindText",
            Self::InFrontOfText => "inFrontOfText",
        }
    }
}

/// Kind of graphical object stored in the document canvas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DrawingObjectKind {
    Picture,
    Shape,
    IconSvg,
    SmartArt,
    Chart,
    WordArt,
    TextBox,
    DrawingCanvas,
    OlePackage,
    OnlineVideo,
    SignatureLine,
}

/// A stateful drawing, picture, shape, chart, SmartArt, WordArt, or OLE object.
#[derive(Debug, Clone, PartialEq)]
pub struct DrawingObject {
    pub id: u32,
    pub kind: DrawingObjectKind,
    pub preset: String,
    pub block_index: usize,
    pub x_twip: i32,
    pub y_twip: i32,
    pub width_twip: i32,
    pub height_twip: i32,
    pub rotation_deg: i32,
    pub z_order: i32,
    pub wrap_mode: WrapMode,
    pub wrap_points: Vec<(i32, i32)>,
    pub group_id: Option<u32>,
    pub fill_hex: Option<String>,
    pub outline_weight_pt: f64,
    pub outline_dash: String,
    pub effect: Option<String>,
    pub text: String,
    pub alt_text: String,
    pub brightness: i32,
    pub grayscale: bool,
    pub posterize: bool,
    pub transparency_pct: u8,
    pub background_removed: bool,
    pub compressed_dpi: Option<u32>,
    pub crop_rect: [f64; 4],
    pub payload_bytes: Vec<u8>,
    pub chart_series: Vec<(String, Vec<f64>)>,
    pub smartart_nodes: Vec<(u8, String)>,
    pub smartart_rtl: bool,
    pub smartart_palette: String,
    pub wordart_warp: Option<String>,
}

impl DrawingObject {
    /// Constructs a new graphical object with sensible geometry defaults.
    pub fn new(
        id: u32,
        kind: DrawingObjectKind,
        preset: impl Into<String>,
        block_index: usize,
    ) -> Self {
        Self {
            id,
            kind,
            preset: preset.into(),
            block_index,
            x_twip: 0,
            y_twip: 0,
            width_twip: 2880,
            height_twip: 1800,
            rotation_deg: 0,
            z_order: id as i32,
            wrap_mode: WrapMode::InLine,
            wrap_points: Vec::new(),
            group_id: None,
            fill_hex: None,
            outline_weight_pt: 1.0,
            outline_dash: "solid".to_string(),
            effect: None,
            text: String::new(),
            alt_text: String::new(),
            brightness: 0,
            grayscale: false,
            posterize: false,
            transparency_pct: 0,
            background_removed: false,
            compressed_dpi: None,
            crop_rect: [0.0, 0.0, 1.0, 1.0],
            payload_bytes: Vec::new(),
            chart_series: Vec::new(),
            smartart_nodes: Vec::new(),
            smartart_rtl: false,
            smartart_palette: "colorful".to_string(),
            wordart_warp: None,
        }
    }
}

/// An ink stroke captured by the Draw subsystem.
#[derive(Debug, Clone, PartialEq)]
pub struct InkStroke {
    pub id: u32,
    pub tool: String,
    pub color_hex: String,
    pub thickness_pt: f64,
    pub points: Vec<(f64, f64)>,
}

/// A developer Structured Document Tag (SDT) or legacy form field entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentControlEntry {
    pub id: u32,
    pub kind: String,
    pub tag: String,
    pub title: String,
    pub block_index: usize,
    pub value: String,
    pub checked: bool,
    pub options: Vec<String>,
    pub xpath_binding: Option<String>,
    pub grouped: bool,
}

/// A tracked document field with instruction code, cached evaluation, and lock flag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldEntry {
    pub id: u32,
    pub block_index: usize,
    pub instruction: String,
    pub cached_result: String,
    pub locked: bool,
    pub show_code: bool,
}

/// A user-defined or modified style record tracked in the session style catalog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomStyleRecord {
    pub style_id: String,
    pub display_name: String,
    pub based_on: Option<String>,
    pub font_family: Option<String>,
    pub size_hps: Option<i32>,
    pub color_hex: Option<String>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
}

/// Clipboard buffer storing both plain text and run formatting properties.
#[derive(Debug, Clone, Default)]
pub struct TabClipboard {
    pub plain_text: String,
    pub source_props: Option<RunProps>,
    pub html_fragment: Option<String>,
}

/// Active mail merge workspace configuration and recipient table.
#[derive(Debug, Clone, Default)]
pub struct MailMergeState {
    pub document_kind: String,
    pub recipients: Option<TabularSheet>,
    pub filter_column: Option<String>,
    pub filter_value: Option<String>,
    pub sort_column: Option<String>,
    pub sort_ascending: bool,
    pub highlight_fields: bool,
    pub rules_applied: Vec<String>,
    pub last_merged_count: usize,
}

/// Extended view, outline, markup, canvas, and macro state.
#[derive(Debug, Clone)]
pub struct ExtendedViewState {
    pub focus_mode: bool,
    pub immersive_learning: bool,
    pub vertical_page_movement: bool,
    pub show_status_bar: bool,
    pub show_ribbon: bool,
    pub page_color_inverse: bool,
    pub split_window: bool,
    pub view_side_by_side: bool,
    pub synchronous_scrolling: bool,
    pub window_position_reset_count: u32,
    pub show_properties_pane: bool,
    pub show_styles_inspector: bool,
    pub show_reveal_formatting: bool,
    pub show_thumbnails_pane: bool,
    pub highlight_bookmarks: bool,
    pub show_field_codes: bool,
    pub field_shading: String,
    pub show_crop_marks: bool,
    pub show_text_boundaries: bool,
    pub show_white_space: bool,
    pub rtl_view: bool,
    pub markup_mode: String,
    pub show_insertions_deletions: bool,
    pub show_formatting_markup: bool,
    pub reviewing_pane: String,
    pub design_mode: bool,
    pub outline_max_level: u8,
    pub outline_collapsed_blocks: BTreeSet<usize>,
    pub outline_first_line_only: bool,
    pub outline_show_formatting: bool,
    pub master_document_shown: bool,
    pub subdocuments: Vec<String>,
    pub ruler_guide: bool,
    pub viewport_width_px: u32,
    pub viewport_height_px: u32,
    pub pan_x_px: i32,
    pub pan_y_px: i32,
    pub macro_recording: bool,
    pub macro_paused: bool,
    pub recorded_macro_steps: Vec<String>,
}

impl Default for ExtendedViewState {
    fn default() -> Self {
        Self {
            focus_mode: false,
            immersive_learning: false,
            vertical_page_movement: true,
            show_status_bar: true,
            show_ribbon: true,
            page_color_inverse: false,
            split_window: false,
            view_side_by_side: false,
            synchronous_scrolling: false,
            window_position_reset_count: 0,
            show_properties_pane: false,
            show_styles_inspector: false,
            show_reveal_formatting: false,
            show_thumbnails_pane: false,
            highlight_bookmarks: false,
            show_field_codes: false,
            field_shading: "selected".to_string(),
            show_crop_marks: false,
            show_text_boundaries: false,
            show_white_space: true,
            rtl_view: false,
            markup_mode: "all".to_string(),
            show_insertions_deletions: true,
            show_formatting_markup: true,
            reviewing_pane: "none".to_string(),
            design_mode: false,
            outline_max_level: 9,
            outline_collapsed_blocks: BTreeSet::new(),
            outline_first_line_only: false,
            outline_show_formatting: true,
            master_document_shown: false,
            subdocuments: Vec::new(),
            ruler_guide: false,
            viewport_width_px: 1280,
            viewport_height_px: 800,
            pan_x_px: 0,
            pan_y_px: 0,
            macro_recording: false,
            macro_paused: false,
            recorded_macro_steps: Vec::new(),
        }
    }
}

/// Complete domain state associated with a `ManagedDocumentTab`.
#[derive(Debug, Clone)]
pub struct EngineTabState {
    pub clipboard: TabClipboard,
    pub comments: Vec<CommentEntry>,
    pub footnotes: Vec<FootnoteEntry>,
    pub objects: Vec<DrawingObject>,
    pub ink_strokes: Vec<InkStroke>,
    pub content_controls: Vec<ContentControlEntry>,
    pub fields: Vec<FieldEntry>,
    pub mail_merge: MailMergeState,
    pub ext_view: ExtendedViewState,
    pub custom_styles: BTreeMap<String, CustomStyleRecord>,
    pub style_set_name: String,
    pub theme_name: String,
    pub color_palette: String,
    pub font_theme: String,
    pub paragraph_spacing_preset: String,
    pub watermark_text: Option<String>,
    pub page_color_hex: Option<String>,
    pub different_odd_even: bool,
    pub link_to_previous: bool,
    pub proofing_language: String,
    pub format_painter: Option<RunProps>,
    pub headers: BTreeMap<String, String>,
    pub footers: BTreeMap<String, String>,
    pub page_number_position: Option<String>,
    pub page_number_format: String,
    pub index_entries: Vec<(String, usize)>,
    pub toa_entries: Vec<String>,
    pub captions: Vec<(String, String, usize)>,
    pub recent_files: Vec<String>,
    pub doc_properties: BTreeMap<String, String>,
    pub print_imposition: String,
    pub options: BTreeMap<String, String>,
    pub active_find_matches: Vec<(usize, usize, usize)>,
    pub active_find_cursor: usize,
    pub active_comment_cursor: usize,
    pub active_change_cursor: usize,
    pub active_footnote_cursor: usize,
    pub active_field_cursor: usize,
    pub active_object_id: Option<u32>,
    pub active_sdt_id: Option<u32>,
    pub draw_tool: String,
    pub stroke_color_hex: String,
    pub stroke_thickness_pt: f64,
    pub show_comments: bool,
    pub lock_tracking: bool,
    pub read_aloud_block: usize,
    pub custom_dictionary: BTreeSet<String>,
    pub add_ins: Vec<String>,
    pub vba_modules: Vec<String>,
    pub equation_display_mode: String,
    pub equation_justification: String,
    pub next_entity_id: u32,
    pub next_bookmark_id: u32,
    pub last_command_id: Option<String>,
    pub last_command_text: Option<String>,
    pub last_saved_bytes: Option<Vec<u8>>,
    pub last_saved_format: Option<String>,
    pub open_password: Option<String>,
    pub multi_level_list_templates: BTreeMap<i32, Vec<String>>,
}

impl Default for EngineTabState {
    fn default() -> Self {
        let mut props = BTreeMap::new();
        props.insert("creator".to_string(), "Docx4 User".to_string());
        props.insert("title".to_string(), "Untitled".to_string());
        props.insert("subject".to_string(), String::new());
        props.insert("keywords".to_string(), String::new());
        Self {
            clipboard: TabClipboard::default(),
            comments: Vec::new(),
            footnotes: Vec::new(),
            objects: Vec::new(),
            ink_strokes: Vec::new(),
            content_controls: Vec::new(),
            fields: Vec::new(),
            mail_merge: MailMergeState {
                document_kind: "normal".to_string(),
                sort_ascending: true,
                ..MailMergeState::default()
            },
            ext_view: ExtendedViewState::default(),
            custom_styles: BTreeMap::new(),
            style_set_name: "Default".to_string(),
            theme_name: "Office".to_string(),
            color_palette: "Office".to_string(),
            font_theme: "Calibri".to_string(),
            paragraph_spacing_preset: "Default".to_string(),
            watermark_text: None,
            page_color_hex: None,
            different_odd_even: false,
            link_to_previous: true,
            proofing_language: "en-US".to_string(),
            format_painter: None,
            headers: BTreeMap::new(),
            footers: BTreeMap::new(),
            page_number_position: None,
            page_number_format: "decimal".to_string(),
            index_entries: Vec::new(),
            toa_entries: Vec::new(),
            captions: Vec::new(),
            recent_files: Vec::new(),
            doc_properties: props,
            print_imposition: "normal".to_string(),
            options: BTreeMap::new(),
            active_find_matches: Vec::new(),
            active_find_cursor: 0,
            active_comment_cursor: 0,
            active_change_cursor: 0,
            active_footnote_cursor: 0,
            active_field_cursor: 0,
            active_object_id: None,
            active_sdt_id: None,
            draw_tool: "select".to_string(),
            stroke_color_hex: "000000".to_string(),
            stroke_thickness_pt: 1.5,
            show_comments: true,
            lock_tracking: false,
            read_aloud_block: 0,
            custom_dictionary: BTreeSet::new(),
            add_ins: vec![
                "docx4-core-proofing".to_string(),
                "docx4-zotero-bridge".to_string(),
            ],
            vba_modules: Vec::new(),
            equation_display_mode: "professional".to_string(),
            equation_justification: "centerGroup".to_string(),
            next_entity_id: 1,
            next_bookmark_id: 1,
            last_command_id: None,
            last_command_text: None,
            last_saved_bytes: None,
            last_saved_format: None,
            open_password: None,
            multi_level_list_templates: BTreeMap::new(),
        }
    }
}

impl EngineTabState {
    /// Allocates a monotonically increasing identifier for objects, controls, or fields.
    pub fn alloc_id(&mut self) -> u32 {
        let id = self.next_entity_id;
        self.next_entity_id = self.next_entity_id.saturating_add(1);
        id
    }

    /// Returns a mutable reference to the currently selected drawing object, or the latest one.
    pub(crate) fn active_object_mut(&mut self) -> Option<&mut DrawingObject> {
        if let Some(target_id) = self.active_object_id {
            if let Some(pos) = self.objects.iter().position(|o| o.id == target_id) {
                return self.objects.get_mut(pos);
            }
        }
        self.objects.last_mut()
    }

    /// Returns a mutable reference to the active drawing object matching a specific kind, or creates one.
    pub(crate) fn ensure_object_of_kind(
        &mut self,
        kind: DrawingObjectKind,
        default_preset: &str,
        block_index: usize,
    ) -> &mut DrawingObject {
        if let Some(target_id) = self.active_object_id {
            if let Some(pos) = self
                .objects
                .iter()
                .position(|o| o.id == target_id && o.kind == kind)
            {
                return &mut self.objects[pos];
            }
        }
        if let Some(pos) = self.objects.iter().rposition(|o| o.kind == kind) {
            self.active_object_id = Some(self.objects[pos].id);
            return &mut self.objects[pos];
        }
        let id = self.alloc_id();
        let obj = DrawingObject::new(id, kind, default_preset, block_index);
        self.objects.push(obj);
        self.active_object_id = Some(id);
        let last = self.objects.len() - 1;
        &mut self.objects[last]
    }
}
