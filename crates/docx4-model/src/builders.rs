// SPDX-License-Identifier: MIT OR Apache-2.0
//! Fluent, ergonomic document-construction DX builders (`RunBuilder`, `ParagraphBuilder`,
//! `TableBuilder`, `TableRowBuilder`, `TableCellBuilder`, `SectionBuilder`, `DocumentBuilder`)
//! that automatically maintain 64-bit `BlockSummaryMask`, `content_hash`, and valid OOXML XML.

use crate::{
    Block, Body, CellMarginsSpec, CellVAlign, ColumnLayoutSpec, FontSlots, HeaderFooterRef,
    HeaderFooterSlot, InlineNode, Justification, LineRule, ModelBorderEdge, Paragraph,
    ParagraphBorders, ParagraphProps, RevisionMeta, Run, RunItem, RunProps, SectPr,
    SectionBreakKind, SectionLineNumberSpec, SectionPageBorders, TabLeaderKind, TabStopKind,
    TabStopSpec, Table, TableCell, TableRow, UnderlineSpec, VMergeState, VertAlignRun,
    WordDocument,
};
use docx4_units::{HalfPt, Line240, ToggleBitset16, Twip};
use docx4_xml::{NamespaceRegistry, XmlElement, XmlNode};

/// Fluent builder for WordprocessingML `<w:r>` runs.
#[derive(Debug, Clone, Default)]
pub struct RunBuilder {
    run: Run,
}

impl RunBuilder {
    /// Starts a new empty run builder.
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts a run builder pre-populated with text.
    pub fn with_text(text: impl Into<String>) -> Self {
        Self::new().text(text)
    }

    /// Appends visible text to this run.
    pub fn text(mut self, text: impl Into<String>) -> Self {
        self.run.items.push(RunItem::Text(text.into()));
        self
    }

    /// Appends deleted text (`<w:delText>`) to this run.
    pub fn deleted_text(mut self, text: impl Into<String>) -> Self {
        self.run.items.push(RunItem::DeletedText(text.into()));
        self
    }

    /// Appends a tab character (`<w:tab/>`).
    pub fn tab(mut self) -> Self {
        self.run.items.push(RunItem::Tab);
        self
    }

    /// Appends a line break (`<w:br/>`).
    pub fn line_break(mut self) -> Self {
        self.run.items.push(RunItem::Break(None));
        self
    }

    /// Appends a page break (`<w:br w:type="page"/>`).
    pub fn page_break(mut self) -> Self {
        self.run
            .items
            .push(RunItem::Break(Some("page".to_string())));
        self
    }

    /// Appends a footnote reference (`<w:footnoteReference>`).
    pub fn footnote_ref(mut self, id: i32) -> Self {
        self.run.items.push(RunItem::FootnoteReference {
            id,
            extra_attrs: Vec::new(),
        });
        self
    }

    /// Appends an endnote reference (`<w:endnoteReference>`).
    pub fn endnote_ref(mut self, id: i32) -> Self {
        self.run.items.push(RunItem::EndnoteReference {
            id,
            extra_attrs: Vec::new(),
        });
        self
    }

    /// Sets the character style ID (`<w:rStyle>`).
    pub fn style(mut self, style_id: impl Into<String>) -> Self {
        self.run.props.present = true;
        self.run.props.style_id = Some(style_id.into());
        self
    }

    /// Sets bold (`<w:b>`).
    pub fn bold(mut self, enabled: bool) -> Self {
        self.run.props.present = true;
        self.run.props.bold = Some(enabled);
        self.run
            .props
            .toggles
            .set(ToggleBitset16::BOLD, Some(enabled));
        self
    }

    /// Sets italic (`<w:i>`).
    pub fn italic(mut self, enabled: bool) -> Self {
        self.run.props.present = true;
        self.run.props.italic = Some(enabled);
        self.run
            .props
            .toggles
            .set(ToggleBitset16::ITALIC, Some(enabled));
        self
    }

    /// Sets single strikethrough (`<w:strike>`).
    pub fn strike(mut self, enabled: bool) -> Self {
        self.run.props.present = true;
        self.run.props.strike = Some(enabled);
        self.run
            .props
            .toggles
            .set(ToggleBitset16::STRIKE, Some(enabled));
        self
    }

    /// Sets double strikethrough (`<w:dstrike>`).
    pub fn dstrike(mut self, enabled: bool) -> Self {
        self.run.props.present = true;
        self.run.props.dstrike = Some(enabled);
        self
    }

    /// Sets all-caps (`<w:caps>`).
    pub fn caps(mut self, enabled: bool) -> Self {
        self.run.props.present = true;
        self.run.props.caps = Some(enabled);
        self.run
            .props
            .toggles
            .set(ToggleBitset16::CAPS, Some(enabled));
        self
    }

