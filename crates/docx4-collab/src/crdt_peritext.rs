// SPDX-License-Identifier: MIT OR Apache-2.0
//! Peritext-style Rich Text Interval CRDT & Multi-Paragraph `RichCrdtDocument`
//! supporting concurrent bold/italic/underline/color/font marks, deterministic LWW
//! conflict resolution, paragraph property CRDT registers, and OOXML `WordDocument`
//! materialization.

use std::collections::BTreeMap;

use docx4_model::{
    Block, FontSlots, InlineNode, Justification, Paragraph, ParagraphProps, Run, RunItem, RunProps,
    UnderlineSpec, VertAlignRun, WordDocument,
};

use crate::crdt_clock::{ElemId, LamportClock, LwwRegister, SiteId, VectorClock};
use crate::crdt_rga::{RgaOp, RgaTextCrdt, TombstoneGcStats};

/// Anchor endpoint for a Peritext rich formatting interval.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MarkAnchor {
    StartOfParagraph,
    Before(ElemId),
    After(ElemId),
    EndOfParagraph,
}

/// Expansion policy determining whether newly inserted text at a mark boundary
/// inherits the formatting mark (Peritext semantics).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MarkExpandPolicy {
    None,
    Before,
    After,
    Both,
}

/// Inline formatting attribute domain managed by the Peritext mark CRDT.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MarkAttr {
    Bold,
    Italic,
    Underline,
    Strike,
    ColorHex,
    Highlight,
    FontSizeHps,
    FontFamily,
    VertAlign,
    ShadingHex,
}

impl MarkAttr {
    /// Returns the default Peritext expansion policy for this attribute.
    #[inline]
    pub const fn default_expand(self) -> MarkExpandPolicy {
        match self {
            Self::Bold
            | Self::Italic
            | Self::Underline
            | Self::Strike
            | Self::ColorHex
            | Self::FontSizeHps
            | Self::FontFamily
            | Self::VertAlign => MarkExpandPolicy::After,
            Self::Highlight | Self::ShadingHex => MarkExpandPolicy::None,
        }
    }
}

/// Typed value carried by a Peritext formatting mark.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum MarkValue {
    Flag(bool),
    Color(Option<String>),
    SizeHps(Option<i32>),
    FontName(Option<String>),
    VertAlign(Option<VertAlignRun>),
}

/// Single Peritext interval mark operation stored in a paragraph's mark set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormatMark {
    pub id: ElemId,
    pub attr: MarkAttr,
    pub value: MarkValue,
    pub start: MarkAnchor,
    pub end: MarkAnchor,
    pub expand: MarkExpandPolicy,
}

/// Coalesced styled text span materialized from a paragraph's RGA + Peritext marks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StyledSpan {
    pub text: String,
    pub props: RunProps,
    pub start_utf8: usize,
    pub end_utf8: usize,
}

/// CRDT-backed paragraph properties using per-field LWW registers.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CrdtParagraphProps {
    pub style_id: LwwRegister<Option<String>>,
    pub justification: LwwRegister<Option<Justification>>,
    pub keep_next: LwwRegister<Option<bool>>,
    pub keep_lines: LwwRegister<Option<bool>>,
    pub page_break_before: LwwRegister<Option<bool>>,
    pub shading_fill_hex: LwwRegister<Option<String>>,
    pub num_id: LwwRegister<Option<i32>>,
    pub num_ilvl: LwwRegister<Option<u8>>,
}

impl CrdtParagraphProps {
    /// Initializes CRDT paragraph registers from an OOXML `ParagraphProps`.
    pub fn from_ooxml(props: &ParagraphProps, version: ElemId) -> Self {
        Self {
            style_id: LwwRegister::new(props.style_id.clone(), version),
            justification: LwwRegister::new(props.justification, version),
            keep_next: LwwRegister::new(props.keep_next, version),
            keep_lines: LwwRegister::new(props.keep_lines, version),
            page_break_before: LwwRegister::new(props.page_break_before, version),
            shading_fill_hex: LwwRegister::new(props.shading_fill_hex.clone(), version),
            num_id: LwwRegister::new(props.num_id, version),
            num_ilvl: LwwRegister::new(props.num_ilvl, version),
        }
    }

