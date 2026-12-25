// SPDX-License-Identifier: MIT OR Apache-2.0
//! Ergonomic DX-friendly top-level facade for the `docx4` Phase 5 clean-room Word (`.docx`) engine.
//! Integrates 20 pure-Rust crates: lazy multi-story OPC storage, empirical Word conformance validation,
//! `BitChunk64` Roaring-style inverted bitmap query optimizer, multi-level Korean/Latin numbering,
//! 2-pass `PAGE`/`NUMPAGES`/`PAGEREF`/`TOC` field convergence, page-checkpointed sub-millisecond incremental layout,
//! DrawingML, native ChartML + Extended ChartML, SmartArt diagrams, Office Math, 150-DPI PNG rendering, and PDF 1.7 export.

#![forbid(unsafe_code)]

pub mod accessibility_ua;
pub mod containers_and_crypto;
pub mod diff_merge;
pub mod dx_sdk;
pub mod template_engine;

pub use accessibility_ua::{
    audit_document_accessibility, relative_luminance, wcag_contrast_ratio, A11yIssue, A11ySeverity,
    AccessibilityReport, StructureTreeNode,
};
pub use diff_merge::{
    block_fingerprint, block_plain_text, diff_documents, diff_words, paragraph_plain_text,
    three_way_merge, BlockDiffOp, ConflictPolicy, DocumentDiffReport, MergeConflict,
    ThreeWayMergeResult, WordDiffOp,
};
pub use dx_sdk::{
    default_heading_props, DocxError, DocxErrorSpan, EditSession, ParagraphBuilder, RenderOptions,
    TableBuilder,
};
pub use template_engine::{
    render_document_template, render_inline_template, TemplateContext, TemplateRenderStats,
    TemplateValue,
};

pub use docx4_metafile::{decode_metafile, sniff_metafile_format, MetafileFormat, MetafilePicture};
pub use docx4_proof::{ProofDiagnostic, ProofDiagnosticKind, ProofEngine};
pub use docx4_shaping::bidi_uax9::{resolve_paragraph_bidi, ParagraphDirection};

use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;
use std::sync::Arc;

pub use docx4_chart::{
    compile_chart_layout, compute_nice_axis, parse_chart_space_element, parse_chart_space_xml,
    solve_linear_ols, ChartDataHitBox, ChartPlotKind, ChartPointHit, ChartPrimitive, ChartSeries,
    ChartSpaceModel, ChartTextAlign, CompiledChart, LegendPos, MarkerSymbol, OFFICE_ACCENT_HEX,
};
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
    FieldEvalContext, FieldFormatSwitch, FieldKind, ParsedField, TocHeadingEntry,
};
pub use docx4_image::{decode_jpeg, decode_png, DecodedImage, ImageDecodeError};
pub use docx4_layout::{
    caret_visual_rect, hit_test_page, hit_test_page_linear_baseline, selection_visual_rects,
    CaretAffinity, CaretVisualRect, CompatibilityMode, DocumentLayoutResult, DrawCmd,
    HitContainerTag, IncrementalLayoutResult, LayoutCaretHit, LayoutEngine, MarkupViewMode,
    MultiStoryContext, PageDisplayList, PageHitIndex, PlacedChartHit, PlacedChartRef,
    PlacedMathBoxRef, PlacedShapeHit, PlacedVectorShapeRef, SelectionHighlightRect,
    TrueTypeFontRegistry, ViewportHitIndex,
};
pub use docx4_model::{
    Block, CellVAlign, ColumnLayoutSpec, CommentsStory, DocumentSettings, DrawingHAlign,
    DrawingSpec, DrawingWrapMode, HeaderFooterSlot, HeaderFooterStory, InlineNode, Justification,
    LineRule, NotesStory, Paragraph, Run, RunItem, RunProps, SectPr, SectionBreakKind, StoryKind,
    Table, VMergeState, WordDocument,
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
    HitProbeOverlay, ImePreeditOverlay, PageEditorOverlay, PagePixelRenderer, RemoteCursorOverlay,
    RgbaPixmap, SelectionOverlayRect,
};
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
    validate_docx_bytes, ValidationFinding, ValidationReport, WordConformanceTier,
};
pub use docx4_xml::{XmlError, XmlLimits};

pub mod prelude {
    pub use crate::{
        validate_docx_bytes, AabbTwip, AccessPathKind, Affine2D, ArrowHeadKind, BitChunk64,
        CellVAlign, ChartPlotKind, ChartSpaceModel, CollabClientState, CollabOp, CollabServerHub,
        CompiledChart, DashPatternBits, DocPos, DocumentQuery, Docx, DocxBuilder, DocxDiagnostic,
        DocxError, DocxErrorSpan, DrawingScene, EditMode, EditSession, EditorSession,
        Hangul2BeolsikAutomaton, HitContainerTag, IncrementalLayoutResult, LaidOutMath, LegendPos,
        MarkerSymbol, MarkupViewMode, MathAtomRole, NumFmt, PageEditorOverlay, PageHitIndex,
        ParagraphBuilder, PdfExportOptions, PlacedChartHit, PlacedChartRef, PlacedShapeHit,
        PointTwip, PresetGeomKind, RenderConfig, RenderOptions, TableBuilder, Twip, UndoTree,
        VMergeState, ViewportHitIndex, WordConformanceTier, STORY_ALL,
    };
}

/// DX-friendly structured diagnostic carrying error code, offending OPC part, and actionable fix hint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocxDiagnostic {
    pub code: &'static str,
    pub part: Option<String>,
    pub message: String,
    pub hint: &'static str,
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
                hint: "Strip DTD headers; Microsoft Word 16.115 rejects all DTDs unconditionally.",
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

#[derive(Debug, Clone, Copy)]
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

/// High-level multi-story `.docx` handle integrating lazy OPC storage, numbering, fields,
/// `BitChunk64` query optimizer, 1:1 multi-column layout, and pixel PNG renderer.
#[derive(Debug, Clone, PartialEq, Eq)]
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

pub struct Docx {
    pub package: OpcPackage,
    pub document: WordDocument,
    pub styles: StyleSheet,
    pub settings: DocumentSettings,
    pub numbering: Option<NumberingSheet>,
    secondary_index: Option<DocumentSecondaryIndex>,
    pub warnings: Vec<DocxWarning>,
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