    /// Sets small-caps (`<w:smallCaps>`).
    pub fn small_caps(mut self, enabled: bool) -> Self {
        self.run.props.present = true;
        self.run.props.small_caps = Some(enabled);
        self.run
            .props
            .toggles
            .set(ToggleBitset16::SMALL_CAPS, Some(enabled));
        self
    }

    /// Sets font size in points (rounded to OOXML half-points).
    pub fn size_pt(mut self, pt: f32) -> Self {
        let hps = (pt * 2.0).round().clamp(2.0, 3276.0) as i32;
        self.run.props.present = true;
        self.run.props.size_hps = Some(HalfPt(hps));
        self.run.props.size_cs_hps = Some(HalfPt(hps));
        self
    }

    /// Sets font size directly in OOXML half-points (`HalfPt`).
    pub fn size_hps(mut self, hps: HalfPt) -> Self {
        self.run.props.present = true;
        self.run.props.size_hps = Some(hps);
        self
    }

    /// Sets foreground text color as a 6-digit RGB hex string (e.g. `"1F4E79"`).
    pub fn color_hex(mut self, hex: impl Into<String>) -> Self {
        let clean = hex.into().trim_start_matches('#').to_ascii_uppercase();
        self.run.props.present = true;
        self.run.props.color_hex = Some(clean);
        self
    }

    /// Sets highlight color name (e.g. `"yellow"`, `"cyan"`).
    pub fn highlight(mut self, color_name: impl Into<String>) -> Self {
        self.run.props.present = true;
        self.run.props.highlight = Some(color_name.into());
        self
    }

    /// Sets underline style (e.g. `"single"`, `"double"`, `"wave"`) and optional hex color.
    pub fn underline(mut self, style: impl Into<String>, color_hex: Option<&str>) -> Self {
        self.run.props.present = true;
        self.run.props.underline = Some(UnderlineSpec {
            val: style.into(),
            color_hex: color_hex.map(|c| c.trim_start_matches('#').to_ascii_uppercase()),
            theme_color: None,
            theme_tint: None,
            theme_shade: None,
        });
        self
    }

    /// Sets all four OOXML font slots (`ascii`, `hAnsi`, `eastAsia`, `cs`) to the same family.
    pub fn font_all(mut self, family: impl Into<String>) -> Self {
        let f = family.into();
        self.run.props.present = true;
        self.run.props.fonts = Some(FontSlots {
            ascii: Some(f.clone()),
            h_ansi: Some(f.clone()),
            east_asia: Some(f.clone()),
            cs: Some(f),
            ..FontSlots::default()
        });
        self
    }

    /// Sets ASCII and East Asian font families separately.
    pub fn fonts_latin_east_asia(
        mut self,
        latin: impl Into<String>,
        east_asia: impl Into<String>,
    ) -> Self {
        let l = latin.into();
        let ea = east_asia.into();
        self.run.props.present = true;
        self.run.props.fonts = Some(FontSlots {
            ascii: Some(l.clone()),
            h_ansi: Some(l),
            east_asia: Some(ea),
            ..FontSlots::default()
        });
        self
    }

    /// Sets vertical alignment to superscript.
    pub fn superscript(mut self) -> Self {
        self.run.props.present = true;
        self.run.props.vert_align = Some(VertAlignRun::Superscript);
        self
    }

    /// Sets vertical alignment to subscript.
    pub fn subscript(mut self) -> Self {
        self.run.props.present = true;
        self.run.props.vert_align = Some(VertAlignRun::Subscript);
        self
    }

    /// Sets character spacing expansion/condensation in twips.
    pub fn char_spacing(mut self, spacing: Twip) -> Self {
        self.run.props.present = true;
        self.run.props.char_spacing_twip = Some(spacing);
        self
    }

    /// Sets explicit `RunProps` directly.
    pub fn props(mut self, props: RunProps) -> Self {
        self.run.props = props;
        self
    }

    /// Finalizes and returns the constructed `Run`.
    pub fn build(self) -> Run {
        self.run
    }
}

/// Fluent builder for WordprocessingML `<w:p>` paragraphs.
#[derive(Debug, Clone, Default)]
pub struct ParagraphBuilder {
    para: Paragraph,
}

impl ParagraphBuilder {
    /// Starts a new empty paragraph builder.
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts a paragraph builder with one plain text run.
    pub fn with_text(text: impl Into<String>) -> Self {
        Self::new().text(text)
    }

