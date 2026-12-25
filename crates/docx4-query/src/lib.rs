// SPDX-License-Identifier: MIT OR Apache-2.0
//! Phase 4 Cost-Based Document Query Optimizer for `docx4`.
//! Combines:
//! 1. Story Projection Pushdown (never decompresses or parses untouched OPC XML stories)
//! 2. O(1) Secondary Hash-Index Access Path (`DocumentSecondaryIndex` for bookmark/comment IDs)
//! 3. Cardinality-Ordered Roaring-Style `BitChunk64` Inverted Index Joins (`InvertedBitmapIndex`:
//!    sorts all 29 structural flag, author, style, list `numId`, math/textbox, and token postings
//!    by hardware `POPCNT` cardinality, intersects the rarest 64-bit bitmap chunks first, and
//!    short-circuits empty chunks)
//! 4. 64-bit `BlockSummaryMask` (32-bit Zone-Map + 32-bit 2-hash Bloom filter) fallback scan
//! 5. Selectivity-ordered residual verification + SQL-style `ExplainAnalyze` telemetry.

#![forbid(unsafe_code)]

use docx4_model::OpcPackageModelExt;
mod bloom256;
mod bm25_index;
mod optimizer;
mod range_spatial;
mod selector_ast;
mod style_cascade_cache;

pub use bloom256::{Bloom256, Bloom256Table};
pub use bm25_index::{Bm25Params, InvertedTextIndex, TermPosting};
pub use optimizer::{
    CandidatePlanEvaluation, CostModel, DocQueryOptimizer, DocStats, OptQueryHit, OptQueryResult,
    PhysicalPlanOp, PlanCostBreakdown, PlanTreeNode, QueryPlanExplanation,
};
pub use range_spatial::{BBox2D, IntervalTree, SpanInterval, SpatialEntry, SpatialGrid2D};
pub use selector_ast::{
    extract_pushdown_predicates, parse_selector, AggregationSpec, AtomicPredicate, CompareOp,
    NodeKindFilter, OptQuery, PredicateExpr, ProjectionField, SelectorParseError,
};
pub use style_cascade_cache::{
    ResolvedBlockStyle, StyleCacheDecision, StyleCacheStats, StyleCacheWorkload, StyleCascadeCache,
    StyleCascadeCachePolicy,
};

use std::collections::HashMap;

use docx4_chart::parse_chart_space_xml;
use docx4_drawing::extract_smartart_plain_tokens;
use docx4_model::{
    extract_drawing_spec, parse_block, Block, InlineNode, Paragraph, StoryKind, WordDocument,
};
use docx4_omml::extract_omml_plain_tokens;
use docx4_opc::OpcPackage;
use docx4_units::{BitChunk64, BlockSummaryMask};
use docx4_xml::XmlLimits;

