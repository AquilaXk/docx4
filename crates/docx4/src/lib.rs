// SPDX-License-Identifier: MIT OR Apache-2.0
//! Ergonomic DX-friendly top-level facade for the `docx4` Phase 5 pure-Rust ECMA-376 WordprocessingML (`.docx`) engine.
//! Integrates 33 pure-Rust crates: lazy multi-story OPC storage, empirical ECMA-376 conformance validation,
//! `BitChunk64` Roaring-style inverted bitmap query optimizer, multi-level Korean/Latin numbering,
//! 2-pass `PAGE`/`NUMPAGES`/`PAGEREF`/`TOC` field convergence, page-checkpointed sub-millisecond incremental layout,
//! DrawingML, native ChartML + Extended ChartML, SmartArt diagrams, Office Math, 150-DPI PNG/SVG rendering, and PDF 1.7 export.
//!
//! # Examples
//!
//! Build a `.docx` document with the fluent builder and inspect its extracted text:
//!
//! ```
//! use docx4::Docx;
//!
//! let mut doc = Docx::builder()
//!     .heading1("Quarterly Engineering Report")
//!     .paragraph("Deterministic pure-Rust layout and export.")
//!     .build()?;
//! assert!(doc.plain_text_body().contains("Quarterly Engineering Report"));
//! let bytes = doc.save_bytes()?;
//! assert!(bytes.starts_with(b"PK"));
//! # Ok::<(), docx4::DocxDiagnostic>(())
//! ```
//!
//! Generate the built-in multi-element showcase sample and validate it:
//!
//! ```
//! use docx4::Docx;
//!
//! let mut sample = Docx::create_sample()?;
//! let saved = sample.save_bytes()?;
//! let report = Docx::validate_bytes(&saved);
//! assert!(report.is_word_editable_clean());
//! # Ok::<(), docx4::DocxDiagnostic>(())
//! ```
//!
//! Build the secondary `BitChunk64` bitmap index and execute a structured query:
//!
//! ```
//! use docx4::{DocumentQuery, Docx};
//!
//! let mut sample = Docx::create_sample()?;
//! sample.build_secondary_index();
//! let res = sample.execute_query(&DocumentQuery::new().with_tables());
//! assert!(!res.hits.is_empty());
//! # Ok::<(), docx4::DocxDiagnostic>(())
//! ```

#![forbid(unsafe_code)]

mod containers_and_crypto;
pub mod dx_sdk;
mod fields_merge;

pub use fields_merge::{
    execute_tabular_mail_merge_doc, TabularMailMergeResult, DEFAULT_MAX_MAIL_MERGE_RECORDS,
};

#[cfg(feature = "engine")]
pub use docx4_engine::accessibility_ua;
#[cfg(feature = "engine")]
pub use docx4_engine::diff_merge;
#[cfg(feature = "engine")]
pub use docx4_engine::doc_template as template_engine;

#[cfg(feature = "engine")]
pub use docx4_engine::accessibility_ua::{
    audit_document_accessibility, relative_luminance, wcag_contrast_ratio, A11yIssue, A11ySeverity,
    AccessibilityReport, StructureTreeNode,
};
#[cfg(feature = "engine")]
pub use docx4_engine::diff_merge::{
    block_fingerprint, block_plain_text, diff_documents, diff_words, paragraph_plain_text,
    three_way_merge, BlockDiffOp, ConflictPolicy, DocumentDiffReport, MergeConflict,
    ThreeWayMergeResult, WordDiffOp,
};
#[cfg(feature = "engine")]
pub use docx4_engine::doc_template::{
    render_document_template, render_inline_template, TemplateContext, TemplateRenderStats,
    TemplateValue,
};
pub use dx_sdk::{
    default_heading_props, DocxError, DocxErrorSpan, EditSession, ParagraphBuilder, RenderOptions,
    TableBuilder,
};

#[cfg(feature = "engine")]
pub use docx4_engine as engine;
#[cfg(feature = "formats")]
pub use docx4_formats as formats;
#[cfg(feature = "mcp")]
pub use docx4_mcp as mcp;
pub use docx4_metafile::{decode_metafile, sniff_metafile_format, MetafileFormat, MetafilePicture};
pub use docx4_model::OpcPackageModelExt;
pub use docx4_proof::{ProofDiagnostic, ProofDiagnosticKind, ProofEngine};
pub use docx4_shaping::bidi_uax9::{resolve_paragraph_bidi, ParagraphDirection};
#[cfg(feature = "zotero")]
pub use docx4_zotero as zotero;

use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;
use std::sync::Arc;

pub use docx4_chart::{
    compile_chart_layout, compute_nice_axis, parse_chart_space_element, parse_chart_space_xml,
    solve_linear_ols, ChartDataHitBox, ChartPlotKind, ChartPointHit, ChartPrimitive, ChartSeries,
    ChartSpaceModel, ChartTextAlign, CompiledChart, LegendPos, MarkerSymbol, OFFICE_ACCENT_HEX,
};
#[cfg(feature = "collab")]
pub use docx4_collab::{
    transform_doc_pos, transform_pair, CollabClientState, CollabOp, CollabServerHub, DocPos, OpId,
    RemotePeerPresence, ServerBroadcast, UndoNode, UndoNodeId, UndoTree, WireCollabMsg,
};
pub use docx4_drawing::{
    extract_smartart_plain_tokens, parse_drawing_scene, parse_smartart_dgm_data_model,
    parse_smartart_dsp_drawing, ArrowEndSpec, ArrowHeadKind, CustomPathCmd, CustomSubPath,
    DrawingScene, FlattenedShape, PresetGeomKind, ShapeHitResult, TessellatedContour,
    TextboxPayload, TextboxVAnchor,
};
pub use docx4_fields::{
    parse_ooxml_sources_xml, serialize_ooxml_sources_xml, BibliographyCatalog, BibliographyError,
    BibliographyLimits, BibliographyPerson, BibliographySource, BibliographyStyle,
    FieldEvalContext, FieldFormatSwitch, FieldKind, ParsedField, TocHeadingEntry,
};
pub use docx4_image::{decode_jpeg, decode_png, DecodedImage, ImageDecodeError};
pub use docx4_layout::{
    caret_visual_rect, hit_test_page, hit_test_page_linear_baseline, selection_visual_rects,
    CaretAffinity, CaretVisualRect, CompatibilityMode, DocumentLayoutResult, DrawCmd,
    EmbeddedFontSlot, HitContainerTag, IncrementalLayoutResult, LayoutCaretHit, LayoutEngine,
    MarkupViewMode, MultiStoryContext, PageDisplayList, PageHitIndex, PlacedChartHit,
    PlacedChartRef, PlacedMathBoxRef, PlacedShapeHit, PlacedVectorShapeRef, SelectionHighlightRect,
    SharedFontDb, SharedFontFace, TrueTypeFontRegistry, ViewportHitIndex, MAX_SHARED_FONT_FAMILIES,
};
pub use docx4_model::{
    Block, BlockSdt, CellVAlign, ColumnLayoutSpec, CommentsStory, DocumentSettings, DrawingHAlign,
    DrawingSpec, DrawingWrapMode, HeaderFooterSlot, HeaderFooterStory, HyperlinkInline, InlineNode,
    InlineSdt, Justification, LineRule, NotesStory, Paragraph, Run, RunItem, RunProps, SectPr,
    SectionBreakKind, SimpleFieldInline, SmartTagInline, StoryKind, Table, VMergeState,
    WordDocument,
};
pub use docx4_numbering::{
    format_number_value, LevelSuffix, NumFmt, NumberingEvaluator, NumberingSheet,
    ResolvedListMarker,
};
pub use docx4_omml::{
    extract_omml_plain_tokens, layout_math_expr, parse_omath_expr, parse_omath_para, FractionKind,
    LaidOutMath, MathAtomHitBox, MathAtomRole, MathExpr, MathJustification, MathMetricsOracle,
    MathNode, MathPara, MathPrimitive, MathSubAtomFastHit, MathSubAtomHit,
};
pub use docx4_opc::{ContentTypesManifest, OpcError, OpcPackage, PackageLimits, RelId, RelStore};
pub use docx4_pdf::{
    export_arc_pages_to_pdf, export_pages_to_pdf, PdfExportOptions, PdfFontEmbedMode,
};
pub use docx4_query::{
    parse_selector, AccessPathKind, CostModel, DocQueryOptimizer, DocumentQuery,
    DocumentSecondaryIndex, ExplainAnalyze, InvertedBitmapIndex, OptQuery, OptQueryHit,
    OptQueryResult, PhysicalPlanOp, QueryHit, QueryPlanExplanation, QueryResult, STORY_ALL,
    STORY_COMMENTS, STORY_ENDNOTES, STORY_FOOTERS, STORY_FOOTNOTES, STORY_HEADERS, STORY_MAIN,
};
pub use docx4_render::{
    compare_png_bytes, render_page_to_svg, HitProbeOverlay, ImePreeditOverlay, PageEditorOverlay,
    PagePixelRenderer, RemoteCursorOverlay, RenderDiffMetrics, RgbaPixmap, SelectionOverlayRect,
};
#[cfg(feature = "session")]
pub use docx4_session::{
    map_2beolsik_ascii, CaretPos, EditMode, EditorSession, Hangul2BeolsikAutomaton,
    HangulFeedOutcome, HangulSyllableBits, ImeState, Selection,
};
pub use docx4_style::{BorderSpec, StyleSheet, ThemeFonts, ThemePalette};
pub use docx4_ttf::TrueTypeFont;
pub use docx4_units::{
    sin_cos_ooxml_60k_q16, AabbTwip, Affine2D, BitChunk64, BlockSummaryMask, DashPatternBits,
    EighthPt, Emu, FenwickIndex, FieldDirtyMask, HalfPt, Line240, Pct50, PointTwip,
    ScanlineIntervalSet, SymbolInterner, ToggleBitset16, Twip,
};
pub use docx4_validate::{
    validate_docx_bytes, validate_docx_with_profile, ValidationFinding, ValidationProfile,
    ValidationReport, WordConformanceTier,
};
pub use docx4_xml::{XmlError, XmlLimits};