    /// Materializes CRDT registers into an OOXML `ParagraphProps`.
    pub(crate) fn to_ooxml(&self) -> ParagraphProps {
        let mut p = ParagraphProps::default();
        p.style_id = self.style_id.value.clone();
        p.justification = self.justification.value;
        p.keep_next = self.keep_next.value;
        p.keep_lines = self.keep_lines.value;
        p.page_break_before = self.page_break_before.value;
        p.shading_fill_hex = self.shading_fill_hex.value.clone();
        p.num_id = self.num_id.value;
        p.num_ilvl = self.num_ilvl.value;
        p.present = p.style_id.is_some()
            || p.justification.is_some()
            || p.keep_next.is_some()
            || p.keep_lines.is_some()
            || p.page_break_before.is_some()
            || p.shading_fill_hex.is_some()
            || p.num_id.is_some();
        p
    }
}

/// Property field mutation for a CRDT paragraph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParaPropUpdate {
    StyleId(Option<String>),
    Justification(Option<Justification>),
    KeepNext(Option<bool>),
    KeepLines(Option<bool>),
    PageBreakBefore(Option<bool>),
    ShadingFillHex(Option<String>),
    Numbering(Option<i32>, Option<u8>),
}

/// Single CRDT paragraph combining `RgaTextCrdt`, Peritext marks, and LWW paragraph properties.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RichCrdtParagraph {
    pub id: ElemId,
    pub deleted: bool,
    pub deleted_at: Option<ElemId>,
    pub text: RgaTextCrdt,
    pub marks: BTreeMap<ElemId, FormatMark>,
    pub props: CrdtParagraphProps,
}

impl RichCrdtParagraph {
    /// Creates an empty rich CRDT paragraph with the given identity and site.
    pub fn new(id: ElemId, site: SiteId) -> Self {
        Self {
            id,
            deleted: false,
            deleted_at: None,
            text: RgaTextCrdt::new(site),
            marks: BTreeMap::new(),
            props: CrdtParagraphProps::default(),
        }
    }

    /// Resolves all active Peritext marks into minimal coalesced `StyledSpan`s.
    pub fn materialize_styled_spans(&self) -> Vec<StyledSpan> {
        let vis = self.text.visible_elements();
        if vis.is_empty() {
            return Vec::new();
        }
        let intervals = self.resolve_mark_char_intervals(vis.len());
        let mut spans: Vec<StyledSpan> = Vec::new();
        for (char_idx, &(_, ch, utf8_off)) in vis.iter().enumerate() {
            let props = self.compute_props_at_char(char_idx, &intervals);
            let next_off = utf8_off + ch.len_utf8();
            let can_extend = spans
                .last()
                .map(|last| last.props == props && last.end_utf8 == utf8_off)
                .unwrap_or(false);
            if can_extend {
                if let Some(last) = spans.last_mut() {
                    last.text.push(ch);
                    last.end_utf8 = next_off;
                }
            } else {
                let mut text = String::new();
                text.push(ch);
                spans.push(StyledSpan {
                    text,
                    props,
                    start_utf8: utf8_off,
                    end_utf8: next_off,
                });
            }
        }
        spans
    }

    /// Converts this rich CRDT paragraph into an OOXML `Paragraph` with fresh `summary_mask`.
    pub(crate) fn to_ooxml_paragraph(&self) -> Paragraph {
        let spans = self.materialize_styled_spans();
        let mut p = Paragraph {
            props: self.props.to_ooxml(),
            ..Paragraph::default()
        };
        for span in spans {
            p.inlines.push(InlineNode::Run(Run {
                attrs: Vec::new(),
                props: span.props,
                items: vec![RunItem::Text(span.text)],
            }));
        }
        p.recompute_summary_mask();
        p
    }