    /// Sets the paragraph style ID (`<w:pStyle>`).
    pub fn style(mut self, style_id: impl Into<String>) -> Self {
        self.para.props.present = true;
        self.para.props.style_id = Some(style_id.into());
        self
    }

    /// Appends a plain text run.
    pub fn text(self, text: impl Into<String>) -> Self {
        self.run(RunBuilder::with_text(text).build())
    }

    /// Appends a bold text run.
    pub fn bold_text(self, text: impl Into<String>) -> Self {
        self.run(RunBuilder::with_text(text).bold(true).build())
    }

    /// Appends an italic text run.
    pub fn italic_text(self, text: impl Into<String>) -> Self {
        self.run(RunBuilder::with_text(text).italic(true).build())
    }

    /// Appends a pre-built `Run`.
    pub fn run(mut self, run: Run) -> Self {
        self.para.inlines.push(InlineNode::Run(run));
        self
    }

    /// Configures and appends a run via closure.
    pub fn with_run<F>(self, f: F) -> Self
    where
        F: FnOnce(RunBuilder) -> RunBuilder,
    {
        self.run(f(RunBuilder::new()).build())
    }

    /// Sets paragraph alignment (`<w:jc>`).
    pub fn align(mut self, jc: Justification) -> Self {
        self.para.props.present = true;
        self.para.props.justification = Some(jc);
        self
    }

    /// Sets before/after paragraph spacing in twips.
    pub fn spacing(mut self, before: Option<Twip>, after: Option<Twip>) -> Self {
        self.para.props.present = true;
        self.para.props.space_before = before;
        self.para.props.space_after = after;
        self
    }

    /// Sets proportional line spacing (e.g. `1.15` -> `Line240(276)`).
    pub fn line_spacing_multiple(mut self, factor: f32) -> Self {
        self.para.props.present = true;
        self.para.props.line_rule = Some(LineRule::Auto);
        self.para.props.line_spacing_auto = Some(Line240((factor * 240.0).round() as i32));
        self
    }

    /// Sets exact line spacing in twips.
    pub fn line_spacing_exact(mut self, twip: Twip) -> Self {
        self.para.props.present = true;
        self.para.props.line_rule = Some(LineRule::Exact);
        self.para.props.line_spacing_twip = Some(twip);
        self
    }

    /// Sets paragraph indentation in twips.
    pub fn indent(
        mut self,
        left: Option<Twip>,
        right: Option<Twip>,
        first_line: Option<Twip>,
        hanging: Option<Twip>,
    ) -> Self {
        self.para.props.present = true;
        self.para.props.indent_left = left;
        self.para.props.indent_right = right;
        self.para.props.indent_first_line = first_line;
        self.para.props.indent_hanging = hanging;
        self
    }

    /// Attaches OOXML numbering list ID and nesting level (`0..=8`).
    pub fn numbering(mut self, num_id: i32, ilvl: u8) -> Self {
        self.para.props.present = true;
        self.para.props.num_id = Some(num_id);
        self.para.props.num_ilvl = Some(ilvl.min(8));
        self
    }

    /// Sets heading outline level (`0..=8`).
    pub fn outline_level(mut self, lvl: u8) -> Self {
        self.para.props.present = true;
        self.para.props.outline_lvl = Some(lvl.min(8));
        self
    }

    /// Sets `keepNext`, `keepLines`, and `pageBreakBefore` pagination flags.
    pub fn pagination(
        mut self,
        keep_next: Option<bool>,
        keep_lines: Option<bool>,
        page_break_before: Option<bool>,
    ) -> Self {
        self.para.props.present = true;
        if keep_next.is_some() {
            self.para.props.keep_next = keep_next;
        }
        if keep_lines.is_some() {
            self.para.props.keep_lines = keep_lines;
        }
        if page_break_before.is_some() {
            self.para.props.page_break_before = page_break_before;
        }
        self
    }

    /// Sets background shading fill as a 6-digit hex RGB string.
    pub fn shading_hex(mut self, hex: impl Into<String>) -> Self {
        self.para.props.present = true;
        self.para.props.shading_fill_hex =
            Some(hex.into().trim_start_matches('#').to_ascii_uppercase());
        self
    }

    /// Adds a bottom paragraph border.
    pub fn border_bottom(
        mut self,
        style: &str,
        sz_eighth_pt: u16,
        color_hex: Option<&str>,
    ) -> Self {
        self.para.props.present = true;
        let bdr = self
            .para
            .props
            .borders
            .get_or_insert_with(ParagraphBorders::default);
        bdr.bottom = Some(ModelBorderEdge {
            val: style.to_string(),
            sz_eighth_pt,
            space_pt: 4,
            color_hex: color_hex.map(|c| c.trim_start_matches('#').to_ascii_uppercase()),
            theme_color: None,
            theme_tint: None,
            theme_shade: None,
        });
        self
    }