pub mod prelude {
    pub use crate::{
        validate_docx_bytes, AabbTwip, AccessPathKind, Affine2D, ArrowHeadKind, BitChunk64,
        CellVAlign, ChartPlotKind, ChartSpaceModel, CompiledChart, DashPatternBits, DocumentQuery,
        Docx, DocxBuilder, DocxDiagnostic, DocxError, DocxErrorSpan, DrawingScene, EditSession,
        HitContainerTag, IncrementalLayoutResult, LaidOutMath, LegendPos, MarkerSymbol,
        MarkupViewMode, MathAtomRole, NumFmt, PageEditorOverlay, PageHitIndex, ParagraphBuilder,
        PdfExportOptions, PlacedChartHit, PlacedChartRef, PlacedShapeHit, PointTwip,
        PresetGeomKind, RenderConfig, RenderOptions, TableBuilder, Twip, VMergeState,
        ViewportHitIndex, WordConformanceTier, STORY_ALL,
    };
    #[cfg(feature = "collab")]
    pub use crate::{CollabClientState, CollabOp, CollabServerHub, DocPos, UndoTree};
    #[cfg(feature = "session")]
    pub use crate::{EditMode, EditorSession, Hangul2BeolsikAutomaton};
}

/// SHA-256 fingerprint of a serialized part, used for dirty-part tracking on save.
fn part_digest(bytes: &[u8]) -> [u8; 32] {
    docx4_xml::c14n_digest::sha256_digest_bytes(bytes)
}

/// DX-friendly structured diagnostic carrying error code, offending OPC part, and actionable fix hint.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct DocxDiagnostic {
    pub code: &'static str,
    pub part: Option<String>,
    pub message: String,
    pub hint: &'static str,
}

impl DocxDiagnostic {
    /// Creates a structured diagnostic with a machine code, human message, and fix hint.
    pub fn new(code: &'static str, message: impl Into<String>, hint: &'static str) -> Self {
        Self {
            code,
            part: None,
            message: message.into(),
            hint,
        }
    }

    /// Attaches the offending OPC part path to this diagnostic.
    pub fn with_part(mut self, part: impl Into<String>) -> Self {
        self.part = Some(part.into());
        self
    }
}

impl fmt::Display for DocxDiagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.part {
            Some(p) => write!(
                f,
                "[{}] ({}): {} | hint: {}",
                self.code, p, self.message, self.hint
            ),
            None => write!(f, "[{}]: {} | hint: {}", self.code, self.message, self.hint),
        }
    }
}

impl std::error::Error for DocxDiagnostic {}

impl From<OpcError> for DocxDiagnostic {
    fn from(err: OpcError) -> Self {
        match err {
            OpcError::CompressionRatioBomb { part, ratio } => Self {
                code: "E_OPC_B1_ZIP_BOMB",
                part: Some(part),
                message: format!("compression ratio {}:1 exceeded safety ceiling", ratio),
                hint: "Inspect untrusted archive or raise PackageLimits::max_compression_ratio for synthetic fixtures.",
            },
            OpcError::EntryFlood { count, limit } => Self {
                code: "E_OPC_B2_ENTRY_FLOOD",
                part: None,
                message: format!("archive contains {} entries (limit {})", count, limit),
                hint: "Increase PackageLimits::max_entries only for verified large customXml bundles.",
            },
            OpcError::Xml(XmlError::DtdForbidden) => Self {
                code: "E_XML_B5_DTD_FORBIDDEN",
                part: None,
                message: "XML DOCTYPE/ENTITY declarations are forbidden in OOXML parts".to_string(),
                hint: "Strip DTD headers; strict ECMA-376 processors reject all DTDs unconditionally.",
            },
            OpcError::Xml(XmlError::TableDepthLimitExceeded { limit }) => Self {
                code: "E_XML_B4_TABLE_DEPTH_BOMB",
                part: None,
                message: format!("nested <w:tbl> depth exceeded safety ceiling ({})", limit),
                hint: "Reject untrusted stack-overflow table bombs or flatten pathological nested tables.",
            },
            OpcError::PathTraversalOrInvalidName(p) => Self {
                code: "E_OPC_B6_PATH_TRAVERSAL",
                part: Some(p),
                message: "invalid or escaping OPC part path".to_string(),
                hint: "Normalize internal relationship targets within package root without '..' escapes.",
            },
            OpcError::ForbiddenExternalRelationship { rel_type, target } => Self {
                code: "E_OPC_B7_EXTERNAL_BEACON",
                part: None,
                message: format!("blocked active/SSRF relationship {} -> {}", rel_type, target),
                hint: "Convert external templates or linked media into embedded internal OPC parts.",
            },
            OpcError::MacroContentForbidden(m) => Self {
                code: "E_OPC_B8_MACRO_FORBIDDEN",
                part: Some(m),
                message: "VBA macro payload rejected in .docx mode".to_string(),
                hint: "Remove vbaProject.bin or disable PackageLimits::block_macros explicitly.",
            },
            OpcError::ActiveScriptInAltChunk(p) => Self {
                code: "E_OPC_B8_ALTCHUNK_SCRIPT",
                part: Some(p),
                message: "active <script> payload detected inside w:altChunk HTML part".to_string(),
                hint: "Sanitize embedded HTML altChunk parts before ingestion.",
            },
            OpcError::InvalidMediaMagicBytes {
                part,
                expected_mime,
            } => Self {
                code: "E_OPC_B10_MEDIA_MAGIC",
                part: Some(part),
                message: format!("binary header does not match declared {}", expected_mime),
                hint: "Verify image magic bytes match [Content_Types].xml declaration.",
            },
            other => Self {
                code: "E_OPC_PACKAGE",
                part: None,
                message: other.to_string(),
                hint: "Check OPC relationship graph and XML well-formedness.",
            },
        }
    }
}

/// Raster rendering configuration for [`Docx::render_all_pages_png`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct RenderConfig {
    pub dpi: u32,
    pub markup_mode: MarkupViewMode,
}

impl Default for RenderConfig {
    fn default() -> Self {
        Self {
            dpi: 150,
            markup_mode: MarkupViewMode::AllMarkup,
        }
    }
}

impl RenderConfig {
    /// Creates a rendering configuration with the requested DPI (clamped to `36..=600`).
    pub fn new(dpi: u32) -> Self {
        Self {
            dpi: dpi.clamp(36, 600),
            ..Self::default()
        }
    }

    /// Overrides the output DPI (clamped to `36..=600`).
    pub fn with_dpi(mut self, dpi: u32) -> Self {
        self.dpi = dpi.clamp(36, 600);
        self
    }

    /// Overrides the tracked-changes markup view mode.
    pub fn with_markup_mode(mut self, markup_mode: MarkupViewMode) -> Self {
        self.markup_mode = markup_mode;
        self
    }
}

/// Non-fatal diagnostic warning recorded while opening a document (for example, quarantined
/// external relationships or skipped optional parts).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct DocxWarning {
    pub part: String,
    pub detail: String,
}

#[derive(Debug, Clone)]
pub struct CowWordDocument {
    pub blocks: Arc<Vec<Arc<Block>>>,
    pub final_sect_pr: Option<docx4_model::SectPr>,
}

impl CowWordDocument {
    pub fn from_document(doc: &WordDocument) -> Self {
        let arc_blocks = doc.body.blocks.iter().cloned().map(Arc::new).collect();
        Self {
            blocks: Arc::new(arc_blocks),
            final_sect_pr: doc.body.final_sect_pr.clone(),
        }
    }

    pub fn block_mut(&mut self, index: usize) -> Option<&mut Block> {
        let vec_mut = Arc::make_mut(&mut self.blocks);
        vec_mut.get_mut(index).map(Arc::make_mut)
    }
}

#[derive(Debug, Clone, Default)]
struct MultiPartSaveState {
    styles_hash: [u8; 32],
    settings_hash: [u8; 32],
    numbering_hash: Option<[u8; 32]>,
    headers_hash: BTreeMap<String, [u8; 32]>,
    footers_hash: BTreeMap<String, [u8; 32]>,
    header_paths: BTreeMap<String, String>,
    footer_paths: BTreeMap<String, String>,
    footnotes_hash: Option<[u8; 32]>,
    endnotes_hash: Option<[u8; 32]>,
    comments_hash: Option<[u8; 32]>,
}

