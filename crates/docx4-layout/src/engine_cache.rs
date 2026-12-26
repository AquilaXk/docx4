// SPDX-License-Identifier: MIT OR Apache-2.0
//! `LayoutEngine` incremental page-checkpoint cache, section partitioner, and chrome preparation.

#[allow(unused_imports)]
use std::collections::{BTreeMap, HashMap};
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use crate::*;
use docx4_chart::ChartSpaceModel;
use docx4_drawing::DrawingScene;
use docx4_fields::FieldEvalContext;
use docx4_image::DecodedImage;
use docx4_model::{Block, SectPr, WordDocument};
use docx4_numbering::NumberingEvaluator;
use docx4_style::StyleSheet;
use docx4_units::{BlockSummaryMask, FenwickIndex, FieldDirtyMask, Twip};

use crate::floating_stories::*;
use crate::line_break_hash::*;
use crate::line_emit::*;
use crate::paragraph_layout::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SelectionHighlightRect {
    pub page_index: usize,
    pub x_twip: Twip,
    pub y_top_twip: Twip,
    pub width_twip: Twip,
    pub height_twip: Twip,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PageBoundaryCheckpoint {
    pub(crate) start_block_idx: usize,
    pub(crate) sect_idx: u16,
    pub(crate) section_local_page_idx: usize,
    pub(crate) num_eval: NumberingEvaluator,
    pub(crate) seq_counters: BTreeMap<String, i32>,
    pub(crate) at_auto_wrap: bool,
}

pub(crate) struct IncrementalSnapshot {
    pub(crate) sections: Vec<SectPr>,
    pub(crate) block_sect_idx: Vec<u16>,
    pub(crate) block_hashes: Vec<u64>,
    pub(crate) block_flags: Vec<u32>,
    pub(crate) pages_arc: Vec<Arc<PageDisplayList>>,
    pub(crate) checkpoints: Vec<Option<Arc<PageBoundaryCheckpoint>>>,
    pub(crate) converged_field_ctx: FieldEvalContext,
    pub(crate) had_second_pass: bool,
    pub(crate) mode_tag: u8,
    pub(crate) stories_fingerprint: u64,
    pub(crate) style_font_fp: u64,
}

pub const PARA_CACHE_MAX_ENTRIES: usize = 4096;
pub(crate) type ParaCacheKey = (u64, i32, u8, u64);

#[derive(Default)]
pub(crate) struct ParaLruCache {
    pub(crate) entries: HashMap<ParaCacheKey, (Arc<CachedParagraphLayout>, u64)>,
    pub(crate) tick: u64,
}

impl ParaLruCache {
    pub(crate) fn clear(&mut self) {
        self.entries.clear();
        self.tick = 0;
    }

    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }

    pub(crate) fn get(&mut self, key: &ParaCacheKey) -> Option<Arc<CachedParagraphLayout>> {
        self.tick = self.tick.wrapping_add(1);
        let now = self.tick;
        self.entries.get_mut(key).map(|(v, t)| {
            *t = now;
            Arc::clone(v)
        })
    }

    pub(crate) fn insert(&mut self, key: ParaCacheKey, val: Arc<CachedParagraphLayout>) {
        self.tick = self.tick.wrapping_add(1);
        let now = self.tick;
        if self.entries.len() >= PARA_CACHE_MAX_ENTRIES && !self.entries.contains_key(&key) {
            if let Some(oldest_k) = self
                .entries
                .iter()
                .min_by_key(|(_, (_, t))| *t)
                .map(|(k, _)| *k)
            {
                self.entries.remove(&oldest_k);
            }
        }
        self.entries.insert(key, (val, now));
    }
}