    /// Appends a custom tab stop.
    pub fn tab_stop(mut self, pos: Twip, kind: TabStopKind, leader: TabLeaderKind) -> Self {
        self.para.props.present = true;
        self.para.props.tabs.push(TabStopSpec { pos, kind, leader });
        self
    }

    /// Wraps inline content inside a bookmark start/end pair.
    pub fn bookmark(mut self, id: impl Into<String>, name: impl Into<String>) -> Self {
        let bid = id.into();
        self.para.inlines.insert(
            0,
            InlineNode::BookmarkStart {
                id: bid.clone(),
                name: name.into(),
                extra_attrs: Vec::new(),
            },
        );
        self.para.inlines.push(InlineNode::BookmarkEnd {
            id: bid,
            extra_attrs: Vec::new(),
        });
        self
    }

    /// Appends a tracked insertion (`<w:ins>`) containing `runs`.
    pub fn inserted(
        mut self,
        id: impl Into<String>,
        author: impl Into<String>,
        date: Option<String>,
        runs: Vec<Run>,
    ) -> Self {
        self.para.inlines.push(InlineNode::Inserted {
            meta: RevisionMeta {
                id: id.into(),
                author: author.into(),
                date,
                extra_attrs: Vec::new(),
                child_order: Vec::new(),
            },
            runs,
            residual: Vec::new(),
        });
        self
    }

    /// Appends a tracked deletion (`<w:del>`) containing `runs`.
    pub fn deleted(
        mut self,
        id: impl Into<String>,
        author: impl Into<String>,
        date: Option<String>,
        runs: Vec<Run>,
    ) -> Self {
        self.para.inlines.push(InlineNode::Deleted {
            meta: RevisionMeta {
                id: id.into(),
                author: author.into(),
                date,
                extra_attrs: Vec::new(),
                child_order: Vec::new(),
            },
            runs,
            residual: Vec::new(),
        });
        self
    }

    /// Attaches a mid-document section break (`<w:pPr><w:sectPr>`).
    pub fn section_break(mut self, sect_pr: SectPr) -> Self {
        self.para.props.present = true;
        self.para.props.sect_pr = Some(sect_pr);
        self
    }

    /// Sets `ParagraphProps` directly.
    pub fn props(mut self, props: ParagraphProps) -> Self {
        self.para.props = props;
        self
    }

    /// Builds the `Paragraph` and automatically computes its `summary_mask` and `content_hash`.
    pub fn build(mut self) -> Paragraph {
        self.para.recompute_summary_mask();
        self.para
    }
}

/// Fluent builder for WordprocessingML `<w:tc>` table cells.
#[derive(Debug, Clone)]
pub struct TableCellBuilder {
    cell: TableCell,
}

impl Default for TableCellBuilder {
    fn default() -> Self {
        Self {
            cell: TableCell {
                grid_span: 1,
                ..TableCell::default()
            },
        }
    }
}

impl TableCellBuilder {
    /// Creates an empty cell builder with `grid_span = 1`.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the explicit cell width in twips.
    pub fn width(mut self, width: Twip) -> Self {
        self.cell.width_twip = Some(width);
        self
    }

    /// Sets horizontal column merge span (`gridSpan`).
    pub fn grid_span(mut self, span: u32) -> Self {
        self.cell.grid_span = span.max(1);
        self
    }

    /// Sets vertical merge state (`Restart` or `Continue`).
    pub fn v_merge(mut self, state: VMergeState) -> Self {
        self.cell.v_merge = Some(state);
        self
    }

    /// Sets vertical alignment inside the cell.
    pub fn v_align(mut self, align: CellVAlign) -> Self {
        self.cell.v_align = align;
        self
    }

    /// Sets cell shading fill color (`RRGGBB`).
    pub fn shading_hex(mut self, hex: impl Into<String>) -> Self {
        self.cell.shading_fill_hex = Some(hex.into().trim_start_matches('#').to_ascii_uppercase());
        self
    }

    /// Appends a paragraph block to this cell.
    pub fn paragraph(mut self, para: Paragraph) -> Self {
        self.cell.blocks.push(Block::Paragraph(para));
        self
    }

    /// Appends a single plain-text paragraph to this cell.
    pub fn text(self, text: impl Into<String>) -> Self {
        self.paragraph(ParagraphBuilder::with_text(text).build())
    }

