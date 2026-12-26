// SPDX-License-Identifier: MIT OR Apache-2.0
//! Ergonomic DX-friendly builders, rich error spans, render options, and transactional edit session.

use std::fmt;

use docx4_layout::{DocumentLayoutResult, LayoutEngine, MarkupViewMode, TrueTypeFontRegistry};
use docx4_model::{
    Block, CellVAlign, InlineNode, Justification, Paragraph, ParagraphProps, Run, RunItem,
    RunProps, Table, TableCell, TableRow,
};
use docx4_render::{render_pages_parallel, RgbaPixmap};
use docx4_units::Twip;
use docx4_xml::{XmlElement, XmlNode};

use crate::{Docx, DocxDiagnostic, PdfExportOptions};

/// Contextual source location span inside an OPC/XML package for actionable diagnostics.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct DocxErrorSpan {
    pub part: String,
    pub byte_offset: Option<usize>,
    pub element_path: Option<String>,
}

impl DocxErrorSpan {
    /// Creates a new diagnostic span targeting the given OPC part path.
    pub fn new(part: impl Into<String>) -> Self {
        Self {
            part: part.into(),
            byte_offset: None,
            element_path: None,
        }
    }
}

/// Rich structured error carrying machine code, optional OPC/XML location span, message, and fix hint.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct DocxError {
    pub code: &'static str,
    pub span: Option<DocxErrorSpan>,
    pub message: String,
    pub hint: &'static str,
}

impl DocxError {
    pub fn new(code: &'static str, message: impl Into<String>, hint: &'static str) -> Self {
        Self {
            code,
            span: None,
            message: message.into(),
            hint,
        }
    }

    pub fn with_span(
        mut self,
        part: impl Into<String>,
        byte_offset: Option<usize>,
        element_path: Option<String>,
    ) -> Self {
        self.span = Some(DocxErrorSpan {
            part: part.into(),
            byte_offset,
            element_path,
        });
        self
    }
}

impl fmt::Display for DocxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.span {
            Some(sp) => {
                write!(f, "[{}] {}", self.code, sp.part)?;
                if let Some(off) = sp.byte_offset {
                    write!(f, "@{}", off)?;
                }
                if let Some(el) = &sp.element_path {
                    write!(f, " <{}>", el)?;
                }
                write!(f, ": {} (hint: {})", self.message, self.hint)
            }
            None => write!(f, "[{}]: {} (hint: {})", self.code, self.message, self.hint),
        }
    }
}

impl std::error::Error for DocxError {}

impl From<DocxDiagnostic> for DocxError {
    fn from(d: DocxDiagnostic) -> Self {
        let span = d.part.map(|p| DocxErrorSpan {
            part: p,
            byte_offset: None,
            element_path: None,
        });
        Self {
            code: d.code,
            span,
            message: d.message,
            hint: d.hint,
        }
    }
}

/// Ergonomic rendering configuration unifying DPI, threads, markup mode, and page range.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct RenderOptions {
    pub dpi: u32,
    pub threads: usize,
    pub markup_mode: MarkupViewMode,
    pub first_page: usize,
    pub max_pages: Option<usize>,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self {
            dpi: 150,
            threads: 4,
            markup_mode: MarkupViewMode::AllMarkup,
            first_page: 0,
            max_pages: None,
        }
    }
}

impl RenderOptions {
    pub fn dpi(mut self, dpi: u32) -> Self {
        self.dpi = dpi.clamp(36, 600);
        self
    }

    pub fn threads(mut self, threads: usize) -> Self {
        self.threads = threads.max(1);
        self
    }

    pub fn markup_mode(mut self, mode: MarkupViewMode) -> Self {
        self.markup_mode = mode;
        self
    }

    pub fn page_range(mut self, first_page: usize, max_pages: usize) -> Self {
        self.first_page = first_page;
        self.max_pages = Some(max_pages);
        self
    }
}

/// Fluent builder for constructing typed `Paragraph` blocks without hand-authoring XML.
///
/// # Examples
///
/// ```
/// use docx4::ParagraphBuilder;
///
/// let para = ParagraphBuilder::new()
///     .style_id("Heading1")
///     .text("Executive Summary")
///     .build();
/// assert_eq!(para.plain_text(), "Executive Summary");
/// ```
#[derive(Debug, Clone, Default)]
pub struct ParagraphBuilder {
    para: Paragraph,
}