    fn resolve_mark_char_intervals(&self, vis_len: usize) -> Vec<(usize, usize, &FormatMark)> {
        let mut out = Vec::with_capacity(self.marks.len());
        for mark in self.marks.values() {
            let start = self.resolve_anchor_start(mark.start, vis_len);
            let end = self.resolve_anchor_end(mark.end, vis_len);
            if start < end {
                out.push((start, end, mark));
            }
        }
        out
    }

    fn resolve_anchor_start(&self, anchor: MarkAnchor, vis_len: usize) -> usize {
        match anchor {
            MarkAnchor::StartOfParagraph => 0,
            MarkAnchor::EndOfParagraph => vis_len,
            MarkAnchor::Before(id) => self.text.visible_char_index_of(id).unwrap_or(0),
            MarkAnchor::After(id) => self
                .text
                .visible_char_index_of(id)
                .map(|i| (i + 1).min(vis_len))
                .unwrap_or(0),
        }
    }

    fn resolve_anchor_end(&self, anchor: MarkAnchor, vis_len: usize) -> usize {
        match anchor {
            MarkAnchor::StartOfParagraph => 0,
            MarkAnchor::EndOfParagraph => vis_len,
            MarkAnchor::Before(id) => self.text.visible_char_index_of(id).unwrap_or(vis_len),
            MarkAnchor::After(id) => self
                .text
                .visible_char_index_of(id)
                .map(|i| (i + 1).min(vis_len))
                .unwrap_or(vis_len),
        }
    }

    fn compute_props_at_char(
        &self,
        char_idx: usize,
        intervals: &[(usize, usize, &FormatMark)],
    ) -> RunProps {
        let mut winners: BTreeMap<MarkAttr, (ElemId, &MarkValue)> = BTreeMap::new();
        for &(start, end, mark) in intervals {
            if char_idx >= start && char_idx < end {
                let replace = winners
                    .get(&mark.attr)
                    .map(|(prev_id, _)| mark.id > *prev_id)
                    .unwrap_or(true);
                if replace {
                    winners.insert(mark.attr, (mark.id, &mark.value));
                }
            }
        }
        apply_mark_winners_to_run_props(&winners)
    }
}

/// Replicated operation targeting a multi-paragraph `RichCrdtDocument`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RichCrdtOp {
    InsertParagraph {
        para_id: ElemId,
        after_para: ElemId,
        site_seq: u64,
    },
    DeleteParagraph {
        para_id: ElemId,
        deleted_at: ElemId,
        site_seq: u64,
    },
    TextOp {
        para_id: ElemId,
        op: RgaOp,
        site_seq: u64,
    },
    AddFormatMark {
        para_id: ElemId,
        mark: FormatMark,
        site_seq: u64,
    },
    SetParaProp {
        para_id: ElemId,
        version: ElemId,
        update: ParaPropUpdate,
        site_seq: u64,
    },
    Batch(Vec<RichCrdtOp>),
}

/// Multi-paragraph rich-text CRDT document combining RGA paragraph ordering,
/// per-paragraph RGA text sequences, Peritext formatting interval CRDT marks,
/// and LWW paragraph properties.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RichCrdtDocument {
    site: SiteId,
    lamport: LamportClock,
    vclock: VectorClock,
    para_order: Vec<ElemId>,
    para_origins: BTreeMap<ElemId, ElemId>,
    paragraphs: BTreeMap<ElemId, RichCrdtParagraph>,
    op_log: Vec<(SiteId, u64, RichCrdtOp)>,
}

impl RichCrdtDocument {
    /// Creates an empty rich CRDT document for `site`.
    pub fn new(site: SiteId) -> Self {
        Self {
            site,
            lamport: LamportClock::default(),
            vclock: VectorClock::new(),
            para_order: Vec::new(),
            para_origins: BTreeMap::new(),
            paragraphs: BTreeMap::new(),
            op_log: Vec::new(),
        }
    }

    /// Initializes a `RichCrdtDocument` from plain paragraphs using a deterministic seed site.
    pub fn from_paragraphs(site: SiteId, seed_site: SiteId, texts: &[&str]) -> Self {
        let mut doc = Self::new(seed_site);
        for (idx, txt) in texts.iter().enumerate() {
            let pid = doc.local_insert_paragraph_at(idx).0;
            if !txt.is_empty() {
                let _op = doc.local_insert_text(pid, 0, txt);
            }
        }
        doc.site = site;
        for p in doc.paragraphs.values_mut() {
            let existing = p.text.clone();
            p.text = clone_rga_for_site(&existing, site);
        }
        doc
    }