    /// Finalizes the `TableCell`, ensuring at least one paragraph and synchronized `<w:tcPr>` XML.
    pub fn build(mut self) -> TableCell {
        if self.cell.blocks.is_empty() {
            self.cell
                .blocks
                .push(Block::Paragraph(ParagraphBuilder::new().build()));
        }
        let mut tc_pr = XmlElement::new("w:tcPr");
        if let Some(w) = self.cell.width_twip {
            let mut tc_w = XmlElement::new("w:tcW");
            tc_w.set_attr("w:w", w.0.to_string());
            tc_w.set_attr("w:type", "dxa");
            tc_pr.children.push(XmlNode::Element(tc_w));
        }
        if self.cell.grid_span > 1 {
            let mut gs = XmlElement::new("w:gridSpan");
            gs.set_attr("w:val", self.cell.grid_span.to_string());
            tc_pr.children.push(XmlNode::Element(gs));
        }
        if let Some(vm) = self.cell.v_merge {
            let mut el = XmlElement::new("w:vMerge");
            if vm == VMergeState::Restart {
                el.set_attr("w:val", "restart");
            }
            tc_pr.children.push(XmlNode::Element(el));
        }
        if let Some(shd) = &self.cell.shading_fill_hex {
            let mut el = XmlElement::new("w:shd");
            el.set_attr("w:val", "clear");
            el.set_attr("w:color", "auto");
            el.set_attr("w:fill", shd);
            tc_pr.children.push(XmlNode::Element(el));
        }
        if self.cell.v_align != CellVAlign::Top {
            let mut el = XmlElement::new("w:vAlign");
            el.set_attr(
                "w:val",
                match self.cell.v_align {
                    CellVAlign::Center => "center",
                    CellVAlign::Bottom => "bottom",
                    CellVAlign::Top => "top",
                },
            );
            tc_pr.children.push(XmlNode::Element(el));
        }
        if !tc_pr.children.is_empty() {
            self.cell.tc_pr = Some(tc_pr);
        }
        self.cell
    }
}

/// Fluent builder for WordprocessingML `<w:tr>` table rows.
#[derive(Debug, Clone, Default)]
pub struct TableRowBuilder {
    row: TableRow,
}

impl TableRowBuilder {
    /// Creates an empty row builder.
    pub fn new() -> Self {
        Self::default()
    }

    /// Marks this row as a repeating table header (`<w:tblHeader/>`).
    pub fn header(mut self, is_header: bool) -> Self {
        self.row.is_header = is_header;
        self
    }

    /// Prevents the row from splitting across page boundaries (`<w:cantSplit/>`).
    pub fn cant_split(mut self, cant_split: bool) -> Self {
        self.row.cant_split = cant_split;
        self
    }

    /// Appends a configured cell built via closure.
    pub fn cell<F>(mut self, f: F) -> Self
    where
        F: FnOnce(TableCellBuilder) -> TableCellBuilder,
    {
        self.row.cells.push(f(TableCellBuilder::new()).build());
        self
    }

    /// Appends a simple text cell with optional width.
    pub fn text_cell(self, text: impl Into<String>, width: Option<Twip>) -> Self {
        self.cell(|c| {
            let c = c.text(text);
            match width {
                Some(w) => c.width(w),
                None => c,
            }
        })
    }

    /// Builds the `TableRow` with synchronized `<w:trPr>` XML.
    pub fn build(mut self) -> TableRow {
        let mut tr_pr = XmlElement::new("w:trPr");
        if self.row.is_header {
            tr_pr
                .children
                .push(XmlNode::Element(XmlElement::new("w:tblHeader")));
        }
        if self.row.cant_split {
            tr_pr
                .children
                .push(XmlNode::Element(XmlElement::new("w:cantSplit")));
        }
        if !tr_pr.children.is_empty() {
            self.row.tr_pr = Some(tr_pr);
        }
        self.row
    }
}

/// Fluent builder for WordprocessingML `<w:tbl>` tables.
#[derive(Debug, Clone, Default)]
pub struct TableBuilder {
    style_id: Option<String>,
    grid_cols: Vec<Twip>,
    layout_fixed: bool,
    bidi_visual: bool,
    indent_left: Option<Twip>,
    all_borders: Option<(String, u16, String)>,
    cell_margins: Option<CellMarginsSpec>,
    rows: Vec<TableRow>,
}

impl TableBuilder {
    /// Creates an empty table builder.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the table style ID (`<w:tblStyle>`).
    pub fn style(mut self, style_id: impl Into<String>) -> Self {
        self.style_id = Some(style_id.into());
        self
    }

    /// Sets `<w:tblGrid>` column widths in twips.
    pub fn grid_cols(mut self, widths: &[Twip]) -> Self {
        self.grid_cols = widths.to_vec();
        self
    }