const CT_STYLES: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml";
const CT_SETTINGS: &str =
    "application/vnd.openxmlformats-officedocument.wordprocessingml.settings+xml";
const CT_NUMBERING: &str =
    "application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml";
const CT_HEADER: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.header+xml";
const CT_FOOTER: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.footer+xml";
const CT_FOOTNOTES: &str =
    "application/vnd.openxmlformats-officedocument.wordprocessingml.footnotes+xml";
const CT_ENDNOTES: &str =
    "application/vnd.openxmlformats-officedocument.wordprocessingml.endnotes+xml";
const CT_COMMENTS: &str =
    "application/vnd.openxmlformats-officedocument.wordprocessingml.comments+xml";

const REL_STYLES: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles";
const REL_SETTINGS: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/settings";
const REL_NUMBERING: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/numbering";
const REL_HEADER: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/header";
const REL_FOOTER: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/footer";
const REL_FOOTNOTES: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/footnotes";
const REL_ENDNOTES: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/endnotes";
const REL_COMMENTS: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments";

fn relative_target_from_owner(owner_part: &str, target_part: &str) -> String {
    let owner_dir = match owner_part.rfind('/') {
        Some(idx) => &owner_part[..idx],
        None => "",
    };
    if owner_dir.is_empty() {
        target_part.trim_start_matches('/').to_string()
    } else if let Some(rest) = target_part
        .trim_start_matches('/')
        .strip_prefix(&format!("{}/", owner_dir))
    {
        rest.to_string()
    } else {
        format!("/{}", target_part.trim_start_matches('/'))
    }
}

fn find_related_part_path(pkg: &OpcPackage, main_part: &str, rel_suffix: &str) -> Option<String> {
    let rels_key = docx4_opc::rels_path_for_part(main_part);
    let base_dir = docx4_opc::source_dir_for_rels(&rels_key);
    let store = pkg.rels.get(&rels_key)?;
    for rel in store.by_id.values() {
        if !rel.is_external && rel.rel_type.ends_with(rel_suffix) {
            if let Some(resolved) = store.resolve_target_for_id(&base_dir, &rel.id.0) {
                return Some(resolved);
            }
        }
    }
    None
}

fn allocate_numbered_word_part(pkg: &OpcPackage, prefix: &str) -> String {
    let mut n = 1usize;
    loop {
        let cand = format!("word/{}{}.xml", prefix, n);
        if !pkg.entries.contains_key(&cand) {
            return cand;
        }
        n += 1;
    }
}

pub struct Docx {
    pub package: OpcPackage,
    pub document: WordDocument,
    pub styles: StyleSheet,
    pub settings: DocumentSettings,
    pub numbering: Option<NumberingSheet>,
    pub headers: BTreeMap<String, HeaderFooterStory>,
    pub footers: BTreeMap<String, HeaderFooterStory>,
    pub footnotes: Option<NotesStory>,
    pub endnotes: Option<NotesStory>,
    pub comments: Option<CommentsStory>,
    secondary_index: Option<DocumentSecondaryIndex>,
    pub warnings: Vec<DocxWarning>,
    part_state: MultiPartSaveState,
}

impl Docx {
    pub fn open_path(path: impl AsRef<Path>) -> Result<Self, DocxDiagnostic> {
        let bytes = std::fs::read(path.as_ref()).map_err(|e| DocxDiagnostic {
            code: "E_IO_READ",
            part: Some(path.as_ref().display().to_string()),
            message: e.to_string(),
            hint: "Verify file path exists and is readable.",
        })?;
        Self::open_bytes(&bytes)
    }

    pub fn open_bytes(bytes: &[u8]) -> Result<Self, DocxDiagnostic> {
        Self::open_bytes_with_limits(bytes, &PackageLimits::default())
    }

    /// Lenient ECMA-376 reader opening real-world `.docx` files that contain unreferenced
    /// custom parts, explicit ZIP directory entries, or external image references.
    pub fn open_reader_lenient(bytes: &[u8]) -> Result<Self, DocxDiagnostic> {
        Self::open_bytes_with_limits(bytes, &PackageLimits::word_reader_compatible())
    }

    pub fn open_bytes_with_limits(
        bytes: &[u8],
        limits: &PackageLimits,
    ) -> Result<Self, DocxDiagnostic> {
        let package = OpcPackage::open(bytes, limits)?;
        let document = package.load_main_document(&limits.xml_limits)?;
        let mut warnings = Vec::new();
        for (rname, rstore) in &package.rels {
            for (rtype, rtarget) in &rstore.quarantined_external {
                warnings.push(DocxWarning {
                    part: rname.clone(),
                    detail: format!("quarantined external relationship {} -> {}", rtype, rtarget),
                });
            }
        }
        let mut styles = match package.part_bytes("word/styles.xml") {
            Some(sb) => match StyleSheet::parse_styles_xml(sb, &limits.xml_limits) {
                Ok(s) => s,
                Err(e) => {
                    warnings.push(DocxWarning {
                        part: "word/styles.xml".to_string(),
                        detail: e.to_string(),
                    });
                    StyleSheet::default()
                }
            },
            None => StyleSheet::default(),
        };
        if let Some(tb) = package.part_bytes("word/theme/theme1.xml") {
            if let Err(e) = styles.apply_theme_xml(tb, &limits.xml_limits) {
                warnings.push(DocxWarning {
                    part: "word/theme/theme1.xml".to_string(),
                    detail: e.to_string(),
                });
            }
        }
        let settings = match package.load_settings(&limits.xml_limits) {
            Ok(Some(st)) => st,
            Ok(None) => docx4_model::DocumentSettings::default(),
            Err(e) => {
                warnings.push(DocxWarning {
                    part: "word/settings.xml".to_string(),
                    detail: e.to_string(),
                });
                docx4_model::DocumentSettings::default()
            }
        };
        let numbering = match package.part_bytes("word/numbering.xml") {
            Some(nb) => match NumberingSheet::parse_xml(nb, &limits.xml_limits) {
                Ok(ns) => Some(ns),
                Err(e) => {
                    warnings.push(DocxWarning {
                        part: "word/numbering.xml".to_string(),
                        detail: e.to_string(),
                    });
                    None
                }
            },
            None => None,
        };
        let footnotes = match package.load_footnotes(&limits.xml_limits) {
            Ok(v) => v,
            Err(e) => {
                warnings.push(DocxWarning {
                    part: "word/footnotes.xml".to_string(),
                    detail: e.to_string(),
                });
                None
            }
        };
        let endnotes = match package.load_endnotes(&limits.xml_limits) {
            Ok(v) => v,
            Err(e) => {
                warnings.push(DocxWarning {
                    part: "word/endnotes.xml".to_string(),
                    detail: e.to_string(),
                });
                None
            }
        };
        let comments = match package.load_comments(&limits.xml_limits) {
            Ok(v) => v,
            Err(e) => {
                warnings.push(DocxWarning {
                    part: "word/comments.xml".to_string(),
                    detail: e.to_string(),
                });
                None
            }
        };

        let mut headers = BTreeMap::new();
        let mut footers = BTreeMap::new();
        let mut header_paths = BTreeMap::new();
        let mut footer_paths = BTreeMap::new();

        let main_part = package.main_document_part_name();
        let main_rels_key = docx4_opc::rels_path_for_part(&main_part);
        let base_dir = docx4_opc::source_dir_for_rels(&main_rels_key);
        if let Some(rels) = package.rels.get(&main_rels_key) {
            for (rid, rel) in &rels.by_id {
                if rel.is_external {
                    continue;
                }
                let is_hdr = rel.rel_type.ends_with("/header");
                let is_ftr = rel.rel_type.ends_with("/footer");
                if !is_hdr && !is_ftr {
                    continue;
                }
                if let Some(target_path) = rels.resolve_target_for_id(&base_dir, &rid.0) {
                    if let Some(raw_bytes) = package.part_bytes(&target_path) {
                        match HeaderFooterStory::parse_xml(raw_bytes, &limits.xml_limits) {
                            Ok(story) => {
                                if is_ftr {
                                    footer_paths.insert(rid.0.clone(), target_path);
                                    footers.insert(rid.0.clone(), story);
                                } else {
                                    header_paths.insert(rid.0.clone(), target_path);
                                    headers.insert(rid.0.clone(), story);
                                }
                            }
                            Err(e) => warnings.push(DocxWarning {
                                part: target_path,
                                detail: e.to_string(),
                            }),
                        }
                    }
                }
            }
        }

        let styles_base = find_related_part_path(&package, &main_part, "/styles")
            .unwrap_or_else(|| "word/styles.xml".to_string());
        let styles_hash =
            part_digest(&styles.serialize_styles_xml_with_base(
                package.part_bytes(&styles_base),
                &limits.xml_limits,
            ));
        let settings_hash = part_digest(&settings.serialize_settings_xml());
        let numbering_hash = numbering.as_ref().map(|n| part_digest(&n.serialize_xml()));
        let headers_hash = headers
            .iter()
            .map(|(k, v)| (k.clone(), part_digest(&v.serialize_xml())))
            .collect();
        let footers_hash = footers
            .iter()
            .map(|(k, v)| (k.clone(), part_digest(&v.serialize_xml())))
            .collect();
        let footnotes_hash = footnotes.as_ref().map(|n| part_digest(&n.serialize_xml()));
        let endnotes_hash = endnotes.as_ref().map(|n| part_digest(&n.serialize_xml()));
        let comments_hash = comments.as_ref().map(|c| part_digest(&c.serialize_xml()));

        let part_state = MultiPartSaveState {
            styles_hash,
            settings_hash,
            numbering_hash,
            headers_hash,
            footers_hash,
            header_paths,
            footer_paths,
            footnotes_hash,
            endnotes_hash,
            comments_hash,
        };

        Ok(Self {
            package,
            document,
            styles,
            settings,
            numbering,
            headers,
            footers,
            footnotes,
            endnotes,
            comments,
            secondary_index: None,
            warnings,
            part_state,
        })
    }