    /// Imports an OOXML `WordDocument`'s paragraphs and run formatting into a CRDT replica.
    pub fn from_word_document(site: SiteId, seed_site: SiteId, wdoc: &WordDocument) -> Self {
        let mut doc = Self::new(seed_site);
        let mut p_idx = 0usize;
        for block in &wdoc.body.blocks {
            if let Block::Paragraph(para) = block {
                let pid = doc.local_insert_paragraph_at(p_idx).0;
                doc.import_paragraph_content(pid, para);
                p_idx += 1;
            }
        }
        doc.rebind_site(site);
        doc
    }

    /// Returns this replica's site identifier.
    #[inline]
    pub const fn site(&self) -> SiteId {
        self.site
    }

    /// Returns this replica's vector clock.
    #[inline]
    pub fn vector_clock(&self) -> &VectorClock {
        &self.vclock
    }

    /// Returns this replica's Lamport clock.
    #[inline]
    pub const fn lamport_clock(&self) -> u64 {
        self.lamport.0
    }

    /// Returns visible paragraph IDs in document order.
    pub fn visible_paragraph_ids(&self) -> Vec<ElemId> {
        self.para_order
            .iter()
            .copied()
            .filter(|id| self.paragraphs.get(id).map(|p| !p.deleted).unwrap_or(false))
            .collect()
    }

    /// Returns a reference to a paragraph by its `ElemId`.
    pub fn paragraph(&self, para_id: ElemId) -> Option<&RichCrdtParagraph> {
        self.paragraphs.get(&para_id)
    }

    /// Returns plain text of all visible paragraphs in document order.
    pub fn plain_paragraphs(&self) -> Vec<String> {
        self.visible_paragraph_ids()
            .into_iter()
            .filter_map(|id| self.paragraphs.get(&id).map(|p| p.text.to_plain_string()))
            .collect()
    }

    /// Materializes this CRDT document into a lossless OOXML `WordDocument`.
    pub fn to_word_document(&self) -> WordDocument {
        let mut blocks = Vec::new();
        for pid in self.visible_paragraph_ids() {
            if let Some(p) = self.paragraphs.get(&pid) {
                blocks.push(Block::Paragraph(p.to_ooxml_paragraph()));
            }
        }
        WordDocument {
            declaration: Some(
                "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>".to_string(),
            ),
            root_qname: "w:document".to_string(),
            root_attrs: Vec::new(),
            namespaces: Default::default(),
            pre_body_elements: Vec::new(),
            body: docx4_model::Body {
                attrs: Vec::new(),
                blocks,
                final_sect_pr: None,
            },
            post_body_elements: Vec::new(),
        }
    }

    /// Inserts a new empty paragraph at visible index `visible_idx`.
    pub(crate) fn local_insert_paragraph_at(&mut self, visible_idx: usize) -> (ElemId, RichCrdtOp) {
        let vis = self.visible_paragraph_ids();
        let after_para = if visible_idx == 0 || vis.is_empty() {
            ElemId::ROOT
        } else {
            vis[(visible_idx - 1).min(vis.len() - 1)]
        };
        let clock = self.lamport.tick();
        let seq = self.vclock.increment(self.site);
        let para_id = ElemId::new(clock, self.site);
        let op = RichCrdtOp::InsertParagraph {
            para_id,
            after_para,
            site_seq: seq,
        };
        self.integrate_insert_paragraph(para_id, after_para);
        self.op_log.push((self.site, seq, op.clone()));
        (para_id, op)
    }