    /// Enables fixed table column layout (`<w:tblLayout w:type="fixed"/>`).
    pub fn fixed_layout(mut self, fixed: bool) -> Self {
        self.layout_fixed = fixed;
        self
    }

    /// Sets left table indentation (`<w:tblInd>`).
    pub fn indent_left(mut self, indent: Twip) -> Self {
        self.indent_left = Some(indent);
        self
    }

    /// Sets uniform borders on all 6 table border slots (`top`, `bottom`, `left`, `right`, `insideH`, `insideV`).
    pub fn borders_all(mut self, style: &str, sz_eighth_pt: u16, color_hex: &str) -> Self {
        self.all_borders = Some((
            style.to_string(),
            sz_eighth_pt,
            color_hex.trim_start_matches('#').to_ascii_uppercase(),
        ));
        self
    }

    /// Sets default table cell margins.
    pub fn cell_margins(mut self, margins: CellMarginsSpec) -> Self {
        self.cell_margins = Some(margins);
        self
    }

    /// Appends a repeating header row via closure.
    pub fn header_row<F>(mut self, f: F) -> Self
    where
        F: FnOnce(TableRowBuilder) -> TableRowBuilder,
    {
        self.rows
            .push(f(TableRowBuilder::new().header(true)).build());
        self
    }

    /// Appends a body row via closure.
    pub fn row<F>(mut self, f: F) -> Self
    where
        F: FnOnce(TableRowBuilder) -> TableRowBuilder,
    {
        self.rows.push(f(TableRowBuilder::new()).build());
        self
    }

    /// Finalizes the `Table` with synchronized `<w:tblPr>`, `<w:tblGrid>`, `summary_mask`, and `content_hash`.
    pub fn build(self) -> Table {
        let tbl_pr = self.build_tbl_pr();
        let tbl_grid_raw = if self.grid_cols.is_empty() {
            None
        } else {
            let mut g = XmlElement::new("w:tblGrid");
            for col in &self.grid_cols {
                let mut gc = XmlElement::new("w:gridCol");
                gc.set_attr("w:w", col.0.to_string());
                g.children.push(XmlNode::Element(gc));
            }
            Some(g)
        };
        let mut tbl = Table {
            tbl_pr,
            tbl_grid: self.grid_cols,
            tbl_grid_raw,
            rows: self.rows,
            extra_children: Vec::new(),
            child_slots: Vec::new(),
            summary_mask: Default::default(),
            content_hash: 0,
        };
        tbl.recompute_summary_mask();
        tbl
    }

    fn build_tbl_pr(&self) -> Option<XmlElement> {
        let mut pr = XmlElement::new("w:tblPr");
        if let Some(sid) = &self.style_id {
            let mut el = XmlElement::new("w:tblStyle");
            el.set_attr("w:val", sid);
            pr.children.push(XmlNode::Element(el));
        }
        if self.layout_fixed {
            let mut el = XmlElement::new("w:tblLayout");
            el.set_attr("w:type", "fixed");
            pr.children.push(XmlNode::Element(el));
        }
        if self.bidi_visual {
            pr.children
                .push(XmlNode::Element(XmlElement::new("w:bidiVisual")));
        }
        if let Some(ind) = self.indent_left {
            let mut el = XmlElement::new("w:tblInd");
            el.set_attr("w:w", ind.0.to_string());
            el.set_attr("w:type", "dxa");
            pr.children.push(XmlNode::Element(el));
        }
        if let Some((style, sz, color)) = &self.all_borders {
            let mut bdrs = XmlElement::new("w:tblBorders");
            for slot in [
                "w:top",
                "w:left",
                "w:bottom",
                "w:right",
                "w:insideH",
                "w:insideV",
            ] {
                let mut e = XmlElement::new(slot);
                e.set_attr("w:val", style);
                e.set_attr("w:sz", sz.to_string());
                e.set_attr("w:space", "0");
                e.set_attr("w:color", color);
                bdrs.children.push(XmlNode::Element(e));
            }
            pr.children.push(XmlNode::Element(bdrs));
        }
        if let Some(m) = self.cell_margins {
            pr.children
                .push(XmlNode::Element(build_cell_margins_xml("w:tblCellMar", m)));
        }
        if pr.children.is_empty() {
            None
        } else {
            Some(pr)
        }
    }
}

fn build_cell_margins_xml(tag: &str, m: CellMarginsSpec) -> XmlElement {
    let mut el = XmlElement::new(tag);
    for (name, val) in [
        ("w:top", m.top),
        ("w:left", m.left),
        ("w:bottom", m.bottom),
        ("w:right", m.right),
    ] {
        if let Some(w) = val {
            let mut c = XmlElement::new(name);
            c.set_attr("w:w", w.0.to_string());
            c.set_attr("w:type", "dxa");
            el.children.push(XmlNode::Element(c));
        }
    }
    el
}