    /// Adds a new header story, binds it to the final section's `header_footer_refs`,
    /// and returns its allocated relationship ID (`rId*`).
    pub fn add_header(&mut self, slot: HeaderFooterSlot, story: HeaderFooterStory) -> String {
        let main_part = self.package.main_document_part_name();
        let rels_key = docx4_opc::rels_path_for_part(&main_part);
        let mut candidate_n = 1u64;
        let rid = loop {
            let id = format!("rId{}", candidate_n);
            let exists_in_rels = self
                .package
                .rels
                .get(&rels_key)
                .map(|s| s.by_id.contains_key(&RelId(id.clone())))
                .unwrap_or(false);
            if !exists_in_rels && !self.headers.contains_key(&id) && !self.footers.contains_key(&id)
            {
                break id;
            }
            candidate_n += 1;
        };
        self.headers.insert(rid.clone(), story);
        let sect = self
            .document
            .body
            .final_sect_pr
            .get_or_insert_with(SectPr::default);
        sect.header_footer_refs
            .retain(|r| r.is_footer || r.slot != slot);
        sect.header_footer_refs.push(docx4_model::HeaderFooterRef {
            is_footer: false,
            slot,
            rel_id: rid.clone(),
        });
        rid
    }

    /// Adds a new footer story, binds it to the final section's `header_footer_refs`,
    /// and returns its allocated relationship ID (`rId*`).
    pub fn add_footer(&mut self, slot: HeaderFooterSlot, story: HeaderFooterStory) -> String {
        let main_part = self.package.main_document_part_name();
        let rels_key = docx4_opc::rels_path_for_part(&main_part);
        let mut candidate_n = 1u64;
        let rid = loop {
            let id = format!("rId{}", candidate_n);
            let exists_in_rels = self
                .package
                .rels
                .get(&rels_key)
                .map(|s| s.by_id.contains_key(&RelId(id.clone())))
                .unwrap_or(false);
            if !exists_in_rels && !self.headers.contains_key(&id) && !self.footers.contains_key(&id)
            {
                break id;
            }
            candidate_n += 1;
        };
        self.footers.insert(rid.clone(), story);
        let sect = self
            .document
            .body
            .final_sect_pr
            .get_or_insert_with(SectPr::default);
        sect.header_footer_refs
            .retain(|r| !r.is_footer || r.slot != slot);
        sect.header_footer_refs.push(docx4_model::HeaderFooterRef {
            is_footer: true,
            slot,
            rel_id: rid.clone(),
        });
        rid
    }

    /// Returns a mutable reference to the footnotes story, initializing an empty one if absent.
    pub fn ensure_footnotes_mut(&mut self) -> &mut NotesStory {
        self.footnotes.get_or_insert_with(NotesStory::new_footnotes)
    }

    /// Returns a mutable reference to the endnotes story, initializing an empty one if absent.
    pub fn ensure_endnotes_mut(&mut self) -> &mut NotesStory {
        self.endnotes.get_or_insert_with(NotesStory::new_endnotes)
    }

    /// Returns a mutable reference to the comments story, initializing an empty one if absent.
    pub fn ensure_comments_mut(&mut self) -> &mut CommentsStory {
        self.comments.get_or_insert_with(CommentsStory::new)
    }

    /// Returns a mutable reference to the numbering sheet, initializing an empty one if absent.
    pub fn ensure_numbering_mut(&mut self) -> &mut NumberingSheet {
        self.numbering.get_or_insert_with(NumberingSheet::default)
    }

    pub fn warnings(&self) -> &[DocxWarning] {
        &self.warnings
    }

    pub fn cow_document(&self) -> CowWordDocument {
        CowWordDocument::from_document(&self.document)
    }

    pub fn validate_bytes(bytes: &[u8]) -> ValidationReport {
        validate_docx_bytes(bytes)
    }

    /// Validates raw `.docx` bytes under the requested conformance profile, executing
    /// the full deep multi-subsystem ECMA-376 validation suite when strict/authoring is chosen.
    pub fn validate_bytes_with_profile(
        bytes: &[u8],
        profile: ValidationProfile,
    ) -> ValidationReport {
        validate_docx_with_profile(bytes, profile)
    }

    pub fn builder() -> DocxBuilder {
        DocxBuilder::new()
    }

    /// Builds a rich multi-element showcase `.docx` sample (headings, styled table,
    /// DrawingML diagram, ChartML chart, Office Math equation, header, and `Page X of Y` footer).
    pub fn create_sample() -> Result<Self, DocxDiagnostic> {
        DocxBuilder::sample().build()
    }

    /// Builds both the `O(1)` bookmark/comment hash index and the Roaring-style `BitChunk64` inverted index.
    pub fn build_secondary_index(&mut self) {
        self.secondary_index = Some(DocumentSecondaryIndex::build_with_package(
            &self.document,
            Some(&self.package),
        ));
    }

    pub fn execute_query(&self, query: &DocumentQuery) -> QueryResult {
        query.execute(
            &self.document,
            Some(&self.package),
            self.secondary_index.as_ref(),
        )
    }