pub const STORY_MAIN: u8 = 1 << 0;
pub const STORY_HEADERS: u8 = 1 << 1;
pub const STORY_FOOTERS: u8 = 1 << 2;
pub const STORY_FOOTNOTES: u8 = 1 << 3;
pub const STORY_ENDNOTES: u8 = 1 << 4;
pub const STORY_COMMENTS: u8 = 1 << 5;
pub const STORY_ALL: u8 =
    STORY_MAIN | STORY_HEADERS | STORY_FOOTERS | STORY_FOOTNOTES | STORY_ENDNOTES | STORY_COMMENTS;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccessPathKind {
    SecondaryBookmarkHashIndex,
    CardinalityOrderedBitmapJoin,
    BitmaskZoneMapAndBloomScan,
    FullStorySequentialScan,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ExplainAnalyze {
    pub access_path: AccessPathKind,
    pub required_flags: u32,
    pub required_bloom_bits: u32,
    pub estimated_cost: f64,
    pub rarest_posting_cardinality: Option<u32>,
    pub bitmap_intersections_run: usize,
    pub stories_considered: usize,
    pub stories_pruned_cold: usize,
    pub blocks_considered: usize,
    pub blocks_pruned_by_64bit_mask: usize,
    pub blocks_bloom_false_positives: usize,
    pub blocks_matched: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueryHit {
    pub story: StoryKind,
    pub story_part: String,
    pub block_index: usize,
    pub style_id: Option<String>,
    pub text_preview: String,
}

#[derive(Debug, Clone)]
pub struct QueryResult {
    pub hits: Vec<QueryHit>,
    pub explain: ExplainAnalyze,
}

#[derive(Debug, Clone, Default)]
pub struct DocumentSecondaryIndex {
    pub bookmark_to_block: HashMap<String, usize>,
    pub comment_id_to_block: HashMap<String, usize>,
    pub external_part_texts: HashMap<usize, String>,
    pub inverted: InvertedBitmapIndex,
}

/// Sparse 64-bit chunked (`BitChunk64`) inverted index over all 29 structural flags, authors,
/// styles, numbering `numId`, Office Math (`m:oMath`) tokens, DrawingML textbox tokens, and prose tokens.
#[derive(Debug, Clone)]
pub struct InvertedBitmapIndex {
    pub total_blocks: u32,
    pub flag_postings: [BitChunk64; BlockSummaryMask::NUM_INDEXED_FLAGS],
    pub author_postings: HashMap<String, BitChunk64>,
    pub style_postings: HashMap<String, BitChunk64>,
    pub num_id_postings: HashMap<i32, BitChunk64>,
    pub token_postings: HashMap<String, BitChunk64>,
}

impl Default for InvertedBitmapIndex {
    fn default() -> Self {
        Self {
            total_blocks: 0,
            flag_postings: std::array::from_fn(|_| BitChunk64::new()),
            author_postings: HashMap::new(),
            style_postings: HashMap::new(),
            num_id_postings: HashMap::new(),
            token_postings: HashMap::new(),
        }
    }
}

impl InvertedBitmapIndex {
    pub fn build(doc: &WordDocument) -> Self {
        let mut idx = Self {
            total_blocks: doc.body.blocks.len() as u32,
            ..Self::default()
        };
        let valid_flag_mask: u32 = (1u32 << BlockSummaryMask::NUM_INDEXED_FLAGS) - 1;

        for (b_usize, block) in doc.body.blocks.iter().enumerate() {
            let bid = b_usize as u32;
            let flags = block.summary_mask().flags();
            let mut f_bits = flags & valid_flag_mask;
            while f_bits != 0 {
                let bit_pos = f_bits.trailing_zeros() as usize;
                idx.flag_postings[bit_pos].insert(bid);
                f_bits &= f_bits - 1;
            }

            match block {
                Block::Paragraph(p) => index_paragraph_postings(&mut idx, bid, p),
                Block::Table(t) => {
                    for row in &t.rows {
                        for cell in &row.cells {
                            for cb in &cell.blocks {
                                if let Block::Paragraph(cp) = cb {
                                    index_paragraph_postings(&mut idx, bid, cp);
                                }
                            }
                        }
                    }
                }
                Block::Opaque(el)
                    if el.local_name() == "oMathPara" || el.local_name() == "oMath" =>
                {
                    let mt = extract_omml_plain_tokens(el);
                    for tok in tokenize_index_terms(&mt) {
                        idx.token_postings.entry(tok).or_default().insert(bid);
                    }
                }
                Block::Sdt(sdt) => {
                    for cb in &sdt.blocks {
                        if let Block::Paragraph(cp) = cb {
                            index_paragraph_postings(&mut idx, bid, cp);
                        }
                    }
                }
                Block::Opaque(_) => {}
            }
        }
        idx
    }
}

fn index_paragraph_postings(idx: &mut InvertedBitmapIndex, bid: u32, p: &Paragraph) {
    if let Some(sid) = &p.props.style_id {
        idx.style_postings
            .entry(sid.to_ascii_lowercase())
            .or_default()
            .insert(bid);
    }
    if let Some(nid) = p.props.num_id {
        if nid > 0 {
            idx.num_id_postings.entry(nid).or_default().insert(bid);
        }
    }
    for node in &p.inlines {
        match node {
            InlineNode::Run(r) => index_run_tokens(idx, bid, r),
            InlineNode::Inserted { meta, runs, .. }
            | InlineNode::Deleted { meta, runs, .. }
            | InlineNode::MovedFrom { meta, runs, .. }
            | InlineNode::MovedTo { meta, runs, .. } => {
                idx.author_postings
                    .entry(meta.author.to_ascii_lowercase())
                    .or_default()
                    .insert(bid);
                for r in runs {
                    index_run_tokens(idx, bid, r);
                }
            }
            InlineNode::Hyperlink(hl) => index_inline_slice_postings(idx, bid, &hl.children),
            InlineNode::SimpleField(fld) => index_inline_slice_postings(idx, bid, &fld.children),
            InlineNode::Sdt(sdt) => index_inline_slice_postings(idx, bid, &sdt.children),
            InlineNode::SmartTag(st) => index_inline_slice_postings(idx, bid, &st.children),
            InlineNode::Opaque(el) if el.qname == "w:hyperlink" || el.qname == "w:fldSimple" => {
                for r in docx4_model::extract_child_runs_from_element(el) {
                    index_run_tokens(idx, bid, &r);
                }
            }
            InlineNode::Opaque(el)
                if el.local_name() == "oMathPara" || el.local_name() == "oMath" =>
            {
                let mt = extract_omml_plain_tokens(el);
                for tok in tokenize_index_terms(&mt) {
                    idx.token_postings.entry(tok).or_default().insert(bid);
                }
            }
            _ => {}
        }
    }
}

fn index_inline_slice_postings(idx: &mut InvertedBitmapIndex, bid: u32, inlines: &[InlineNode]) {
    for node in inlines {
        match node {
            InlineNode::Run(r) => index_run_tokens(idx, bid, r),
            InlineNode::Inserted { meta, runs, .. }
            | InlineNode::Deleted { meta, runs, .. }
            | InlineNode::MovedFrom { meta, runs, .. }
            | InlineNode::MovedTo { meta, runs, .. } => {
                idx.author_postings
                    .entry(meta.author.to_ascii_lowercase())
                    .or_default()
                    .insert(bid);
                for r in runs {
                    index_run_tokens(idx, bid, r);
                }
            }
            InlineNode::Hyperlink(hl) => index_inline_slice_postings(idx, bid, &hl.children),
            InlineNode::SimpleField(fld) => index_inline_slice_postings(idx, bid, &fld.children),
            InlineNode::Sdt(sdt) => index_inline_slice_postings(idx, bid, &sdt.children),
            InlineNode::SmartTag(st) => index_inline_slice_postings(idx, bid, &st.children),
            _ => {}
        }
    }
}

fn index_run_tokens(idx: &mut InvertedBitmapIndex, bid: u32, r: &docx4_model::Run) {
    for item in &r.items {
        match item {
            docx4_model::RunItem::Text(t) | docx4_model::RunItem::DeletedText(t) => {
                for tok in tokenize_index_terms(t) {
                    idx.token_postings.entry(tok).or_default().insert(bid);
                }
            }
            docx4_model::RunItem::Opaque(el)
                if el.qname == "w:drawing" || el.qname == "mc:AlternateContent" =>
            {
                if let Some(ds) = extract_drawing_spec(el) {
                    if let Some(vs) = &ds.vector_scene {
                        for sh in &vs.shapes {
                            if let Some(tb) = &sh.textbox {
                                for pel in &tb.paragraph_elements {
                                    if let Block::Paragraph(tp) = parse_block(pel) {
                                        index_paragraph_postings(idx, bid, &tp);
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

fn tokenize_index_terms(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for ch in text.chars() {
        if ch.is_alphanumeric()
            || ('\u{AC00}'..='\u{D7AF}').contains(&ch)
            || ('\u{0391}'..='\u{03C9}').contains(&ch)
            || matches!(ch, '∑' | '∫' | '∏' | '√')
        {
            for lc in ch.to_lowercase() {
                cur.push(lc);
            }
        } else if !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

impl DocumentSecondaryIndex {
    pub fn build(doc: &WordDocument) -> Self {
        Self::build_with_package(doc, None)
    }

    pub fn build_with_package(doc: &WordDocument, opc: Option<&OpcPackage>) -> Self {
        let mut inverted = InvertedBitmapIndex::build(doc);
        let mut external_part_texts = HashMap::new();
        if let Some(pkg) = opc {
            for (b_i, block) in doc.body.blocks.iter().enumerate() {
                if block
                    .summary_mask()
                    .may_match(BlockSummaryMask::HAS_CHART, 0)
                    || block
                        .summary_mask()
                        .may_match(BlockSummaryMask::HAS_SMARTART, 0)
                {
                    let ext = collect_block_external_part_text(block, pkg);
                    if !ext.is_empty() {
                        let bid = b_i as u32;
                        if ext.chars().any(|c| ('\u{AC00}'..='\u{D7AF}').contains(&c)) {
                            let h_pos = BlockSummaryMask::HAS_HANGUL.trailing_zeros() as usize;
                            inverted.flag_postings[h_pos].insert(bid);
                        }
                        for tok in tokenize_index_terms(&ext) {
                            inverted.token_postings.entry(tok).or_default().insert(bid);
                        }
                        external_part_texts.insert(b_i, ext);
                    }
                }
            }
        }
        let mut idx = Self {
            bookmark_to_block: HashMap::new(),
            comment_id_to_block: HashMap::new(),
            external_part_texts,
            inverted,
        };
        for (b_i, block) in doc.body.blocks.iter().enumerate() {
            if !block
                .summary_mask()
                .may_match(BlockSummaryMask::HAS_BOOKMARK, 0)
                && !block
                    .summary_mask()
                    .may_match(BlockSummaryMask::HAS_COMMENT, 0)
            {
                continue;
            }
            if let Block::Paragraph(p) = block {
                for node in &p.inlines {
                    match node {
                        InlineNode::BookmarkStart { name, .. } => {
                            idx.bookmark_to_block.insert(name.clone(), b_i);
                        }
                        InlineNode::CommentRangeStart { id, .. } => {
                            idx.comment_id_to_block.insert(id.clone(), b_i);
                        }
                        _ => {}
                    }
                }
            }
        }
        idx
    }
}

#[derive(Debug, Clone)]
pub struct DocumentQuery {
    story_mask: u8,
    required_flags: u32,
    style_id: Option<String>,
    author: Option<String>,
    bookmark_name: Option<String>,
    list_num_id: Option<i32>,
    exact_tokens: Vec<String>,
    substring: Option<String>,
    limit: Option<usize>,
    force_full_scan_for_bench: bool,
}

impl Default for DocumentQuery {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Default)]
struct ScanAcc {
    stories_considered: usize,
    stories_pruned_cold: usize,
    blocks_considered: usize,
    blocks_pruned: usize,
    bloom_fp: usize,
    hits: Vec<QueryHit>,
}

impl DocumentQuery {
    pub fn new() -> Self {
        Self {
            story_mask: STORY_MAIN,
            required_flags: 0,
            style_id: None,
            author: None,
            bookmark_name: None,
            list_num_id: None,
            exact_tokens: Vec::new(),
            substring: None,
            limit: None,
            force_full_scan_for_bench: false,
        }
    }

    pub fn disable_optimizer_pushdown(mut self) -> Self {
        self.force_full_scan_for_bench = true;
        self
    }

    pub fn in_stories(mut self, story_mask: u8) -> Self {
        self.story_mask = story_mask;
        self
    }

    pub fn in_all_stories(mut self) -> Self {
        self.story_mask = STORY_ALL;
        self
    }

    pub fn with_insertions(mut self) -> Self {
        self.required_flags |= BlockSummaryMask::HAS_INS;
        self
    }

    pub fn with_deletions(mut self) -> Self {
        self.required_flags |= BlockSummaryMask::HAS_DEL;
        self
    }

    pub fn with_comments(mut self) -> Self {
        self.required_flags |= BlockSummaryMask::HAS_COMMENT;
        self
    }

    pub fn with_footnotes(mut self) -> Self {
        self.required_flags |= BlockSummaryMask::HAS_FOOTNOTE_REF;
        self
    }

    pub fn with_tables(mut self) -> Self {
        self.required_flags |= BlockSummaryMask::HAS_TABLE;
        self
    }

    pub fn with_images(mut self) -> Self {
        self.required_flags |= BlockSummaryMask::HAS_DRAWING;
        self
    }

    pub fn with_floating_anchors(mut self) -> Self {
        self.required_flags |= BlockSummaryMask::HAS_FLOATING_ANCHOR;
        self
    }

    pub fn with_fields(mut self) -> Self {
        self.required_flags |= BlockSummaryMask::HAS_FIELD;
        self
    }

    pub fn with_numbering(mut self) -> Self {
        self.required_flags |= BlockSummaryMask::HAS_NUMBERING;
        self
    }

    pub fn with_list_num_id(mut self, num_id: i32) -> Self {
        self.required_flags |= BlockSummaryMask::HAS_NUMBERING;
        self.list_num_id = Some(num_id);
        self
    }

    pub fn with_hyperlinks(mut self) -> Self {
        self.required_flags |= BlockSummaryMask::HAS_HYPERLINK;
        self
    }

    pub fn with_outline_headings(mut self) -> Self {
        self.required_flags |= BlockSummaryMask::HAS_OUTLINE_HEADING;
        self
    }

    pub fn with_hangul(mut self) -> Self {
        self.required_flags |= BlockSummaryMask::HAS_HANGUL;
        self
    }

    /// Matches blocks containing any Office Math (`<m:oMath>` or `<m:oMathPara>`) equation.
    pub fn with_math(mut self) -> Self {
        self.required_flags |= BlockSummaryMask::HAS_OMATH;
        self
    }

    /// Matches blocks containing a display-mode Office Math paragraph (`<m:oMathPara>`).
    pub fn with_display_math(mut self) -> Self {
        self.required_flags |= BlockSummaryMask::HAS_OMATH | BlockSummaryMask::HAS_OMATH_PARA;
        self
    }

    /// Matches blocks containing a DrawingML rich textbox (`<wps:txbx><w:txbxContent>`).
    pub fn with_textboxes(mut self) -> Self {
        self.required_flags |= BlockSummaryMask::HAS_DRAWING | BlockSummaryMask::HAS_TEXTBOX;
        self
    }

    /// Matches blocks containing a hierarchical DrawingML group shape (`<wpg:wgp>`).
    pub fn with_group_shapes(mut self) -> Self {
        self.required_flags |= BlockSummaryMask::HAS_DRAWING | BlockSummaryMask::HAS_GROUP_SHAPE;
        self
    }

    /// Matches blocks containing DrawingML vector arrow shapes or connector arrowheads.
    pub fn with_vector_arrows(mut self) -> Self {
        self.required_flags |= BlockSummaryMask::HAS_DRAWING | BlockSummaryMask::HAS_VECTOR_ARROW;
        self
    }

    /// Matches blocks containing DrawingML custom vector paths (`<a:custGeom>`).
    pub fn with_custom_geometry(mut self) -> Self {
        self.required_flags |= BlockSummaryMask::HAS_DRAWING | BlockSummaryMask::HAS_CUSTOM_GEOM;
        self
    }

    pub fn with_charts(mut self) -> Self {
        self.required_flags |= BlockSummaryMask::HAS_DRAWING | BlockSummaryMask::HAS_CHART;
        self
    }

    pub fn with_smartart(mut self) -> Self {
        self.required_flags |= BlockSummaryMask::HAS_DRAWING | BlockSummaryMask::HAS_SMARTART;
        self
    }

    pub fn with_style(mut self, style_id: impl Into<String>) -> Self {
        self.required_flags |= BlockSummaryMask::HAS_CUSTOM_STYLE;
        self.style_id = Some(style_id.into());
        self
    }

    pub fn by_author(mut self, author: impl Into<String>) -> Self {
        self.author = Some(author.into());
        self
    }

    pub fn bookmark_named(mut self, name: impl Into<String>) -> Self {
        self.required_flags |= BlockSummaryMask::HAS_BOOKMARK;
        self.bookmark_name = Some(name.into());
        self
    }

    pub fn all_tokens(mut self, tokens: &[&str]) -> Self {
        for &t in tokens {
            for norm in tokenize_index_terms(t) {
                if norm.chars().any(|c| ('\u{AC00}'..='\u{D7AF}').contains(&c)) {
                    self.required_flags |= BlockSummaryMask::HAS_HANGUL;
                }
                self.exact_tokens.push(norm);
            }
        }
        self
    }

    pub fn containing_text(mut self, needle: impl Into<String>) -> Self {
        let needle = needle.into();
        if needle
            .chars()
            .any(|c| ('\u{AC00}'..='\u{D7AF}').contains(&c))
        {
            self.required_flags |= BlockSummaryMask::HAS_HANGUL;
        }
        self.substring = Some(needle);
        self
    }

    pub fn limit(mut self, max_hits: usize) -> Self {
        self.limit = Some(max_hits);
        self
    }

    fn compile_bloom_mask(&self) -> u32 {
        let mut bloom = 0u32;
        if let Some(s) = &self.style_id {
            bloom |= BlockSummaryMask::bloom_signature_for_token(s);
        }
        if let Some(a) = &self.author {
            bloom |= BlockSummaryMask::bloom_signature_for_token(a);
        }
        if let Some(bm) = &self.bookmark_name {
            bloom |= BlockSummaryMask::bloom_signature_for_token(bm);
        }
        for tok in &self.exact_tokens {
            bloom |= BlockSummaryMask::bloom_signature_for_token(tok);
        }
        if let Some(sub) = &self.substring {
            let words: Vec<&str> = sub.split_whitespace().collect();
            if words.len() >= 3 {
                for mid in &words[1..words.len() - 1] {
                    bloom |= BlockSummaryMask::bloom_signature_for_token(mid);
                }
            }
        }
        bloom
    }

    pub fn execute(
        &self,
        main_doc: &WordDocument,
        opc: Option<&OpcPackage>,
        sec_index: Option<&DocumentSecondaryIndex>,
    ) -> QueryResult {
        let bloom_bits = self.compile_bloom_mask();
        let n_main = main_doc.body.blocks.len();

        if !self.force_full_scan_for_bench && self.story_mask == STORY_MAIN {
            if let (Some(bm_name), Some(idx)) = (&self.bookmark_name, sec_index) {
                let mut hits = Vec::new();
                let mut matched = 0usize;
                if let Some(&b_idx) = idx.bookmark_to_block.get(bm_name) {
                    if let Some(block) = main_doc.body.blocks.get(b_idx) {
                        if let Some(hit) = self.verify_residual(
                            StoryKind::MainDocument,
                            "word/document.xml",
                            b_idx,
                            block,
                            opc,
                            sec_index,
                        ) {
                            matched = 1;
                            hits.push(hit);
                        }
                    }
                }
                return QueryResult {
                    hits,
                    explain: ExplainAnalyze {
                        access_path: AccessPathKind::SecondaryBookmarkHashIndex,
                        required_flags: self.required_flags,
                        required_bloom_bits: bloom_bits,
                        estimated_cost: 1.0,
                        rarest_posting_cardinality: Some(1),
                        bitmap_intersections_run: 0,
                        stories_considered: 1,
                        stories_pruned_cold: 5,
                        blocks_considered: 1,
                        blocks_pruned_by_64bit_mask: n_main.saturating_sub(1),
                        blocks_bloom_false_positives: 0,
                        blocks_matched: matched,
                    },
                };
            }

            if let Some(idx) = sec_index {
                if let Some(qr) =
                    self.try_execute_bitmap_join(main_doc, opc, idx, &idx.inverted, bloom_bits)
                {
                    return qr;
                }
            }
        }

        let mut acc = ScanAcc::default();

        if (self.story_mask & STORY_MAIN) != 0 {
            acc.stories_considered += 1;
            self.scan_blocks(
                StoryKind::MainDocument,
                "word/document.xml",
                &main_doc.body.blocks,
                bloom_bits,
                opc,
                sec_index,
                &mut acc,
            );
        } else {
            acc.stories_pruned_cold += 1;
        }

        if let Some(pkg) = opc {
            let lim = XmlLimits::default();
            let part_names: Vec<String> = pkg.entries.keys().cloned().collect();
            for p_name in &part_names {
                if p_name.starts_with("word/header") && p_name.ends_with(".xml") {
                    if (self.story_mask & STORY_HEADERS) != 0 && !self.reached_limit(&acc) {
                        acc.stories_considered += 1;
                        if let Some(b) = pkg.part_bytes(p_name) {
                            if let Ok(st) = docx4_model::HeaderFooterStory::parse_xml(b, &lim) {
                                if self.force_full_scan_for_bench
                                    || st.summary_mask.may_match(self.required_flags, bloom_bits)
                                {
                                    self.scan_blocks(
                                        StoryKind::Header,
                                        p_name,
                                        &st.blocks,
                                        bloom_bits,
                                        opc,
                                        None,
                                        &mut acc,
                                    );
                                } else {
                                    acc.blocks_considered += st.blocks.len();
                                    acc.blocks_pruned += st.blocks.len();
                                }
                            }
                        }
                    } else {
                        acc.stories_pruned_cold += 1;
                    }
                } else if p_name.starts_with("word/footer") && p_name.ends_with(".xml") {
                    if (self.story_mask & STORY_FOOTERS) != 0 && !self.reached_limit(&acc) {
                        acc.stories_considered += 1;
                        if let Some(b) = pkg.part_bytes(p_name) {
                            if let Ok(st) = docx4_model::HeaderFooterStory::parse_xml(b, &lim) {
                                if self.force_full_scan_for_bench
                                    || st.summary_mask.may_match(self.required_flags, bloom_bits)
                                {
                                    self.scan_blocks(
                                        StoryKind::Footer,
                                        p_name,
                                        &st.blocks,
                                        bloom_bits,
                                        opc,
                                        None,
                                        &mut acc,
                                    );
                                } else {
                                    acc.blocks_considered += st.blocks.len();
                                    acc.blocks_pruned += st.blocks.len();
                                }
                            }
                        }
                    } else {
                        acc.stories_pruned_cold += 1;
                    }
                }
            }

            if pkg.part_bytes("word/footnotes.xml").is_some() {
                if (self.story_mask & STORY_FOOTNOTES) != 0 && !self.reached_limit(&acc) {
                    acc.stories_considered += 1;
                    if let Ok(Some(notes)) = pkg.load_footnotes(&lim) {
                        for entry in notes.notes.values() {
                            self.scan_blocks(
                                StoryKind::Footnotes,
                                "word/footnotes.xml",
                                &entry.blocks,
                                bloom_bits,
                                opc,
                                None,
                                &mut acc,
                            );
                        }
                    }
                } else {
                    acc.stories_pruned_cold += 1;
                }
            }

            if pkg.part_bytes("word/endnotes.xml").is_some() {
                if (self.story_mask & STORY_ENDNOTES) != 0 && !self.reached_limit(&acc) {
                    acc.stories_considered += 1;
                    if let Ok(Some(notes)) = pkg.load_endnotes(&lim) {
                        for entry in notes.notes.values() {
                            self.scan_blocks(
                                StoryKind::Endnotes,
                                "word/endnotes.xml",
                                &entry.blocks,
                                bloom_bits,
                                opc,
                                None,
                                &mut acc,
                            );
                        }
                    }
                } else {
                    acc.stories_pruned_cold += 1;
                }
            }

            if pkg.part_bytes("word/comments.xml").is_some() {
                if (self.story_mask & STORY_COMMENTS) != 0 && !self.reached_limit(&acc) {
                    acc.stories_considered += 1;
                    if let Ok(Some(comments)) = pkg.load_comments(&lim) {
                        for (c_idx, id) in comments.order.iter().enumerate() {
                            if self.reached_limit(&acc) {
                                break;
                            }
                            if let Some(cm) = comments.comments.get(id) {
                                acc.blocks_considered += 1;
                                if !self.force_full_scan_for_bench
                                    && !cm.summary_mask.may_match(self.required_flags, bloom_bits)
                                {
                                    acc.blocks_pruned += 1;
                                    continue;
                                }
                                if let Some(req_author) = &self.author {
                                    if !cm.author.eq_ignore_ascii_case(req_author) {
                                        let author_match_inside = cm.blocks.iter().any(|b| {
                                            if let Block::Paragraph(p) = b {
                                                paragraph_has_author(p, req_author)
                                            } else {
                                                false
                                            }
                                        });
                                        if !author_match_inside {
                                            acc.bloom_fp += 1;
                                            continue;
                                        }
                                    }
                                }
                                let joined_text: String = cm
                                    .blocks
                                    .iter()
                                    .filter_map(|b| match b {
                                        Block::Paragraph(p) => Some(p.plain_text()),
                                        _ => None,
                                    })
                                    .collect::<Vec<_>>()
                                    .join(" ");
                                if let Some(sub) = &self.substring {
                                    if !joined_text.to_lowercase().contains(&sub.to_lowercase()) {
                                        acc.bloom_fp += 1;
                                        continue;
                                    }
                                }
                                acc.hits.push(QueryHit {
                                    story: StoryKind::Comments,
                                    story_part: "word/comments.xml".to_string(),
                                    block_index: c_idx,
                                    style_id: None,
                                    text_preview: truncate_preview(&joined_text, 96),
                                });
                            }
                        }
                    }
                } else {
                    acc.stories_pruned_cold += 1;
                }
            }
        }

        let access_path =
            if self.force_full_scan_for_bench || (self.required_flags == 0 && bloom_bits == 0) {
                AccessPathKind::FullStorySequentialScan
            } else {
                AccessPathKind::BitmaskZoneMapAndBloomScan
            };

        let matched = acc.hits.len();
        let est_cost = if access_path == AccessPathKind::FullStorySequentialScan {
            (acc.blocks_considered as f64) * 10.0
        } else {
            (acc.blocks_considered as f64) * 0.15
                + ((acc.blocks_considered - acc.blocks_pruned) as f64) * 8.0
        };

        QueryResult {
            hits: acc.hits,
            explain: ExplainAnalyze {
                access_path,
                required_flags: self.required_flags,
                required_bloom_bits: bloom_bits,
                estimated_cost: est_cost,
                rarest_posting_cardinality: None,
                bitmap_intersections_run: 0,
                stories_considered: acc.stories_considered,
                stories_pruned_cold: acc.stories_pruned_cold,
                blocks_considered: acc.blocks_considered,
                blocks_pruned_by_64bit_mask: acc.blocks_pruned,
                blocks_bloom_false_positives: acc.bloom_fp,
                blocks_matched: matched,
            },
        }
    }

    fn try_execute_bitmap_join(
        &self,
        main_doc: &WordDocument,
        opc: Option<&OpcPackage>,
        sec_index: &DocumentSecondaryIndex,
        inv: &InvertedBitmapIndex,
        bloom_bits: u32,
    ) -> Option<QueryResult> {
        let mut postings: Vec<&BitChunk64> = Vec::new();
        let valid_flag_mask: u32 = (1u32 << BlockSummaryMask::NUM_INDEXED_FLAGS) - 1;

        let mut f_bits = self.required_flags & valid_flag_mask;
        while f_bits != 0 {
            let bit_pos = f_bits.trailing_zeros() as usize;
            postings.push(&inv.flag_postings[bit_pos]);
            f_bits &= f_bits - 1;
        }
        if let Some(a) = &self.author {
            match inv.author_postings.get(&a.to_ascii_lowercase()) {
                Some(bm) => postings.push(bm),
                None => {
                    return Some(self.empty_bitmap_result(main_doc.body.blocks.len(), bloom_bits))
                }
            }
        }
        if let Some(sid) = &self.style_id {
            match inv.style_postings.get(&sid.to_ascii_lowercase()) {
                Some(bm) => postings.push(bm),
                None => {
                    return Some(self.empty_bitmap_result(main_doc.body.blocks.len(), bloom_bits))
                }
            }
        }
        if let Some(nid) = self.list_num_id {
            match inv.num_id_postings.get(&nid) {
                Some(bm) => postings.push(bm),
                None => {
                    return Some(self.empty_bitmap_result(main_doc.body.blocks.len(), bloom_bits))
                }
            }
        }
        for tok in &self.exact_tokens {
            match inv.token_postings.get(tok) {
                Some(bm) => postings.push(bm),
                None => {
                    return Some(self.empty_bitmap_result(main_doc.body.blocks.len(), bloom_bits))
                }
            }
        }

        if postings.is_empty() {
            return None;
        }

        let mut keyed: Vec<(u32, &BitChunk64)> =
            postings.into_iter().map(|b| (b.cardinality(), b)).collect();
        keyed.sort_unstable_by_key(|&(c, _)| c);

        let rarest_card = keyed[0].0;
        if rarest_card == 0 {
            return Some(self.empty_bitmap_result(main_doc.body.blocks.len(), bloom_bits));
        }

        let mut acc_bm = keyed[0].1.clone();
        let mut joins_run = 0usize;
        for &(_, next_bm) in &keyed[1..] {
            acc_bm = acc_bm.intersect_and(next_bm);
            joins_run += 1;
            if acc_bm.is_empty() {
                break;
            }
        }

        let candidate_ids = acc_bm.to_vec();
        let mut hits = Vec::with_capacity(candidate_ids.len());
        let mut fp = 0usize;
        for bid in &candidate_ids {
            if let Some(lim) = self.limit {
                if hits.len() >= lim {
                    break;
                }
            }
            if let Some(block) = main_doc.body.blocks.get(*bid as usize) {
                match self.verify_residual(
                    StoryKind::MainDocument,
                    "word/document.xml",
                    *bid as usize,
                    block,
                    opc,
                    Some(sec_index),
                ) {
                    Some(h) => hits.push(h),
                    None => fp += 1,
                }
            }
        }

        let n_total = main_doc.body.blocks.len();
        let matched = hits.len();
        Some(QueryResult {
            hits,
            explain: ExplainAnalyze {
                access_path: AccessPathKind::CardinalityOrderedBitmapJoin,
                required_flags: self.required_flags,
                required_bloom_bits: bloom_bits,
                estimated_cost: (rarest_card as f64) * 0.5 + (joins_run as f64) * 1.2,
                rarest_posting_cardinality: Some(rarest_card),
                bitmap_intersections_run: joins_run,
                stories_considered: 1,
                stories_pruned_cold: 5,
                blocks_considered: candidate_ids.len(),
                blocks_pruned_by_64bit_mask: n_total.saturating_sub(candidate_ids.len()),
                blocks_bloom_false_positives: fp,
                blocks_matched: matched,
            },
        })
    }

    fn empty_bitmap_result(&self, n_total: usize, bloom_bits: u32) -> QueryResult {
        QueryResult {
            hits: Vec::new(),
            explain: ExplainAnalyze {
                access_path: AccessPathKind::CardinalityOrderedBitmapJoin,
                required_flags: self.required_flags,
                required_bloom_bits: bloom_bits,
                estimated_cost: 0.5,
                rarest_posting_cardinality: Some(0),
                bitmap_intersections_run: 0,
                stories_considered: 1,
                stories_pruned_cold: 5,
                blocks_considered: 0,
                blocks_pruned_by_64bit_mask: n_total,
                blocks_bloom_false_positives: 0,
                blocks_matched: 0,
            },
        }
    }

    #[inline]
    fn reached_limit(&self, acc: &ScanAcc) -> bool {
        match self.limit {
            Some(l) => acc.hits.len() >= l,
            None => false,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn scan_blocks(
        &self,
        story: StoryKind,
        part_name: &str,
        blocks: &[Block],
        bloom_bits: u32,
        opc: Option<&OpcPackage>,
        sec_index: Option<&DocumentSecondaryIndex>,
        acc: &mut ScanAcc,
    ) {
        for (b_idx, block) in blocks.iter().enumerate() {
            if self.reached_limit(acc) {
                break;
            }
            acc.blocks_considered += 1;
            let has_external_part = block
                .summary_mask()
                .may_match(BlockSummaryMask::HAS_CHART, 0)
                || block
                    .summary_mask()
                    .may_match(BlockSummaryMask::HAS_SMARTART, 0);
            let eff_flags = if has_external_part {
                self.required_flags & !BlockSummaryMask::HAS_HANGUL
            } else {
                self.required_flags
            };
            let eff_bloom = if has_external_part { 0 } else { bloom_bits };
            if !self.force_full_scan_for_bench
                && !block.summary_mask().may_match(eff_flags, eff_bloom)
            {
                acc.blocks_pruned += 1;
                continue;
            }
            match self.verify_residual(story, part_name, b_idx, block, opc, sec_index) {
                Some(hit) => acc.hits.push(hit),
                None => {
                    if self.required_flags != 0 || bloom_bits != 0 {
                        acc.bloom_fp += 1;
                    }
                }
            }
        }
    }

    fn verify_residual(
        &self,
        story: StoryKind,
        part_name: &str,
        b_idx: usize,
        block: &Block,
        opc: Option<&OpcPackage>,
        sec_index: Option<&DocumentSecondaryIndex>,
    ) -> Option<QueryHit> {
        let has_ext = block
            .summary_mask()
            .may_match(BlockSummaryMask::HAS_CHART, 0)
            || block
                .summary_mask()
                .may_match(BlockSummaryMask::HAS_SMARTART, 0);
        let strict_flags = if has_ext {
            self.required_flags & !BlockSummaryMask::HAS_HANGUL
        } else {
            self.required_flags
        };
        if strict_flags != 0 && (block.summary_mask().flags() & strict_flags) != strict_flags {
            return None;
        }
        match block {
            Block::Paragraph(p) => {
                if let Some(bm) = &self.bookmark_name {
                    let has_bm = p
                        .inlines
                        .iter()
                        .any(|n| matches!(n, InlineNode::BookmarkStart { name, .. } if name == bm));
                    if !has_bm {
                        return None;
                    }
                }
                if let Some(nid) = self.list_num_id {
                    if p.props.num_id != Some(nid) {
                        return None;
                    }
                }
                if let Some(req_author) = &self.author {
                    if !paragraph_has_author(p, req_author) {
                        return None;
                    }
                }
                if let Some(req_style) = &self.style_id {
                    match &p.props.style_id {
                        Some(s) if s.eq_ignore_ascii_case(req_style) => {}
                        _ => return None,
                    }
                }
                let mut text = extract_all_paragraph_text(p);
                if has_ext {
                    let ext_str = sec_index
                        .and_then(|si| si.external_part_texts.get(&b_idx).cloned())
                        .or_else(|| opc.map(|pkg| collect_block_external_part_text(block, pkg)))
                        .unwrap_or_default();
                    if !ext_str.is_empty() {
                        if !text.is_empty() {
                            text.push(' ');
                        }
                        text.push_str(&ext_str);
                    }
                    if (self.required_flags & BlockSummaryMask::HAS_HANGUL) != 0
                        && !text.chars().any(|c| ('\u{AC00}'..='\u{D7AF}').contains(&c))
                    {
                        return None;
                    }
                }
                if !self.exact_tokens.is_empty() {
                    let terms = tokenize_index_terms(&text);
                    for req_tok in &self.exact_tokens {
                        if !terms.iter().any(|t| t == req_tok) {
                            return None;
                        }
                    }
                }
                if let Some(sub) = &self.substring {
                    if !text.to_lowercase().contains(&sub.to_lowercase()) {
                        return None;
                    }
                }
                Some(QueryHit {
                    story,
                    story_part: part_name.to_string(),
                    block_index: b_idx,
                    style_id: p.props.style_id.clone(),
                    text_preview: truncate_preview(&text, 96),
                })
            }
            Block::Table(t) => {
                if self.bookmark_name.is_some()
                    || self.style_id.is_some()
                    || self.list_num_id.is_some()
                {
                    return None;
                }
                let mut agg_text = String::new();
                let mut author_ok = self.author.is_none();
                for row in &t.rows {
                    for cell in &row.cells {
                        for cb in &cell.blocks {
                            if let Block::Paragraph(cp) = cb {
                                if let Some(req_author) = &self.author {
                                    if paragraph_has_author(cp, req_author) {
                                        author_ok = true;
                                    }
                                }
                                if !agg_text.is_empty() {
                                    agg_text.push(' ');
                                }
                                agg_text.push_str(&extract_all_paragraph_text(cp));
                                if cp.summary_mask.may_match(BlockSummaryMask::HAS_CHART, 0)
                                    || cp.summary_mask.may_match(BlockSummaryMask::HAS_SMARTART, 0)
                                {
                                    if let Some(pkg) = opc {
                                        let ext = collect_paragraph_external_part_text(cp, pkg);
                                        if !ext.is_empty() {
                                            agg_text.push(' ');
                                            agg_text.push_str(&ext);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                if !author_ok {
                    return None;
                }
                if !self.exact_tokens.is_empty() {
                    let terms = tokenize_index_terms(&agg_text);
                    for req_tok in &self.exact_tokens {
                        if !terms.iter().any(|t| t == req_tok) {
                            return None;
                        }
                    }
                }
                if let Some(sub) = &self.substring {
                    if !agg_text.to_lowercase().contains(&sub.to_lowercase()) {
                        return None;
                    }
                }
                Some(QueryHit {
                    story,
                    story_part: part_name.to_string(),
                    block_index: b_idx,
                    style_id: None,
                    text_preview: truncate_preview(&agg_text, 96),
                })
            }
            Block::Opaque(el) if el.local_name() == "oMathPara" || el.local_name() == "oMath" => {
                if self.bookmark_name.is_some()
                    || self.style_id.is_some()
                    || self.list_num_id.is_some()
                    || self.author.is_some()
                {
                    return None;
                }
                let text = extract_omml_plain_tokens(el);
                if !self.exact_tokens.is_empty() {
                    let terms = tokenize_index_terms(&text);
                    for req_tok in &self.exact_tokens {
                        if !terms.iter().any(|t| t == req_tok) {
                            return None;
                        }
                    }
                }
                if let Some(sub) = &self.substring {
                    if !text.to_lowercase().contains(&sub.to_lowercase()) {
                        return None;
                    }
                }
                Some(QueryHit {
                    story,
                    story_part: part_name.to_string(),
                    block_index: b_idx,
                    style_id: None,
                    text_preview: truncate_preview(&text, 96),
                })
            }
            Block::Sdt(sdt) => {
                if self.bookmark_name.is_some()
                    || self.style_id.is_some()
                    || self.list_num_id.is_some()
                    || self.author.is_some()
                {
                    return None;
                }
                let text = sdt.plain_text();
                if !self.exact_tokens.is_empty() {
                    let terms = tokenize_index_terms(&text);
                    for req_tok in &self.exact_tokens {
                        if !terms.iter().any(|t| t == req_tok) {
                            return None;
                        }
                    }
                }
                if let Some(sub) = &self.substring {
                    if !text.to_lowercase().contains(&sub.to_lowercase()) {
                        return None;
                    }
                }
                Some(QueryHit {
                    story,
                    story_part: part_name.to_string(),
                    block_index: b_idx,
                    style_id: None,
                    text_preview: truncate_preview(&text, 96),
                })
            }
            Block::Opaque(_) => None,
        }
    }
}

fn paragraph_has_author(p: &Paragraph, target_author: &str) -> bool {
    p.inlines.iter().any(|n| match n {
        InlineNode::Inserted { meta, .. }
        | InlineNode::Deleted { meta, .. }
        | InlineNode::MovedFrom { meta, .. }
        | InlineNode::MovedTo { meta, .. } => meta.author.eq_ignore_ascii_case(target_author),
        _ => false,
    })
}

fn extract_all_paragraph_text(p: &Paragraph) -> String {
    let mut s = String::new();
    for n in &p.inlines {
        match n {
            InlineNode::Run(r) => append_any_run_text(r, &mut s),
            InlineNode::Inserted { runs, .. }
            | InlineNode::Deleted { runs, .. }
            | InlineNode::MovedFrom { runs, .. }
            | InlineNode::MovedTo { runs, .. } => {
                for r in runs {
                    append_any_run_text(r, &mut s);
                }
            }
            InlineNode::Hyperlink(hl) => append_inlines_any_text(&hl.children, &mut s),
            InlineNode::SimpleField(fld) => append_inlines_any_text(&fld.children, &mut s),
            InlineNode::Sdt(sdt) => append_inlines_any_text(&sdt.children, &mut s),
            InlineNode::SmartTag(st) => append_inlines_any_text(&st.children, &mut s),
            InlineNode::Opaque(el) if el.qname == "w:hyperlink" || el.qname == "w:fldSimple" => {
                for r in docx4_model::extract_child_runs_from_element(el) {
                    append_any_run_text(&r, &mut s);
                }
            }
            InlineNode::Opaque(el)
                if el.local_name() == "oMathPara" || el.local_name() == "oMath" =>
            {
                let mt = extract_omml_plain_tokens(el);
                if !mt.is_empty() {
                    if !s.is_empty() {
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

fn append_inlines_any_text(inlines: &[InlineNode], s: &mut String) {
    for n in inlines {
        match n {
            InlineNode::Run(r) => append_any_run_text(r, s),
            InlineNode::Inserted { runs, .. }
            | InlineNode::Deleted { runs, .. }
            | InlineNode::MovedFrom { runs, .. }
            | InlineNode::MovedTo { runs, .. } => {
                for r in runs {
                    append_any_run_text(r, s);
                }
            }
            InlineNode::Hyperlink(hl) => append_inlines_any_text(&hl.children, s),
            InlineNode::SimpleField(fld) => append_inlines_any_text(&fld.children, s),
            InlineNode::Sdt(sdt) => append_inlines_any_text(&sdt.children, s),
            InlineNode::SmartTag(st) => append_inlines_any_text(&st.children, s),
            _ => {}
        }
    }
}

fn append_any_run_text(r: &docx4_model::Run, out: &mut String) {
    for item in &r.items {
        match item {
            docx4_model::RunItem::Text(t) | docx4_model::RunItem::DeletedText(t) => {
                out.push_str(t);
            }
            docx4_model::RunItem::Tab => out.push('\t'),
            docx4_model::RunItem::Break(_) => out.push('\n'),
            docx4_model::RunItem::Opaque(el)
                if el.qname == "w:drawing" || el.qname == "mc:AlternateContent" =>
            {
                if let Some(ds) = extract_drawing_spec(el) {
                    if let Some(vs) = &ds.vector_scene {
                        for sh in &vs.shapes {
                            if let Some(tb) = &sh.textbox {
                                for pel in &tb.paragraph_elements {
                                    if let Block::Paragraph(tp) = parse_block(pel) {
                                        let inner = extract_all_paragraph_text(&tp);
                                        if !inner.is_empty() {
                                            if !out.is_empty() {
                                                out.push(' ');
                                            }
                                            out.push_str(&inner);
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

fn collect_block_external_part_text(block: &Block, pkg: &OpcPackage) -> String {
    match block {
        Block::Paragraph(p) => collect_paragraph_external_part_text(p, pkg),
        Block::Table(t) => {
            let mut out = String::new();
            for r in &t.rows {
                for c in &r.cells {
                    for cb in &c.blocks {
                        if let Block::Paragraph(cp) = cb {
                            let s = collect_paragraph_external_part_text(cp, pkg);
                            if !s.is_empty() {
                                if !out.is_empty() {
                                    out.push(' ');
                                }
                                out.push_str(&s);
                            }
                        }
                    }
                }
            }
            out
        }
        Block::Sdt(sdt) => {
            let mut out = String::new();
            for cb in &sdt.blocks {
                let s = collect_block_external_part_text(cb, pkg);
                if !s.is_empty() {
                    if !out.is_empty() {
                        out.push(' ');
                    }
                    out.push_str(&s);
                }
            }
            out
        }
        Block::Opaque(_) => String::new(),
    }
}

fn collect_paragraph_external_part_text(p: &Paragraph, pkg: &OpcPackage) -> String {
    let mut out = String::new();
    let main_part = pkg.main_document_part_name();
    let lim = XmlLimits::default();
    let mut inspect_run = |r: &docx4_model::Run| {
        for item in &r.items {
            if let docx4_model::RunItem::Opaque(el) = item {
                if el.qname == "w:drawing" || el.qname == "mc:AlternateContent" {
                    if let Some(ds) = extract_drawing_spec(el) {
                        if let Some(crid) = &ds.chart_rel_id {
                            if let Some(bytes) = pkg.resolve_media_bytes_for_part(&main_part, crid)
                            {
                                if let Ok(cm) = parse_chart_space_xml(bytes, &lim) {
                                    let tok = cm.plain_tokens();
                                    if !tok.is_empty() {
                                        if !out.is_empty() {
                                            out.push(' ');
                                        }
                                        out.push_str(&tok);
                                    }
                                }
                            }
                        }
                        if let Some(drid) = &ds.diagram_data_rel_id {
                            if let Some(bytes) = pkg.resolve_media_bytes_for_part(&main_part, drid)
                            {
                                if let Ok(xdoc) = docx4_xml::parse_xml_bytes(bytes, &lim) {
                                    let tok = extract_smartart_plain_tokens(&xdoc.root);
                                    if !tok.is_empty() {
                                        if !out.is_empty() {
                                            out.push(' ');
                                        }
                                        out.push_str(&tok);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    };
    for node in &p.inlines {
        match node {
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
    out
}

fn truncate_preview(s: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i >= max_chars {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use docx4_model::parse_document_xml;

    #[test]
    fn query_optimizer_executes_cardinality_ordered_bitchunk64_join_and_zone_map() {
        let mut body_xml = String::from(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?><w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" xmlns:m=\"http://schemas.openxmlformats.org/officeDocument/2006/math\"><w:body>",
        );
        for i in 0..1000 {
            if i == 412 {
                body_xml.push_str("<w:p><w:pPr><w:pStyle w:val=\"Heading2\"/></w:pPr><w:bookmarkStart w:id=\"7\" w:name=\"TargetClause\"/><w:ins w:id=\"99\" w:author=\"LegalCounsel\"><w:r><w:t>손해배상 상한액 조항 개정</w:t></w:r></w:ins><w:bookmarkEnd w:id=\"7\"/></w:p>");
            } else if i == 777 {
                body_xml.push_str("<w:p><m:oMathPara><m:oMath><m:r><m:t>σ</m:t></m:r><m:r><m:t>=</m:t></m:r><m:rad><m:e><m:r><m:t>Var</m:t></m:r></m:e></m:rad></m:oMath></m:oMathPara></w:p>");
            } else {
                body_xml.push_str("<w:p><w:r><w:t>Standard boilerplate commercial terms paragraph.</w:t></w:r></w:p>");
            }
        }
        body_xml.push_str(
            "<w:sectPr><w:pgSz w:w=\"11906\" w:h=\"16838\"/></w:sectPr></w:body></w:document>",
        );

        let doc = parse_document_xml(body_xml.as_bytes(), &XmlLimits::default()).unwrap();
        let sec = DocumentSecondaryIndex::build(&doc);

        let q1 = DocumentQuery::new()
            .with_insertions()
            .by_author("LegalCounsel")
            .containing_text("손해배상");
        let res1 = q1.execute(&doc, None, None);
        assert_eq!(res1.hits.len(), 1);
        assert_eq!(res1.hits[0].block_index, 412);
        assert_eq!(
            res1.explain.access_path,
            AccessPathKind::BitmaskZoneMapAndBloomScan
        );
        assert!(res1.explain.blocks_pruned_by_64bit_mask >= 999);

        let q_join = DocumentQuery::new()
            .with_insertions()
            .by_author("LegalCounsel")
            .all_tokens(&["손해배상", "상한액"]);
        let res_join = q_join.execute(&doc, None, Some(&sec));
        assert_eq!(res_join.hits.len(), 1);
        assert_eq!(res_join.hits[0].block_index, 412);
        assert_eq!(
            res_join.explain.access_path,
            AccessPathKind::CardinalityOrderedBitmapJoin
        );
        assert_eq!(res_join.explain.rarest_posting_cardinality, Some(1));
        assert_eq!(res_join.explain.blocks_considered, 1);

        let q_math = DocumentQuery::new()
            .with_display_math()
            .all_tokens(&["σ", "var"]);
        let res_math = q_math.execute(&doc, None, Some(&sec));
        assert_eq!(res_math.hits.len(), 1);
        assert_eq!(res_math.hits[0].block_index, 777);
        assert_eq!(
            res_math.explain.access_path,
            AccessPathKind::CardinalityOrderedBitmapJoin
        );
        assert_eq!(res_math.explain.blocks_considered, 1);

        let q2 = DocumentQuery::new().bookmark_named("TargetClause");
        let res2 = q2.execute(&doc, None, Some(&sec));
        assert_eq!(res2.hits.len(), 1);
        assert_eq!(
            res2.explain.access_path,
            AccessPathKind::SecondaryBookmarkHashIndex
        );
    }
}