pub(crate) fn remap_page_for_delta(
    page: &Arc<PageDisplayList>,
    new_page_idx: usize,
    block_delta: isize,
) -> Arc<PageDisplayList> {
    if page.page_index == new_page_idx && block_delta == 0 {
        return Arc::clone(page);
    }
    let mut cloned = (**page).clone();
    cloned.page_index = new_page_idx;
    if block_delta != 0 {
        let shift = |b: usize| -> usize { ((b as isize) + block_delta).max(0) as usize };
        for pl in &mut cloned.placed_lines {
            pl.block_index = shift(pl.block_index);
        }
        for ps in &mut cloned.placed_shapes {
            ps.block_index = shift(ps.block_index);
        }
        for pc in &mut cloned.placed_charts {
            pc.block_index = shift(pc.block_index);
        }
        for pm in &mut cloned.placed_math_boxes {
            pm.block_index = shift(pm.block_index);
        }
    }
    Arc::new(cloned)
}

pub(crate) fn remap_ckpt_for_delta(
    ck_opt: &Option<Arc<PageBoundaryCheckpoint>>,
    block_delta: isize,
) -> Option<Arc<PageBoundaryCheckpoint>> {
    match ck_opt {
        None => None,
        Some(ck) if block_delta == 0 => Some(Arc::clone(ck)),
        Some(ck) => {
            let mut c = (**ck).clone();
            c.start_block_idx = ((c.start_block_idx as isize) + block_delta).max(0) as usize;
            Some(Arc::new(c))
        }
    }
}

#[derive(Debug, Clone)]
pub struct IncrementalLayoutResult {
    pub pages: Vec<Arc<PageDisplayList>>,
    pub page_y_fenwick: FenwickIndex,
    pub layout_passes_executed: u8,
    pub reused_prefix_pages: usize,
    pub recomputed_pages: usize,
    pub reused_suffix_pages: usize,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct VisualAssets<'a> {
    pub(crate) media_images: Option<&'a HashMap<String, Arc<DecodedImage>>>,
    pub(crate) charts: Option<&'a HashMap<String, Arc<ChartSpaceModel>>>,
    pub(crate) smartart_scenes: Option<&'a HashMap<String, Arc<DrawingScene>>>,
    pub(crate) auto_hyphenation: bool,
    pub(crate) default_tab_stop_twip: i32,
}

impl<'a> VisualAssets<'a> {
    pub(crate) fn from_stories(stories: &'a MultiStoryContext) -> Self {
        Self {
            media_images: Some(&stories.media_images),
            charts: Some(&stories.charts),
            smartart_scenes: Some(&stories.smartart_scenes),
            auto_hyphenation: stories.auto_hyphenation,
            default_tab_stop_twip: stories.default_tab_stop_twip,
        }
    }

    pub(crate) fn get_image(&self, rid: &str) -> Option<&'a Arc<DecodedImage>> {
        self.media_images.and_then(|m| m.get(rid))
    }

    pub(crate) fn get_chart(&self, rid: &str) -> Option<&'a Arc<ChartSpaceModel>> {
        self.charts.and_then(|m| m.get(rid))
    }

    pub(crate) fn get_smartart(&self, rid: &str) -> Option<&'a Arc<DrawingScene>> {
        self.smartart_scenes.and_then(|m| m.get(rid))
    }
}

pub(crate) fn partition_document_sections(doc: &WordDocument) -> (Vec<SectPr>, Vec<u16>) {
    let n = doc.body.blocks.len();
    let default_sect = doc.body.final_sect_pr.clone().unwrap_or_default();
    if n == 0 {
        return (vec![default_sect], Vec::new());
    }
    let mut rev_sects: Vec<SectPr> = vec![default_sect];
    let mut block_sect_idx = vec![0u16; n];
    let mut cur_idx = 0u16;
    for idx in (0..n).rev() {
        let blk = &doc.body.blocks[idx];
        if (blk.summary_mask().flags() & BlockSummaryMask::HAS_SECT_BREAK) != 0 {
            if let Block::Paragraph(p) = blk {
                if let Some(sp) = &p.props.sect_pr {
                    if sp != &rev_sects[cur_idx as usize] {
                        rev_sects.push(sp.clone());
                        cur_idx = (rev_sects.len() - 1) as u16;
                    }
                }
            }
        }
        block_sect_idx[idx] = cur_idx;
    }
    let num_sects = rev_sects.len();
    rev_sects.reverse();
    let max_idx = (num_sects - 1) as u16;
    for slot in &mut block_sect_idx {
        *slot = max_idx - *slot;
    }
    (rev_sects, block_sect_idx)
}