    /// Tombstones a paragraph by ID.
    pub fn local_delete_paragraph(&mut self, para_id: ElemId) -> Option<RichCrdtOp> {
        if !self.paragraphs.contains_key(&para_id) {
            return None;
        }
        let clock = self.lamport.tick();
        let seq = self.vclock.increment(self.site);
        let deleted_at = ElemId::new(clock, self.site);
        let op = RichCrdtOp::DeleteParagraph {
            para_id,
            deleted_at,
            site_seq: seq,
        };
        self.integrate_delete_paragraph(para_id, deleted_at);
        self.op_log.push((self.site, seq, op.clone()));
        Some(op)
    }

    /// Inserts UTF-8 text into `para_id` at `utf8_offset`.
    pub fn local_insert_text(
        &mut self,
        para_id: ElemId,
        utf8_offset: usize,
        text: &str,
    ) -> Option<RichCrdtOp> {
        let para = self.paragraphs.get_mut(&para_id)?;
        let rga_op = para.text.local_insert_str(utf8_offset, text);
        self.lamport.witness(rga_op.max_lamport());
        let seq = self.vclock.increment(self.site);
        let op = RichCrdtOp::TextOp {
            para_id,
            op: rga_op,
            site_seq: seq,
        };
        self.op_log.push((self.site, seq, op.clone()));
        Some(op)
    }

    /// Deletes visible UTF-8 range `[start_utf8, end_utf8)` inside `para_id`.
    pub fn local_delete_text(
        &mut self,
        para_id: ElemId,
        start_utf8: usize,
        end_utf8: usize,
    ) -> Option<RichCrdtOp> {
        let para = self.paragraphs.get_mut(&para_id)?;
        let rga_op = para.text.local_delete_utf8_range(start_utf8, end_utf8);
        self.lamport.witness(rga_op.max_lamport());
        let seq = self.vclock.increment(self.site);
        let op = RichCrdtOp::TextOp {
            para_id,
            op: rga_op,
            site_seq: seq,
        };
        self.op_log.push((self.site, seq, op.clone()));
        Some(op)
    }

    /// Adds a Peritext formatting mark over visible UTF-8 range `[start_utf8, end_utf8)`.
    pub fn local_format_range(
        &mut self,
        para_id: ElemId,
        start_utf8: usize,
        end_utf8: usize,
        attr: MarkAttr,
        value: MarkValue,
    ) -> Option<RichCrdtOp> {
        let para = self.paragraphs.get(&para_id)?;
        if start_utf8 >= end_utf8 {
            return None;
        }
        let start_anchor = match para.text.elem_id_at_utf8_offset(start_utf8) {
            Some(id) => MarkAnchor::Before(id),
            None => MarkAnchor::StartOfParagraph,
        };
        let end_anchor = match para.text.elem_id_at_utf8_offset(end_utf8) {
            Some(id) => MarkAnchor::Before(id),
            None => MarkAnchor::EndOfParagraph,
        };
        let clock = self.lamport.tick();
        let seq = self.vclock.increment(self.site);
        let mark = FormatMark {
            id: ElemId::new(clock, self.site),
            attr,
            value,
            start: start_anchor,
            end: end_anchor,
            expand: attr.default_expand(),
        };
        let op = RichCrdtOp::AddFormatMark {
            para_id,
            mark: mark.clone(),
            site_seq: seq,
        };
        if let Some(p) = self.paragraphs.get_mut(&para_id) {
            p.marks.insert(mark.id, mark);
        }
        self.op_log.push((self.site, seq, op.clone()));
        Some(op)
    }

    /// Updates a paragraph-level LWW property register.
    pub fn local_set_para_prop(
        &mut self,
        para_id: ElemId,
        update: ParaPropUpdate,
    ) -> Option<RichCrdtOp> {
        if !self.paragraphs.contains_key(&para_id) {
            return None;
        }
        let clock = self.lamport.tick();
        let seq = self.vclock.increment(self.site);
        let version = ElemId::new(clock, self.site);
        let op = RichCrdtOp::SetParaProp {
            para_id,
            version,
            update: update.clone(),
            site_seq: seq,
        };
        self.integrate_para_prop(para_id, version, &update);
        self.op_log.push((self.site, seq, op.clone()));
        Some(op)
    }