impl ParagraphBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn style_id(mut self, style: impl Into<String>) -> Self {
        self.para.props.present = true;
        self.para.props.style_id = Some(style.into());
        self
    }

    pub fn align(mut self, jc: Justification) -> Self {
        self.para.props.present = true;
        self.para.props.justification = Some(jc);
        self
    }

    pub fn spacing(mut self, before_twip: i32, after_twip: i32) -> Self {
        self.para.props.present = true;
        self.para.props.space_before = Some(Twip(before_twip));
        self.para.props.space_after = Some(Twip(after_twip));
        self
    }

    pub fn indent_left(mut self, left_twip: i32) -> Self {
        self.para.props.present = true;
        self.para.props.indent_left = Some(Twip(left_twip));
        self
    }

    pub fn keep_next(mut self, enabled: bool) -> Self {
        self.para.props.present = true;
        self.para.props.keep_next = Some(enabled);
        self
    }

    pub fn page_break_before(mut self, enabled: bool) -> Self {
        self.para.props.present = true;
        self.para.props.page_break_before = Some(enabled);
        self
    }

    pub fn text(mut self, s: impl Into<String>) -> Self {
        self.para.inlines.push(InlineNode::Run(Run {
            attrs: Vec::new(),
            props: RunProps::default(),
            items: vec![RunItem::Text(s.into())],
        }));
        self
    }

    pub fn styled_run(
        mut self,
        text: impl Into<String>,
        bold: bool,
        italic: bool,
        size_hps: Option<u32>,
        color_hex: Option<&str>,
    ) -> Self {
        let mut props = RunProps {
            present: true,
            ..RunProps::default()
        };
        if bold {
            props.bold = Some(true);
        }
        if italic {
            props.italic = Some(true);
        }
        if let Some(sz) = size_hps {
            props.size_hps = Some(docx4_units::HalfPt(sz.min(i32::MAX as u32) as i32));
        }
        if let Some(c) = color_hex {
            props.color_hex = Some(c.trim_start_matches('#').to_string());
        }
        self.para.inlines.push(InlineNode::Run(Run {
            attrs: Vec::new(),
            props,
            items: vec![RunItem::Text(text.into())],
        }));
        self
    }

    pub fn build(mut self) -> Paragraph {
        self.para.recompute_summary_mask();
        self.para
    }
}

/// Fluent builder for constructing typed `Table` blocks with explicit column widths and cell paragraphs.
#[derive(Debug, Clone, Default)]
pub struct TableBuilder {
    grid_cols: Vec<Twip>,
    rows: Vec<TableRow>,
    style_id: Option<String>,
}

impl TableBuilder {
    pub fn new(col_widths_twip: &[i32]) -> Self {
        Self {
            grid_cols: col_widths_twip.iter().map(|&w| Twip(w)).collect(),
            rows: Vec::new(),
            style_id: None,
        }
    }

    pub fn style_id(mut self, style: impl Into<String>) -> Self {
        self.style_id = Some(style.into());
        self
    }

    pub fn header_row(mut self, cells: &[&str]) -> Self {
        let row = self.make_row(cells, true, true);
        self.rows.push(row);
        self
    }

    pub fn row(mut self, cells: &[&str]) -> Self {
        let row = self.make_row(cells, false, false);
        self.rows.push(row);
        self
    }

    fn make_row(&self, cells: &[&str], is_header: bool, bold: bool) -> TableRow {
        let mut tc_vec = Vec::with_capacity(cells.len());
        for (idx, text) in cells.iter().enumerate() {
            let w = self.grid_cols.get(idx).copied().unwrap_or(Twip(2400));
            let para = if bold {
                ParagraphBuilder::new()
                    .styled_run(*text, true, false, None, None)
                    .build()
            } else {
                ParagraphBuilder::new().text(*text).build()
            };
            tc_vec.push(TableCell {
                attrs: Vec::new(),
                tc_pr: None,
                width_twip: Some(w),
                shading_fill_hex: None,
                grid_span: 1,
                v_merge: None,
                v_align: CellVAlign::Top,
                blocks: vec![Block::Paragraph(para)],
            });
        }
        TableRow {
            attrs: Vec::new(),
            tr_pr: None,
            is_header,
            cant_split: false,
            cells: tc_vec,
            child_slots: Vec::new(),
        }
    }

    pub fn build(self) -> Table {
        let tbl_pr = self.style_id.map(|st| {
            let mut pr = XmlElement::new("w:tblPr");
            let mut st_el = XmlElement::new("w:tblStyle");
            st_el.set_attr("w:val", &st);
            pr.children.push(XmlNode::Element(st_el));
            pr
        });
        let mut tbl = Table {
            tbl_pr,
            tbl_grid: self.grid_cols,
            tbl_grid_raw: None,
            rows: self.rows,
            extra_children: Vec::new(),
            child_slots: Vec::new(),
            summary_mask: docx4_units::BlockSummaryMask::default(),
            content_hash: 0,
        };
        tbl.recompute_summary_mask();
        tbl
    }
}

/// High-level transactional editing session with O(1) structural undo/redo snapshots and live relayout.
pub struct EditSession {
    docx: Docx,
    undo_stack: Vec<Vec<Block>>,
    redo_stack: Vec<Vec<Block>>,
    layout_engine: LayoutEngine,
}

impl EditSession {
    pub fn from_docx(docx: Docx) -> Self {
        Self {
            docx,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            layout_engine: LayoutEngine::default(),
        }
    }