pub(crate) fn fingerprint_stories(stories: &MultiStoryContext) -> u64 {
    let mut h = FxHasher64::new();
    stories.doc_author.hash(&mut h);
    stories.doc_title.hash(&mut h);
    stories.even_and_odd_headers.hash(&mut h);
    stories.adjust_line_height_in_table.hash(&mut h);
    stories.headers_by_rel.len().hash(&mut h);
    stories.footers_by_rel.len().hash(&mut h);
    stories.numbering.is_some().hash(&mut h);
    stories.media_images.len().hash(&mut h);
    stories.charts.len().hash(&mut h);
    stories.smartart_scenes.len().hash(&mut h);
    stories
        .footnotes
        .as_ref()
        .map(|n| n.notes.len())
        .hash(&mut h);
    stories
        .endnotes
        .as_ref()
        .map(|n| n.notes.len())
        .hash(&mut h);
    stories
        .comments
        .as_ref()
        .map(|c| c.comments.len())
        .hash(&mut h);
    stories.auto_hyphenation.hash(&mut h);
    h.finish()
}

pub(crate) fn compute_style_font_fingerprint(
    styles: &StyleSheet,
    fonts: &dyn FontMetricsProvider,
) -> u64 {
    styles.fingerprint() ^ fonts.metrics_fingerprint().rotate_left(17)
}

pub struct LayoutEngine {
    pub(crate) para_cache: ParaLruCache,
    prev_snapshot: Option<IncrementalSnapshot>,
    pub cache_hits: usize,
    pub cache_misses: usize,
    pub compat_mode: CompatibilityMode,
    pub view_mode: crate::view_modes::LayoutViewMode,
    pub optimal_line_breaking: bool,
}

impl Default for LayoutEngine {
    fn default() -> Self {
        Self {
            para_cache: ParaLruCache::default(),
            prev_snapshot: None,
            cache_hits: 0,
            cache_misses: 0,
            compat_mode: CompatibilityMode::default(),
            view_mode: crate::view_modes::LayoutViewMode::PrintLayout,
            optimal_line_breaking: false,
        }
    }
}

impl LayoutEngine {
    pub fn new(compat_mode: CompatibilityMode) -> Self {
        Self {
            para_cache: ParaLruCache::default(),
            prev_snapshot: None,
            cache_hits: 0,
            cache_misses: 0,
            compat_mode,
            view_mode: crate::view_modes::LayoutViewMode::PrintLayout,
            optimal_line_breaking: false,
        }
    }

    pub(crate) fn compute_section_columns_for_view(&self, sect: &SectPr) -> Vec<(Twip, Twip)> {
        let vg = crate::view_modes::resolve_view_mode_geometry(
            self.view_mode,
            sect.page_width,
            sect.margin_left,
            sect.margin_right,
        );
        let typo = crate::typography_engine::extract_section_typography(sect);
        crate::multicolumn_balancer::resolve_visual_columns(
            sect.margin_left,
            vg.effective_text_width,
            sect.cols.num_cols.max(1),
            sect.cols.equal_width,
            sect.cols.space,
            &sect.cols.custom_cols,
            typo.rtl_section,
        )
    }

    pub fn clear_caches(&mut self) {
        self.para_cache.clear();
        self.prev_snapshot = None;
    }

    /// Analyzes cross-block dependency invalidation (bookmarks, TOC headings, list sequences)
    /// for a document using `incremental_diff_engine::DocumentDependencyGraph`.
    pub fn build_dependency_graph(
        &self,
        doc: &WordDocument,
    ) -> crate::incremental_diff_engine::DocumentDependencyGraph {
        crate::incremental_diff_engine::DocumentDependencyGraph::build(doc)
    }

    pub fn para_cache_len(&self) -> usize {
        self.para_cache.len()
    }