    /// Applies a remote `RichCrdtOp` idempotently.
    pub fn apply_remote_op(&mut self, op: &RichCrdtOp) -> bool {
        match op {
            RichCrdtOp::InsertParagraph {
                para_id,
                after_para,
                site_seq,
            } => self.apply_remote_insert_para(*para_id, *after_para, *site_seq, op),
            RichCrdtOp::DeleteParagraph {
                para_id,
                deleted_at,
                site_seq,
            } => self.apply_remote_delete_para(*para_id, *deleted_at, *site_seq, op),
            RichCrdtOp::TextOp {
                para_id,
                op: rga_op,
                site_seq,
            } => self.apply_remote_text_op(*para_id, rga_op, *site_seq, op),
            RichCrdtOp::AddFormatMark {
                para_id,
                mark,
                site_seq,
            } => self.apply_remote_mark_op(*para_id, mark, *site_seq, op),
            RichCrdtOp::SetParaProp {
                para_id,
                version,
                update,
                site_seq,
            } => self.apply_remote_prop_op(*para_id, *version, update, *site_seq, op),
            RichCrdtOp::Batch(ops) => {
                let mut any = false;
                for sub in ops {
                    if self.apply_remote_op(sub) {
                        any = true;
                    }
                }
                any
            }
        }
    }

    fn apply_remote_insert_para(
        &mut self,
        para_id: ElemId,
        after_para: ElemId,
        site_seq: u64,
        op: &RichCrdtOp,
    ) -> bool {
        self.lamport.witness(para_id.clock);
        self.vclock.observe(para_id.site, site_seq);
        let changed = self.integrate_insert_paragraph(para_id, after_para);
        if changed {
            self.op_log.push((para_id.site, site_seq, op.clone()));
        }
        changed
    }

    fn apply_remote_delete_para(
        &mut self,
        para_id: ElemId,
        deleted_at: ElemId,
        site_seq: u64,
        op: &RichCrdtOp,
    ) -> bool {
        self.lamport.witness(deleted_at.clock);
        self.vclock.observe(deleted_at.site, site_seq);
        let changed = self.integrate_delete_paragraph(para_id, deleted_at);
        if changed {
            self.op_log.push((deleted_at.site, site_seq, op.clone()));
        }
        changed
    }

    fn apply_remote_text_op(
        &mut self,
        para_id: ElemId,
        rga_op: &RgaOp,
        site_seq: u64,
        op: &RichCrdtOp,
    ) -> bool {
        self.lamport.witness(rga_op.max_lamport());
        let site = extract_rga_op_site(rga_op);
        if let Some(s) = site {
            self.vclock.observe(s, site_seq);
        }
        let changed = self
            .paragraphs
            .get_mut(&para_id)
            .map(|p| p.text.apply_remote_op(rga_op))
            .unwrap_or(false);
        if changed {
            if let Some(s) = site {
                self.op_log.push((s, site_seq, op.clone()));
            }
        }
        changed
    }

    fn apply_remote_mark_op(
        &mut self,
        para_id: ElemId,
        mark: &FormatMark,
        site_seq: u64,
        op: &RichCrdtOp,
    ) -> bool {
        self.lamport.witness(mark.id.clock);
        self.vclock.observe(mark.id.site, site_seq);
        let changed = self
            .paragraphs
            .get_mut(&para_id)
            .map(|p| p.marks.insert(mark.id, mark.clone()).is_none())
            .unwrap_or(false);
        if changed {
            self.op_log.push((mark.id.site, site_seq, op.clone()));
        }
        changed
    }

    fn apply_remote_prop_op(
        &mut self,
        para_id: ElemId,
        version: ElemId,
        update: &ParaPropUpdate,
        site_seq: u64,
        op: &RichCrdtOp,
    ) -> bool {
        self.lamport.witness(version.clock);
        self.vclock.observe(version.site, site_seq);
        let changed = self.integrate_para_prop(para_id, version, update);
        if changed {
            self.op_log.push((version.site, site_seq, op.clone()));
        }
        changed
    }