    /// Word-compatible lenient reader opening real-world `.docx` files that contain unreferenced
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
                        detail: format!("{:?}", e),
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
                    detail: format!("{:?}", e),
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
                        detail: format!("{:?}", e),
                    });
                    None
                }
            },
            None => None,
        };
        if let Err(e) = package.load_footnotes(&limits.xml_limits) {
            warnings.push(DocxWarning {
                part: "word/footnotes.xml".to_string(),
                detail: e.to_string(),
            });
        }
        if let Err(e) = package.load_endnotes(&limits.xml_limits) {
            warnings.push(DocxWarning {
                part: "word/endnotes.xml".to_string(),
                detail: e.to_string(),
            });
        }
        if let Err(e) = package.load_comments(&limits.xml_limits) {
            warnings.push(DocxWarning {
                part: "word/comments.xml".to_string(),
                detail: e.to_string(),
            });
        }
        Ok(Self {
            package,
            document,
            styles,
            settings,
            numbering,
            secondary_index: None,
            warnings,
        })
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

    pub fn builder() -> DocxBuilder {
        DocxBuilder::new()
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
                Block::Opaque(_) => {}
            }
        }
        out
    }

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
            if let Ok(Some((_, story))) = self
                .package
                .load_header_or_footer_by_rel(&hf_ref.rel_id, &lim)
            {
                if hf_ref.is_footer {
                    ctx.footers_by_rel.insert(hf_ref.rel_id, story);
                } else {
                    ctx.headers_by_rel.insert(hf_ref.rel_id, story);
                }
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
            ctx.footnotes = self.package.load_footnotes(&lim).ok().flatten();
        }
        let any_en = self.document.body.blocks.iter().any(|b| {
            b.summary_mask()
                .may_match(BlockSummaryMask::HAS_ENDNOTE_REF, 0)
        });
        if any_en {
            ctx.endnotes = self.package.load_endnotes(&lim).ok().flatten();
        }
        let any_cm = self
            .document
            .body
            .blocks
            .iter()
            .any(|b| b.summary_mask().may_match(BlockSummaryMask::HAS_COMMENT, 0));
        if any_cm {
            ctx.comments = self.package.load_comments(&lim).ok().flatten();
        }
        ctx
    }

    pub fn layout(
        &self,
        fonts: &TrueTypeFontRegistry,
        markup_mode: MarkupViewMode,
    ) -> Result<DocumentLayoutResult, DocxDiagnostic> {
        let ctx = self.build_multi_story_context(markup_mode);
        let mut engine = LayoutEngine::new(self.compat_mode());
        Ok(engine.layout_document_with_stories(&self.document, &self.styles, fonts, &ctx))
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
        let laid_out = self.layout(fonts, markup_mode)?;
        export_pages_to_pdf(&laid_out.pages, fonts, opts).map_err(|msg| DocxDiagnostic {
            code: "E_EXPORT_PDF",
            part: None,
            message: msg,
            hint: "Verify zlib stream compression and TrueType glyph tables.",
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
        let laid_out = self.layout(fonts, config.markup_mode)?;
        let mut renderer = PagePixelRenderer::new();
        let mut out = Vec::with_capacity(laid_out.pages.len());
        for page in &laid_out.pages {
            let pix = renderer.render_page(page, config.dpi, fonts);
            let png = pix.encode_png().map_err(|msg| DocxDiagnostic {
                code: "E_RENDER_PNG",
                part: None,
                message: msg,
                hint: "Check zlib compression buffer capacity.",
            })?;
            out.push(png);
        }
        Ok(out)
    }

    pub fn save_bytes(&mut self) -> Result<Vec<u8>, DocxDiagnostic> {
        let main_part = self.package.main_document_part_name();
        let xml_bytes = docx4_model::serialize_document_xml(&self.document);
        self.package.update_part(&main_part, xml_bytes)?;
        Ok(self.package.save()?)
    }
}

/// Fluent DX-friendly builder constructing valid Phase 1 & Phase 2 multi-story `.docx` packages.
type SmartArtBuilderPart = (String, String, Vec<u8>, String, String, Vec<u8>);

pub struct DocxBuilder {
    header_text: Option<String>,
    footer_xml: Option<String>,
    body_xml_fragments: Vec<String>,
    footnotes: Vec<(i32, String)>,
    comments: Vec<(String, String, String)>,
    media_parts: Vec<(String, String, String, Vec<u8>)>,
    chart_parts: Vec<(String, String, Vec<u8>)>,
    smartart_parts: Vec<SmartArtBuilderPart>,
    has_dynamic_body_fields: bool,
    enable_korean_legal_numbering: bool,
    final_cols: Option<(usize, i32, bool)>,
}

impl Default for DocxBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl DocxBuilder {
    pub fn new() -> Self {
        Self {
            header_text: None,
            footer_xml: None,
            body_xml_fragments: Vec::new(),
            footnotes: Vec::new(),
            comments: Vec::new(),
            media_parts: Vec::new(),
            chart_parts: Vec::new(),
            smartart_parts: Vec::new(),
            has_dynamic_body_fields: false,
            enable_korean_legal_numbering: false,
            final_cols: None,
        }
    }

    pub fn header(mut self, text: impl Into<String>) -> Self {
        self.header_text = Some(text.into());
        self
    }

    pub fn footer(mut self, text: impl Into<String>) -> Self {
        let escaped = escape_xml(&text.into());
        self.footer_xml = Some(format!(
            "<w:p><w:pPr><w:jc w:val=\"center\"/></w:pPr><w:r><w:rPr><w:color w:val=\"666666\"/><w:sz w:val=\"18\"/></w:rPr><w:t>{}</w:t></w:r></w:p>",
            escaped
        ));
        self
    }

    /// Dynamic 2-pass `Page X of Y` (`PAGE` / `NUMPAGES`) footer in standard OOXML `w:fldSimple`.
    pub fn page_x_of_y_footer(mut self, prefix_label: &str) -> Self {
        self.footer_xml = Some(format!(
            "<w:p><w:pPr><w:jc w:val=\"center\"/></w:pPr><w:r><w:rPr><w:color w:val=\"555555\"/><w:sz w:val=\"18\"/></w:rPr><w:t xml:space=\"preserve\">{} | Page </w:t></w:r><w:fldSimple w:instr=\"PAGE \\* Arabic\"><w:r><w:rPr><w:color w:val=\"555555\"/><w:sz w:val=\"18\"/></w:rPr><w:t>1</w:t></w:r></w:fldSimple><w:r><w:rPr><w:color w:val=\"555555\"/><w:sz w:val=\"18\"/></w:rPr><w:t xml:space=\"preserve\"> of </w:t></w:r><w:fldSimple w:instr=\"NUMPAGES \\* Arabic\"><w:r><w:rPr><w:color w:val=\"555555\"/><w:sz w:val=\"18\"/></w:rPr><w:t>1</w:t></w:r></w:fldSimple></w:p>",
            escape_xml(prefix_label)
        ));
        self
    }

    pub fn heading1(mut self, text: &str) -> Self {
        self.body_xml_fragments.push(format!(
            "<w:p><w:pPr><w:pStyle w:val=\"Heading1\"/><w:keepNext/><w:spacing w:before=\"220\" w:after=\"100\"/><w:outlineLvl w:val=\"0\"/></w:pPr><w:r><w:rPr><w:b/><w:color w:val=\"1F4E79\"/><w:sz w:val=\"32\"/></w:rPr><w:t>{}</w:t></w:r></w:p>",
            escape_xml(text)
        ));
        self
    }

    pub fn heading2_with_bookmark(mut self, text: &str, bookmark_name: &str, bm_id: u32) -> Self {
        self.body_xml_fragments.push(format!(
            "<w:p><w:pPr><w:pStyle w:val=\"Heading2\"/><w:keepNext/><w:spacing w:before=\"180\" w:after=\"80\"/><w:outlineLvl w:val=\"1\"/></w:pPr><w:bookmarkStart w:id=\"{}\" w:name=\"{}\"/><w:r><w:rPr><w:b/><w:color w:val=\"2F5597\"/><w:sz w:val=\"26\"/></w:rPr><w:t>{}</w:t></w:r><w:bookmarkEnd w:id=\"{}\"/></w:p>",
            bm_id,
            escape_xml(bookmark_name),
            escape_xml(text),
            bm_id
        ));
        self
    }

    pub fn toc_field(mut self, title: &str) -> Self {
        self.has_dynamic_body_fields = true;
        self.body_xml_fragments.push(format!(
            "<w:p><w:pPr><w:spacing w:before=\"120\" w:after=\"60\"/></w:pPr><w:r><w:rPr><w:b/><w:color w:val=\"1F4E79\"/><w:sz w:val=\"24\"/></w:rPr><w:t>{}</w:t></w:r></w:p><w:p><w:pPr><w:spacing w:after=\"160\" w:line=\"260\" w:lineRule=\"auto\"/></w:pPr><w:fldSimple w:instr=\"TOC \\o &quot;1-2&quot; \\h\"><w:r><w:rPr><w:sz w:val=\"20\"/></w:rPr><w:t>목차 자동 생성 영역</w:t></w:r></w:fldSimple></w:p>",
            escape_xml(title)
        ));
        self
    }

    pub fn enable_korean_legal_list(mut self) -> Self {
        self.enable_korean_legal_numbering = true;
        self
    }

    /// Adds a numbered list item (`numId = 1` = Korean legal `제1조` / `가.` / `1)` hierarchy, `numId = 2` = bullets).
    pub fn numbered_item(mut self, num_id: i32, ilvl: u8, text: &str) -> Self {
        self.enable_korean_legal_numbering = true;
        self.body_xml_fragments.push(format!(
            "<w:p><w:pPr><w:numPr><w:ilvl w:val=\"{}\"/><w:numId w:val=\"{}\"/></w:numPr><w:spacing w:after=\"100\" w:line=\"264\" w:lineRule=\"auto\"/></w:pPr><w:r><w:rPr><w:sz w:val=\"21\"/></w:rPr><w:t>{}</w:t></w:r></w:p>",
            ilvl,
            num_id,
            escape_xml(text)
        ));
        self
    }

    /// Ends the current single-column band with a continuous section break so subsequent content flows in N columns,
    /// or configures the document's final section column layout (`num_cols`, `space_twip`, `draw_sep`).
    pub fn end_single_column_band_before_columns(
        mut self,
        num_cols: usize,
        space_twip: i32,
        draw_sep: bool,
    ) -> Self {
        self.body_xml_fragments
            .push("__SECT1_BREAK_PLACEHOLDER__".to_string());
        self.final_cols = Some((num_cols, space_twip, draw_sep));
        self
    }

    pub fn column_break(mut self) -> Self {
        self.body_xml_fragments
            .push(r#"<w:p><w:r><w:br w:type="column"/></w:r></w:p>"#.to_string());
        self
    }

    pub fn set_columns(mut self, num_cols: usize, space_twip: i32, draw_sep: bool) -> Self {
        self.final_cols = Some((num_cols, space_twip, draw_sep));
        self
    }

    /// Embeds a PNG image inline (`wp:inline`) inside a centered or left-aligned paragraph.
    pub fn inline_image_png(
        mut self,
        png_bytes: Vec<u8>,
        width_twip: i32,
        height_twip: i32,
        caption: Option<&str>,
    ) -> Self {
        let idx = self.media_parts.len() + 1;
        let rid = format!("rIdImg{}", idx);
        let target = format!("media/image{}.png", idx);
        self.media_parts
            .push((rid.clone(), target, "image/png".to_string(), png_bytes));
        let cx_emu = (width_twip as i64) * 635;
        let cy_emu = (height_twip as i64) * 635;
        self.body_xml_fragments.push(format!(
            "<w:p><w:pPr><w:spacing w:before=\"80\" w:after=\"60\"/></w:pPr><w:r><w:drawing><wp:inline xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\" distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\"><wp:extent cx=\"{}\" cy=\"{}\"/><wp:docPr id=\"{}\" name=\"Picture {}\"/><a:graphic xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:pic xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:blipFill><a:blip r:embed=\"{}\"/></pic:blipFill></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>",
            cx_emu, cy_emu, 100 + idx, idx, rid
        ));
        if let Some(cap) = caption {
            self.body_xml_fragments.push(format!(
                "<w:p><w:pPr><w:spacing w:after=\"140\"/></w:pPr><w:r><w:rPr><w:i/><w:color w:val=\"555555\"/><w:sz w:val=\"18\"/></w:rPr><w:t>{}</w:t></w:r></w:p>",
                escape_xml(cap)
            ));
        }
        self
    }

    /// Embeds a floating right-aligned `wp:anchor` (`wrapSquare`) image so surrounding paragraph lines wrap alongside it!
    pub fn floating_right_image_png(
        mut self,
        png_bytes: Vec<u8>,
        width_twip: i32,
        height_twip: i32,
        accompanied_paragraph: &str,
    ) -> Self {
        let idx = self.media_parts.len() + 1;
        let rid = format!("rIdImg{}", idx);
        let target = format!("media/image{}.png", idx);
        self.media_parts
            .push((rid.clone(), target, "image/png".to_string(), png_bytes));
        let cx_emu = (width_twip as i64) * 635;
        let cy_emu = (height_twip as i64) * 635;
        let dist_lr = 180i64 * 635;
        self.body_xml_fragments.push(format!(
            "<w:p><w:pPr><w:spacing w:after=\"160\" w:line=\"276\" w:lineRule=\"auto\"/></w:pPr><w:r><w:drawing><wp:anchor xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\" distT=\"0\" distB=\"76200\" distL=\"{}\" distR=\"0\" simplePos=\"0\" relativeHeight=\"251658240\" behindDoc=\"0\" locked=\"0\" layoutInCell=\"1\" allowOverlap=\"1\"><wp:positionH relativeFrom=\"column\"><wp:align>right</wp:align></wp:positionH><wp:positionV relativeFrom=\"paragraph\"><wp:posOffset>0</wp:posOffset></wp:positionV><wp:extent cx=\"{}\" cy=\"{}\"/><wp:wrapSquare wrapText=\"bothSides\"/><wp:docPr id=\"{}\" name=\"FloatingPic {}\"/><a:graphic xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:pic xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:blipFill><a:blip r:embed=\"{}\"/></pic:blipFill></pic:pic></a:graphicData></a:graphic></wp:anchor></w:drawing><w:rPr><w:sz w:val=\"21\"/></w:rPr><w:t>{}</w:t></w:r></w:p>",
            dist_lr,
            cx_emu,
            cy_emu,
            200 + idx,
            idx,
            rid,
            escape_xml(accompanied_paragraph)
        ));
        self
    }

    pub fn paragraph(mut self, text: &str) -> Self {
        self.body_xml_fragments.push(format!(
            "<w:p><w:pPr><w:spacing w:after=\"150\" w:line=\"276\" w:lineRule=\"auto\"/></w:pPr><w:r><w:rPr><w:sz w:val=\"21\"/></w:rPr><w:t>{}</w:t></w:r></w:p>",
            escape_xml(text)
        ));
        self
    }

    /// Appends a centered ECMA-376 display math paragraph (`<w:p><m:oMathPara><m:oMath>...</m:oMath></m:oMathPara></w:p>`).
    pub fn omml_display_equation(mut self, omath_inner_xml: &str) -> Self {
        self.body_xml_fragments.push(format!(
            "<w:p><w:pPr><w:spacing w:before=\"120\" w:after=\"140\"/></w:pPr><m:oMathPara><m:oMathParaPr><m:jc m:val=\"center\"/></m:oMathParaPr><m:oMath>{}</m:oMath></m:oMathPara></w:p>",
            omath_inner_xml
        ));
        self
    }

    /// Appends a body paragraph containing mixed Korean/English prose and an inline `<m:oMath>` expression.
    pub fn paragraph_with_inline_omml(
        mut self,
        prefix: &str,
        omath_inner_xml: &str,
        suffix: &str,
    ) -> Self {
        self.body_xml_fragments.push(format!(
            "<w:p><w:pPr><w:spacing w:after=\"140\" w:line=\"276\" w:lineRule=\"auto\"/></w:pPr><w:r><w:rPr><w:sz w:val=\"21\"/></w:rPr><w:t xml:space=\"preserve\">{}</w:t></w:r><m:oMath>{}</m:oMath><w:r><w:rPr><w:sz w:val=\"21\"/></w:rPr><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>",
            escape_xml(prefix),
            omath_inner_xml,
            escape_xml(suffix)
        ));
        self
    }

    /// Appends raw `<w:p>` or `<w:drawing>` XML fragment directly into `<w:body>`.
    pub fn raw_body_xml(mut self, xml_fragment: &str) -> Self {
        self.body_xml_fragments.push(xml_fragment.to_string());
        self
    }

    /// Appends a multi-shape DrawingML `wpg:wgp` group architecture diagram with nested 2D affine transforms,
    /// rich multi-paragraph `wps:txbx` textboxes, block arrows (`rightArrow`, `chevron`), and dashed/solid
    /// vector connectors (`a:headEnd` / `a:tailEnd` rotated arrowheads).
    pub fn drawingml_group_architecture_diagram(
        mut self,
        box1_title: &str,
        box1_detail: &str,
        box2_title: &str,
        box2_detail: &str,
        box3_title: &str,
        box3_detail: &str,
    ) -> Self {
        let frag = format!(
            concat!(
                "<w:p><w:pPr><w:jc w:val=\"center\"/><w:spacing w:before=\"100\" w:after=\"140\"/></w:pPr>",
                "<w:r><w:drawing><wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\">",
                "<wp:extent cx=\"5715000\" cy=\"1587500\"/>",
                "<wp:docPr id=\"400\" name=\"Phase4VectorPipeline\"/>",
                "<a:graphic><a:graphicData uri=\"http://schemas.microsoft.com/office/word/2010/wordprocessingGroup\">",
                "<wpg:wgp>",
                "<wpg:grpSpPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"5715000\" cy=\"1587500\"/><a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"9000000\" cy=\"2500000\"/></a:xfrm></wpg:grpSpPr>",
                "<wps:wsp><wps:cNvPr id=\"401\" name=\"Stage1Textbox\"/>",
                "<wps:spPr><a:xfrm><a:off x=\"80000\" y=\"180000\"/><a:ext cx=\"2350000\" cy=\"1450000\"/></a:xfrm>",
                "<a:prstGeom prst=\"roundRect\"><a:avLst><a:gd name=\"adj\" fmla=\"val 14000\"/></a:avLst></a:prstGeom>",
                "<a:solidFill><a:srgbClr val=\"EFF6FF\"/></a:solidFill>",
                "<a:ln w=\"22225\"><a:solidFill><a:srgbClr val=\"1D4ED8\"/></a:solidFill></a:ln></wps:spPr>",
                "<wps:txbx><w:txbxContent>",
                "<w:p><w:pPr><w:jc w:val=\"center\"/><w:spacing w:after=\"30\"/></w:pPr><w:r><w:rPr><w:b/><w:color w:val=\"1E3A8A\"/><w:sz w:val=\"19\"/></w:rPr><w:t>{}</w:t></w:r></w:p>",
                "<w:p><w:pPr><w:jc w:val=\"center\"/><w:spacing w:after=\"0\"/></w:pPr><w:r><w:rPr><w:color w:val=\"334155\"/><w:sz w:val=\"16\"/></w:rPr><w:t>{}</w:t></w:r></w:p>",
                "</w:txbxContent></wps:txbx>",
                "<wps:bodyPr anchor=\"ctr\" lIns=\"57150\" tIns=\"38100\" rIns=\"57150\" bIns=\"38100\"/></wps:wsp>",
                "<wps:wsp><wps:cNvPr id=\"402\" name=\"ArrowStage1To2\"/>",
                "<wps:spPr><a:xfrm><a:off x=\"2510000\" y=\"640000\"/><a:ext cx=\"720000\" cy=\"520000\"/></a:xfrm>",
                "<a:prstGeom prst=\"rightArrow\"><a:avLst/></a:prstGeom>",
                "<a:solidFill><a:srgbClr val=\"2563EB\"/></a:solidFill>",
                "<a:ln w=\"12700\"><a:solidFill><a:srgbClr val=\"1E40AF\"/></a:solidFill></a:ln></wps:spPr></wps:wsp>",
                "<wpg:grpSp>",
                "<wpg:grpSpPr><a:xfrm><a:off x=\"3310000\" y=\"180000\"/><a:ext cx=\"5610000\" cy=\"1450000\"/><a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"5610000\" cy=\"1450000\"/></a:xfrm></wpg:grpSpPr>",
                "<wps:wsp><wps:cNvPr id=\"403\" name=\"Stage2Textbox\"/>",
                "<wps:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"2420000\" cy=\"1450000\"/></a:xfrm>",
                "<a:prstGeom prst=\"flowChartProcess\"><a:avLst/></a:prstGeom>",
                "<a:solidFill><a:srgbClr val=\"ECFDF5\"/></a:solidFill>",
                "<a:ln w=\"22225\"><a:solidFill><a:srgbClr val=\"047857\"/></a:solidFill></a:ln></wps:spPr>",
                "<wps:txbx><w:txbxContent>",
                "<w:p><w:pPr><w:jc w:val=\"center\"/><w:spacing w:after=\"30\"/></w:pPr><w:r><w:rPr><w:b/><w:color w:val=\"065F46\"/><w:sz w:val=\"19\"/></w:rPr><w:t>{}</w:t></w:r></w:p>",
                "<w:p><w:pPr><w:jc w:val=\"center\"/><w:spacing w:after=\"0\"/></w:pPr><w:r><w:rPr><w:color w:val=\"334155\"/><w:sz w:val=\"16\"/></w:rPr><w:t>{}</w:t></w:r></w:p>",
                "</w:txbxContent></wps:txbx>",
                "<wps:bodyPr anchor=\"ctr\" lIns=\"57150\" tIns=\"38100\" rIns=\"57150\" bIns=\"38100\"/></wps:wsp>",
                "<wps:wsp><wps:cNvPr id=\"404\" name=\"ArrowStage2To3\"/>",
                "<wps:spPr><a:xfrm><a:off x=\"2510000\" y=\"460000\"/><a:ext cx=\"620000\" cy=\"520000\"/></a:xfrm>",
                "<a:prstGeom prst=\"chevron\"><a:avLst/></a:prstGeom>",
                "<a:solidFill><a:srgbClr val=\"059669\"/></a:solidFill></wps:spPr></wps:wsp>",
                "<wps:wsp><wps:cNvPr id=\"405\" name=\"Stage3Textbox\"/>",
                "<wps:spPr><a:xfrm><a:off x=\"3210000\" y=\"0\"/><a:ext cx=\"2400000\" cy=\"1450000\"/></a:xfrm>",
                "<a:prstGeom prst=\"roundRect\"><a:avLst><a:gd name=\"adj\" fmla=\"val 14000\"/></a:avLst></a:prstGeom>",
                "<a:solidFill><a:srgbClr val=\"FEF3C7\"/></a:solidFill>",
                "<a:ln w=\"22225\"><a:solidFill><a:srgbClr val=\"B45309\"/></a:solidFill></a:ln></wps:spPr>",
                "<wps:txbx><w:txbxContent>",
                "<w:p><w:pPr><w:jc w:val=\"center\"/><w:spacing w:after=\"30\"/></w:pPr><w:r><w:rPr><w:b/><w:color w:val=\"92400E\"/><w:sz w:val=\"19\"/></w:rPr><w:t>{}</w:t></w:r></w:p>",
                "<w:p><w:pPr><w:jc w:val=\"center\"/><w:spacing w:after=\"0\"/></w:pPr><w:r><w:rPr><w:color w:val=\"334155\"/><w:sz w:val=\"16\"/></w:rPr><w:t>{}</w:t></w:r></w:p>",
                "</w:txbxContent></wps:txbx>",
                "<wps:bodyPr anchor=\"ctr\" lIns=\"57150\" tIns=\"38100\" rIns=\"57150\" bIns=\"38100\"/></wps:wsp>",
                "</wpg:grpSp>",
                "<wps:wsp><wps:cNvPr id=\"406\" name=\"FeedbackDashedConnector\"/>",
                "<wps:spPr><a:xfrm flipV=\"1\"><a:off x=\"1250000\" y=\"1780000\"/><a:ext cx=\"6450000\" cy=\"420000\"/></a:xfrm>",
                "<a:prstGeom prst=\"bentConnector3\"><a:avLst><a:gd name=\"adj1\" fmla=\"val 50000\"/></a:avLst></a:prstGeom>",
                "<a:ln w=\"22225\"><a:solidFill><a:srgbClr val=\"DC2626\"/></a:solidFill><a:prstDash val=\"dash\"/><a:headEnd type=\"stealth\" w=\"med\" len=\"med\"/><a:tailEnd type=\"oval\" w=\"sm\" len=\"sm\"/></a:ln></wps:spPr></wps:wsp>",
                "</wpg:wgp></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"
            ),
            escape_xml(box1_title),
            escape_xml(box1_detail),
            escape_xml(box2_title),
            escape_xml(box2_detail),
            escape_xml(box3_title),
            escape_xml(box3_detail),
        );
        self.body_xml_fragments.push(frag);
        self
    }

    pub fn chart_xml(
        mut self,
        chart_space_xml: impl Into<String>,
        width_twip: i32,
        height_twip: i32,
    ) -> Self {
        let idx = self.chart_parts.len() + 1;
        let rid = format!("rIdChart{}", idx);
        let rel_target = format!("charts/chart{}.xml", idx);
        self.chart_parts
            .push((rid.clone(), rel_target, chart_space_xml.into().into_bytes()));
        let cx_emu = (width_twip as i64) * 635;
        let cy_emu = (height_twip as i64) * 635;
        self.body_xml_fragments.push(format!(
            "<w:p><w:pPr><w:jc w:val=\"center\"/><w:spacing w:before=\"100\" w:after=\"140\"/></w:pPr><w:r><w:drawing><wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\"><wp:extent cx=\"{}\" cy=\"{}\"/><wp:docPr id=\"{}\" name=\"Chart {}\"/><wp:cNvGraphicFramePr/><a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/chart\"><c:chart xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" r:id=\"{}\"/></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>",
            cx_emu,
            cy_emu,
            500 + idx,
            idx,
            rid
        ));
        self
    }

    pub fn chart_column_clustered(
        self,
        title: &str,
        categories: &[&str],
        series: &[(&str, &[f64])],
        width_twip: i32,
        height_twip: i32,
    ) -> Self {
        let mut ser_xml = String::new();
        for (si, (sname, vals)) in series.iter().enumerate() {
            let col = OFFICE_ACCENT_HEX[si % OFFICE_ACCENT_HEX.len()];
            let mut cat_pts = String::new();
            for (ci, c) in categories.iter().enumerate() {
                cat_pts.push_str(&format!(
                    "<c:pt idx=\"{}\"><c:v>{}</c:v></c:pt>",
                    ci,
                    escape_xml(c)
                ));
            }
            let mut val_pts = String::new();
            for (vi, v) in vals.iter().enumerate() {
                val_pts.push_str(&format!("<c:pt idx=\"{}\"><c:v>{}</c:v></c:pt>", vi, v));
            }
            ser_xml.push_str(&format!(
                "<c:ser><c:idx val=\"{}\"/><c:order val=\"{}\"/><c:tx><c:v>{}</c:v></c:tx><c:spPr><a:solidFill><a:srgbClr val=\"{}\"/></a:solidFill></c:spPr><c:cat><c:strRef><c:strCache><c:ptCount val=\"{}\" />{}</c:strCache></c:strRef></c:cat><c:val><c:numRef><c:numCache><c:ptCount val=\"{}\" />{}</c:numCache></c:numRef></c:val></c:ser>",
                si,
                si,
                escape_xml(sname),
                col,
                categories.len(),
                cat_pts,
                vals.len(),
                val_pts
            ));
        }
        let xml = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<c:chartSpace xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"><c:chart><c:title><c:tx><c:rich><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>{}</a:t></a:r></a:p></c:rich></c:tx><c:overlay val=\"0\"/></c:title><c:autoTitleDeleted val=\"0\"/><c:plotArea><c:barChart><c:barDir val=\"col\"/><c:grouping val=\"clustered\"/><c:varyColors val=\"0\"/>{}<c:gapWidth val=\"150\"/><c:axId val=\"101\"/><c:axId val=\"102\"/></c:barChart><c:catAx><c:axId val=\"101\"/><c:scaling><c:orientation val=\"minMax\"/></c:scaling><c:delete val=\"0\"/><c:axPos val=\"b\"/><c:crossAx val=\"102\"/></c:catAx><c:valAx><c:axId val=\"102\"/><c:scaling><c:orientation val=\"minMax\"/></c:scaling><c:delete val=\"0\"/><c:axPos val=\"l\"/><c:majorGridlines/><c:crossAx val=\"101\"/></c:valAx></c:plotArea><c:legend><c:legendPos val=\"b\"/><c:overlay val=\"0\"/></c:legend></c:chart></c:chartSpace>",
            escape_xml(title),
            ser_xml
        );
        self.chart_xml(xml, width_twip, height_twip)
    }

    pub fn chart_line_smooth(
        self,
        title: &str,
        categories: &[&str],
        series: &[(&str, &[f64])],
        width_twip: i32,
        height_twip: i32,
    ) -> Self {
        let mut ser_xml = String::new();
        for (si, (sname, vals)) in series.iter().enumerate() {
            let col = OFFICE_ACCENT_HEX[si % OFFICE_ACCENT_HEX.len()];
            let mut cat_pts = String::new();
            for (ci, c) in categories.iter().enumerate() {
                cat_pts.push_str(&format!(
                    "<c:pt idx=\"{}\"><c:v>{}</c:v></c:pt>",
                    ci,
                    escape_xml(c)
                ));
            }
            let mut val_pts = String::new();
            for (vi, v) in vals.iter().enumerate() {
                val_pts.push_str(&format!("<c:pt idx=\"{}\"><c:v>{}</c:v></c:pt>", vi, v));
            }
            ser_xml.push_str(&format!(
                "<c:ser><c:idx val=\"{}\"/><c:order val=\"{}\"/><c:tx><c:v>{}</c:v></c:tx><c:spPr><a:ln w=\"28575\"><a:solidFill><a:srgbClr val=\"{}\"/></a:solidFill></a:ln></c:spPr><c:marker><c:symbol val=\"circle\"/></c:marker><c:cat><c:strRef><c:strCache><c:ptCount val=\"{}\" />{}</c:strCache></c:strRef></c:cat><c:val><c:numRef><c:numCache><c:ptCount val=\"{}\" />{}</c:numCache></c:numRef></c:val><c:smooth val=\"1\"/></c:ser>",
                si,
                si,
                escape_xml(sname),
                col,
                categories.len(),
                cat_pts,
                vals.len(),
                val_pts
            ));
        }
        let xml = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<c:chartSpace xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"><c:chart><c:title><c:tx><c:rich><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>{}</a:t></a:r></a:p></c:rich></c:tx><c:overlay val=\"0\"/></c:title><c:autoTitleDeleted val=\"0\"/><c:plotArea><c:lineChart><c:grouping val=\"standard\"/>{}<c:axId val=\"201\"/><c:axId val=\"202\"/></c:lineChart><c:catAx><c:axId val=\"201\"/><c:scaling><c:orientation val=\"minMax\"/></c:scaling><c:delete val=\"0\"/><c:axPos val=\"b\"/><c:crossAx val=\"202\"/></c:catAx><c:valAx><c:axId val=\"202\"/><c:scaling><c:orientation val=\"minMax\"/></c:scaling><c:delete val=\"0\"/><c:axPos val=\"l\"/><c:majorGridlines/><c:crossAx val=\"201\"/></c:valAx></c:plotArea><c:legend><c:legendPos val=\"b\"/><c:overlay val=\"0\"/></c:legend></c:chart></c:chartSpace>",
            escape_xml(title),
            ser_xml
        );
        self.chart_xml(xml, width_twip, height_twip)
    }

    pub fn chart_pie(
        self,
        title: &str,
        slices: &[(&str, f64)],
        doughnut_hole_pct: Option<u8>,
        width_twip: i32,
        height_twip: i32,
    ) -> Self {
        let mut cat_pts = String::new();
        let mut val_pts = String::new();
        for (i, &(lbl, v)) in slices.iter().enumerate() {
            cat_pts.push_str(&format!(
                "<c:pt idx=\"{}\"><c:v>{}</c:v></c:pt>",
                i,
                escape_xml(lbl)
            ));
            val_pts.push_str(&format!("<c:pt idx=\"{}\"><c:v>{}</c:v></c:pt>", i, v));
        }
        let ser_body = format!(
            "<c:varyColors val=\"1\"/><c:ser><c:idx val=\"0\"/><c:order val=\"0\"/><c:tx><c:v>{}</c:v></c:tx><c:dLbls><c:showVal val=\"0\"/><c:showPercent val=\"1\"/></c:dLbls><c:cat><c:strRef><c:strCache><c:ptCount val=\"{}\"/>{}</c:strCache></c:strRef></c:cat><c:val><c:numRef><c:numCache><c:ptCount val=\"{}\"/>{}</c:numCache></c:numRef></c:val></c:ser>",
            escape_xml(title),
            slices.len(),
            cat_pts,
            slices.len(),
            val_pts
        );
        let plot_tag = match doughnut_hole_pct {
            Some(hole) => format!(
                "<c:doughnutChart>{}<c:firstSliceAng val=\"0\"/><c:holeSize val=\"{}\"/></c:doughnutChart>",
                ser_body,
                hole.clamp(15, 85)
            ),
            None => format!(
                "<c:pieChart>{}<c:firstSliceAng val=\"0\"/></c:pieChart>",
                ser_body
            ),
        };
        let xml = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<c:chartSpace xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"><c:chart><c:title><c:tx><c:rich><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>{}</a:t></a:r></a:p></c:rich></c:tx><c:overlay val=\"0\"/></c:title><c:autoTitleDeleted val=\"0\"/><c:plotArea>{}</c:plotArea><c:legend><c:legendPos val=\"r\"/><c:overlay val=\"0\"/></c:legend></c:chart></c:chartSpace>",
            escape_xml(title),
            plot_tag
        );
        self.chart_xml(xml, width_twip, height_twip)
    }

    pub fn chart_scatter_with_linear_trendline(
        self,
        title: &str,
        series_name: &str,
        points: &[(f64, f64)],
        width_twip: i32,
        height_twip: i32,
    ) -> Self {
        let mut x_pts = String::new();
        let mut y_pts = String::new();
        for (i, &(xv, yv)) in points.iter().enumerate() {
            x_pts.push_str(&format!("<c:pt idx=\"{}\"><c:v>{}</c:v></c:pt>", i, xv));
            y_pts.push_str(&format!("<c:pt idx=\"{}\"><c:v>{}</c:v></c:pt>", i, yv));
        }
        let xml = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<c:chartSpace xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"><c:chart><c:title><c:tx><c:rich><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>{}</a:t></a:r></a:p></c:rich></c:tx><c:overlay val=\"0\"/></c:title><c:autoTitleDeleted val=\"0\"/><c:plotArea><c:scatterChart><c:scatterStyle val=\"lineMarker\"/><c:varyColors val=\"0\"/><c:ser><c:idx val=\"0\"/><c:order val=\"0\"/><c:tx><c:v>{}</c:v></c:tx><c:spPr><a:ln><a:noFill/></a:ln></c:spPr><c:marker><c:symbol val=\"circle\"/></c:marker><c:trendline><c:trendlineType val=\"linear\"/></c:trendline><c:xVal><c:numRef><c:numCache><c:ptCount val=\"{}\"/>{}</c:numCache></c:numRef></c:xVal><c:yVal><c:numRef><c:numCache><c:ptCount val=\"{}\"/>{}</c:numCache></c:numRef></c:yVal></c:ser><c:axId val=\"301\"/><c:axId val=\"302\"/></c:scatterChart><c:valAx><c:axId val=\"301\"/><c:scaling><c:orientation val=\"minMax\"/></c:scaling><c:delete val=\"0\"/><c:axPos val=\"b\"/><c:majorGridlines/><c:crossAx val=\"302\"/></c:valAx><c:valAx><c:axId val=\"302\"/><c:scaling><c:orientation val=\"minMax\"/></c:scaling><c:delete val=\"0\"/><c:axPos val=\"l\"/><c:majorGridlines/><c:crossAx val=\"301\"/></c:valAx></c:plotArea><c:legend><c:legendPos val=\"b\"/><c:overlay val=\"0\"/></c:legend></c:chart></c:chartSpace>",
            escape_xml(title),
            escape_xml(series_name),
            points.len(),
            x_pts,
            points.len(),
            y_pts
        );
        self.chart_xml(xml, width_twip, height_twip)
    }

    pub fn smartart_process(
        mut self,
        step_labels: &[&str],
        width_twip: i32,
        height_twip: i32,
    ) -> Self {
        let idx = self.smartart_parts.len() + 1;
        let dm_rid = format!("rIdDiagData{}", idx);
        let drw_rid = format!("rIdDiagDraw{}", idx);
        let dm_target = format!("diagrams/data{}.xml", idx);
        let drw_target = format!("diagrams/drawing{}.xml", idx);

        let n = step_labels.len().max(1);
        let cx_emu = (width_twip.max(1800) as i64) * 635;
        let cy_emu = (height_twip.max(720) as i64) * 635;

        let mut pt_xml = String::from(
            "<dgm:pt modelId=\"{00000000-0000-0000-0000-000000000000}\" type=\"doc\"/>",
        );
        for (i, &lbl) in step_labels.iter().enumerate() {
            pt_xml.push_str(&format!(
                "<dgm:pt modelId=\"{{00000000-0000-0000-0000-{:012}}}\" type=\"node\"><dgm:t><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>{}</a:t></a:r></a:p></dgm:t></dgm:pt>",
                i + 1,
                escape_xml(lbl)
            ));
        }
        let data_xml = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<dgm:dataModel xmlns:dgm=\"http://schemas.openxmlformats.org/drawingml/2006/diagram\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:dsp=\"http://schemas.microsoft.com/office/drawing/2008/diagram\"><dgm:ptLst>{}</dgm:ptLst><dgm:cxnLst/><dgm:bg/><dgm:whole/><dgm:extLst><a:ext uri=\"http://schemas.microsoft.com/office/drawing/2008/diagram\"><dsp:dataModelExt relId=\"{}\" minVer=\"http://schemas.openxmlformats.org/drawingml/2006/diagram\"/></a:ext></dgm:extLst></dgm:dataModel>",
            pt_xml, drw_rid
        );

        let arrow_slots = n.saturating_sub(1) as i64;
        let arrow_w_emu = if arrow_slots > 0 {
            (cx_emu / ((n as i64) * 5)).clamp(90_000, 260_000)
        } else {
            0
        };
        let gap_emu = if arrow_slots > 0 { 45_000i64 } else { 0 };
        let box_w_emu = ((cx_emu - arrow_slots * (arrow_w_emu + gap_emu * 2) - 50_000)
            / (n as i64))
            .max(240_000);
        let box_h_emu = ((cy_emu * 72) / 100).max(240_000);
        let box_y_emu = (cy_emu - box_h_emu) / 2;
        let palette = ["2F5597", "2E75B6", "548235", "C55A11", "BF9000", "70AD47"];

        let mut sp_xml = String::new();
        let mut cur_x_emu = 25_000i64;
        for (i, &lbl) in step_labels.iter().enumerate() {
            let col = palette[i % palette.len()];
            let sid = 700 + i * 2 + 1;
            sp_xml.push_str(&format!(
                "<dsp:sp modelId=\"{{00000000-0000-0000-0000-{:012}}}\"><dsp:nvSpPr><dsp:cNvPr id=\"{}\" name=\"SmartArtNode{}\"/><dsp:cNvSpPr/></dsp:nvSpPr><dsp:spPr><a:xfrm><a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{}\" cy=\"{}\"/></a:xfrm><a:prstGeom prst=\"roundRect\"><a:avLst><a:gd name=\"adj\" fmla=\"val 14000\"/></a:avLst></a:prstGeom><a:solidFill><a:srgbClr val=\"{}\"/></a:solidFill><a:ln><a:noFill/></a:ln></dsp:spPr><dsp:txBody><a:bodyPr lIns=\"45720\" tIns=\"38100\" rIns=\"45720\" bIns=\"38100\" anchor=\"ctr\"/><a:lstStyle/><a:p><a:pPr algn=\"ctr\"/><a:r><a:rPr sz=\"1050\" b=\"1\"><a:solidFill><a:srgbClr val=\"FFFFFF\"/></a:solidFill></a:rPr><a:t>{}</a:t></a:r></a:p></dsp:txBody><dsp:txXfrm><a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{}\" cy=\"{}\"/></dsp:txXfrm></dsp:sp>",
                i + 1,
                sid,
                i + 1,
                cur_x_emu,
                box_y_emu,
                box_w_emu,
                box_h_emu,
                col,
                escape_xml(lbl),
                cur_x_emu,
                box_y_emu,
                box_w_emu,
                box_h_emu
            ));
            cur_x_emu += box_w_emu;
            if i + 1 < n {
                cur_x_emu += gap_emu;
                let ah = (box_h_emu * 38) / 100;
                let ay = box_y_emu + (box_h_emu - ah) / 2;
                sp_xml.push_str(&format!(
                    "<dsp:sp modelId=\"{{00000000-0000-0000-0001-{:012}}}\"><dsp:nvSpPr><dsp:cNvPr id=\"{}\" name=\"SmartArtArrow{}\"/><dsp:cNvSpPr/></dsp:nvSpPr><dsp:spPr><a:xfrm><a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{}\" cy=\"{}\"/></a:xfrm><a:prstGeom prst=\"rightArrow\"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val=\"9DC3E6\"/></a:solidFill><a:ln><a:noFill/></a:ln></dsp:spPr></dsp:sp>",
                    i + 1,
                    sid + 1,
                    i + 1,
                    cur_x_emu,
                    ay,
                    arrow_w_emu,
                    ah
                ));
                cur_x_emu += arrow_w_emu + gap_emu;
            }
        }
        let drawing_xml = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<dsp:drawing xmlns:dsp=\"http://schemas.microsoft.com/office/drawing/2008/diagram\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"><dsp:spTree><dsp:nvGrpSpPr><dsp:cNvPr id=\"0\" name=\"\"/><dsp:cNvGrpSpPr/></dsp:nvGrpSpPr><dsp:grpSpPr/>{}</dsp:spTree></dsp:drawing>",
            sp_xml
        );

        self.smartart_parts.push((
            dm_rid.clone(),
            dm_target,
            data_xml.into_bytes(),
            drw_rid,
            drw_target,
            drawing_xml.into_bytes(),
        ));

        self.body_xml_fragments.push(format!(
            "<w:p><w:pPr><w:jc w:val=\"center\"/><w:spacing w:before=\"100\" w:after=\"140\"/></w:pPr><w:r><w:drawing><wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\"><wp:extent cx=\"{}\" cy=\"{}\"/><wp:docPr id=\"{}\" name=\"SmartArt {}\"/><wp:cNvGraphicFramePr/><a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/diagram\"><dgm:relIds xmlns:dgm=\"http://schemas.openxmlformats.org/drawingml/2006/diagram\" r:dm=\"{}\" r:lo=\"rIdDiagLayout{}\" r:qs=\"rIdDiagStyle{}\" r:cs=\"rIdDiagColor{}\"/></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>",
            cx_emu,
            cy_emu,
            600 + idx,
            idx,
            dm_rid,
            idx,
            idx,
            idx
        ));
        self
    }

    pub fn paragraph_with_pageref(
        mut self,
        prefix: &str,
        bookmark_target: &str,
        suffix: &str,
    ) -> Self {
        self.has_dynamic_body_fields = true;
        self.body_xml_fragments.push(format!(
            "<w:p><w:pPr><w:spacing w:after=\"150\" w:line=\"276\" w:lineRule=\"auto\"/></w:pPr><w:r><w:rPr><w:sz w:val=\"21\"/></w:rPr><w:t xml:space=\"preserve\">{}</w:t></w:r><w:fldSimple w:instr=\"PAGEREF {}\"><w:r><w:rPr><w:b/><w:color w:val=\"0563C1\"/><w:sz w:val=\"21\"/></w:rPr><w:t>1</w:t></w:r></w:fldSimple><w:r><w:rPr><w:sz w:val=\"21\"/></w:rPr><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>",
            escape_xml(prefix),
            escape_xml(bookmark_target),
            escape_xml(suffix)
        ));
        self
    }

    pub fn paragraph_with_redline(
        mut self,
        prefix: &str,
        deleted: &str,
        inserted: &str,
        suffix: &str,
        author: &str,
    ) -> Self {
        self.body_xml_fragments.push(format!(
            "<w:p><w:pPr><w:spacing w:after=\"150\" w:line=\"276\" w:lineRule=\"auto\"/></w:pPr><w:r><w:rPr><w:sz w:val=\"21\"/></w:rPr><w:t xml:space=\"preserve\">{}</w:t></w:r><w:del w:id=\"10\" w:author=\"{}\" w:date=\"2026-12-22T13:00:00Z\"><w:r><w:rPr><w:sz w:val=\"21\"/></w:rPr><w:delText>{}</w:delText></w:r></w:del><w:ins w:id=\"11\" w:author=\"{}\" w:date=\"2026-12-22T13:00:00Z\"><w:r><w:rPr><w:sz w:val=\"21\"/></w:rPr><w:t xml:space=\"preserve\">{}</w:t></w:r></w:ins><w:r><w:rPr><w:sz w:val=\"21\"/></w:rPr><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>",
            escape_xml(prefix),
            escape_xml(author),
            escape_xml(deleted),
            escape_xml(author),
            escape_xml(inserted),
            escape_xml(suffix)
        ));
        self
    }

    pub fn paragraph_with_footnote(
        mut self,
        body_text: &str,
        footnote_id: i32,
        footnote_text: &str,
    ) -> Self {
        self.footnotes
            .push((footnote_id, footnote_text.to_string()));
        self.body_xml_fragments.push(format!(
            "<w:p><w:pPr><w:spacing w:after=\"150\" w:line=\"276\" w:lineRule=\"auto\"/></w:pPr><w:r><w:rPr><w:sz w:val=\"21\"/></w:rPr><w:t>{}</w:t></w:r><w:r><w:rPr><w:vertAlign w:val=\"superscript\"/><w:sz w:val=\"21\"/></w:rPr><w:footnoteReference w:id=\"{}\"/></w:r></w:p>",
            escape_xml(body_text),
            footnote_id
        ));
        self
    }

    pub fn add_comment(mut self, id: &str, author: &str, text: &str) -> Self {
        self.comments
            .push((id.to_string(), author.to_string(), text.to_string()));
        self
    }

    pub fn table(mut self, col_widths_twip: &[i32], headers: &[&str], rows: &[Vec<&str>]) -> Self {
        let mut s = String::from(
            "<w:tbl><w:tblPr><w:tblW w:w=\"0\" w:type=\"auto\"/><w:tblBorders><w:top w:val=\"single\" w:sz=\"6\" w:space=\"0\" w:color=\"333333\"/><w:left w:val=\"single\" w:sz=\"6\" w:space=\"0\" w:color=\"333333\"/><w:bottom w:val=\"single\" w:sz=\"6\" w:space=\"0\" w:color=\"333333\"/><w:right w:val=\"single\" w:sz=\"6\" w:space=\"0\" w:color=\"333333\"/><w:insideH w:val=\"single\" w:sz=\"6\" w:space=\"0\" w:color=\"333333\"/><w:insideV w:val=\"single\" w:sz=\"6\" w:space=\"0\" w:color=\"333333\"/></w:tblBorders><w:tblCellMar><w:top w:w=\"72\" w:type=\"dxa\"/><w:left w:w=\"108\" w:type=\"dxa\"/><w:bottom w:w=\"72\" w:type=\"dxa\"/><w:right w:w=\"108\" w:type=\"dxa\"/></w:tblCellMar></w:tblPr><w:tblGrid>",
        );
        for &w in col_widths_twip {
            s.push_str(&format!("<w:gridCol w:w=\"{}\"/>", w));
        }
        s.push_str("</w:tblGrid>");

        if !headers.is_empty() {
            s.push_str("<w:tr><w:trPr><w:tblHeader/><w:cantSplit/></w:trPr>");
            for (i, h) in headers.iter().enumerate() {
                let cw = col_widths_twip.get(i).copied().unwrap_or(2400);
                s.push_str(&format!(
                    "<w:tc><w:tcPr><w:tcW w:w=\"{}\" w:type=\"dxa\"/><w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"D9E2F3\"/></w:tcPr><w:p><w:r><w:rPr><w:b/><w:sz w:val=\"19\"/></w:rPr><w:t>{}</w:t></w:r></w:p></w:tc>",
                    cw,
                    escape_xml(h)
                ));
            }
            s.push_str("</w:tr>");
        }

        for row in rows {
            s.push_str("<w:tr><w:trPr><w:cantSplit/></w:trPr>");
            for (i, cell_txt) in row.iter().enumerate() {
                let cw = col_widths_twip.get(i).copied().unwrap_or(2400);
                s.push_str(&format!(
                    "<w:tc><w:tcPr><w:tcW w:w=\"{}\" w:type=\"dxa\"/></w:tcPr><w:p><w:r><w:rPr><w:sz w:val=\"19\"/></w:rPr><w:t>{}</w:t></w:r></w:p></w:tc>",
                    cw,
                    escape_xml(cell_txt)
                ));
            }
            s.push_str("</w:tr>");
        }
        s.push_str("</w:tbl>");
        self.body_xml_fragments.push(s);
        self
    }

    /// Table supporting vertical cell merging (`vMerge`: `Some(true)` = `restart`, `Some(false)` = `continue`).
    pub fn table_with_vmerge(
        mut self,
        col_widths_twip: &[i32],
        headers: &[&str],
        rows: &[Vec<(&str, Option<bool>)>],
    ) -> Self {
        let mut s = String::from(
            "<w:tbl><w:tblPr><w:tblW w:w=\"0\" w:type=\"auto\"/><w:tblBorders><w:top w:val=\"single\" w:sz=\"6\" w:space=\"0\" w:color=\"333333\"/><w:left w:val=\"single\" w:sz=\"6\" w:space=\"0\" w:color=\"333333\"/><w:bottom w:val=\"single\" w:sz=\"6\" w:space=\"0\" w:color=\"333333\"/><w:right w:val=\"single\" w:sz=\"6\" w:space=\"0\" w:color=\"333333\"/><w:insideH w:val=\"single\" w:sz=\"6\" w:space=\"0\" w:color=\"333333\"/><w:insideV w:val=\"single\" w:sz=\"6\" w:space=\"0\" w:color=\"333333\"/></w:tblBorders><w:tblCellMar><w:top w:w=\"72\" w:type=\"dxa\"/><w:left w:w=\"108\" w:type=\"dxa\"/><w:bottom w:w=\"72\" w:type=\"dxa\"/><w:right w:w=\"108\" w:type=\"dxa\"/></w:tblCellMar></w:tblPr><w:tblGrid>",
        );
        for &w in col_widths_twip {
            s.push_str(&format!("<w:gridCol w:w=\"{}\"/>", w));
        }
        s.push_str("</w:tblGrid>");

        if !headers.is_empty() {
            s.push_str("<w:tr><w:trPr><w:tblHeader/><w:cantSplit/></w:trPr>");
            for (i, h) in headers.iter().enumerate() {
                let cw = col_widths_twip.get(i).copied().unwrap_or(2400);
                s.push_str(&format!(
                    "<w:tc><w:tcPr><w:tcW w:w=\"{}\" w:type=\"dxa\"/><w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"D9E2F3\"/></w:tcPr><w:p><w:r><w:rPr><w:b/><w:sz w:val=\"19\"/></w:rPr><w:t>{}</w:t></w:r></w:p></w:tc>",
                    cw,
                    escape_xml(h)
                ));
            }
            s.push_str("</w:tr>");
        }

        for row in rows {
            s.push_str("<w:tr><w:trPr><w:cantSplit/></w:trPr>");
            for (i, &(cell_txt, vm)) in row.iter().enumerate() {
                let cw = col_widths_twip.get(i).copied().unwrap_or(2400);
                let vm_xml = match vm {
                    Some(true) => "<w:vMerge w:val=\"restart\"/><w:vAlign w:val=\"center\"/><w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"F1F5F9\"/>",
                    Some(false) => "<w:vMerge/>",
                    None => "",
                };
                s.push_str(&format!(
                    "<w:tc><w:tcPr><w:tcW w:w=\"{}\" w:type=\"dxa\"/>{}</w:tcPr><w:p><w:r><w:rPr><w:sz w:val=\"19\"/></w:rPr><w:t>{}</w:t></w:r></w:p></w:tc>",
                    cw,
                    vm_xml,
                    escape_xml(cell_txt)
                ));
            }
            s.push_str("</w:tr>");
        }
        s.push_str("</w:tbl>");
        self.body_xml_fragments.push(s);
        self
    }

    pub fn build(self) -> Result<Docx, DocxDiagnostic> {
        let mut ct = ContentTypesManifest::default();
        ct.defaults.insert(
            "rels".to_string(),
            "application/vnd.openxmlformats-package.relationships+xml".to_string(),
        );
        ct.defaults
            .insert("xml".to_string(), "application/xml".to_string());
        ct.defaults
            .insert("png".to_string(), "image/png".to_string());
        ct.defaults
            .insert("jpeg".to_string(), "image/jpeg".to_string());
        ct.defaults
            .insert("jpg".to_string(), "image/jpeg".to_string());
        ct.register_override(
            "word/document.xml",
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml",
        );
        ct.register_override(
            "word/styles.xml",
            "application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml",
        );
        ct.register_override(
            "word/settings.xml",
            "application/vnd.openxmlformats-officedocument.wordprocessingml.settings+xml",
        );

        let mut pkg = OpcPackage {
            entries: BTreeMap::new(),
            rels: BTreeMap::new(),
            content_types: None,
        };

        let root_rels = b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/></Relationships>";
        pkg.update_part("_rels/.rels", root_rels.to_vec())?;

        let mut doc_rels_xml = String::from(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rIdStyles\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/><Relationship Id=\"rIdSettings\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/settings\" Target=\"settings.xml\"/>",
        );
        let mut sect_refs = String::new();

        if self.enable_korean_legal_numbering {
            doc_rels_xml.push_str("<Relationship Id=\"rIdNumbering\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/numbering\" Target=\"numbering.xml\"/>");
            ct.register_override(
                "word/numbering.xml",
                "application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml",
            );
            let num_xml = b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:numbering xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:abstractNum w:abstractNumId=\"1\"><w:lvl w:ilvl=\"0\"><w:start w:val=\"1\"/><w:numFmt w:val=\"decimal\"/><w:lvlText w:val=\"%1.\"/><w:pPr><w:ind w:left=\"480\" w:hanging=\"360\"/></w:pPr><w:rPr><w:color w:val=\"1F4E79\"/></w:rPr></w:lvl><w:lvl w:ilvl=\"1\"><w:start w:val=\"1\"/><w:numFmt w:val=\"ganada\"/><w:lvlText w:val=\"%2.\"/><w:pPr><w:ind w:left=\"840\" w:hanging=\"360\"/></w:pPr></w:lvl><w:lvl w:ilvl=\"2\"><w:start w:val=\"1\"/><w:numFmt w:val=\"decimal\"/><w:lvlText w:val=\"(%3)\"/><w:pPr><w:ind w:left=\"1200\" w:hanging=\"360\"/></w:pPr></w:lvl></w:abstractNum><w:abstractNum w:abstractNumId=\"2\"><w:lvl w:ilvl=\"0\"><w:start w:val=\"1\"/><w:numFmt w:val=\"bullet\"/><w:lvlText w:val=\"&#x2022;\"/><w:pPr><w:ind w:left=\"480\" w:hanging=\"280\"/></w:pPr></w:lvl></w:abstractNum><w:num w:numId=\"1\"><w:abstractNumId w:val=\"1\"/></w:num><w:num w:numId=\"2\"><w:abstractNumId w:val=\"2\"/></w:num></w:numbering>";
            pkg.update_part("word/numbering.xml", num_xml.to_vec())?;
        }

        for (rid, rel_target, _mime, img_bytes) in &self.media_parts {
            doc_rels_xml.push_str(&format!(
                "<Relationship Id=\"{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/image\" Target=\"{}\"/>",
                rid, rel_target
            ));
            pkg.update_part(&format!("word/{}", rel_target), img_bytes.clone())?;
        }

        for (rid, rel_target, chart_bytes) in &self.chart_parts {
            doc_rels_xml.push_str(&format!(
                "<Relationship Id=\"{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart\" Target=\"{}\"/>",
                rid, rel_target
            ));
            let part_path = format!("word/{}", rel_target);
            ct.register_override(
                &part_path,
                "application/vnd.openxmlformats-officedocument.drawingml.chart+xml",
            );
            pkg.update_part(&part_path, chart_bytes.clone())?;
        }

        for (sa_i, (dm_rid, dm_target, dm_bytes, drw_rid, drw_target, drw_bytes)) in
            self.smartart_parts.iter().enumerate()
        {
            let idx = sa_i + 1;
            let lo_target = format!("diagrams/layout{}.xml", idx);
            let qs_target = format!("diagrams/quickStyle{}.xml", idx);
            let cs_target = format!("diagrams/colors{}.xml", idx);
            doc_rels_xml.push_str(&format!(
                "<Relationship Id=\"{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/diagramData\" Target=\"{}\"/>",
                dm_rid, dm_target
            ));
            doc_rels_xml.push_str(&format!(
                "<Relationship Id=\"{}\" Type=\"http://schemas.microsoft.com/office/2007/relationships/diagramDrawing\" Target=\"{}\"/>",
                drw_rid, drw_target
            ));
            doc_rels_xml.push_str(&format!(
                "<Relationship Id=\"rIdDiagLayout{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/diagramLayout\" Target=\"{}\"/>",
                idx, lo_target
            ));
            doc_rels_xml.push_str(&format!(
                "<Relationship Id=\"rIdDiagStyle{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/diagramQuickStyle\" Target=\"{}\"/>",
                idx, qs_target
            ));
            doc_rels_xml.push_str(&format!(
                "<Relationship Id=\"rIdDiagColor{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/diagramColors\" Target=\"{}\"/>",
                idx, cs_target
            ));
            let dm_path = format!("word/{}", dm_target);
            let drw_path = format!("word/{}", drw_target);
            let lo_path = format!("word/{}", lo_target);
            let qs_path = format!("word/{}", qs_target);
            let cs_path = format!("word/{}", cs_target);
            ct.register_override(
                &dm_path,
                "application/vnd.openxmlformats-officedocument.drawingml.diagramData+xml",
            );
            ct.register_override(
                &drw_path,
                "application/vnd.ms-office.drawingml.diagramDrawing+xml",
            );
            ct.register_override(
                &lo_path,
                "application/vnd.openxmlformats-officedocument.drawingml.diagramLayout+xml",
            );
            ct.register_override(
                &qs_path,
                "application/vnd.openxmlformats-officedocument.drawingml.diagramStyle+xml",
            );
            ct.register_override(
                &cs_path,
                "application/vnd.openxmlformats-officedocument.drawingml.diagramColors+xml",
            );
            pkg.update_part(&dm_path, dm_bytes.clone())?;
            pkg.update_part(&drw_path, drw_bytes.clone())?;
            pkg.update_part(
                &lo_path,
                b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><dgm:layoutDef xmlns:dgm=\"http://schemas.openxmlformats.org/drawingml/2006/diagram\" uniqueId=\"urn:microsoft.com/office/officeart/2005/8/layout/process1\"><dgm:layoutNode name=\"diagram\"/></dgm:layoutDef>".to_vec(),
            )?;
            pkg.update_part(
                &qs_path,
                b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><dgm:styleDef xmlns:dgm=\"http://schemas.openxmlformats.org/drawingml/2006/diagram\" uniqueId=\"urn:microsoft.com/office/officeart/2005/8/quickstyle/simple1\"><dgm:styleLbl name=\"node0\"/></dgm:styleDef>".to_vec(),
            )?;
            pkg.update_part(
                &cs_path,
                b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><dgm:colorsDef xmlns:dgm=\"http://schemas.openxmlformats.org/drawingml/2006/diagram\" uniqueId=\"urn:microsoft.com/office/officeart/2005/8/colors/accent1_2\"><dgm:styleClrLst name=\"node0\"/></dgm:colorsDef>".to_vec(),
            )?;
        }

        if let Some(ht) = &self.header_text {
            doc_rels_xml.push_str("<Relationship Id=\"rIdHeader1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/header\" Target=\"header1.xml\"/>");
            sect_refs.push_str("<w:headerReference w:type=\"default\" r:id=\"rIdHeader1\"/>");
            ct.register_override(
                "word/header1.xml",
                "application/vnd.openxmlformats-officedocument.wordprocessingml.header+xml",
            );
            let h_xml = format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:hdr xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:p><w:pPr><w:jc w:val=\"right\"/></w:pPr><w:r><w:rPr><w:color w:val=\"666666\"/><w:sz w:val=\"18\"/></w:rPr><w:t>{}</w:t></w:r></w:p></w:hdr>",
                escape_xml(ht)
            );
            pkg.update_part("word/header1.xml", h_xml.into_bytes())?;
        }

        if let Some(f_body) = &self.footer_xml {
            doc_rels_xml.push_str("<Relationship Id=\"rIdFooter1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/footer\" Target=\"footer1.xml\"/>");
            sect_refs.push_str("<w:footerReference w:type=\"default\" r:id=\"rIdFooter1\"/>");
            ct.register_override(
                "word/footer1.xml",
                "application/vnd.openxmlformats-officedocument.wordprocessingml.footer+xml",
            );
            let f_xml = format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:ftr xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\">{}</w:ftr>",
                f_body
            );
            pkg.update_part("word/footer1.xml", f_xml.into_bytes())?;
        }

        if !self.footnotes.is_empty() {
            doc_rels_xml.push_str("<Relationship Id=\"rIdFootnotes\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/footnotes\" Target=\"footnotes.xml\"/>");
            ct.register_override(
                "word/footnotes.xml",
                "application/vnd.openxmlformats-officedocument.wordprocessingml.footnotes+xml",
            );
            let mut fn_xml = String::from(
                "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:footnotes xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:footnote w:type=\"separator\" w:id=\"-1\"><w:p><w:r><w:separator/></w:r></w:p></w:footnote>",
            );
            for (fid, ftxt) in &self.footnotes {
                fn_xml.push_str(&format!(
                    "<w:footnote w:id=\"{}\"><w:p><w:r><w:rPr><w:color w:val=\"444444\"/><w:sz w:val=\"18\"/></w:rPr><w:t>[{}] {}</w:t></w:r></w:p></w:footnote>",
                    fid,
                    fid,
                    escape_xml(ftxt)
                ));
            }
            fn_xml.push_str("</w:footnotes>");
            pkg.update_part("word/footnotes.xml", fn_xml.into_bytes())?;
        }

        if !self.comments.is_empty() {
            doc_rels_xml.push_str("<Relationship Id=\"rIdComments\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments\" Target=\"comments.xml\"/>");
            ct.register_override(
                "word/comments.xml",
                "application/vnd.openxmlformats-officedocument.wordprocessingml.comments+xml",
            );
            let mut cm_xml = String::from(
                "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:comments xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\">",
            );
            for (cid, cauthor, ctxt) in &self.comments {
                cm_xml.push_str(&format!(
                    "<w:comment w:id=\"{}\" w:author=\"{}\" w:date=\"2026-12-22T13:00:00Z\"><w:p><w:r><w:t>{}</w:t></w:r></w:p></w:comment>",
                    escape_xml(cid),
                    escape_xml(cauthor),
                    escape_xml(ctxt)
                ));
            }
            cm_xml.push_str("</w:comments>");
            pkg.update_part("word/comments.xml", cm_xml.into_bytes())?;
        }

        doc_rels_xml.push_str("</Relationships>");
        pkg.update_part("word/_rels/document.xml.rels", doc_rels_xml.into_bytes())?;

        let styles_xml = b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:styles xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii=\"Carlito\" w:hAnsi=\"Carlito\" w:eastAsia=\"Noto Sans CJK KR\" w:cs=\"Carlito\"/><w:sz w:val=\"21\"/></w:rPr></w:rPrDefault></w:docDefaults><w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/></w:style><w:style w:type=\"paragraph\" w:styleId=\"Heading1\"><w:name w:val=\"heading 1\"/><w:pPr><w:keepNext/><w:outlineLvl w:val=\"0\"/></w:pPr><w:rPr><w:b/><w:color w:val=\"1F4E79\"/><w:sz w:val=\"32\"/></w:rPr></w:style><w:style w:type=\"paragraph\" w:styleId=\"Heading2\"><w:name w:val=\"heading 2\"/><w:pPr><w:keepNext/><w:outlineLvl w:val=\"1\"/></w:pPr><w:rPr><w:b/><w:color w:val=\"2F5597\"/><w:sz w:val=\"26\"/></w:rPr></w:style></w:styles>";
        pkg.update_part("word/styles.xml", styles_xml.to_vec())?;

        let settings_xml = b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:settings xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:defaultTabStop w:val=\"720\"/><w:compat><w:compatSetting w:name=\"compatibilityMode\" w:uri=\"http://schemas.microsoft.com/office/word\" w:val=\"15\"/></w:compat></w:settings>";
        pkg.update_part("word/settings.xml", settings_xml.to_vec())?;

        let cols_xml = match self.final_cols {
            Some((n, sp, sep)) => format!(
                "<w:cols w:num=\"{}\" w:space=\"{}\" w:sep=\"{}\"/>",
                n,
                sp,
                if sep { "1" } else { "0" }
            ),
            None => String::new(),
        };
        let cont_type = "";

        let mut doc_xml = String::from(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" xmlns:m=\"http://schemas.openxmlformats.org/officeDocument/2006/math\" xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:wps=\"http://schemas.microsoft.com/office/word/2010/wordprocessingShape\" xmlns:wpg=\"http://schemas.microsoft.com/office/word/2010/wordprocessingGroup\" xmlns:wpc=\"http://schemas.microsoft.com/office/word/2010/wordprocessingCanvas\"><w:body>",
        );
        let sect1_xml = format!(
            "<w:p><w:pPr><w:sectPr>{}<w:pgSz w:w=\"11906\" w:h=\"16838\"/><w:pgMar w:top=\"1440\" w:right=\"1440\" w:bottom=\"1440\" w:left=\"1440\" w:header=\"720\" w:footer=\"720\"/><w:cols w:num=\"1\" w:space=\"720\"/></w:sectPr></w:pPr></w:p>",
            sect_refs
        );
        for frag in &self.body_xml_fragments {
            if frag == "__SECT1_BREAK_PLACEHOLDER__" {
                doc_xml.push_str(&sect1_xml);
            } else {
                doc_xml.push_str(frag);
            }
        }
        doc_xml.push_str(&format!(
            "<w:sectPr>{}{}<w:pgSz w:w=\"11906\" w:h=\"16838\"/><w:pgMar w:top=\"1440\" w:right=\"1440\" w:bottom=\"1440\" w:left=\"1440\" w:header=\"720\" w:footer=\"720\"/>{}</w:sectPr></w:body></w:document>",
            sect_refs, cont_type, cols_xml
        ));
        pkg.update_part("word/document.xml", doc_xml.into_bytes())?;
        pkg.update_part("[Content_Types].xml", ct.serialize_xml())?;

        let zip_bytes = pkg.save()?;
        let mut docx = Docx::open_bytes(&zip_bytes)?;
        if self.has_dynamic_body_fields {
            let fonts = TrueTypeFontRegistry::load_system_word_compatible_defaults();
            docx.materialize_dynamic_fields(&fonts)?;
        }
        Ok(docx)
    }
}