/// Fluent builder for WordprocessingML `<w:sectPr>` page & section setup.
#[derive(Debug, Clone, Default)]
pub struct SectionBuilder {
    sect: SectPr,
}

impl SectionBuilder {
    /// Creates an A4 portrait section builder with 1-inch margins.
    pub fn new() -> Self {
        Self::default()
    }

    /// Configures ISO A4 portrait page dimensions (`11906 x 16838` twips).
    pub fn a4(mut self) -> Self {
        self.sect.page_width = Twip(11906);
        self.sect.page_height = Twip(16838);
        self
    }

    /// Configures US Letter portrait page dimensions (`12240 x 15840` twips).
    pub fn letter(mut self) -> Self {
        self.sect.page_width = Twip(12240);
        self.sect.page_height = Twip(15840);
        self
    }

    /// Swaps page width and height to landscape orientation.
    pub fn landscape(mut self) -> Self {
        if self.sect.page_width.0 < self.sect.page_height.0 {
            std::mem::swap(&mut self.sect.page_width, &mut self.sect.page_height);
        }
        self
    }

    /// Sets custom page width and height in twips.
    pub fn page_size(mut self, width: Twip, height: Twip) -> Self {
        self.sect.page_width = width;
        self.sect.page_height = height;
        self
    }

    /// Sets top, right, bottom, left page margins in twips.
    pub fn margins(mut self, top: Twip, right: Twip, bottom: Twip, left: Twip) -> Self {
        self.sect.margin_top = top;
        self.sect.margin_right = right;
        self.sect.margin_bottom = bottom;
        self.sect.margin_left = left;
        self
    }

    /// Sets header and footer edge distances in twips.
    pub fn header_footer_margins(mut self, header: Twip, footer: Twip) -> Self {
        self.sect.header_margin = header;
        self.sect.footer_margin = footer;
        self
    }

    /// Configures multi-column section layout.
    pub fn columns(mut self, num_cols: usize, space: Twip, draw_separator: bool) -> Self {
        self.sect.cols = ColumnLayoutSpec {
            num_cols: num_cols.max(1),
            equal_width: true,
            space,
            draw_separator,
            custom_cols: Vec::new(),
        };
        self
    }

    /// Sets the section break kind (`NextPage`, `Continuous`, `EvenPage`, `OddPage`).
    pub fn break_kind(mut self, kind: SectionBreakKind) -> Self {
        self.sect.break_kind = kind;
        self
    }

    /// Enables or disables `<w:titlePg/>` (different first-page header/footer).
    pub fn different_first_page(mut self, enabled: bool) -> Self {
        self.sect.title_pg = enabled;
        self
    }

    /// Adds a header or footer relationship reference.
    pub fn header_footer_ref(
        mut self,
        is_footer: bool,
        slot: HeaderFooterSlot,
        rel_id: impl Into<String>,
    ) -> Self {
        self.sect.header_footer_refs.push(HeaderFooterRef {
            is_footer,
            slot,
            rel_id: rel_id.into(),
        });
        self
    }

    /// Sets line numbering spec (`<w:lnNumType>`).
    pub fn line_numbers(mut self, spec: SectionLineNumberSpec) -> Self {
        self.sect.ln_num_type = Some(spec);
        self
    }

    /// Sets page borders (`<w:pgBorders>`).
    pub fn page_borders(mut self, borders: SectionPageBorders) -> Self {
        self.sect.pg_borders = Some(borders);
        self
    }

    /// Finalizes the `SectPr` and synchronizes its `raw` XML children for lossless serialization.
    pub fn build(mut self) -> SectPr {
        self.sect.raw = build_sect_pr_xml(&self.sect);
        self.sect
    }
}