    pub fn docx(&self) -> &Docx {
        &self.docx
    }

    pub fn docx_mut(&mut self) -> &mut Docx {
        &mut self.docx
    }

    pub fn into_docx(self) -> Docx {
        self.docx
    }

    fn checkpoint(&mut self) {
        self.undo_stack.push(self.docx.document.body.blocks.clone());
        self.redo_stack.clear();
    }

    pub fn append_paragraph(&mut self, para: Paragraph) -> usize {
        self.checkpoint();
        self.docx.document.body.blocks.push(Block::Paragraph(para));
        self.docx.document.body.blocks.len() - 1
    }

    pub fn insert_paragraph(&mut self, index: usize, para: Paragraph) -> usize {
        self.checkpoint();
        let pos = index.min(self.docx.document.body.blocks.len());
        self.docx
            .document
            .body
            .blocks
            .insert(pos, Block::Paragraph(para));
        pos
    }

    pub fn append_table(&mut self, table: Table) -> usize {
        self.checkpoint();
        self.docx.document.body.blocks.push(Block::Table(table));
        self.docx.document.body.blocks.len() - 1
    }

    pub fn remove_block(&mut self, index: usize) -> Option<Block> {
        if index >= self.docx.document.body.blocks.len() {
            return None;
        }
        self.checkpoint();
        Some(self.docx.document.body.blocks.remove(index))
    }

    pub fn replace_paragraph_text(
        &mut self,
        block_index: usize,
        new_text: &str,
    ) -> Result<(), DocxError> {
        if block_index >= self.docx.document.body.blocks.len() {
            return Err(DocxError::new(
                "E_EDIT_OUT_OF_RANGE",
                format!("block index {} out of range", block_index),
                "Inspect docx.document.body.blocks.len() before mutating.",
            ));
        }
        self.checkpoint();
        match &mut self.docx.document.body.blocks[block_index] {
            Block::Paragraph(p) => {
                p.inlines.clear();
                p.inlines.push(InlineNode::Run(Run {
                    attrs: Vec::new(),
                    props: RunProps::default(),
                    items: vec![RunItem::Text(new_text.to_string())],
                }));
                p.recompute_summary_mask();
                Ok(())
            }
            _ => Err(DocxError::new(
                "E_EDIT_NOT_PARAGRAPH",
                format!("block {} is not a paragraph", block_index),
                "Target a paragraph block or use table mutation methods.",
            )),
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        if let Some(prev) = self.undo_stack.pop() {
            let cur = std::mem::replace(&mut self.docx.document.body.blocks, prev);
            self.redo_stack.push(cur);
            true
        } else {
            false
        }
    }

    pub fn redo(&mut self) -> bool {
        if let Some(next) = self.redo_stack.pop() {
            let cur = std::mem::replace(&mut self.docx.document.body.blocks, next);
            self.undo_stack.push(cur);
            true
        } else {
            false
        }
    }

    pub fn relayout(
        &mut self,
        fonts: &TrueTypeFontRegistry,
        mode: MarkupViewMode,
    ) -> DocumentLayoutResult {
        let stories = self.docx.build_multi_story_context(mode);
        let inc = self.layout_engine.layout_document_incremental(
            &self.docx.document,
            &self.docx.styles,
            fonts,
            &stories,
        );
        DocumentLayoutResult {
            pages: inc.pages.iter().map(|p| (**p).clone()).collect(),
            page_y_fenwick: inc.page_y_fenwick,
            layout_passes_executed: inc.layout_passes_executed,
        }
    }

    pub fn render_pixmaps(
        &mut self,
        fonts: &TrueTypeFontRegistry,
        opts: RenderOptions,
    ) -> Vec<RgbaPixmap> {
        let laid = self.relayout(fonts, opts.markup_mode);
        let start = opts.first_page.min(laid.pages.len());
        let end = match opts.max_pages {
            Some(max_p) => (start + max_p).min(laid.pages.len()),
            None => laid.pages.len(),
        };
        render_pages_parallel(&laid.pages[start..end], opts.dpi, fonts, opts.threads)
    }

    pub fn export_pdf_bytes(
        &self,
        fonts: &TrueTypeFontRegistry,
        opts: &PdfExportOptions,
    ) -> Result<Vec<u8>, DocxError> {
        self.docx
            .export_pdf_bytes(fonts, opts)
            .map_err(DocxError::from)
    }

    pub fn save_bytes(&mut self) -> Result<Vec<u8>, DocxError> {
        self.docx.save_bytes().map_err(DocxError::from)
    }
}

/// Helper for building a minimal styled paragraph properties struct cleanly.
pub fn default_heading_props(style_id: &str) -> ParagraphProps {
    ParagraphProps {
        present: true,
        style_id: Some(style_id.to_string()),
        keep_next: Some(true),
        ..ParagraphProps::default()
    }
}