    pub fn plain_text_body(&self) -> String {
        let mut out = String::new();
        for b in &self.document.body.blocks {
            match b {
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
                    for r in &tbl.rows {
                        for c in &r.cells {
                            for cb in &c.blocks {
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
                Block::Opaque(el)
                    if el.qname == "m:oMathPara"
                        || el.local_name() == "oMathPara"
                        || el.qname == "m:oMath"
                        || el.local_name() == "oMath" =>
                {
                    let t = docx4_omml::extract_omml_plain_tokens(el);
                    if !t.is_empty() {
                        if !out.is_empty() {
                            out.push('\n');
                        }
                        out.push_str(&t);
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

    #[cfg(feature = "session")]
    pub fn into_editor_session(self, author: impl Into<String>) -> EditorSession {
        EditorSession::new(self.document, self.styles, author)
    }

    pub fn compat_mode(&self) -> CompatibilityMode {
        match self.settings.compatibility_mode {
            0..=12 => CompatibilityMode::Word2007Mode12,
            14 => CompatibilityMode::Word2010Mode14,
            _ => CompatibilityMode::Word2013PlusMode15,
        }
    }

    pub fn build_multi_story_context(&self, markup_mode: MarkupViewMode) -> MultiStoryContext {
        let lim = XmlLimits::default();
        let mut ctx = MultiStoryContext {
            numbering: self.numbering.clone(),
            even_and_odd_headers: self.settings.even_and_odd_headers,
            adjust_line_height_in_table: self.settings.adjust_line_height_in_table,
            default_tab_stop_twip: self.settings.default_tab_stop.0,
            markup_mode,
            ..MultiStoryContext::default()
        };

        let mut all_hf_refs = Vec::new();
        for b in &self.document.body.blocks {
            if let Block::Paragraph(p) = b {
                if let Some(sp) = &p.props.sect_pr {
                    all_hf_refs.extend(sp.header_footer_refs.iter().cloned());
                }
            }
        }
        if let Some(sect) = &self.document.body.final_sect_pr {
            all_hf_refs.extend(sect.header_footer_refs.iter().cloned());
        }
        for hf_ref in all_hf_refs {
            if hf_ref.is_footer {
                if let Some(story) = self.footers.get(&hf_ref.rel_id) {
                    ctx.footers_by_rel.insert(hf_ref.rel_id, story.clone());
                } else if let Ok(Some((_, story))) = self
                    .package
                    .load_header_or_footer_by_rel(&hf_ref.rel_id, &lim)
                {
                    ctx.footers_by_rel.insert(hf_ref.rel_id, story);
                }
            } else if let Some(story) = self.headers.get(&hf_ref.rel_id) {
                ctx.headers_by_rel.insert(hf_ref.rel_id, story.clone());
            } else if let Ok(Some((_, story))) = self
                .package
                .load_header_or_footer_by_rel(&hf_ref.rel_id, &lim)
            {
                ctx.headers_by_rel.insert(hf_ref.rel_id, story);
            }
        }

        let any_drawing = self
            .document
            .body
            .blocks
            .iter()
            .any(|b| b.summary_mask().may_match(BlockSummaryMask::HAS_DRAWING, 0));
        if any_drawing {
            let main_part = self.package.main_document_part_name();
            let main_rels_key = match main_part.rfind('/') {
                Some(i) => format!("{}/_rels/{}.rels", &main_part[..i], &main_part[i + 1..]),
                None => format!("_rels/{}.rels", main_part),
            };
            if let Some(rels) = self.package.rels.get(&main_rels_key) {
                for (rid, rel) in &rels.by_id {
                    if rel.is_external {
                        continue;
                    }
                    if rel.rel_type.ends_with("/image") {
                        if let Some(raw_img) = self
                            .package
                            .resolve_media_bytes_for_part(&main_part, &rid.0)
                        {
                            if let Ok(decoded) = DecodedImage::decode_auto(raw_img) {
                                ctx.media_images.insert(rid.0.clone(), Arc::new(decoded));
                            }
                        }
                    } else if rel.rel_type.ends_with("/chart") || rel.rel_type.ends_with("/chartEx")
                    {
                        if let Some(raw_chart) = self
                            .package
                            .resolve_media_bytes_for_part(&main_part, &rid.0)
                        {
                            if let Ok(cmodel) = parse_chart_space_xml(raw_chart, &lim) {
                                ctx.charts.insert(rid.0.clone(), Arc::new(cmodel));
                            }
                        }
                    }
                }

                let any_smartart = self.document.body.blocks.iter().any(|b| {
                    b.summary_mask()
                        .may_match(BlockSummaryMask::HAS_SMARTART, 0)
                });
                if any_smartart {
                    let mut diag_specs: Vec<(String, Twip, Twip)> = Vec::new();
                    collect_diagram_specs_in_blocks(&self.document.body.blocks, &mut diag_specs);
                    for (dm_rid, ext_w, ext_h) in diag_specs {
                        if ctx.smartart_scenes.contains_key(&dm_rid) {
                            continue;
                        }
                        if let Some(dm_bytes) = self
                            .package
                            .resolve_media_bytes_for_part(&main_part, &dm_rid)
                        {
                            if let Ok(dm_xml) = docx4_xml::parse_xml_bytes(dm_bytes, &lim) {
                                let (mut dsp_rid, fallback_scene) =
                                    parse_smartart_dgm_data_model(&dm_xml.root, ext_w, ext_h);
                                if dsp_rid.is_none() {
                                    if let Some(dm_rel) = rels.by_id.get(&RelId(dm_rid.clone())) {
                                        let expected_drw = dm_rel.target.replace("data", "drawing");
                                        for (cand_id, cand_rel) in &rels.by_id {
                                            if cand_rel.rel_type.ends_with("/diagramDrawing")
                                                && cand_rel.target == expected_drw
                                            {
                                                dsp_rid = Some(cand_id.0.clone());
                                                break;
                                            }
                                        }
                                    }
                                }
                                let mut resolved_scene = None;
                                if let Some(drw_id) = dsp_rid {
                                    if let Some(drw_bytes) = self
                                        .package
                                        .resolve_media_bytes_for_part(&main_part, &drw_id)
                                    {
                                        if let Ok(drw_xml) =
                                            docx4_xml::parse_xml_bytes(drw_bytes, &lim)
                                        {
                                            resolved_scene = parse_smartart_dsp_drawing(
                                                &drw_xml.root,
                                                ext_w,
                                                ext_h,
                                            );
                                        }
                                    }
                                }
                                if let Some(sc) = resolved_scene.or(fallback_scene) {
                                    ctx.smartart_scenes.insert(dm_rid, Arc::new(sc));
                                }
                            }
                        }
                    }
                }
            }
        }

        let any_fn = self.document.body.blocks.iter().any(|b| {
            b.summary_mask()
                .may_match(BlockSummaryMask::HAS_FOOTNOTE_REF, 0)
        });
        if any_fn {
            ctx.footnotes = self
                .footnotes
                .clone()
                .or_else(|| self.package.load_footnotes(&lim).ok().flatten());
        }
        let any_en = self.document.body.blocks.iter().any(|b| {
            b.summary_mask()
                .may_match(BlockSummaryMask::HAS_ENDNOTE_REF, 0)
        });
        if any_en {
            ctx.endnotes = self
                .endnotes
                .clone()
                .or_else(|| self.package.load_endnotes(&lim).ok().flatten());
        }
        let any_cm = self
            .document
            .body
            .blocks
            .iter()
            .any(|b| b.summary_mask().may_match(BlockSummaryMask::HAS_COMMENT, 0));
        if any_cm {
            ctx.comments = self
                .comments
                .clone()
                .or_else(|| self.package.load_comments(&lim).ok().flatten());
        }
        ctx
    }

    /// Font family names the document asks for: `word/fontTable.xml` entries,
    /// theme major/minor fonts, and `w:rFonts` on document defaults and styles
    /// (sorted, de-duplicated). Hosts use this to answer [`SharedFontDb`]
    /// queries up front.
    pub fn font_families(&self) -> Vec<String> {
        let mut out = std::collections::BTreeSet::new();
        let mut push_slots = |slots: &Option<docx4_model::FontSlots>| {
            if let Some(s) = slots {
                for name in [&s.ascii, &s.h_ansi, &s.east_asia, &s.cs]
                    .into_iter()
                    .flatten()
                {
                    out.insert(name.clone());
                }
            }
        };
        push_slots(&self.styles.doc_default_r.fonts);
        for def in self.styles.styles.values() {
            push_slots(&def.r_pr.fonts);
        }
        let theme = &self.styles.theme_fonts;
        for name in [
            &theme.major_latin,
            &theme.major_east_asia,
            &theme.minor_latin,
            &theme.minor_east_asia,
        ] {
            out.insert(name.clone());
        }
        let main_part = self.package.main_document_part_name();
        let font_table_part = find_related_part_path(&self.package, &main_part, "/fontTable")
            .unwrap_or_else(|| "word/fontTable.xml".to_string());
        if let Some(ft) = self
            .package
            .part_bytes(&font_table_part)
            .and_then(|b| docx4_xml::parse_xml_bytes(b, &XmlLimits::default()).ok())
        {
            for font_el in ft.root.child_elements() {
                if font_el.local_name() == "font" {
                    if let Some(name) = font_el.attr("w:name") {
                        out.insert(name.to_string());
                    }
                }
            }
        }
        out.into_iter()
            .map(|n| n.trim().to_string())
            .filter(|n| !n.is_empty())
            .collect()
    }

    /// Builds a filesystem-free font registry from a host [`SharedFontDb`]
    /// covering [`font_families`](Self::font_families), plus fonts embedded in
    /// the package. Pass the result to layout, raster rendering and PDF export.
    pub fn fonts_from_shared_db(&self, db: &dyn SharedFontDb) -> TrueTypeFontRegistry {
        let families = self.font_families();
        let mut reg =
            TrueTypeFontRegistry::from_shared_font_db(db, families.iter().map(String::as_str));
        self.load_embedded_fonts_into(&mut reg);
        reg
    }

    /// Loads any embedded TrueType/OpenType or ECMA-376 Part 2 `.odttf` fonts referenced
    /// in `word/fontTable.xml` into `registry`, returning the number of font faces loaded.
    pub fn load_embedded_fonts_into(&self, registry: &mut TrueTypeFontRegistry) -> usize {
        let lim = XmlLimits::default();
        let main_part = self.package.main_document_part_name();
        let font_table_part = find_related_part_path(&self.package, &main_part, "/fontTable")
            .unwrap_or_else(|| "word/fontTable.xml".to_string());
        let Some(ft_bytes) = self.package.part_bytes(&font_table_part) else {
            return 0;
        };
        let Ok(ft_doc) = docx4_xml::parse_xml_bytes(ft_bytes, &lim) else {
            return 0;
        };
        let rels_path = docx4_opc::rels_path_for_part(&font_table_part);
        let base_dir = docx4_opc::source_dir_for_rels(&rels_path);
        let Some(rels) = self.package.rels.get(&rels_path) else {
            return 0;
        };

        let mut loaded = 0usize;
        for font_el in ft_doc.root.child_elements() {
            if font_el.local_name() != "font" {
                continue;
            }
            let Some(family) = font_el.attr("w:name").filter(|n| !n.trim().is_empty()) else {
                continue;
            };
            for child in font_el.child_elements() {
                let slot = match child.local_name() {
                    "embedRegular" => EmbeddedFontSlot::Regular,
                    "embedBold" => EmbeddedFontSlot::Bold,
                    "embedItalic" => EmbeddedFontSlot::Italic,
                    "embedBoldItalic" => EmbeddedFontSlot::BoldItalic,
                    _ => continue,
                };
                let Some(rid) = child.attr("r:id").filter(|id| !id.is_empty()) else {
                    continue;
                };
                let Some(target_part) = rels.resolve_target_for_id(&base_dir, rid) else {
                    continue;
                };
                let Some(raw_font) = self.package.part_bytes(&target_part) else {
                    continue;
                };
                let is_odttf = target_part.to_ascii_lowercase().ends_with(".odttf");
                let font_key = child
                    .attr("w:fontKey")
                    .or_else(|| child.attr("fontKey"))
                    .filter(|k| !k.trim().is_empty());
                if is_odttf && font_key.is_none() {
                    continue;
                }
                let effective_key = if is_odttf { font_key } else { None };
                if registry
                    .register_embedded_font_bytes(family, slot, raw_font, effective_key)
                    .is_ok()
                {
                    loaded += 1;
                }
            }
        }
        loaded
    }

    /// Returns a font registry combining `base` with any embedded fonts declared in
    /// `word/fontTable.xml` (cloning `base` only when embedded fonts are present).
    fn effective_fonts<'a>(
        &self,
        base: &'a TrueTypeFontRegistry,
    ) -> std::borrow::Cow<'a, TrueTypeFontRegistry> {
        let main_part = self.package.main_document_part_name();
        let font_table_part = find_related_part_path(&self.package, &main_part, "/fontTable")
            .unwrap_or_else(|| "word/fontTable.xml".to_string());
        let rels_path = docx4_opc::rels_path_for_part(&font_table_part);
        if self.package.part_bytes(&font_table_part).is_some()
            && self
                .package
                .rels
                .get(&rels_path)
                .map(|r| !r.by_id.is_empty())
                .unwrap_or(false)
        {
            let mut merged = base.clone();
            if self.load_embedded_fonts_into(&mut merged) > 0 {
                return std::borrow::Cow::Owned(merged);
            }
        }
        std::borrow::Cow::Borrowed(base)
    }

    pub fn layout(
        &self,
        fonts: &TrueTypeFontRegistry,
        markup_mode: MarkupViewMode,
    ) -> Result<DocumentLayoutResult, DocxDiagnostic> {
        let eff_fonts = self.effective_fonts(fonts);
        let ctx = self.build_multi_story_context(markup_mode);
        let mut engine = LayoutEngine::new(self.compat_mode());
        Ok(engine.layout_document_with_stories(
            &self.document,
            &self.styles,
            eff_fonts.as_ref(),
            &ctx,
        ))
    }

    pub fn layout_incremental(
        &self,
        engine: &mut LayoutEngine,
        fonts: &TrueTypeFontRegistry,
        stories: &MultiStoryContext,
    ) -> IncrementalLayoutResult {
        engine.layout_document_incremental(&self.document, &self.styles, fonts, stories)
    }

    pub fn export_pdf_bytes(
        &self,
        fonts: &TrueTypeFontRegistry,
        opts: &PdfExportOptions,
    ) -> Result<Vec<u8>, DocxDiagnostic> {
        self.export_pdf_bytes_with_mode(fonts, MarkupViewMode::AllMarkup, opts)
    }

    pub fn export_pdf_bytes_with_mode(
        &self,
        fonts: &TrueTypeFontRegistry,
        markup_mode: MarkupViewMode,
        opts: &PdfExportOptions,
    ) -> Result<Vec<u8>, DocxDiagnostic> {
        let eff_fonts = self.effective_fonts(fonts);
        let laid_out = self.layout(eff_fonts.as_ref(), markup_mode)?;
        export_pages_to_pdf(&laid_out.pages, eff_fonts.as_ref(), opts).map_err(|msg| {
            DocxDiagnostic {
                code: "E_EXPORT_PDF",
                part: None,
                message: msg.to_string(),
                hint: "Verify zlib stream compression and TrueType glyph tables.",
            }
        })
    }

    pub fn materialize_dynamic_fields(
        &mut self,
        fonts: &TrueTypeFontRegistry,
    ) -> Result<(), DocxDiagnostic> {
        let ctx = self.build_multi_story_context(MarkupViewMode::AllMarkup);
        let mut engine = LayoutEngine::new(self.compat_mode());
        let laid_out =
            engine.layout_document_with_stories(&self.document, &self.styles, fonts, &ctx);
        let total_pages = laid_out.pages.len().max(1) as u32;

        let mut fctx = FieldEvalContext::new();
        fctx.total_pages = total_pages;
        fctx.current_section_pages = total_pages;
        for page in &laid_out.pages {
            let p_num = (page.page_index + 1) as u32;
            let mut visited_blocks = std::collections::BTreeSet::new();
            for pl in &page.placed_lines {
                if !pl.container.is_body() || !visited_blocks.insert(pl.block_index) {
                    continue;
                }
                if let Some(Block::Paragraph(p)) = self.document.body.blocks.get(pl.block_index) {
                    for node in &p.inlines {
                        if let InlineNode::BookmarkStart { name, .. } = node {
                            if !name.is_empty() && !name.starts_with('_') {
                                fctx.bookmark_pages.entry(name.clone()).or_insert(p_num);
                                fctx.bookmark_texts
                                    .entry(name.clone())
                                    .or_insert_with(|| p.plain_text());
                            }
                        }
                    }
                    if let Some(ol) = detect_outline_lvl_for_toc(p) {
                        let title = p.plain_text().trim().to_string();
                        if !title.is_empty() {
                            fctx.toc_headings.push(TocHeadingEntry {
                                outline_level: ol,
                                title,
                                page_number_1based: p_num,
                                bookmark_anchor: None,
                            });
                        }
                    }
                }
            }
        }

        let mut mutated = false;
        for block in &mut self.document.body.blocks {
            if materialize_fields_in_block(block, &mut fctx) {
                block.recompute_summary_mask();
                mutated = true;
            }
        }
        if mutated {
            let main_part = self.package.main_document_part_name();
            let xml_bytes = docx4_model::serialize_document_xml(&self.document);
            self.package.update_part(&main_part, xml_bytes)?;
        }
        Ok(())
    }

    pub fn render_all_pages_png(
        &self,
        config: RenderConfig,
        fonts: &TrueTypeFontRegistry,
    ) -> Result<Vec<Vec<u8>>, DocxDiagnostic> {
        let eff_fonts = self.effective_fonts(fonts);
        let laid_out = self.layout(eff_fonts.as_ref(), config.markup_mode)?;
        let mut renderer = PagePixelRenderer::new();
        let mut out = Vec::with_capacity(laid_out.pages.len());
        for page in &laid_out.pages {
            let pix = renderer.render_page(page, config.dpi, eff_fonts.as_ref());
            let png = pix.encode_png().map_err(|msg| DocxDiagnostic {
                code: "E_RENDER_PNG",
                part: None,
                message: msg.to_string(),
                hint: "Check zlib compression buffer capacity.",
            })?;
            out.push(png);
        }
        Ok(out)
    }

    pub fn render_all_pages_svg(
        &self,
        markup_mode: MarkupViewMode,
        fonts: &TrueTypeFontRegistry,
    ) -> Result<Vec<String>, DocxDiagnostic> {
        let laid_out = self.layout(fonts, markup_mode)?;
        Ok(laid_out.pages.iter().map(render_page_to_svg).collect())
    }

    /// Executes a tabular mail merge (`MERGEFIELD`, `IF`, `NEXT`, `NEXTIF`,
    /// `SKIPIF`) over host-supplied `rows`, capped at `max_records`.
    pub fn execute_tabular_mail_merge(
        &self,
        rows: &[std::collections::BTreeMap<String, String>],
        max_records: usize,
    ) -> Result<TabularMailMergeResult, DocxDiagnostic> {
        fields_merge::execute_tabular_mail_merge_doc(&self.document, rows, max_records).map_err(
            |msg| {
                DocxDiagnostic::new(
                    "E_MAIL_MERGE_LIMIT",
                    msg,
                    "Reduce input row count or increase max_records.",
                )
            },
        )
    }

    /// Synchronizes all dirty or newly added WordprocessingML parts (`document`, `styles`,
    /// `settings`, `numbering`, `headers`, `footers`, `footnotes`, `endnotes`, `comments`)
    /// into the underlying `OpcPackage` with strict `[Content_Types].xml` and `.rels` integrity.
    pub fn sync_dirty_parts_to_package(&mut self) -> Result<(), DocxDiagnostic> {
        let lim = XmlLimits::default();
        let main_part = self.package.main_document_part_name();

        // 1. Main document body
        let xml_bytes = docx4_model::serialize_document_xml(&self.document);
        self.package.update_part(&main_part, xml_bytes)?;

        // 2. Styles part (`word/styles.xml`)
        let styles_part = find_related_part_path(&self.package, &main_part, "/styles")
            .unwrap_or_else(|| "word/styles.xml".to_string());
        let styles_xml = self
            .styles
            .serialize_styles_xml_with_base(self.package.part_bytes(&styles_part), &lim);
        let styles_hash = part_digest(&styles_xml);
        if styles_hash != self.part_state.styles_hash {
            self.package
                .add_or_update_override_part(&styles_part, CT_STYLES, styles_xml)?;
            let target = relative_target_from_owner(&main_part, &styles_part);
            self.package
                .ensure_part_relationship(&main_part, REL_STYLES, &target)?;
            self.part_state.styles_hash = styles_hash;
        }

        // 3. Settings part (`word/settings.xml`)
        let settings_part = find_related_part_path(&self.package, &main_part, "/settings")
            .unwrap_or_else(|| "word/settings.xml".to_string());
        let settings_xml = self.settings.serialize_settings_xml();
        let settings_hash = part_digest(&settings_xml);
        if settings_hash != self.part_state.settings_hash {
            self.package
                .add_or_update_override_part(&settings_part, CT_SETTINGS, settings_xml)?;
            let target = relative_target_from_owner(&main_part, &settings_part);
            self.package
                .ensure_part_relationship(&main_part, REL_SETTINGS, &target)?;
            self.part_state.settings_hash = settings_hash;
        }

        // 4. Numbering part (`word/numbering.xml`)
        let numbering_part = find_related_part_path(&self.package, &main_part, "/numbering")
            .unwrap_or_else(|| "word/numbering.xml".to_string());
        match &self.numbering {
            Some(ns) => {
                let num_xml = ns.serialize_xml();
                let num_hash = part_digest(&num_xml);
                if self.part_state.numbering_hash != Some(num_hash) {
                    self.package.add_or_update_override_part(
                        &numbering_part,
                        CT_NUMBERING,
                        num_xml,
                    )?;
                    let target = relative_target_from_owner(&main_part, &numbering_part);
                    self.package
                        .ensure_part_relationship(&main_part, REL_NUMBERING, &target)?;
                    self.part_state.numbering_hash = Some(num_hash);
                }
            }
            None => {
                if self.part_state.numbering_hash.is_some() {
                    self.package
                        .remove_part_and_relationships(&numbering_part)?;
                    self.part_state.numbering_hash = None;
                }
            }
        }

        // 5. Headers (`word/header*.xml`)
        let removed_headers: Vec<String> = self
            .part_state
            .headers_hash
            .keys()
            .filter(|rid| !self.headers.contains_key(*rid))
            .cloned()
            .collect();
        for rid in removed_headers {
            if let Some(path) = self.part_state.header_paths.remove(&rid) {
                self.package.remove_part_and_relationships(&path)?;
            }
            self.part_state.headers_hash.remove(&rid);
        }
        for (rid, story) in &self.headers {
            let hdr_xml = story.serialize_xml();
            let hdr_hash = part_digest(&hdr_xml);
            if self.part_state.headers_hash.get(rid) != Some(&hdr_hash) {
                let part_path = self
                    .part_state
                    .header_paths
                    .get(rid)
                    .cloned()
                    .unwrap_or_else(|| allocate_numbered_word_part(&self.package, "header"));
                self.package
                    .add_or_update_override_part(&part_path, CT_HEADER, hdr_xml)?;
                let target = relative_target_from_owner(&main_part, &part_path);
                self.package
                    .set_part_relationship(&main_part, rid, REL_HEADER, &target)?;
                self.part_state.header_paths.insert(rid.clone(), part_path);
                self.part_state.headers_hash.insert(rid.clone(), hdr_hash);
            }
        }

        // 6. Footers (`word/footer*.xml`)
        let removed_footers: Vec<String> = self
            .part_state
            .footers_hash
            .keys()
            .filter(|rid| !self.footers.contains_key(*rid))
            .cloned()
            .collect();
        for rid in removed_footers {
            if let Some(path) = self.part_state.footer_paths.remove(&rid) {
                self.package.remove_part_and_relationships(&path)?;
            }
            self.part_state.footers_hash.remove(&rid);
        }
        for (rid, story) in &self.footers {
            let ftr_xml = story.serialize_xml();
            let ftr_hash = part_digest(&ftr_xml);
            if self.part_state.footers_hash.get(rid) != Some(&ftr_hash) {
                let part_path = self
                    .part_state
                    .footer_paths
                    .get(rid)
                    .cloned()
                    .unwrap_or_else(|| allocate_numbered_word_part(&self.package, "footer"));
                self.package
                    .add_or_update_override_part(&part_path, CT_FOOTER, ftr_xml)?;
                let target = relative_target_from_owner(&main_part, &part_path);
                self.package
                    .set_part_relationship(&main_part, rid, REL_FOOTER, &target)?;
                self.part_state.footer_paths.insert(rid.clone(), part_path);
                self.part_state.footers_hash.insert(rid.clone(), ftr_hash);
            }
        }

        // 7. Footnotes (`word/footnotes.xml`)
        let footnotes_part = find_related_part_path(&self.package, &main_part, "/footnotes")
            .unwrap_or_else(|| "word/footnotes.xml".to_string());
        match &self.footnotes {
            Some(fn_story) => {
                let fn_xml = fn_story.serialize_xml();
                let fn_hash = part_digest(&fn_xml);
                if self.part_state.footnotes_hash != Some(fn_hash) {
                    self.package.add_or_update_override_part(
                        &footnotes_part,
                        CT_FOOTNOTES,
                        fn_xml,
                    )?;
                    let target = relative_target_from_owner(&main_part, &footnotes_part);
                    self.package
                        .ensure_part_relationship(&main_part, REL_FOOTNOTES, &target)?;
                    self.part_state.footnotes_hash = Some(fn_hash);
                }
            }
            None => {
                if self.part_state.footnotes_hash.is_some() {
                    self.package
                        .remove_part_and_relationships(&footnotes_part)?;
                    self.part_state.footnotes_hash = None;
                }
            }
        }

        // 8. Endnotes (`word/endnotes.xml`)
        let endnotes_part = find_related_part_path(&self.package, &main_part, "/endnotes")
            .unwrap_or_else(|| "word/endnotes.xml".to_string());
        match &self.endnotes {
            Some(en_story) => {
                let en_xml = en_story.serialize_xml();
                let en_hash = part_digest(&en_xml);
                if self.part_state.endnotes_hash != Some(en_hash) {
                    self.package.add_or_update_override_part(
                        &endnotes_part,
                        CT_ENDNOTES,
                        en_xml,
                    )?;
                    let target = relative_target_from_owner(&main_part, &endnotes_part);
                    self.package
                        .ensure_part_relationship(&main_part, REL_ENDNOTES, &target)?;
                    self.part_state.endnotes_hash = Some(en_hash);
                }
            }
            None => {
                if self.part_state.endnotes_hash.is_some() {
                    self.package.remove_part_and_relationships(&endnotes_part)?;
                    self.part_state.endnotes_hash = None;
                }
            }
        }

        // 9. Comments (`word/comments.xml`)
        let comments_part = find_related_part_path(&self.package, &main_part, "/comments")
            .unwrap_or_else(|| "word/comments.xml".to_string());
        match &self.comments {
            Some(cm_story) => {
                let cm_xml = cm_story.serialize_xml();
                let cm_hash = part_digest(&cm_xml);
                if self.part_state.comments_hash != Some(cm_hash) {
                    self.package.add_or_update_override_part(
                        &comments_part,
                        CT_COMMENTS,
                        cm_xml,
                    )?;
                    let target = relative_target_from_owner(&main_part, &comments_part);
                    self.package
                        .ensure_part_relationship(&main_part, REL_COMMENTS, &target)?;
                    self.part_state.comments_hash = Some(cm_hash);
                }
            }
            None => {
                if self.part_state.comments_hash.is_some() {
                    self.package.remove_part_and_relationships(&comments_part)?;
                    self.part_state.comments_hash = None;
                }
            }
        }

        Ok(())
    }

    pub fn save_bytes(&mut self) -> Result<Vec<u8>, DocxDiagnostic> {
        self.sync_dirty_parts_to_package()?;
        Ok(self.package.save()?)
    }
}

mod builder;
pub use builder::DocxBuilder;
use builder::{
    collect_diagram_specs_in_blocks, detect_outline_lvl_for_toc, materialize_fields_in_block,
};

impl Docx {
    pub fn container_kinds() -> &'static [&'static str] {
        crate::containers_and_crypto::supported_container_kinds()
    }

    pub fn open_any_container(raw: &[u8]) -> Result<Self, DocxDiagnostic> {
        Self::open_any_bytes(raw, None)
    }

    #[cfg(feature = "crypto")]
    pub fn open_with_password(raw: &[u8], password: &str) -> Result<Self, DocxDiagnostic> {
        Self::open_encrypted_with_password(raw, password)
    }

    pub fn to_strict_ooxml_bytes(&mut self) -> Result<Vec<u8>, DocxDiagnostic> {
        self.save_strict_bytes()
    }

    pub fn build_cost_optimizer(&self, cost_model: CostModel) -> DocQueryOptimizer {
        DocQueryOptimizer::build(&self.document, cost_model)
    }
}

#[cfg(feature = "engine")]
impl Docx {
    pub fn diff_against(&self, other: &Self) -> DocumentDiffReport {
        diff_documents(&self.document, &other.document)
    }

    pub fn audit_accessibility(&self) -> AccessibilityReport {
        audit_document_accessibility(&self.document)
    }

    pub fn render_template(&mut self, ctx: &TemplateContext) -> TemplateRenderStats {
        render_document_template(&mut self.document, ctx)
    }
}

#[cfg(test)]
mod tests {
    use super::prelude::*;
    use crate::{RgbaPixmap, TrueTypeFontRegistry};

    #[test]
    fn phase2_builder_numbering_fields_images_vmerge_and_bitmap_query_work_end_to_end() {
        let mut badge_pix = RgbaPixmap::new_solid(48, 32, [31, 78, 121, 255]);
        badge_pix.fill_rect(4, 4, 40, 24, [217, 226, 243, 255]);
        let badge_png = badge_pix.encode_png().unwrap();

        let mut docx = Docx::builder()
            .header("docx4 Phase 2 Spec-Compliant Document Engine")
            .page_x_of_y_footer("CONFIDENTIAL")
            .heading1("1. Phase 2 통합 조판 및 옵티마이저 검증")
            .toc_field("목차 (Table of Contents)")
            .numbered_item(1, 0, "다단계 번호매기기(1. -> 가.) 및 한글 자모 렌더링")
            .numbered_item(1, 1, "하위 가나다 항목 자동 들여쓰기")
            .floating_right_image_png(
                badge_png,
                1600,
                1080,
                "우측 플로팅 이미지(wp:anchor wrapSquare) 주변으로 본문 줄바꿈 폭이 스캔라인 인터벌 연산으로 자동 축소되어 배치됩니다.",
            )
            .heading2_with_bookmark("1.1 셀 병합 및 페이지 참조", "SecMerges", 42)
            .paragraph_with_pageref("본 절의 시작 페이지는 ", "SecMerges", "쪽입니다.")
            .table_with_vmerge(
                &[2200, 3600, 3226],
                &["분류", "Phase 2 엔진 구성요소", "검증 결과"],
                &[
                    vec![
                        ("코어 조판", Some(true)),
                        ("2-Pass 필드(PAGE/NUMPAGES/TOC) + 다단", None),
                        ("PASS", None),
                    ],
                    vec![
                        ("", Some(false)),
                        ("wp:anchor 플로팅 제외 + vMerge 셀 병합", None),
                        ("PASS", None),
                    ],
                ],
            )
            .build()
            .unwrap();

        docx.build_secondary_index();

        let q = DocumentQuery::new()
            .with_images()
            .with_floating_anchors()
            .all_tokens(&["스캔라인", "인터벌"]);
        let qr = docx.execute_query(&q);
        assert_eq!(qr.hits.len(), 1);
        assert_eq!(
            qr.explain.access_path,
            AccessPathKind::CardinalityOrderedBitmapJoin
        );

        let fonts = TrueTypeFontRegistry::load_system_word_compatible_defaults();
        let laid_out = docx.layout(&fonts, MarkupViewMode::AllMarkup).unwrap();
        assert_eq!(laid_out.layout_passes_executed, 2);

        let pngs = docx
            .render_all_pages_png(RenderConfig::default(), &fonts)
            .unwrap();
        assert!(!pngs.is_empty());
        assert!(pngs[0].len() > 15_000);

        let saved = docx.save_bytes().unwrap();
        let report = Docx::validate_bytes(&saved);
        assert!(
            report.is_word_editable_clean(),
            "findings: {:?}",
            report.findings
        );
    }

    #[test]
    fn phase4_drawingml_groups_textboxes_omml_equations_150dpi_render_and_2d_hittest_end_to_end() {
        let gaussian_omml = concat!(
            "<m:nary><m:naryPr><m:chr m:val=\"∫\"/><m:limLoc m:val=\"subSup\"/></m:naryPr>",
            "<m:sub><m:r><m:t>-∞</m:t></m:r></m:sub>",
            "<m:sup><m:r><m:t>+∞</m:t></m:r></m:sup>",
            "<m:e><m:sSup><m:e><m:r><m:t>e</m:t></m:r></m:e><m:sup><m:r><m:t>-x</m:t></m:r></m:sup></m:sSup><m:r><m:t>dx</m:t></m:r></m:e>",
            "</m:nary>",
            "<m:r><m:t>=</m:t></m:r>",
            "<m:f><m:num><m:rad><m:deg><m:r><m:t>2</m:t></m:r></m:deg><m:e><m:r><m:t>π</m:t></m:r></m:e></m:rad></m:num><m:den><m:r><m:t>2</m:t></m:r></m:den></m:f>"
        );

        let mut docx = Docx::builder()
            .heading1("Phase 4 DrawingML & Office Math 통합 테스트")
            .drawingml_group_architecture_diagram(
                "DrawingML 파서",
                "Q16 아핀 변환",
                "OMML 수식 조판",
                "TeX 박스 모델",
                "150 DPI 렌더러",
                "4x 서브스캔라인",
            )
            .omml_display_equation(gaussian_omml)
            .paragraph_with_inline_omml(
                "인라인 오일러 항등식 ",
                "<m:sSup><m:e><m:r><m:t>e</m:t></m:r></m:e><m:sup><m:r><m:t>iπ</m:t></m:r></m:sup></m:sSup><m:r><m:t>+1=0</m:t></m:r>",
                " 검증 완료.",
            )
            .build()
            .unwrap();

        docx.build_secondary_index();

        let q_diag = DocumentQuery::new()
            .with_group_shapes()
            .with_textboxes()
            .with_vector_arrows()
            .all_tokens(&["아핀", "서브스캔라인"]);
        let r_diag = docx.execute_query(&q_diag);
        assert_eq!(r_diag.hits.len(), 1);

        let q_math = DocumentQuery::new().with_display_math();
        let r_math = docx.execute_query(&q_math);
        assert_eq!(r_math.hits.len(), 1);

        let fonts = TrueTypeFontRegistry::load_system_word_compatible_defaults();
        let laid = docx.layout(&fonts, MarkupViewMode::AllMarkup).unwrap();
        assert_eq!(laid.pages.len(), 1);
        let p0 = &laid.pages[0];
        assert_eq!(p0.placed_shapes.len(), 1);
        assert_eq!(p0.placed_math_boxes.len(), 2);

        let hit_idx = PageHitIndex::build(p0);
        let mb0 = &p0.placed_math_boxes[0];
        let num_atom = mb0
            .math
            .hit_atoms
            .iter()
            .find(|a| a.role == MathAtomRole::Radicand)
            .unwrap();
        let px_x = (mb0.origin_x.0 + (num_atom.bounds.min_x.0 + num_atom.bounds.max_x.0) / 2)
            as f64
            * (150.0 / 1440.0);
        let px_y = (mb0.top_y().0 + (num_atom.bounds.min_y.0 + num_atom.bounds.max_y.0) / 2) as f64
            * (150.0 / 1440.0);
        let m_hit = hit_idx.hit_test_pixel(p0, px_x, px_y, 150).unwrap();
        assert_eq!(
            m_hit.container.omath_coords().map(|c| c.2),
            Some(MathAtomRole::Radicand)
        );

        let pngs = docx
            .render_all_pages_png(RenderConfig::default(), &fonts)
            .unwrap();
        assert_eq!(pngs.len(), 1);
        assert!(pngs[0].len() > 20_000);

        let saved = docx.save_bytes().unwrap();
        let rep = Docx::validate_bytes(&saved);
        assert!(rep.is_word_editable_clean(), "findings: {:?}", rep.findings);
    }

    #[test]
    fn phase5_chartml_smartart_pdf_export_and_bitchunk64_query_work_end_to_end() {
        let mut docx = Docx::builder()
            .header("docx4 Phase 5 Reference Suite")
            .page_x_of_y_footer("docx4 v0.5")
            .heading1("1. Phase 5 ChartML, SmartArt 및 PDF 1.7 검증")
            .toc_field("목차")
            .smartart_process(
                &["1단계 OPC 파싱", "2단계 증분 조판", "3단계 PDF 1.7 출력"],
                8600,
                1300,
            )
            .chart_column_clustered(
                "분기별 엔진 처리량 (MB/s)",
                &["Q1", "Q2", "Q3", "Q4"],
                &[
                    ("docx4 Rust", &[385.0, 412.0, 448.0, 490.0]),
                    ("Baseline", &[92.0, 96.0, 101.0, 105.0]),
                ],
                7800,
                4200,
            )
            .chart_scatter_with_linear_trendline(
                "문서 크기 대비 증분 지연",
                "Incremental Latency",
                &[(50.0, 0.14), (100.0, 0.17), (150.0, 0.21), (200.0, 0.25)],
                7800,
                3800,
            )
            .build()
            .unwrap();

        docx.build_secondary_index();

        let q_chart = DocumentQuery::new()
            .with_charts()
            .all_tokens(&["분기별", "처리량"]);
        let r_chart = docx.execute_query(&q_chart);
        assert_eq!(r_chart.hits.len(), 1);
        assert_eq!(
            r_chart.explain.access_path,
            AccessPathKind::CardinalityOrderedBitmapJoin
        );

        let q_smart = DocumentQuery::new()
            .with_smartart()
            .all_tokens(&["증분", "출력"]);
        let r_smart = docx.execute_query(&q_smart);
        assert_eq!(r_smart.hits.len(), 1);

        let fonts = TrueTypeFontRegistry::load_system_word_compatible_defaults();
        let laid = docx.layout(&fonts, MarkupViewMode::AllMarkup).unwrap();
        assert!(!laid.pages.is_empty());
        let total_charts: usize = laid.pages.iter().map(|p| p.placed_charts.len()).sum();
        let total_shapes: usize = laid.pages.iter().map(|p| p.placed_shapes.len()).sum();
        assert_eq!(total_charts, 2);
        assert_eq!(total_shapes, 1);

        let pdf_bytes = docx
            .export_pdf_bytes(
                &fonts,
                &crate::PdfExportOptions {
                    title: Some("Phase 5 Verification".to_string()),
                    author: Some("docx4".to_string()),
                    compress_streams: true,
                    ..PdfExportOptions::default()
                },
            )
            .unwrap();
        assert!(pdf_bytes.starts_with(b"%PDF-1.7\n"));
        assert!(pdf_bytes.len() > 4_000);

        let saved = docx.save_bytes().unwrap();
        let rep = Docx::validate_bytes(&saved);
        assert!(rep.is_word_editable_clean(), "findings: {:?}", rep.findings);
    }
}