    /// Runs stability-horizon tombstone GC across all paragraphs in this document.
    pub fn gc_tombstones(&mut self, horizon: &VectorClock) -> TombstoneGcStats {
        let mut total = TombstoneGcStats::default();
        for p in self.paragraphs.values_mut() {
            let st = p.text.gc_tombstones(horizon);
            total.inspected += st.inspected;
            total.collected += st.collected;
            total.retained_tombstones += st.retained_tombstones;
            total.reanchored_origins += st.reanchored_origins;
        }
        total
    }

    /// Extracts all document operations missing from `remote_clock`.
    pub fn extract_delta_since(&self, remote_clock: &VectorClock) -> Vec<RichCrdtOp> {
        let mut out = Vec::new();
        for (site, seq, op) in &self.op_log {
            if *seq > remote_clock.get(*site) {
                out.push(op.clone());
            }
        }
        out
    }

    fn integrate_insert_paragraph(&mut self, para_id: ElemId, after_para: ElemId) -> bool {
        if self.paragraphs.contains_key(&para_id) {
            return false;
        }
        let start = if after_para == ElemId::ROOT {
            0
        } else {
            self.para_order
                .iter()
                .position(|&id| id == after_para)
                .map(|i| i + 1)
                .unwrap_or(0)
        };
        let mut pos = start;
        while pos < self.para_order.len() {
            if self.para_order[pos].precedes_rga_sibling(para_id) {
                pos += 1;
            } else {
                break;
            }
        }
        self.para_order.insert(pos, para_id);
        self.para_origins.insert(para_id, after_para);
        self.paragraphs
            .insert(para_id, RichCrdtParagraph::new(para_id, self.site));
        true
    }

    fn integrate_delete_paragraph(&mut self, para_id: ElemId, deleted_at: ElemId) -> bool {
        let Some(p) = self.paragraphs.get_mut(&para_id) else {
            return false;
        };
        if p.deleted {
            return false;
        }
        p.deleted = true;
        p.deleted_at = Some(deleted_at);
        true
    }

    fn integrate_para_prop(
        &mut self,
        para_id: ElemId,
        version: ElemId,
        update: &ParaPropUpdate,
    ) -> bool {
        let Some(p) = self.paragraphs.get_mut(&para_id) else {
            return false;
        };
        match update {
            ParaPropUpdate::StyleId(v) => p.props.style_id.apply(v.clone(), version),
            ParaPropUpdate::Justification(v) => p.props.justification.apply(*v, version),
            ParaPropUpdate::KeepNext(v) => p.props.keep_next.apply(*v, version),
            ParaPropUpdate::KeepLines(v) => p.props.keep_lines.apply(*v, version),
            ParaPropUpdate::PageBreakBefore(v) => p.props.page_break_before.apply(*v, version),
            ParaPropUpdate::ShadingFillHex(v) => p.props.shading_fill_hex.apply(v.clone(), version),
            ParaPropUpdate::Numbering(nid, ilvl) => {
                let a = p.props.num_id.apply(*nid, version);
                let b = p.props.num_ilvl.apply(*ilvl, version);
                a || b
            }
        }
    }

    fn import_paragraph_content(&mut self, pid: ElemId, para: &Paragraph) {
        let ver = ElemId::new(self.lamport.tick(), self.site);
        if let Some(p) = self.paragraphs.get_mut(&pid) {
            p.props = CrdtParagraphProps::from_ooxml(&para.props, ver);
        }
        let mut cursor = 0usize;
        for node in &para.inlines {
            if let InlineNode::Run(run) = node {
                let txt: String = run
                    .items
                    .iter()
                    .filter_map(|it| match it {
                        RunItem::Text(t) => Some(t.as_str()),
                        _ => None,
                    })
                    .collect();
                if txt.is_empty() {
                    continue;
                }
                let start = cursor;
                let end = cursor + txt.len();
                if self.local_insert_text(pid, start, &txt).is_some() {
                    self.emit_run_prop_marks(pid, start, end, &run.props);
                }
                cursor = end;
            }
        }
    }

