// SPDX-License-Identifier: MIT OR Apache-2.0
//! Core multi-column, multi-story, floating-anchor, and footnote pagination loop.

#[allow(unused_imports)]
use std::collections::{BTreeMap, HashMap};
use std::ops::ControlFlow;
use std::sync::Arc;

use crate::*;
use docx4_fields::{FieldEvalContext, TocHeadingEntry};
use docx4_model::{
    Block, InlineNode, Paragraph, Run, RunItem, SectPr, SectionBreakKind, VertAlignRun,
    WordDocument,
};
use docx4_numbering::NumberingEvaluator;
use docx4_style::StyleSheet;
use docx4_units::{BlockSummaryMask, FieldDirtyMask, HalfPt, Twip};

use crate::engine_cache::*;
use crate::floating_stories::*;
use crate::line_emit::*;
use crate::paragraph_layout::*;
use crate::table_layout::*;

#[allow(clippy::too_many_arguments)]
pub(crate) fn invoke_pagination_core(
    engine: &mut LayoutEngine,
    doc: &WordDocument,
    styles: &StyleSheet,
    fonts: &dyn FontMetricsProvider,
    stories: &MultiStoryContext,
    sections: &[SectPr],
    block_sect_idx: &[u16],
    block_hashes: &[u64],
    seed_field_ctx: &FieldEvalContext,
    allow_para_cache: bool,
    resume_slice: Option<PaginationResumeSlice<'_>>,
) -> PaginationCoreResult {
    engine.run_pagination_core(
        doc,
        styles,
        fonts,
        stories,
        sections,
        block_sect_idx,
        block_hashes,
        seed_field_ctx,
        allow_para_cache,
        resume_slice,
    )
}

fn prepare_live_field_ctx(seed: &FieldEvalContext) -> FieldEvalContext {
    let mut live = seed.clone();
    live.reset_sequences();
    live
}

fn prepare_next_field_ctx(seed: &FieldEvalContext) -> FieldEvalContext {
    let mut next = seed.clone();
    next.bookmark_pages.clear();
    next.bookmark_texts.clear();
    next.toc_headings.clear();
    next.toc_captions.clear();
    next.index_entries.clear();
    next
}

#[inline]
fn markup_mode_tag(mode: MarkupViewMode) -> u8 {
    match mode {
        MarkupViewMode::AllMarkup => 1u8,
        MarkupViewMode::FinalAccepted => 0u8,
    }
}

#[inline]
fn initial_section_line_num(sect: &SectPr) -> usize {
    sect.ln_num_type
        .as_ref()
        .map(|l| l.start.max(1) as usize)
        .unwrap_or(1)
}

fn build_initial_checkpoint(
    sect_idx: u16,
    num_eval: &NumberingEvaluator,
    seq_counters: &BTreeMap<String, i32>,
) -> Arc<PageBoundaryCheckpoint> {
    Arc::new(PageBoundaryCheckpoint {
        start_block_idx: 0,
        sect_idx,
        section_local_page_idx: 0,
        num_eval: num_eval.clone(),
        seq_counters: seq_counters.clone(),
        at_auto_wrap: false,
    })
}

#[inline]
fn separator_bottom_twip(
    body_bottom: Twip,
    reserved_footnote_h: i32,
    col_top_anchor: Twip,
) -> Twip {
    Twip((body_bottom.0 - reserved_footnote_h).max(col_top_anchor.0 + 240))
}

#[inline]
fn column_midpoint_x(left_col: (Twip, Twip), right_col: (Twip, Twip)) -> Twip {
    Twip(((left_col.0 + left_col.1).0 + right_col.0 .0) / 2)
}

fn emit_column_separator_rules(
    page: &mut PageDisplayList,
    sect: &SectPr,
    cols: &[(Twip, Twip)],
    col_top_anchor: Twip,
    body_bottom: Twip,
    reserved_footnote_h: i32,
) {
    if sect.cols.draw_separator && cols.len() > 1 {
        let sep_bottom = separator_bottom_twip(body_bottom, reserved_footnote_h, col_top_anchor);
        for w_pair in cols.windows(2) {
            let mid_x = column_midpoint_x(w_pair[0], w_pair[1]);
            page.commands.push(DrawCmd::DrawLine {
                x0: mid_x,
                y0: col_top_anchor,
                x1: mid_x,
                y1: sep_bottom,
                stroke_twip: Twip(10),
                rgba_hex: "999999".to_string(),
            });
        }
    }
}

#[inline]
fn should_draw_column_rules(sect: &SectPr, col_count: usize) -> bool {
    sect.cols.draw_separator && col_count > 1
}

#[inline]
fn resolve_initial_sect_idx(block_sect_idx: &[u16]) -> u16 {
    block_sect_idx.first().copied().unwrap_or(0)
}