fn collect_diagram_specs_in_blocks(blocks: &[Block], out: &mut Vec<(String, Twip, Twip)>) {
    for b in blocks {
        match b {
            Block::Paragraph(p) => {
                let mut inspect_run = |r: &Run| {
                    for it in &r.items {
                        if let RunItem::Opaque(el) = it {
                            if el.qname == "w:drawing" || el.qname == "mc:AlternateContent" {
                                if let Some(ds) = docx4_model::extract_drawing_spec(el) {
                                    if let Some(dm) = ds.diagram_data_rel_id {
                                        out.push((dm, ds.width_twip, ds.height_twip));
                                    }
                                }
                            }
                        }
                    }
                };
                for n in &p.inlines {
                    match n {
                        InlineNode::Run(r) => inspect_run(r),
                        InlineNode::Inserted { runs, .. }
                        | InlineNode::Deleted { runs, .. }
                        | InlineNode::MovedFrom { runs, .. }
                        | InlineNode::MovedTo { runs, .. } => {
                            for r in runs {
                                inspect_run(r);
                            }
                        }
                        _ => {}
                    }
                }
            }
            Block::Table(t) => {
                for row in &t.rows {
                    for cell in &row.cells {
                        collect_diagram_specs_in_blocks(&cell.blocks, out);
                    }
                }
            }
            Block::Opaque(_) => {}
        }
    }
}