fn build_sect_pr_xml(s: &SectPr) -> XmlElement {
    let mut raw = XmlElement::new("w:sectPr");
    for hf in &s.header_footer_refs {
        let mut el = XmlElement::new(if hf.is_footer {
            "w:footerReference"
        } else {
            "w:headerReference"
        });
        el.set_attr(
            "w:type",
            match hf.slot {
                HeaderFooterSlot::Default => "default",
                HeaderFooterSlot::First => "first",
                HeaderFooterSlot::Even => "even",
            },
        );
        el.set_attr("r:id", &hf.rel_id);
        raw.children.push(XmlNode::Element(el));
    }
    if s.break_kind != SectionBreakKind::NextPage {
        let mut ty = XmlElement::new("w:type");
        ty.set_attr(
            "w:val",
            match s.break_kind {
                SectionBreakKind::Continuous => "continuous",
                SectionBreakKind::EvenPage => "evenPage",
                SectionBreakKind::OddPage => "oddPage",
                SectionBreakKind::NextPage => "nextPage",
            },
        );
        raw.children.push(XmlNode::Element(ty));
    }
    let mut pg_sz = XmlElement::new("w:pgSz");
    pg_sz.set_attr("w:w", s.page_width.0.to_string());
    pg_sz.set_attr("w:h", s.page_height.0.to_string());
    if s.page_width.0 > s.page_height.0 {
        pg_sz.set_attr("w:orient", "landscape");
    }
    raw.children.push(XmlNode::Element(pg_sz));
    let mut pg_mar = XmlElement::new("w:pgMar");
    pg_mar.set_attr("w:top", s.margin_top.0.to_string());
    pg_mar.set_attr("w:right", s.margin_right.0.to_string());
    pg_mar.set_attr("w:bottom", s.margin_bottom.0.to_string());
    pg_mar.set_attr("w:left", s.margin_left.0.to_string());
    pg_mar.set_attr("w:header", s.header_margin.0.to_string());
    pg_mar.set_attr("w:footer", s.footer_margin.0.to_string());
    raw.children.push(XmlNode::Element(pg_mar));
    if s.cols.num_cols > 1 {
        let mut cols = XmlElement::new("w:cols");
        cols.set_attr("w:num", s.cols.num_cols.to_string());
        cols.set_attr("w:space", s.cols.space.0.to_string());
        if s.cols.draw_separator {
            cols.set_attr("w:sep", "1");
        }
        raw.children.push(XmlNode::Element(cols));
    }
    if s.title_pg {
        raw.children
            .push(XmlNode::Element(XmlElement::new("w:titlePg")));
    }
    raw
}

/// Top-level fluent builder for constructing complete OOXML `WordDocument` instances.
#[derive(Debug, Clone, Default)]
pub struct DocumentBuilder {
    blocks: Vec<Block>,
    final_sect_pr: Option<SectPr>,
}

impl DocumentBuilder {
    /// Creates an empty document builder.
    pub fn new() -> Self {
        Self::default()
    }

    /// Appends a pre-built `Paragraph`.
    pub fn paragraph(mut self, para: Paragraph) -> Self {
        self.blocks.push(Block::Paragraph(para));
        self
    }

    /// Configures and appends a paragraph via closure.
    pub fn with_paragraph<F>(self, f: F) -> Self
    where
        F: FnOnce(ParagraphBuilder) -> ParagraphBuilder,
    {
        self.paragraph(f(ParagraphBuilder::new()).build())
    }

    /// Appends a styled heading paragraph (`Heading1`..`Heading9`).
    pub fn heading(self, level: u8, text: impl Into<String>) -> Self {
        let clamped = level.clamp(1, 9);
        self.paragraph(
            ParagraphBuilder::with_text(text)
                .style(format!("Heading{}", clamped))
                .outline_level(clamped - 1)
                .pagination(Some(true), Some(true), None)
                .build(),
        )
    }

    /// Appends a pre-built `Table`.
    pub fn table(mut self, table: Table) -> Self {
        self.blocks.push(Block::Table(table));
        self
    }

    /// Configures and appends a table via closure.
    pub fn with_table<F>(self, f: F) -> Self
    where
        F: FnOnce(TableBuilder) -> TableBuilder,
    {
        self.table(f(TableBuilder::new()).build())
    }

    /// Sets the final body section properties (`<w:sectPr>`).
    pub fn section(mut self, sect_pr: SectPr) -> Self {
        self.final_sect_pr = Some(sect_pr);
        self
    }

    /// Finalizes and returns the `WordDocument` with standard OOXML namespaces.
    pub fn build(self) -> WordDocument {
        let mut namespaces = NamespaceRegistry::default();
        namespaces.insert_or_keep(
            "xmlns:w".to_string(),
            "http://schemas.openxmlformats.org/wordprocessingml/2006/main".to_string(),
        );
        namespaces.insert_or_keep(
            "xmlns:r".to_string(),
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships".to_string(),
        );
        WordDocument {
            declaration: Some(
                "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>".to_string(),
            ),
            root_qname: "w:document".to_string(),
            root_attrs: Vec::new(),
            namespaces,
            pre_body_elements: Vec::new(),
            body: Body {
                attrs: Vec::new(),
                blocks: self.blocks,
                final_sect_pr: Some(
                    self.final_sect_pr
                        .unwrap_or_else(|| SectionBuilder::new().build()),
                ),
            },
            post_body_elements: Vec::new(),
        }
    }
}