impl LayoutEngine {
    #[allow(clippy::too_many_arguments, unused_assignments)]
    pub(crate) fn run_pagination_core(
        &mut self,
        doc: &WordDocument,
        styles: &StyleSheet,
        fonts: &dyn FontMetricsProvider,
        stories: &MultiStoryContext,
        sections: &[SectPr],
        block_sect_idx: &[u16],
        block_hashes: &[u64],
        seed_field_ctx: &FieldEvalContext,
        allow_para_cache: bool,
        resume_slice: Option<PaginationResumeSlice<'_>>,
    ) -> PaginationCoreResult {
        let mut live_fctx = prepare_live_field_ctx(seed_field_ctx);
        let mut next_fctx = prepare_next_field_ctx(seed_field_ctx);
        let mut total_dirty = FieldDirtyMask::empty();
        let mode_tag = markup_mode_tag(stories.markup_mode);
        let visual_assets = VisualAssets::from_stories(stories);

        let mut pages_arc: Vec<Arc<PageDisplayList>>;
        let mut checkpoints: Vec<Option<Arc<PageBoundaryCheckpoint>>>;
        let start_b_idx: usize;
        let mut active_sect_idx: u16;
        let mut section_local_page_idx: usize;
        let mut num_eval: NumberingEvaluator;
        #[allow(unused_assignments)]
        let mut at_auto_wrap: bool;
        let start_page_idx: usize;

        let style_font_fp = compute_style_font_fingerprint(styles, fonts);
        if let Some((r_page, ckpt, prev_pages, prev_ckpts, _, _)) = resume_slice {
            pages_arc = Vec::with_capacity(prev_pages.len());
            pages_arc.extend_from_slice(&prev_pages[..r_page]);
            checkpoints = Vec::with_capacity(prev_ckpts.len());
            checkpoints.extend_from_slice(&prev_ckpts[..r_page]);
            start_b_idx = ckpt.start_block_idx;
            active_sect_idx = ckpt.sect_idx;
            section_local_page_idx = ckpt.section_local_page_idx;
            num_eval = ckpt.num_eval.clone();
            live_fctx.seq_counters = ckpt.seq_counters.clone();
            at_auto_wrap = ckpt.at_auto_wrap;
            start_page_idx = r_page;
            checkpoints.push(Some(Arc::new(ckpt.clone())));
        } else {
            pages_arc = Vec::new();
            checkpoints = Vec::new();
            start_b_idx = 0;
            active_sect_idx = resolve_initial_sect_idx(block_sect_idx);
            section_local_page_idx = 0;
            num_eval = NumberingEvaluator::new();
            at_auto_wrap = false;
            start_page_idx = 0;
            checkpoints.push(Some(build_initial_checkpoint(
                active_sect_idx,
                &num_eval,
                &live_fctx.seq_counters,
            )));
        }

        let (mut cur_page, mut body_top, mut body_bottom, hdr_dirty) = self.prepare_page_chrome(
            start_page_idx,
            sections,
            active_sect_idx as usize,
            section_local_page_idx,
            styles,
            fonts,
            stories,
            &mut live_fctx,
        );
        total_dirty = total_dirty.union(hdr_dirty);

        let mut cols = self.compute_section_columns_for_view(&sections[active_sect_idx as usize]);
        let mut col_idx = 0usize;
        let mut col_top_anchor = body_top;
        let mut cur_y = body_top;
        let mut max_col_y_seen = body_top;
        let mut prev_after = Twip::ZERO;
        let mut prev_style_id: Option<String> = None;
        let mut prev_contextual = false;
        let mut page_footnotes: Vec<i32> = Vec::new();
        let mut carry_footnotes: Vec<(i32, usize)> = Vec::new();
        let mut doc_endnotes: Vec<i32> = Vec::new();
        let mut page_comments: Vec<(String, Twip)> = Vec::new();
        let mut reserved_footnote_h = 0i32;
        let mut active_anchors: Vec<crate::floating_exclusion::ResolvedFloatingAnchor> = Vec::new();
        let mut foreground_anchor_cmds: Vec<DrawCmd> = Vec::new();
        let mut page_line_num_counter: usize =
            initial_section_line_num(&sections[active_sect_idx as usize]);

        macro_rules! flush_and_advance_page {
            ($cand_ckpt:expr, $next_sect_idx:expr, $next_auto_wrap:expr) => {{
                let cur_sect_ref = &sections[active_sect_idx as usize];
                if should_draw_column_rules(cur_sect_ref, cols.len()) {
                    emit_column_separator_rules(
                        &mut cur_page,
                        cur_sect_ref,
                        &cols,
                        col_top_anchor,
                        body_bottom,
                        reserved_footnote_h,
                    );
                }
                if !page_footnotes.is_empty() || !carry_footnotes.is_empty() {
                    let body_left = cur_sect_ref.margin_left;
                    let body_width = Twip(
                        (cur_sect_ref.page_width.0
                            - cur_sect_ref.margin_left.0
                            - cur_sect_ref.margin_right.0)
                            .max(720),
                    );
                    carry_footnotes = emit_footnotes_on_page_with_split(
                        &mut cur_page,
                        &page_footnotes,
                        &carry_footnotes,
                        stories.footnotes.as_ref(),
                        styles,
                        fonts,
                        body_left,
                        body_width,
                        body_bottom,
                        reserved_footnote_h,
                        self.compat_mode,
                    );
                    page_footnotes.clear();
                    reserved_footnote_h = measure_carry_footnotes_height(
                        &carry_footnotes,
                        stories.footnotes.as_ref(),
                        styles,
                        fonts,
                        body_width,
                        self.compat_mode,
                        (body_bottom.0 - body_top.0) / 2,
                    );
                }
                if !page_comments.is_empty() {
                    emit_margin_comments_on_page(
                        &mut cur_page,
                        &page_comments,
                        stories.comments.as_ref(),
                        cur_sect_ref,
                        styles,
                        fonts,
                    );
                    page_comments.clear();
                }
                cur_page.commands.append(&mut foreground_anchor_cmds);
                active_anchors.clear();

                let next_sect_i: u16 = $next_sect_idx;
                let cand_opt: Option<PageBoundaryCheckpoint> = $cand_ckpt;
                let finished_page = std::mem::replace(
                    &mut cur_page,
                    new_blank_page(pages_arc.len() + 1, &sections[next_sect_i as usize]),
                );
                pages_arc.push(Arc::new(finished_page));
                let new_p_idx = pages_arc.len();

                if let Some((r_page, _, prev_pages, prev_ckpts, min_reconv_b, block_delta)) =
                    resume_slice
                {
                    if let Some(ref ck) = cand_opt {
                        if ck.start_block_idx >= min_reconv_b {
                            let has_hf = !stories.headers_by_rel.is_empty()
                                || !stories.footers_by_rel.is_empty();
                            let matched_prev_idx =
                                prev_ckpts.iter().enumerate().find_map(|(pi, opt)| {
                                    if has_hf && pi != new_p_idx {
                                        return None;
                                    }
                                    let pck = opt.as_deref()?;
                                    let shifted_start =
                                        (pck.start_block_idx as isize) + block_delta;
                                    if shifted_start == (ck.start_block_idx as isize)
                                        && pck.sect_idx == ck.sect_idx
                                        && pck.section_local_page_idx == ck.section_local_page_idx
                                        && pck.num_eval == ck.num_eval
                                        && pck.seq_counters == ck.seq_counters
                                        && pck.at_auto_wrap == ck.at_auto_wrap
                                    {
                                        Some(pi)
                                    } else {
                                        None
                                    }
                                });
                            if let Some(prev_pi) = matched_prev_idx {
                                let recomputed = new_p_idx - r_page;
                                let reused_suffix = prev_pages.len() - prev_pi;
                                checkpoints.push(Some(Arc::new(ck.clone())));
                                for offset in 0..reused_suffix {
                                    let src_page = &prev_pages[prev_pi + offset];
                                    let dst_p_idx = new_p_idx + offset;
                                    pages_arc.push(remap_page_for_delta(
                                        src_page,
                                        dst_p_idx,
                                        block_delta,
                                    ));
                                    if offset > 0 {
                                        if let Some(src_ck) = prev_ckpts.get(prev_pi + offset) {
                                            checkpoints
                                                .push(remap_ckpt_for_delta(src_ck, block_delta));
                                        }
                                    }
                                }
                                next_fctx.index_entries = live_fctx.index_entries.clone();
                                next_fctx.toc_captions = live_fctx.toc_captions.clone();
                                next_fctx.total_pages = pages_arc.len().max(1) as u32;
                                next_fctx.current_section_pages = next_fctx.total_pages;
                                return (
                                    pages_arc,
                                    checkpoints,
                                    total_dirty,
                                    next_fctx,
                                    Some((r_page, recomputed, reused_suffix)),
                                );
                            }
                        }
                    }
                }

                let sect_changed = active_sect_idx != next_sect_i;
                active_sect_idx = next_sect_i;
                if sect_changed {
                    section_local_page_idx = 0;
                } else {
                    section_local_page_idx += 1;
                }
                if let Some(lnt) = &sections[active_sect_idx as usize].ln_num_type {
                    if lnt.restart == "newPage" || (sect_changed && lnt.restart == "newSection") {
                        page_line_num_counter = lnt.start.max(1) as usize;
                    }
                }
                cols = self.compute_section_columns_for_view(&sections[active_sect_idx as usize]);
                col_idx = 0;
                at_auto_wrap = $next_auto_wrap;
                live_fctx.current_page_1based = (new_p_idx + 1) as u32;
                let (np, nt, nb, hd) = self.prepare_page_chrome(
                    new_p_idx,
                    sections,
                    active_sect_idx as usize,
                    section_local_page_idx,
                    styles,
                    fonts,
                    stories,
                    &mut live_fctx,
                );
                total_dirty = total_dirty.union(hd);
                cur_page = np;
                body_top = nt;
                body_bottom = nb;
                col_top_anchor = nt;
                cur_y = nt;
                max_col_y_seen = nt;
                checkpoints.push(cand_opt.map(Arc::new));
                ControlFlow::<(), ()>::Continue(())
            }};
        }

        for (b_idx, block) in doc.body.blocks.iter().enumerate().skip(start_b_idx) {
            let (col_left, col_width) = cols[col_idx];
            let had_active_anchors_before = !active_anchors.is_empty();
            let same_col0_width = col_width == cols[0].1;
            let num_eval_before = num_eval.clone();
            let seq_before = live_fctx.seq_counters.clone();

            match block {
                Block::Paragraph(p) => {
                    let outline_lvl = detect_heading_outline_level(p);
                    let (outline_visible, _first_line_only, _outline_indent) =
                        crate::view_modes::filter_outline_paragraph_visibility(
                            outline_lvl,
                            self.view_mode,
                        );
                    if !outline_visible {
                        continue;
                    }
                    let sect_typo = crate::typography_engine::extract_section_typography(
                        &sections[active_sect_idx as usize],
                    );
                    if sect_typo.vertical_mode.is_vertical() {
                        let p_text = p.plain_text();
                        let def_r =
                            styles.resolve_run(&p.props, &docx4_model::RunProps::default(), None);
                        let v_span = crate::paragraph_layout_passes::emit_vertical_section_text(
                            &p_text,
                            sect_typo.vertical_mode,
                            cols[col_idx].0,
                            cur_y,
                            cols[col_idx].1,
                            Twip((body_bottom.0 - cur_y.0).max(720)),
                            &def_r,
                            styles,
                            fonts,
                            &mut cur_page.commands,
                        );
                        cur_y += v_span.max(Twip(240));
                        if cur_y > max_col_y_seen {
                            max_col_y_seen = cur_y;
                        }
                        continue;
                    }
                    let (eff_num_id, eff_num_ilvl) = styles.resolve_paragraph_num_pr(&p.props);
                    let list_marker = match (&stories.numbering, eff_num_id) {
                        (Some(ns), Some(nid)) if nid > 0 => {
                            num_eval.next_marker(ns, nid, eff_num_ilvl.unwrap_or(0))
                        }
                        _ => None,
                    };

                    let has_field = p.summary_mask.may_match(BlockSummaryMask::HAS_FIELD, 0);
                    let has_dyn_features = has_field
                        || p.summary_mask.may_match(
                            BlockSummaryMask::HAS_DRAWING
                                | BlockSummaryMask::HAS_OMATH
                                | BlockSummaryMask::HAS_OMATH_PARA,
                            0,
                        )
                        || list_marker.is_some()
                        || had_active_anchors_before;

                    live_fctx.current_page_1based = (pages_arc.len() + 1) as u32;
                    let cur_line_pitch = sect_typo.effective_line_pitch;

                    let mut layout =
                        if allow_para_cache && !has_dyn_features && !stories.auto_hyphenation {
                            let h = block_hashes[b_idx];
                            let key = (h, col_width.0, mode_tag, style_font_fp);
                            if let Some(cached) = self.para_cache.get(&key) {
                                self.cache_hits += 1;
                                cached
                            } else {
                                self.cache_misses += 1;
                                let computed = Arc::new(layout_paragraph_full(
                                    p,
                                    styles,
                                    fonts,
                                    col_width,
                                    cur_line_pitch,
                                    self.compat_mode,
                                    stories.markup_mode,
                                    None,
                                    visual_assets,
                                    &mut live_fctx,
                                ));
                                self.para_cache.insert(key, Arc::clone(&computed));
                                computed
                            }
                        } else {
                            self.cache_misses += 1;
                            let eff_width = compute_available_width_at_y(
                                col_left,
                                col_width,
                                cur_y,
                                Twip(280),
                                &active_anchors,
                            )
                            .map(|(_, w)| w)
                            .unwrap_or(col_width);
                            Arc::new(layout_paragraph_full(
                                p,
                                styles,
                                fonts,
                                eff_width,
                                cur_line_pitch,
                                self.compat_mode,
                                stories.markup_mode,
                                list_marker.as_ref(),
                                visual_assets,
                                &mut live_fctx,
                            ))
                        };

                    total_dirty = total_dirty.union(layout.field_dirty_mask);
                    let can_ckpt_before_block = !had_active_anchors_before
                        && same_col0_width
                        && !has_field
                        && layout.floating_anchors.is_empty();

                    if layout.p_style.page_break_before && !cur_page.placed_lines.is_empty() {
                        if col_idx + 1 < cols.len() {
                            col_idx += 1;
                            cur_y = col_top_anchor;
                            prev_after = Twip::ZERO;
                            at_auto_wrap = false;
                        } else {
                            let ck = if can_ckpt_before_block {
                                Some(PageBoundaryCheckpoint {
                                    start_block_idx: b_idx,
                                    sect_idx: active_sect_idx,
                                    section_local_page_idx: section_local_page_idx + 1,
                                    num_eval: num_eval_before.clone(),
                                    seq_counters: seq_before.clone(),
                                    at_auto_wrap: false,
                                })
                            } else {
                                None
                            };
                            let _ = flush_and_advance_page!(ck, active_sect_idx, false);
                            prev_after = Twip::ZERO;
                        }
                    }

                    if !layout.floating_anchors.is_empty() {
                        for ds in &layout.floating_anchors {
                            place_floating_anchor_on_page(
                                b_idx,
                                ds,
                                &sections[active_sect_idx as usize],
                                cols[col_idx].0,
                                cols[col_idx].1,
                                cur_y,
                                visual_assets,
                                styles,
                                fonts,
                                self.compat_mode,
                                stories.markup_mode,
                                &mut cur_page,
                                &mut foreground_anchor_cmds,
                                &mut active_anchors,
                            );
                        }
                        if let Some((_, narrowed_w)) = compute_available_width_at_y(
                            cols[col_idx].0,
                            cols[col_idx].1,
                            cur_y,
                            Twip(280),
                            &active_anchors,
                        ) {
                            if narrowed_w < cols[col_idx].1 {
                                let mut fctx_snapshot = live_fctx.clone();
                                layout = Arc::new(layout_paragraph_full(
                                    p,
                                    styles,
                                    fonts,
                                    narrowed_w,
                                    cur_line_pitch,
                                    self.compat_mode,
                                    stories.markup_mode,
                                    list_marker.as_ref(),
                                    visual_assets,
                                    &mut fctx_snapshot,
                                ));
                            }
                        }
                    }

                    let effective_gap = if cur_y == col_top_anchor {
                        if at_auto_wrap {
                            Twip::ZERO
                        } else {
                            layout.space_before
                        }
                    } else if prev_contextual
                        && prev_style_id.is_some()
                        && prev_style_id == layout.style_id
                    {
                        Twip((layout.space_before.0 - prev_after.0).max(0))
                    } else {
                        Twip(prev_after.0.max(layout.space_before.0))
                    };

                    let total_para_h: i32 = layout.lines.iter().map(|l| l.height_twip.0).sum();
                    let eff_limit = body_bottom.0 - reserved_footnote_h;
                    let full_col_avail = body_bottom.0 - col_top_anchor.0;

                    if cur_y == col_top_anchor {
                        cur_y += effective_gap;
                    } else {
                        let rem = eff_limit - (cur_y.0 + effective_gap.0);
                        let must_move_whole = (layout.p_style.keep_lines
                            && total_para_h <= full_col_avail
                            && total_para_h > rem)
                            || (layout.p_style.widow_control
                                && layout.lines.len() == 3
                                && total_para_h > rem
                                && total_para_h <= full_col_avail)
                            || (layout.p_style.widow_control
                                && layout.lines.len() >= 2
                                && (layout.lines[0].height_twip.0 + layout.lines[1].height_twip.0)
                                    > rem);
                        if must_move_whole {
                            if col_idx + 1 < cols.len() {
                                col_idx += 1;
                                cur_y = col_top_anchor;
                                at_auto_wrap = true;
                            } else {
                                let ck = if can_ckpt_before_block {
                                    Some(PageBoundaryCheckpoint {
                                        start_block_idx: b_idx,
                                        sect_idx: active_sect_idx,
                                        section_local_page_idx: section_local_page_idx + 1,
                                        num_eval: num_eval_before.clone(),
                                        seq_counters: seq_before.clone(),
                                        at_auto_wrap: true,
                                    })
                                } else {
                                    None
                                };
                                let _ = flush_and_advance_page!(ck, active_sect_idx, true);
                            }
                        } else {
                            cur_y += effective_gap;
                        }
                    }

                    let n_lines = layout.lines.len();
                    let mut l_idx = 0usize;
                    let mut recorded_landing = false;
                    while l_idx < n_lines {
                        let line = &layout.lines[l_idx];

                        if !active_anchors.is_empty() {
                            while compute_available_width_at_y(
                                cols[col_idx].0,
                                cols[col_idx].1,
                                cur_y,
                                line.height_twip,
                                &active_anchors,
                            )
                            .is_none()
                            {
                                cur_y += Twip(120);
                                if cur_y.0 >= body_bottom.0 - reserved_footnote_h {
                                    break;
                                }
                            }
                        }

                        let fn_extra_h = measure_new_footnotes_height(
                            &line.referenced_footnotes,
                            &page_footnotes,
                            stories.footnotes.as_ref(),
                            styles,
                            fonts,
                            cols[col_idx].1,
                            self.compat_mode,
                        );
                        let eff_limit_now = body_bottom.0 - reserved_footnote_h - fn_extra_h;
                        let rem = eff_limit_now - cur_y.0;
                        let leaves_single_widow = layout.p_style.widow_control
                            && (n_lines - l_idx == 2)
                            && (line.height_twip.0 + layout.lines[l_idx + 1].height_twip.0 > rem)
                            && l_idx > 0;

                        if cur_y > col_top_anchor
                            && (line.height_twip.0 > rem || leaves_single_widow)
                        {
                            if col_idx + 1 < cols.len() {
                                col_idx += 1;
                                cur_y = col_top_anchor;
                                at_auto_wrap = true;
                            } else {
                                let ck = if l_idx == 0 && can_ckpt_before_block {
                                    Some(PageBoundaryCheckpoint {
                                        start_block_idx: b_idx,
                                        sect_idx: active_sect_idx,
                                        section_local_page_idx: section_local_page_idx + 1,
                                        num_eval: num_eval_before.clone(),
                                        seq_counters: seq_before.clone(),
                                        at_auto_wrap: true,
                                    })
                                } else {
                                    None
                                };
                                let _ = flush_and_advance_page!(ck, active_sect_idx, true);
                            }
                        }

                        if !recorded_landing {
                            recorded_landing = true;
                            let landed_page_1based = (pages_arc.len() + 1) as u32;
                            for node in &p.inlines {
                                if let InlineNode::BookmarkStart { name, .. } = node {
                                    if !name.is_empty() && !name.starts_with('_') {
                                        next_fctx
                                            .bookmark_pages
                                            .insert(name.clone(), landed_page_1based);
                                        next_fctx
                                            .bookmark_texts
                                            .insert(name.clone(), p.plain_text());
                                    }
                                }
                            }
                            if let Some(ol) = detect_heading_outline_level(p) {
                                let title = p.plain_text().trim().to_string();
                                if !title.is_empty() {
                                    next_fctx.toc_headings.push(TocHeadingEntry {
                                        outline_level: ol,
                                        title,
                                        page_number_1based: landed_page_1based,
                                        bookmark_anchor: None,
                                    });
                                }
                            }
                        }

                        if !line.referenced_footnotes.is_empty() {
                            let max_fn_cap = ((body_bottom.0 - col_top_anchor.0) * 3) / 5;
                            let added = measure_new_footnotes_height(
                                &line.referenced_footnotes,
                                &page_footnotes,
                                stories.footnotes.as_ref(),
                                styles,
                                fonts,
                                cols[col_idx].1,
                                self.compat_mode,
                            );
                            reserved_footnote_h =
                                (reserved_footnote_h + added).min(max_fn_cap.max(360));
                            for &fid in &line.referenced_footnotes {
                                if !page_footnotes.contains(&fid) {
                                    page_footnotes.push(fid);
                                }
                            }
                        }
                        for &eid in &line.referenced_endnotes {
                            if !doc_endnotes.contains(&eid) {
                                doc_endnotes.push(eid);
                            }
                        }
                        if stories.markup_mode == MarkupViewMode::AllMarkup {
                            for cid in &line.referenced_comments {
                                if !page_comments.iter().any(|(c, _)| c == cid) {
                                    page_comments.push((cid.clone(), cur_y));
                                }
                            }
                        }

                        let (line_origin_x, line_avail_w) = compute_available_width_at_y(
                            cols[col_idx].0,
                            cols[col_idx].1,
                            cur_y,
                            line.height_twip,
                            &active_anchors,
                        )
                        .unwrap_or((cols[col_idx].0, cols[col_idx].1));

                        emit_paragraph_line_box_decorations(
                            &mut cur_page.commands,
                            styles,
                            &layout.p_style,
                            line_origin_x,
                            cur_y,
                            line_avail_w,
                            line.height_twip,
                            l_idx == 0,
                            l_idx + 1 == n_lines,
                        );

                        if let Some(lnt) = &sections[active_sect_idx as usize].ln_num_type {
                            if !layout.p_style.suppress_line_numbers {
                                let num = page_line_num_counter;
                                page_line_num_counter += 1;
                                if num.is_multiple_of(lnt.count_by.max(1) as usize) {
                                    let dist = lnt.distance.unwrap_or(Twip(360));
                                    let num_str = num.to_string();
                                    let def_rs = styles.resolve_run(
                                        &docx4_model::ParagraphProps::default(),
                                        &docx4_model::RunProps::default(),
                                        None,
                                    );
                                    let ff = styles.font_for_char(&def_rs, '1');
                                    let num_hps = HalfPt(18);
                                    let mut nw = 0i32;
                                    for ch in num_str.chars() {
                                        nw += fonts.char_advance_twip(&ff, false, ch, num_hps).0;
                                    }
                                    let nx = Twip((cols[col_idx].0 .0 - dist.0 - nw).max(72));
                                    cur_page.commands.push(DrawCmd::DrawGlyphCluster {
                                        font_family: ff,
                                        size_hps: num_hps,
                                        bold: false,
                                        italic: false,
                                        color_hex: "64748B".to_string(),
                                        x: nx,
                                        baseline_y: cur_y + line.baseline_offset_twip,
                                        text: num_str,
                                    });
                                }
                            }
                        }

                        emit_line_to_page(&mut cur_page, b_idx, l_idx, line_origin_x, cur_y, line);
                        cur_y += line.height_twip;
                        at_auto_wrap = false;
                        if cur_y > max_col_y_seen {
                            max_col_y_seen = cur_y;
                        }
                        if line.after_break == LineAfterBreak::Column && col_idx + 1 < cols.len() {
                            col_idx += 1;
                            cur_y = col_top_anchor;
                            at_auto_wrap = false;
                        } else if line.after_break == LineAfterBreak::Page
                            || (line.after_break == LineAfterBreak::Column
                                && col_idx + 1 >= cols.len())
                        {
                            let ck = if l_idx + 1 == n_lines
                                && p.props.sect_pr.is_none()
                                && b_idx + 1 < doc.body.blocks.len()
                            {
                                Some(PageBoundaryCheckpoint {
                                    start_block_idx: b_idx + 1,
                                    sect_idx: active_sect_idx,
                                    section_local_page_idx: section_local_page_idx + 1,
                                    num_eval: num_eval.clone(),
                                    seq_counters: live_fctx.seq_counters.clone(),
                                    at_auto_wrap: false,
                                })
                            } else {
                                None
                            };
                            let _ = flush_and_advance_page!(ck, active_sect_idx, false);
                        }
                        l_idx += 1;
                    }

                    prev_after = layout.space_after;
                    prev_style_id = layout.style_id.clone();
                    prev_contextual = layout.p_style.contextual_spacing;

                    if p.props.sect_pr.is_some() {
                        let last_sect = sections.len().saturating_sub(1) as u16;
                        let next_sect_i =
                            block_sect_idx.get(b_idx + 1).copied().unwrap_or(last_sect);
                        let next_sect = &sections[next_sect_i as usize];
                        if next_sect.break_kind == SectionBreakKind::Continuous {
                            let sep_xs =
                                crate::multicolumn_balancer::compute_column_separator_xs(&cols);
                            if sections[active_sect_idx as usize].cols.draw_separator
                                && !sep_xs.is_empty()
                            {
                                for mid_x in sep_xs {
                                    cur_page.commands.push(DrawCmd::DrawLine {
                                        x0: mid_x,
                                        y0: col_top_anchor,
                                        x1: mid_x,
                                        y1: max_col_y_seen,
                                        stroke_twip: Twip(10),
                                        rgba_hex: "999999".to_string(),
                                    });
                                }
                            }
                            active_sect_idx = next_sect_i;
                            cols = self.compute_section_columns_for_view(
                                &sections[active_sect_idx as usize],
                            );
                            col_idx = 0;
                            col_top_anchor = max_col_y_seen + prev_after;
                            cur_y = col_top_anchor;
                            max_col_y_seen = cur_y;
                            prev_after = Twip::ZERO;
                            at_auto_wrap = false;
                        } else if b_idx + 1 < doc.body.blocks.len() {
                            let ck = Some(PageBoundaryCheckpoint {
                                start_block_idx: b_idx + 1,
                                sect_idx: next_sect_i,
                                section_local_page_idx: if next_sect_i != active_sect_idx {
                                    0
                                } else {
                                    section_local_page_idx + 1
                                },
                                num_eval: num_eval.clone(),
                                seq_counters: live_fctx.seq_counters.clone(),
                                at_auto_wrap: false,
                            });
                            let _ = flush_and_advance_page!(ck, next_sect_i, false);
                            if crate::pagination_solver::section_break_needs_blank_page(
                                next_sect.break_kind,
                                pages_arc.len() + 1,
                            ) {
                                let _ = flush_and_advance_page!(None, next_sect_i, false);
                            }
                            prev_after = Twip::ZERO;
                        }
                    }
                }
                Block::Table(t) => {
                    if cur_y > col_top_anchor && prev_after.0 > 0 {
                        cur_y += prev_after;
                    }
                    let mut tbl_x_origin = cols[col_idx].0;
                    if let Some(tbl_pr) = &t.tbl_pr {
                        if let Some(tblp) = tbl_pr.find_child("w:tblpPr") {
                            if let Some(y_val) =
                                tblp.attr("w:tblpY").and_then(|v| v.parse::<i32>().ok())
                            {
                                let target_y = match tblp.attr("w:vertAnchor") {
                                    Some("page") => Twip(y_val),
                                    Some("text") => Twip(cur_y.0 + y_val),
                                    _ => Twip(col_top_anchor.0 + y_val),
                                };
                                if target_y > cur_y {
                                    cur_y = target_y;
                                }
                            }
                            if let Some(x_val) =
                                tblp.attr("w:tblpX").and_then(|v| v.parse::<i32>().ok())
                            {
                                let target_x = match tblp.attr("w:horzAnchor") {
                                    Some("page") => Twip(x_val),
                                    _ => Twip(cols[col_idx].0 .0 + x_val),
                                };
                                tbl_x_origin = target_x.max(Twip::ZERO);
                            }
                        }
                    }
                    let tbl_pitch = if stories.adjust_line_height_in_table {
                        sections[active_sect_idx as usize].line_pitch
                    } else {
                        None
                    };
                    let shaped_tbl = layout_table_with_merges(
                        t,
                        styles,
                        fonts,
                        cols[col_idx].1,
                        tbl_pitch,
                        self.compat_mode,
                        stories.markup_mode,
                        visual_assets,
                        &mut live_fctx,
                    );
                    total_dirty = total_dirty.union(shaped_tbl.dirty_mask);

                    let header_count = shaped_tbl.rows.iter().take_while(|r| r.is_header).count();

                    let row_heights: Vec<Twip> = shaped_tbl.rows.iter().map(|r| r.height).collect();
                    let header_h = crate::table_split_engine::compute_repeating_header_height(
                        &row_heights,
                        header_count,
                    );
                    let row_break_infos: Vec<crate::pagination_solver::TableRowBreakInfo> =
                        shaped_tbl
                            .rows
                            .iter()
                            .enumerate()
                            .map(|(i, r)| crate::pagination_solver::TableRowBreakInfo {
                                row_index: i,
                                height_twip: r.height.0,
                                is_header: r.is_header,
                                cant_split: r.cant_split,
                                vmerge_group_end: i,
                            })
                            .collect();

                    for (r_idx, row) in shaped_tbl.rows.iter().enumerate() {
                        let eff_limit_now = body_bottom.0 - reserved_footnote_h;
                        let rem_now = eff_limit_now - cur_y.0;
                        let full_avail = body_bottom.0 - col_top_anchor.0;
                        let decision = crate::pagination_solver::decide_table_row_pagination(
                            &row_break_infos,
                            r_idx,
                            rem_now,
                            full_avail,
                            header_h.0,
                            cur_y == col_top_anchor,
                        );
                        if matches!(
                            decision,
                            crate::pagination_solver::RowPageDecision::MoveToNextPageWithHeaders
                        ) {
                            if col_idx + 1 < cols.len() {
                                col_idx += 1;
                                cur_y = col_top_anchor;
                                at_auto_wrap = true;
                            } else {
                                let ck = if r_idx == 0
                                    && !had_active_anchors_before
                                    && same_col0_width
                                    && !shaped_tbl.dirty_mask.requires_second_layout_pass()
                                {
                                    Some(PageBoundaryCheckpoint {
                                        start_block_idx: b_idx,
                                        sect_idx: active_sect_idx,
                                        section_local_page_idx: section_local_page_idx + 1,
                                        num_eval: num_eval_before.clone(),
                                        seq_counters: seq_before.clone(),
                                        at_auto_wrap: true,
                                    })
                                } else {
                                    None
                                };
                                let _ = flush_and_advance_page!(ck, active_sect_idx, true);
                            }
                            if r_idx >= header_count {
                                for (h_i, header_row) in
                                    shaped_tbl.rows.iter().enumerate().take(header_count)
                                {
                                    emit_merged_table_row(
                                        &mut cur_page,
                                        b_idx,
                                        tbl_x_origin,
                                        cur_y,
                                        &shaped_tbl,
                                        h_i,
                                    );
                                    cur_y += header_row.height;
                                }
                            }
                        }
                        emit_merged_table_row(
                            &mut cur_page,
                            b_idx,
                            tbl_x_origin,
                            cur_y,
                            &shaped_tbl,
                            r_idx,
                        );
                        cur_y += row.height;
                        at_auto_wrap = false;
                        if cur_y > max_col_y_seen {
                            max_col_y_seen = cur_y;
                        }
                    }
                    prev_after = Twip::ZERO;
                    prev_style_id = None;
                    prev_contextual = false;
                }
                Block::Opaque(el)
                    if el.qname == "m:oMathPara"
                        || el.local_name() == "oMathPara"
                        || el.qname == "m:oMath"
                        || el.local_name() == "oMath" =>
                {
                    let mut synth_p = Paragraph::default();
                    synth_p.inlines.push(InlineNode::Opaque(el.clone()));
                    let pl = layout_paragraph_full(
                        &synth_p,
                        styles,
                        fonts,
                        cols[col_idx].1,
                        sections[active_sect_idx as usize].line_pitch,
                        self.compat_mode,
                        stories.markup_mode,
                        None,
                        visual_assets,
                        &mut live_fctx,
                    );
                    for (l_idx, line) in pl.lines.iter().enumerate() {
                        let eff_limit_now = body_bottom.0 - reserved_footnote_h;
                        if cur_y > col_top_anchor && cur_y.0 + line.height_twip.0 > eff_limit_now {
                            if col_idx + 1 < cols.len() {
                                col_idx += 1;
                                cur_y = col_top_anchor;
                                at_auto_wrap = true;
                            } else {
                                let _ = flush_and_advance_page!(None, active_sect_idx, true);
                            }
                        }
                        emit_line_to_page(
                            &mut cur_page,
                            b_idx,
                            l_idx,
                            cols[col_idx].0,
                            cur_y,
                            line,
                        );
                        cur_y += line.height_twip;
                        at_auto_wrap = false;
                        if cur_y > max_col_y_seen {
                            max_col_y_seen = cur_y;
                        }
                    }
                    prev_after = pl.space_after;
                    prev_style_id = None;
                    prev_contextual = false;
                }
                Block::Sdt(sdt) => {
                    for inner in &sdt.blocks {
                        if let Block::Paragraph(p) = inner {
                            let pl = layout_paragraph_full(
                                p,
                                styles,
                                fonts,
                                cols[col_idx].1,
                                sections[active_sect_idx as usize].line_pitch,
                                self.compat_mode,
                                stories.markup_mode,
                                None,
                                visual_assets,
                                &mut live_fctx,
                            );
                            for (l_idx, line) in pl.lines.iter().enumerate() {
                                let eff_limit_now = body_bottom.0 - reserved_footnote_h;
                                if cur_y > col_top_anchor
                                    && cur_y.0 + line.height_twip.0 > eff_limit_now
                                {
                                    if col_idx + 1 < cols.len() {
                                        col_idx += 1;
                                        cur_y = col_top_anchor;
                                        at_auto_wrap = true;
                                    } else {
                                        let _ =
                                            flush_and_advance_page!(None, active_sect_idx, true);
                                    }
                                }
                                emit_line_to_page(
                                    &mut cur_page,
                                    b_idx,
                                    l_idx,
                                    cols[col_idx].0,
                                    cur_y,
                                    line,
                                );
                                cur_y += line.height_twip;
                                at_auto_wrap = false;
                                if cur_y > max_col_y_seen {
                                    max_col_y_seen = cur_y;
                                }
                            }
                            prev_after = pl.space_after;
                            prev_style_id = pl.style_id.clone();
                            prev_contextual = pl.p_style.contextual_spacing;
                        }
                    }
                }
                Block::Opaque(_) => {}
            }
        }

        let final_sect = &sections[active_sect_idx as usize];
        if final_sect.cols.draw_separator && cols.len() > 1 {
            for w_pair in cols.windows(2) {
                let mid_x = Twip((w_pair[0].0 .0 + w_pair[0].1 .0 + w_pair[1].0 .0) / 2);
                let sep_end = max_col_y_seen.max(col_top_anchor + Twip(240));
                cur_page.commands.push(DrawCmd::DrawLine {
                    x0: mid_x,
                    y0: col_top_anchor,
                    x1: mid_x,
                    y1: sep_end,
                    stroke_twip: Twip(10),
                    rgba_hex: "999999".to_string(),
                });
            }
        }
        if !doc_endnotes.is_empty() && !final_sect.no_endnote {
            if let Some(en_story) = stories.endnotes.as_ref() {
                let (en_left, en_width) = cols[col_idx];
                let sep_h = Twip(220);
                if cur_y.0 + sep_h.0 > body_bottom.0 - reserved_footnote_h {
                    let _ = flush_and_advance_page!(None, active_sect_idx, true);
                }
                if cur_y > col_top_anchor {
                    cur_y += Twip(120);
                }
                cur_page.commands.push(DrawCmd::DrawLine {
                    x0: cols[col_idx].0,
                    y0: cur_y + Twip(40),
                    x1: cols[col_idx].0 + Twip(2880.min(en_width.0)),
                    y1: cur_y + Twip(40),
                    stroke_twip: Twip(12),
                    rgba_hex: "555555".to_string(),
                });
                cur_y += Twip(140);
                let _ = en_left;
                let mut fctx_en = live_fctx.clone();
                for (en_ord, &eid) in doc_endnotes.iter().enumerate() {
                    if let Some(entry) = en_story.notes.get(&eid) {
                        let roman = crate::footnote_endnote_engine::FootnoteOverflowTracker::format_endnote_marker(
                            (en_ord + 1) as i32,
                            None,
                        );
                        for (eb_i, eb) in entry.blocks.iter().enumerate() {
                            if let Block::Paragraph(ep) = eb {
                                let mut ep_mod = ep.clone();
                                if eb_i == 0 {
                                    let mut prefix_r = Run::default();
                                    prefix_r.props.vert_align = Some(VertAlignRun::Superscript);
                                    prefix_r.items.push(RunItem::Text(format!("{} ", roman)));
                                    ep_mod.inlines.insert(0, InlineNode::Run(prefix_r));
                                }
                                let pl = layout_paragraph_full(
                                    &ep_mod,
                                    styles,
                                    fonts,
                                    cols[col_idx].1,
                                    None,
                                    self.compat_mode,
                                    MarkupViewMode::FinalAccepted,
                                    None,
                                    visual_assets,
                                    &mut fctx_en,
                                );
                                for line in &pl.lines {
                                    if cur_y > col_top_anchor
                                        && cur_y.0 + line.height_twip.0
                                            > body_bottom.0 - reserved_footnote_h
                                    {
                                        if col_idx + 1 < cols.len() {
                                            col_idx += 1;
                                            cur_y = col_top_anchor;
                                        } else {
                                            let _ = flush_and_advance_page!(
                                                None,
                                                active_sect_idx,
                                                true
                                            );
                                        }
                                    }
                                    emit_line_commands_only(
                                        &mut cur_page,
                                        cols[col_idx].0,
                                        cur_y,
                                        line,
                                    );
                                    cur_y += line.height_twip;
                                    if cur_y > max_col_y_seen {
                                        max_col_y_seen = cur_y;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        while !page_footnotes.is_empty() || !carry_footnotes.is_empty() {
            let cur_sect_now = &sections[active_sect_idx as usize];
            let body_left = cur_sect_now.margin_left;
            let body_width = Twip(
                (cur_sect_now.page_width.0
                    - cur_sect_now.margin_left.0
                    - cur_sect_now.margin_right.0)
                    .max(720),
            );
            carry_footnotes = emit_footnotes_on_page_with_split(
                &mut cur_page,
                &page_footnotes,
                &carry_footnotes,
                stories.footnotes.as_ref(),
                styles,
                fonts,
                body_left,
                body_width,
                body_bottom,
                reserved_footnote_h.max(300),
                self.compat_mode,
            );
            page_footnotes.clear();
            if carry_footnotes.is_empty() {
                break;
            }
            reserved_footnote_h = measure_carry_footnotes_height(
                &carry_footnotes,
                stories.footnotes.as_ref(),
                styles,
                fonts,
                body_width,
                self.compat_mode,
                (body_bottom.0 - body_top.0) / 2,
            );
            let _ = flush_and_advance_page!(None, active_sect_idx, true);
        }
        if !page_comments.is_empty() {
            emit_margin_comments_on_page(
                &mut cur_page,
                &page_comments,
                stories.comments.as_ref(),
                &sections[active_sect_idx as usize],
                styles,
                fonts,
            );
            page_comments.clear();
        }
        cur_page.commands.append(&mut foreground_anchor_cmds);
        pages_arc.push(Arc::new(cur_page));
        let _ = body_top;

        next_fctx.index_entries = live_fctx.index_entries.clone();
        next_fctx.toc_captions = live_fctx.toc_captions.clone();
        next_fctx.total_pages = pages_arc.len().max(1) as u32;
        next_fctx.current_section_pages = next_fctx.total_pages;

        let stats = resume_slice.map(|(r_page, _, _, _, _, _)| {
            (r_page, pages_arc.len().saturating_sub(r_page), 0usize)
        });
        (pages_arc, checkpoints, total_dirty, next_fctx, stats)
    }
}