fn detect_outline_lvl_for_toc(p: &Paragraph) -> Option<u8> {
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

fn materialize_fields_in_block(block: &mut Block, fctx: &mut FieldEvalContext) -> bool {
    match block {
        Block::Paragraph(p) => materialize_fields_in_paragraph(p, fctx),
        Block::Table(t) => {
            let mut changed = false;
            for r in &mut t.rows {
                for c in &mut r.cells {
                    for cb in &mut c.blocks {
                        if materialize_fields_in_block(cb, fctx) {
                            changed = true;
                        }
                    }
                }
            }
            changed
        }
        Block::Opaque(_) => false,
    }
}

fn materialize_fields_in_paragraph(p: &mut Paragraph, fctx: &mut FieldEvalContext) -> bool {
    let mut changed = false;
    for node in &mut p.inlines {
        if let InlineNode::Opaque(el) = node {
            if el.qname == "w:fldSimple" {
                let instr = el.attr("w:instr").unwrap_or("");
                let pf = ParsedField::parse(instr);
                if matches!(
                    pf.kind,
                    FieldKind::Toc { .. }
                        | FieldKind::PageRef { .. }
                        | FieldKind::Ref { .. }
                        | FieldKind::NumPages
                        | FieldKind::SectionPages
                        | FieldKind::Index { .. }
                        | FieldKind::Citation { .. }
                        | FieldKind::If { .. }
                ) {
                    let existing_runs = docx4_model::extract_child_runs_from_element(el);
                    let cached: String = existing_runs
                        .iter()
                        .flat_map(|r| r.items.iter())
                        .filter_map(|it| match it {
                            RunItem::Text(t) => Some(t.as_str()),
                            _ => None,
                        })
                        .collect();
                    let eval = fctx.evaluate(&pf, Some(&cached));
                    if !eval.is_empty() && eval != cached {
                        let template_rpr = el
                            .child_elements()
                            .find(|c| c.qname == "w:r")
                            .and_then(|r| r.child_elements().find(|rc| rc.qname == "w:rPr"))
                            .cloned();
                        let mut wr = docx4_xml::XmlElement::new("w:r");
                        if let Some(rpr) = template_rpr {
                            wr.children.push(docx4_xml::XmlNode::Element(rpr));
                        }
                        let parts: Vec<&str> = eval.split('\n').collect();
                        for (idx, line_str) in parts.iter().enumerate() {
                            if idx > 0 {
                                wr.children.push(docx4_xml::XmlNode::Element(
                                    docx4_xml::XmlElement::new("w:br"),
                                ));
                            }
                            let mut wt = docx4_xml::XmlElement::new("w:t");
                            wt.set_attr("xml:space", "preserve");
                            wt.children
                                .push(docx4_xml::XmlNode::Text((*line_str).to_string()));
                            wr.children.push(docx4_xml::XmlNode::Element(wt));
                        }
                        el.children = vec![docx4_xml::XmlNode::Element(wr)];
                        changed = true;
                    }
                }
            }
        }
    }
    changed
}

fn escape_xml(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
    out
}

impl Docx {
    pub fn container_kinds() -> &'static [&'static str] {
        crate::containers_and_crypto::supported_container_kinds()
    }

    pub fn open_any_container(raw: &[u8]) -> Result<Self, DocxDiagnostic> {
        Self::open_any_bytes(raw, None)
    }

    pub fn open_with_password(raw: &[u8], password: &str) -> Result<Self, DocxDiagnostic> {
        Self::open_encrypted_with_password(raw, password)
    }

    pub fn to_strict_ooxml_bytes(&mut self) -> Result<Vec<u8>, DocxDiagnostic> {
        self.save_strict_bytes()
    }

    pub fn diff_against(&self, other: &Self) -> DocumentDiffReport {
        diff_documents(&self.document, &other.document)
    }

    pub fn audit_accessibility(&self) -> AccessibilityReport {
        audit_document_accessibility(&self.document)
    }

    pub fn render_template(&mut self, ctx: &TemplateContext) -> TemplateRenderStats {
        render_document_template(&mut self.document, ctx)
    }

    pub fn build_cost_optimizer(&self, cost_model: CostModel) -> DocQueryOptimizer {
        DocQueryOptimizer::build(&self.document, cost_model)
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
            .header("docx4 Phase 2 Clean-Room Word Engine")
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