    pub fn layout_document(
        &mut self,
        doc: &WordDocument,
        styles: &StyleSheet,
        fonts: &dyn FontMetricsProvider,
    ) -> Vec<PageDisplayList> {
        self.layout_document_with_stories(doc, styles, fonts, &MultiStoryContext::default())
            .pages
    }

    pub fn layout_document_with_stories(
        &mut self,
        doc: &WordDocument,
        styles: &StyleSheet,
        fonts: &dyn FontMetricsProvider,
        stories: &MultiStoryContext,
    ) -> DocumentLayoutResult {
        let inc = self.run_full_and_record_snapshot(doc, styles, fonts, stories);
        let pages = inc
            .pages
            .into_iter()
            .map(|arc_p| match Arc::try_unwrap(arc_p) {
                Ok(owned) => owned,
                Err(shared) => (*shared).clone(),
            })
            .collect();
        DocumentLayoutResult {
            pages,
            page_y_fenwick: inc.page_y_fenwick,
            layout_passes_executed: inc.layout_passes_executed,
        }
    }

    pub fn layout_document_incremental(
        &mut self,
        doc: &WordDocument,
        styles: &StyleSheet,
        fonts: &dyn FontMetricsProvider,
        stories: &MultiStoryContext,
    ) -> IncrementalLayoutResult {
        self.cache_hits = 0;
        self.cache_misses = 0;

        let (sections, block_sect_idx) = partition_document_sections(doc);
        let n_blocks = doc.body.blocks.len();
        let mut block_hashes = Vec::with_capacity(n_blocks);
        let mut block_flags = Vec::with_capacity(n_blocks);
        for (i, b) in doc.body.blocks.iter().enumerate() {
            let pitch = block_sect_idx
                .get(i)
                .and_then(|&si| sections[si as usize].line_pitch);
            block_hashes.push(hash_block_fast(b, pitch));
            block_flags.push(b.summary_mask().flags());
        }
        let mode_tag = match stories.markup_mode {
            MarkupViewMode::AllMarkup => 1u8,
            MarkupViewMode::FinalAccepted => 0u8,
        };
        let stories_fp = fingerprint_stories(stories);
        let style_font_fp = compute_style_font_fingerprint(styles, fonts);

        if let Some(prev) = self.prev_snapshot.take() {
            let old_n = prev.block_hashes.len();
            let has_endnotes = stories
                .endnotes
                .as_ref()
                .map(|e| !e.notes.is_empty())
                .unwrap_or(false);
            let compatible = prev.mode_tag == mode_tag
                && prev.stories_fingerprint == stories_fp
                && prev.style_font_fp == style_font_fp
                && prev.sections == sections
                && !has_endnotes
                && old_n > 0
                && n_blocks > 0;

            if compatible {
                let min_n = old_n.min(n_blocks);
                let mut common_prefix = 0usize;
                while common_prefix < min_n
                    && prev.block_hashes[common_prefix] == block_hashes[common_prefix]
                    && prev.block_sect_idx[common_prefix] == block_sect_idx[common_prefix]
                {
                    common_prefix += 1;
                }

                if common_prefix == old_n && old_n == n_blocks {
                    let heights: Vec<i64> = prev
                        .pages_arc
                        .iter()
                        .map(|p| (p.height_twip.0 + 240) as i64)
                        .collect();
                    let fenwick = FenwickIndex::from_slice(&heights);
                    let total_p = prev.pages_arc.len();
                    let pages_out = prev.pages_arc.clone();
                    self.prev_snapshot = Some(prev);
                    return IncrementalLayoutResult {
                        pages: pages_out,
                        page_y_fenwick: fenwick,
                        layout_passes_executed: 0,
                        reused_prefix_pages: total_p,
                        recomputed_pages: 0,
                        reused_suffix_pages: 0,
                    };
                }

                let max_suf = min_n - common_prefix;
                let mut common_suffix = 0usize;
                while common_suffix < max_suf
                    && prev.block_hashes[old_n - 1 - common_suffix]
                        == block_hashes[n_blocks - 1 - common_suffix]
                    && prev.block_sect_idx[old_n - 1 - common_suffix]
                        == block_sect_idx[n_blocks - 1 - common_suffix]
                {
                    common_suffix += 1;
                }

                let old_dirty_end = old_n - common_suffix;
                let new_dirty_end = n_blocks - common_suffix;
                let block_delta = (n_blocks as isize) - (old_n as isize);

                let global_ref_mask = BlockSummaryMask::HAS_BOOKMARK
                    | BlockSummaryMask::HAS_OUTLINE_HEADING
                    | BlockSummaryMask::HAS_SECT_BREAK;
                let old_touched = prev.block_flags[common_prefix..old_dirty_end]
                    .iter()
                    .any(|&f| (f & global_ref_mask) != 0);
                let new_touched = block_flags[common_prefix..new_dirty_end]
                    .iter()
                    .any(|&f| (f & global_ref_mask) != 0);
                let line_num_continuous = sections.iter().any(|s| {
                    s.ln_num_type
                        .as_ref()
                        .map(|l| l.restart == "continuous")
                        .unwrap_or(false)
                });
                let touched_global_refs =
                    (prev.had_second_pass && (old_touched || new_touched)) || line_num_continuous;

                if !touched_global_refs {
                    let mut resume_page = 0usize;
                    for (p_i, ck_opt) in prev.checkpoints.iter().enumerate() {
                        if let Some(ck) = ck_opt {
                            if ck.start_block_idx < common_prefix {
                                resume_page = p_i;
                            } else {
                                break;
                            }
                        }
                    }
                    if let Some(resume_ckpt) =
                        prev.checkpoints.get(resume_page).and_then(|c| c.as_ref())
                    {
                        let had_p2 = prev.had_second_pass;
                        let prev_len = prev.pages_arc.len();

                        let (new_pages, new_ckpts, _, _, reconv_stats) =
                            crate::pagination_core::invoke_pagination_core(
                                self,
                                doc,
                                styles,
                                fonts,
                                stories,
                                &sections,
                                &block_sect_idx,
                                &block_hashes,
                                &prev.converged_field_ctx,
                                true,
                                Some((
                                    resume_page,
                                    resume_ckpt.as_ref(),
                                    &prev.pages_arc,
                                    &prev.checkpoints,
                                    new_dirty_end,
                                    block_delta,
                                )),
                            );

                        if new_pages.len() == prev_len || !had_p2 {
                            let (rp, rc, rs) = reconv_stats.unwrap_or((
                                resume_page,
                                new_pages.len().saturating_sub(resume_page),
                                0,
                            ));
                            let heights: Vec<i64> = new_pages
                                .iter()
                                .map(|p| (p.height_twip.0 + 240) as i64)
                                .collect();
                            let page_y_fenwick = FenwickIndex::from_slice(&heights);
                            let mut updated_ctx = prev.converged_field_ctx;
                            updated_ctx.total_pages = new_pages.len().max(1) as u32;
                            updated_ctx.current_section_pages = updated_ctx.total_pages;
                            self.prev_snapshot = Some(IncrementalSnapshot {
                                sections,
                                block_sect_idx,
                                block_hashes,
                                block_flags,
                                pages_arc: new_pages.clone(),
                                checkpoints: new_ckpts,
                                converged_field_ctx: updated_ctx,
                                had_second_pass: had_p2,
                                mode_tag,
                                stories_fingerprint: stories_fp,
                                style_font_fp,
                            });
                            return IncrementalLayoutResult {
                                pages: new_pages,
                                page_y_fenwick,
                                layout_passes_executed: 1,
                                reused_prefix_pages: rp,
                                recomputed_pages: rc,
                                reused_suffix_pages: rs,
                            };
                        }
                    }
                }
            }
        }

        self.run_full_with_precomputed(
            doc,
            styles,
            fonts,
            stories,
            sections,
            block_sect_idx,
            block_hashes,
            block_flags,
            mode_tag,
            stories_fp,
            style_font_fp,
        )
    }