    fn emit_run_prop_marks(&mut self, pid: ElemId, start: usize, end: usize, rpr: &RunProps) {
        let mut pending: Vec<(MarkAttr, MarkValue)> = Vec::new();
        if let Some(b) = rpr.bold {
            pending.push((MarkAttr::Bold, MarkValue::Flag(b)));
        }
        if let Some(i) = rpr.italic {
            pending.push((MarkAttr::Italic, MarkValue::Flag(i)));
        }
        if let Some(u) = &rpr.underline {
            pending.push((MarkAttr::Underline, MarkValue::Flag(u.is_active())));
        }
        if let Some(s) = rpr.strike {
            pending.push((MarkAttr::Strike, MarkValue::Flag(s)));
        }
        if let Some(c) = &rpr.color_hex {
            pending.push((MarkAttr::ColorHex, MarkValue::Color(Some(c.clone()))));
        }
        if let Some(sz) = rpr.size_hps {
            pending.push((MarkAttr::FontSizeHps, MarkValue::SizeHps(Some(sz.0))));
        }
        for (attr, val) in pending {
            self.local_format_range(pid, start, end, attr, val);
        }
    }

    fn rebind_site(&mut self, site: SiteId) {
        self.site = site;
        for p in self.paragraphs.values_mut() {
            let cloned = clone_rga_for_site(&p.text, site);
            p.text = cloned;
        }
    }
}

fn clone_rga_for_site(src: &RgaTextCrdt, target_site: SiteId) -> RgaTextCrdt {
    let mut dst = RgaTextCrdt::new(target_site);
    let delta = src.extract_delta_since(&VectorClock::new());
    for op in delta {
        dst.apply_remote_op(&op);
    }
    dst
}

fn extract_rga_op_site(op: &RgaOp) -> Option<SiteId> {
    match op {
        RgaOp::Insert { id, .. } => Some(id.site),
        RgaOp::Delete { deleted_at, .. } => Some(deleted_at.site),
        RgaOp::Batch(ops) => ops.first().and_then(extract_rga_op_site),
    }
}

fn apply_mark_winners_to_run_props(winners: &BTreeMap<MarkAttr, (ElemId, &MarkValue)>) -> RunProps {
    let mut rp = RunProps::default();
    if winners.is_empty() {
        return rp;
    }
    rp.present = true;
    for (&attr, &(_, val)) in winners {
        apply_single_mark_value(&mut rp, attr, val);
    }
    rp
}

fn apply_single_mark_value(rp: &mut RunProps, attr: MarkAttr, val: &MarkValue) {
    match (attr, val) {
        (MarkAttr::Bold, MarkValue::Flag(v)) => rp.bold = Some(*v),
        (MarkAttr::Italic, MarkValue::Flag(v)) => rp.italic = Some(*v),
        (MarkAttr::Strike, MarkValue::Flag(v)) => rp.strike = Some(*v),
        (MarkAttr::Underline, MarkValue::Flag(v)) => {
            rp.underline = if *v {
                Some(UnderlineSpec {
                    val: "single".to_string(),
                    color_hex: None,
                    theme_color: None,
                    theme_tint: None,
                    theme_shade: None,
                })
            } else {
                None
            };
        }
        (MarkAttr::ColorHex, MarkValue::Color(c)) => rp.color_hex = c.clone(),
        (MarkAttr::Highlight, MarkValue::Color(c)) => rp.highlight = c.clone(),
        (MarkAttr::ShadingHex, MarkValue::Color(c)) => rp.shading_fill_hex = c.clone(),
        (MarkAttr::FontSizeHps, MarkValue::SizeHps(sz)) => match sz {
            Some(val) => {
                rp.size_hps = Some(Default::default());
                if let Some(slot) = rp.size_hps.as_mut() {
                    slot.0 = *val;
                }
            }
            None => rp.size_hps = None,
        },
        (MarkAttr::FontFamily, MarkValue::FontName(name)) => {
            rp.fonts = name.as_ref().map(|n| FontSlots {
                ascii: Some(n.clone()),
                h_ansi: Some(n.clone()),
                east_asia: Some(n.clone()),
                ..FontSlots::default()
            });
        }
        (MarkAttr::VertAlign, MarkValue::VertAlign(va)) => rp.vert_align = *va,
        _ => {}
    }
}