    pub(crate) fn run_full_and_record_snapshot(
        &mut self,
        doc: &WordDocument,
        styles: &StyleSheet,
        fonts: &dyn FontMetricsProvider,
        stories: &MultiStoryContext,
    ) -> IncrementalLayoutResult {
        self.cache_hits = 0;
        self.cache_misses = 0;
        let (sections, block_sect_idx) = partition_document_sections(doc);
        let n_blocks = doc.body.blocks.len();
        let mut block_hashes = Vec::with_capacity(n_blocks);
        let mut block_flags = Vec::with_capacity(n_blocks);
        for (i, b) in doc.body.blocks.iter().enumerate() {
            let pitch = block_sect_idx
                .get(i)
                .and_then(|&si| sections[si as usize].line_pitch);
            block_hashes.push(hash_block_fast(b, pitch));
            block_flags.push(b.summary_mask().flags());
        }
        let mode_tag = match stories.markup_mode {
            MarkupViewMode::AllMarkup => 1u8,
            MarkupViewMode::FinalAccepted => 0u8,
        };
        let stories_fp = fingerprint_stories(stories);
        let style_font_fp = compute_style_font_fingerprint(styles, fonts);
        self.run_full_with_precomputed(
            doc,
            styles,
            fonts,
            stories,
            sections,
            block_sect_idx,
            block_hashes,
            block_flags,
            mode_tag,
            stories_fp,
            style_font_fp,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn run_full_with_precomputed(
        &mut self,
        doc: &WordDocument,
        styles: &StyleSheet,
        fonts: &dyn FontMetricsProvider,
        stories: &MultiStoryContext,
        sections: Vec<SectPr>,
        block_sect_idx: Vec<u16>,
        block_hashes: Vec<u64>,
        block_flags: Vec<u32>,
        mode_tag: u8,
        stories_fp: u64,
        style_font_fp: u64,
    ) -> IncrementalLayoutResult {
        let mut field_ctx = FieldEvalContext::new();
        field_ctx.doc_author = stories.doc_author.clone();
        field_ctx.doc_title = stories.doc_title.clone();

        let (pages_p1, ckpts_p1, dirty_mask, collected_ctx, _) =
            crate::pagination_core::invoke_pagination_core(
                self,
                doc,
                styles,
                fonts,
                stories,
                &sections,
                &block_sect_idx,
                &block_hashes,
                &field_ctx,
                true,
                None,
            );

        let had_second_pass = dirty_mask.requires_second_layout_pass();
        let (final_pages, final_ckpts, converged_ctx, passes) = if had_second_pass {
            let (pages_p2, ckpts_p2, _, ctx_p2, _) = crate::pagination_core::invoke_pagination_core(
                self,
                doc,
                styles,
                fonts,
                stories,
                &sections,
                &block_sect_idx,
                &block_hashes,
                &collected_ctx,
                true,
                None,
            );
            (pages_p2, ckpts_p2, ctx_p2, 2u8)
        } else {
            (pages_p1, ckpts_p1, collected_ctx, 1u8)
        };

        let heights: Vec<i64> = final_pages
            .iter()
            .map(|p| (p.height_twip.0 + 240) as i64)
            .collect();
        let page_y_fenwick = FenwickIndex::from_slice(&heights);
        let recomputed = final_pages.len();

        self.prev_snapshot = Some(IncrementalSnapshot {
            sections,
            block_sect_idx,
            block_hashes,
            block_flags,
            pages_arc: final_pages.clone(),
            checkpoints: final_ckpts,
            converged_field_ctx: converged_ctx,
            had_second_pass,
            mode_tag,
            stories_fingerprint: stories_fp,
            style_font_fp,
        });

        IncrementalLayoutResult {
            pages: final_pages,
            page_y_fenwick,
            layout_passes_executed: passes,
            reused_prefix_pages: 0,
            recomputed_pages: recomputed,
            reused_suffix_pages: 0,
        }
    }

    #[allow(clippy::too_many_arguments, unused_assignments)]
    pub(crate) fn prepare_page_chrome(
        &self,
        page_idx: usize,
        sections: &[SectPr],
        sect_idx: usize,
        section_local_page_idx: usize,
        styles: &StyleSheet,
        fonts: &dyn FontMetricsProvider,
        stories: &MultiStoryContext,
        field_ctx: &mut FieldEvalContext,
    ) -> (PageDisplayList, Twip, Twip, FieldDirtyMask) {
        let sect = &sections[sect_idx.min(sections.len().saturating_sub(1))];
        field_ctx.current_page_1based = (page_idx + 1) as u32;
        let mut page = new_blank_page(page_idx, sect);
        let gutter_spec = crate::header_footer_layout::parse_section_gutter_spec(sect, false);
        let margins = crate::header_footer_layout::resolve_page_margins_for_index(
            sect,
            page_idx,
            gutter_spec,
        );
        let body_left = margins.left;
        let body_width = margins.printable_width;
        let mut eff_top = margins.top;
        let mut eff_bottom = Twip((sect.page_height.0 - margins.bottom.0).max(eff_top.0 + 720));
        let mut chrome_dirty = FieldDirtyMask::empty();

        if let Some(hdr) = crate::header_footer_layout::resolve_inherited_header_footer(
            sections,
            sect_idx,
            section_local_page_idx,
            false,
            stories.even_and_odd_headers,
            &stories.headers_by_rel,
        ) {
            let mut hy = sect.header_margin;
            let mut prev_h_after = Twip::ZERO;
            for (h_idx, hb) in hdr.blocks.iter().enumerate() {
                if let Block::Paragraph(hp) = hb {
                    let hl = layout_paragraph_full(
                        hp,
                        styles,
                        fonts,
                        body_width,
                        None,
                        self.compat_mode,
                        stories.markup_mode,
                        None,
                        VisualAssets::from_stories(stories),
                        field_ctx,
                    );
                    chrome_dirty = chrome_dirty.union(hl.field_dirty_mask);
                    if h_idx > 0 {
                        hy += Twip(prev_h_after.0.max(hl.space_before.0));
                    }
                    let n_hl = hl.lines.len();
                    for (l_idx, line) in hl.lines.iter().enumerate() {
                        emit_paragraph_line_box_decorations(
                            &mut page.commands,
                            styles,
                            &hl.p_style,
                            body_left,
                            hy,
                            body_width,
                            line.height_twip,
                            l_idx == 0,
                            l_idx + 1 == n_hl,
                        );
                        emit_line_commands_only(&mut page, body_left, hy, line);
                        hy += line.height_twip;
                    }
                    prev_h_after = hl.space_after;
                }
            }
            if sect.margin_top.0 > 0 && hy.0 + 120 > eff_top.0 {
                eff_top = Twip(hy.0 + 120);
            }
        }

        if let Some(ftr) = crate::header_footer_layout::resolve_inherited_header_footer(
            sections,
            sect_idx,
            section_local_page_idx,
            true,
            stories.even_and_odd_headers,
            &stories.footers_by_rel,
        ) {
            let mut f_paras = Vec::new();
            let mut total_fh = 0i32;
            let mut prev_f_after = Twip::ZERO;
            for fb in &ftr.blocks {
                if let Block::Paragraph(fp) = fb {
                    let fl = layout_paragraph_full(
                        fp,
                        styles,
                        fonts,
                        body_width,
                        None,
                        self.compat_mode,
                        stories.markup_mode,
                        None,
                        VisualAssets::from_stories(stories),
                        field_ctx,
                    );
                    chrome_dirty = chrome_dirty.union(fl.field_dirty_mask);
                    let gap = if !f_paras.is_empty() {
                        prev_f_after.0.max(fl.space_before.0)
                    } else {
                        0
                    };
                    total_fh += gap;
                    for l in &fl.lines {
                        total_fh += l.height_twip.0;
                    }
                    prev_f_after = fl.space_after;
                    f_paras.push((gap, fl));
                }
            }
            total_fh += prev_f_after.0;
            let fy_start =
                Twip((sect.page_height.0 - sect.footer_margin.0 - total_fh).max(eff_top.0 + 720));
            let mut fy = fy_start;
            for (gap, fl) in &f_paras {
                fy += Twip(*gap);
                let n_fl = fl.lines.len();
                for (l_idx, line) in fl.lines.iter().enumerate() {
                    emit_paragraph_line_box_decorations(
                        &mut page.commands,
                        styles,
                        &fl.p_style,
                        body_left,
                        fy,
                        body_width,
                        line.height_twip,
                        l_idx == 0,
                        l_idx + 1 == n_fl,
                    );
                    emit_line_commands_only(&mut page, body_left, fy, line);
                    fy += line.height_twip;
                }
            }
            if sect.margin_bottom.0 > 0 && fy_start.0 - 120 < eff_bottom.0 {
                eff_bottom = Twip((fy_start.0 - 120).max(eff_top.0 + 720));
            }
        }

        if let Some(pgb) = &sect.pg_borders {
            let offset_base = if pgb.offset_from == "page" {
                crate::page_decor::PageBorderOffsetBase::PageEdge
            } else {
                crate::page_decor::PageBorderOffsetBase::TextMargin
            };
            let display = match pgb.display.as_str() {
                "firstPage" => crate::page_decor::PageBorderDisplayScope::FirstPageOnly,
                "notFirstPage" => crate::page_decor::PageBorderDisplayScope::NotFirstPage,
                _ => crate::page_decor::PageBorderDisplayScope::AllPages,
            };
            let any_edge = pgb
                .top
                .as_ref()
                .or(pgb.bottom.as_ref())
                .or(pgb.left.as_ref())
                .or(pgb.right.as_ref());
            if let Some(sample) = any_edge {
                let bspec = styles.model_border_to_spec(sample, false);
                let col_hex = format!(
                    "{:02X}{:02X}{:02X}",
                    bspec.color_rgb[0], bspec.color_rgb[1], bspec.color_rgb[2]
                );
                let pb_spec = crate::page_decor::PageBorderSpec {
                    offset_from: offset_base,
                    display,
                    top_space_pt: pgb.top.as_ref().map(|e| e.space_pt as i32).unwrap_or(24),
                    bottom_space_pt: pgb.bottom.as_ref().map(|e| e.space_pt as i32).unwrap_or(24),
                    left_space_pt: pgb.left.as_ref().map(|e| e.space_pt as i32).unwrap_or(24),
                    right_space_pt: pgb.right.as_ref().map(|e| e.space_pt as i32).unwrap_or(24),
                    stroke_width_eighth_pt: sample.sz_eighth_pt.max(4) as u32,
                    color_hex: col_hex,
                    double_line: sample.val == "double",
                };
                if let Some(rect) = crate::page_decor::compute_page_border_rect(
                    &pb_spec,
                    page_idx == 0,
                    sect.page_width,
                    sect.page_height,
                    (
                        sect.margin_top,
                        sect.margin_bottom,
                        sect.margin_left,
                        sect.margin_right,
                    ),
                ) {
                    emit_optional_border_edge(
                        &mut page.commands,
                        styles,
                        pgb.top.as_ref(),
                        rect.min_x,
                        rect.min_y,
                        rect.max_x,
                        rect.min_y,
                    );
                    emit_optional_border_edge(
                        &mut page.commands,
                        styles,
                        pgb.bottom.as_ref(),
                        rect.min_x,
                        rect.max_y,
                        rect.max_x,
                        rect.max_y,
                    );
                    emit_optional_border_edge(
                        &mut page.commands,
                        styles,
                        pgb.left.as_ref(),
                        rect.min_x,
                        rect.min_y,
                        rect.min_x,
                        rect.max_y,
                    );
                    emit_optional_border_edge(
                        &mut page.commands,
                        styles,
                        pgb.right.as_ref(),
                        rect.max_x,
                        rect.min_y,
                        rect.max_x,
                        rect.max_y,
                    );
                }
            }
        }

        (page, eff_top, eff_bottom, chrome_dirty)
    }
}
