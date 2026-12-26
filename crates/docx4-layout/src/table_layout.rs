// SPDX-License-Identifier: MIT OR Apache-2.0
//! Coalesced line emission, run decorations, border conflict arbitration, and merged table layout.

#[allow(unused_imports)]
use std::collections::{BTreeMap, HashMap};

use crate::*;
use docx4_fields::FieldEvalContext;
use docx4_model::{Block, CellVAlign, ModelBorderEdge, Table, VMergeState};
use docx4_style::{
    resolve_tc_border_conflict, solve_table_cell_regions, BorderSpec, StyleSheet, TableCellContext,
    TableGridPosition, TblLookMask,
};
use docx4_units::{FieldDirtyMask, Twip};

use crate::engine_cache::*;
use crate::floating_stories::*;
use crate::paragraph_layout::*;

use crate::line_emit::*;

#[derive(Clone)]
pub(crate) struct ResolvedCellEdge {
    pub(crate) spec: BorderSpec,
    pub(crate) val_name: String,
    pub(crate) explicit_none: bool,
}

impl ResolvedCellEdge {
    fn none_default() -> Self {
        Self {
            spec: BorderSpec::NONE,
            val_name: "none".to_string(),
            explicit_none: false,
        }
    }
}

pub(crate) struct ShapedMergedCell {
    pub(crate) col_start: usize,
    pub(crate) col_span: usize,
    pub(crate) v_merge: Option<VMergeState>,
    pub(crate) v_align: CellVAlign,
    pub(crate) fill_hex: Option<String>,
    pub(crate) pad_top: Twip,
    pub(crate) pad_bottom: Twip,
    pub(crate) pad_left: Twip,
    pub(crate) top_bdr: ResolvedCellEdge,
    pub(crate) bottom_bdr: ResolvedCellEdge,
    pub(crate) left_bdr: ResolvedCellEdge,
    pub(crate) right_bdr: ResolvedCellEdge,
    pub(crate) items: Vec<CellBlockItem>,
    pub(crate) content_h: Twip,
}

pub(crate) struct ShapedMergedRow {
    pub(crate) is_header: bool,
    pub(crate) cant_split: bool,
    pub(crate) height: Twip,
    pub(crate) cells: Vec<ShapedMergedCell>,
}

pub(crate) struct ShapedTable {
    pub(crate) col_widths: Vec<Twip>,
    pub(crate) col_x_offsets: Vec<Twip>,
    pub(crate) indent_left: Twip,
    pub(crate) rows: Vec<ShapedMergedRow>,
    pub(crate) dirty_mask: FieldDirtyMask,
}

fn parse_raw_grid_cols_with_omitted(table: &Table, n_cols: usize) -> Option<Vec<Option<Twip>>> {
    let raw = table.tbl_grid_raw.as_ref()?;
    let cols: Vec<Option<Twip>> = raw
        .child_elements()
        .filter(|c| c.qname == "w:gridCol" || c.local_name() == "gridCol")
        .map(|gc| {
            gc.attr("w:w")
                .or_else(|| gc.attr("w"))
                .and_then(|v| v.trim().parse::<i32>().ok())
                .filter(|&w| w > 0)
                .map(Twip)
        })
        .collect();
    if cols.len() == n_cols && cols.iter().any(|c| c.is_some()) && cols.iter().any(|c| c.is_none())
    {
        Some(cols)
    } else {
        None
    }
}

pub(crate) fn resolve_cell_edge_candidate(
    styles: &StyleSheet,
    cell_edge: Option<&ModelBorderEdge>,
    tbl_edge: Option<&ModelBorderEdge>,
) -> ResolvedCellEdge {
    if let Some(ce) = cell_edge {
        if ce.is_none_or_nil() {
            return ResolvedCellEdge {
                spec: BorderSpec {
                    is_explicit_cell: true,
                    style_rank: 0,
                    size_eighth_pt: docx4_units::EighthPt(0),
                    color_rgb: [0, 0, 0],
                },
                val_name: ce.val.clone(),
                explicit_none: true,
            };
        }
        return ResolvedCellEdge {
            spec: styles.model_border_to_spec(ce, true),
            val_name: ce.val.clone(),
            explicit_none: false,
        };
    }
    if let Some(te) = tbl_edge {
        if te.is_none_or_nil() {
            return ResolvedCellEdge {
                spec: BorderSpec::NONE,
                val_name: te.val.clone(),
                explicit_none: true,
            };
        }
        return ResolvedCellEdge {
            spec: styles.model_border_to_spec(te, false),
            val_name: te.val.clone(),
            explicit_none: false,
        };
    }
    ResolvedCellEdge::none_default()
}

pub(crate) fn arbitrate_shared_edge<'a>(
    a: &'a ResolvedCellEdge,
    b: &'a ResolvedCellEdge,
) -> &'a ResolvedCellEdge {
    if a.explicit_none && a.spec.is_explicit_cell && !b.spec.is_explicit_cell {
        return a;
    }
    if b.explicit_none && b.spec.is_explicit_cell && !a.spec.is_explicit_cell {
        return b;
    }
    let winner = resolve_tc_border_conflict(&a.spec, &b.spec);
    if std::ptr::eq(winner, &a.spec) {
        a
    } else {
        b
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn layout_table_with_merges(
    table: &Table,
    styles: &StyleSheet,
    fonts: &dyn FontMetricsProvider,
    avail_width: Twip,
    tbl_pitch: Option<Twip>,
    compat_mode: CompatibilityMode,
    markup_mode: MarkupViewMode,
    visual_assets: VisualAssets<'_>,
    field_ctx: &mut FieldEvalContext,
) -> ShapedTable {
    layout_table_with_merges_depth(
        table,
        styles,
        fonts,
        avail_width,
        tbl_pitch,
        compat_mode,
        markup_mode,
        visual_assets,
        field_ctx,
        0,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn layout_table_with_merges_depth(
    table: &Table,
    styles: &StyleSheet,
    fonts: &dyn FontMetricsProvider,
    avail_width: Twip,
    tbl_pitch: Option<Twip>,
    compat_mode: CompatibilityMode,
    markup_mode: MarkupViewMode,
    visual_assets: VisualAssets<'_>,
    field_ctx: &mut FieldEvalContext,
    depth: u8,
) -> ShapedTable {
    let tp = table.extract_props();
    let n_cols = crate::pagination_solver::compute_effective_table_grid_cols(table);
    let cell_spacing = crate::pagination_solver::parse_table_cell_spacing_twip(table);
    let tbl_align = crate::table_split_engine::parse_table_horizontal_align(table);

    let col_widths = if table.tbl_grid.len() == n_cols {
        table.tbl_grid.clone()
    } else if let Some(partial_grid) = parse_raw_grid_cols_with_omitted(table, n_cols) {
        // ECMA-376: when w:tblGrid declares all columns with some omitted w:gridCol/@w:w,
        // preserve explicit grid widths and size omitted columns minimally from content.
        let mut out_w = Vec::with_capacity(n_cols);
        for (c_idx, gw) in partial_grid.into_iter().enumerate() {
            if let Some(w) = gw {
                out_w.push(w);
            } else {
                let mut content_w = 0i32;
                for row in &table.rows {
                    let mut cur = 0usize;
                    for cell in &row.cells {
                        let span = (cell.grid_span as usize).max(1);
                        if span == 1 && cur == c_idx {
                            for cb in &cell.blocks {
                                if let Block::Paragraph(cp) = cb {
                                    let txt = cp.plain_text();
                                    if !txt.trim().is_empty() {
                                        content_w =
                                            content_w.max((txt.chars().count() as i32) * 110 + 216);
                                    }
                                }
                            }
                        }
                        cur += span;
                    }
                }
                out_w.push(Twip(content_w.max(20)));
            }
        }
        out_w
    } else {
        let mut af_metrics = Vec::new();
        for row in &table.rows {
            let mut c_cur = 0usize;
            for cell in &row.cells {
                let span = (cell.grid_span as usize).max(1);
                let pref = match cell.width_twip {
                    Some(w) if w.0 > 0 => crate::table_autofit::CellWidthPreference::FixedDxa(w),
                    _ => crate::table_autofit::CellWidthPreference::Auto,
                };
                let mut max_line = 240i32;
                let mut min_word = 120i32;
                for cb in &cell.blocks {
                    if let Block::Paragraph(cp) = cb {
                        let txt = cp.plain_text();
                        let approx_w = (txt.chars().count() as i32) * 110;
                        max_line = max_line.max(approx_w);
                        for w_tok in txt.split_whitespace() {
                            min_word = min_word.max((w_tok.chars().count() as i32) * 110);
                        }
                    }
                }
                af_metrics.push(crate::table_autofit::AutoFitCellMetric {
                    col_start: c_cur,
                    grid_span: span,
                    pref,
                    min_word_twip: Twip(min_word),
                    max_line_twip: Twip(max_line),
                    h_padding_twip: Twip(216),
                });
                c_cur += span;
            }
        }
        let solved = crate::table_autofit::solve_table_autofit_widths(
            n_cols,
            &table.tbl_grid,
            &af_metrics,
            avail_width,
            tp.layout_fixed,
        );
        if solved.len() == n_cols {
            solved
        } else {
            vec![Twip(avail_width.0 / (n_cols as i32)); n_cols]
        }
    };

    let col_x_offsets = crate::bidi_layout::compute_visual_table_column_x_offsets(
        &col_widths,
        Twip::ZERO,
        tp.bidi_visual,
    );

    let style_tbl = styles.resolve_table_style_props(tp.style_id.as_deref());
    let eff_bdr_top = tp.borders.top.as_ref().or(style_tbl.borders.top.as_ref());
    let eff_bdr_bottom = tp
        .borders
        .bottom
        .as_ref()
        .or(style_tbl.borders.bottom.as_ref());
    let eff_bdr_left = tp.borders.left.as_ref().or(style_tbl.borders.left.as_ref());
    let eff_bdr_right = tp
        .borders
        .right
        .as_ref()
        .or(style_tbl.borders.right.as_ref());
    let eff_bdr_inside_h = tp
        .borders
        .inside_h
        .as_ref()
        .or(style_tbl.borders.inside_h.as_ref());
    let eff_bdr_inside_v = tp
        .borders
        .inside_v
        .as_ref()
        .or(style_tbl.borders.inside_v.as_ref());

    let def_top = tp
        .cell_margins
        .top
        .or(style_tbl.cell_margins.top)
        .unwrap_or(Twip::ZERO);
    let def_bottom = tp
        .cell_margins
        .bottom
        .or(style_tbl.cell_margins.bottom)
        .unwrap_or(Twip::ZERO);
    let def_left = tp
        .cell_margins
        .left
        .or(style_tbl.cell_margins.left)
        .unwrap_or(Twip(108));
    let def_right = tp
        .cell_margins
        .right
        .or(style_tbl.cell_margins.right)
        .unwrap_or(Twip(108));

    let n_rows = table.rows.len();
    let tbl_look = table
        .tbl_pr
        .as_ref()
        .and_then(|pr| {
            pr.child_elements()
                .find(|c| c.qname == "w:tblLook" || c.local_name() == "tblLook")
        })
        .map(TblLookMask::parse_xml_element)
        .unwrap_or(TblLookMask::WORD_DEFAULT);
    let mut dirty = FieldDirtyMask::empty();
    let mut rows_out = Vec::with_capacity(n_rows);

    for (r_idx, row) in table.rows.iter().enumerate() {
        let row_props = crate::pagination_solver::parse_row_layout_props(row);
        let mut max_h = Twip(240);
        let mut cells_out = Vec::with_capacity(row.cells.len());
        let mut col_cursor = row_props.grid_before;

        for cell in &row.cells {
            let cp_props = cell.extract_props();
            let pad_top = cp_props.margins.top.unwrap_or(def_top);
            let pad_bottom = cp_props.margins.bottom.unwrap_or(def_bottom);
            let pad_left = cp_props.margins.left.unwrap_or(def_left);
            let pad_right = cp_props.margins.right.unwrap_or(def_right);

            let span = (cell.grid_span as usize).max(1);
            let span_w: i32 = col_widths
                .iter()
                .skip(col_cursor)
                .take(span)
                .map(|w| w.0)
                .sum();
            let inner_w = Twip((span_w - pad_left.0 - pad_right.0).max(160));
            let mut items_in_cell = Vec::new();
            let mut text_h = 0i32;

            let active_regions = solve_table_cell_regions(
                tbl_look,
                TableGridPosition::new(r_idx, col_cursor, n_rows, n_cols),
            )
            .to_ordered_vec();
            let cell_table_ctx = tp.style_id.as_deref().map(|sid| TableCellContext {
                table_style_id: Some(sid),
                active_regions: &active_regions,
            });

            if cell.v_merge != Some(VMergeState::Continue) {
                let mut prev_cell_after = Twip::ZERO;
                let mut prev_cell_ctx = false;
                let mut prev_cell_sid: Option<String> = None;
                for (cb_idx, cb) in cell.blocks.iter().enumerate() {
                    match cb {
                        Block::Paragraph(cp) => {
                            let pl = layout_paragraph_full_with_table_ctx(
                                cp,
                                styles,
                                fonts,
                                inner_w,
                                tbl_pitch,
                                compat_mode,
                                markup_mode,
                                None,
                                visual_assets,
                                field_ctx,
                                cell_table_ctx,
                                cell.shading_fill_hex.as_deref(),
                            );
                            if cb_idx > 0 {
                                let gap = crate::table_split_engine::compute_cell_paragraph_gap(
                                    prev_cell_after,
                                    pl.space_before,
                                    prev_cell_ctx,
                                    prev_cell_sid.is_some() && prev_cell_sid == pl.style_id,
                                );
                                text_h += gap.0;
                            }
                            prev_cell_after = pl.space_after;
                            prev_cell_ctx = pl.p_style.contextual_spacing;
                            prev_cell_sid = pl.style_id.clone();
                            dirty = dirty.union(pl.field_dirty_mask);
                            for l in pl.lines {
                                text_h += l.height_twip.0;
                                items_in_cell.push(CellBlockItem::Line(cb_idx as u16, l));
                            }
                        }
                        Block::Table(nested_t) if depth < 6 => {
                            let nt = layout_table_with_merges_depth(
                                nested_t,
                                styles,
                                fonts,
                                inner_w,
                                tbl_pitch,
                                compat_mode,
                                markup_mode,
                                visual_assets,
                                field_ctx,
                                depth + 1,
                            );
                            dirty = dirty.union(nt.dirty_mask);
                            let nh: i32 = nt.rows.iter().map(|nr| nr.height.0).sum();
                            text_h += nh;
                            items_in_cell.push(CellBlockItem::NestedTable(nt));
                        }
                        _ => {}
                    }
                }
            }

            let tbl_top = if r_idx == 0 {
                eff_bdr_top
            } else {
                eff_bdr_inside_h
            };
            let tbl_bottom = if r_idx + 1 == n_rows {
                eff_bdr_bottom
            } else {
                eff_bdr_inside_h
            };
            let tbl_left = if col_cursor == 0 {
                eff_bdr_left
            } else {
                eff_bdr_inside_v
            };
            let tbl_right = if col_cursor + span >= n_cols {
                eff_bdr_right
            } else {
                eff_bdr_inside_v
            };

            let top_bdr =
                resolve_cell_edge_candidate(styles, cp_props.borders.top.as_ref(), tbl_top);
            let bottom_bdr =
                resolve_cell_edge_candidate(styles, cp_props.borders.bottom.as_ref(), tbl_bottom);
            let left_bdr =
                resolve_cell_edge_candidate(styles, cp_props.borders.left.as_ref(), tbl_left);
            let right_bdr =
                resolve_cell_edge_candidate(styles, cp_props.borders.right.as_ref(), tbl_right);

            let total_cell_h = text_h + pad_top.0 + pad_bottom.0 + cell_spacing.0 * 2;
            if cell.v_merge.is_none() && total_cell_h > max_h.0 {
                max_h = Twip(total_cell_h);
            }
            cells_out.push(ShapedMergedCell {
                col_start: col_cursor,
                col_span: span,
                v_merge: cell.v_merge,
                v_align: cell.v_align,
                fill_hex: cell.shading_fill_hex.clone(),
                pad_top,
                pad_bottom,
                pad_left,
                top_bdr,
                bottom_bdr,
                left_bdr,
                right_bdr,
                items: items_in_cell,
                content_h: Twip(text_h),
            });
            col_cursor += span;
        }

        let resolved_row_h = crate::pagination_solver::resolve_row_height_twip(max_h, &row_props);
        rows_out.push(ShapedMergedRow {
            is_header: row_props.is_header,
            cant_split: row_props.cant_split,
            height: resolved_row_h,
            cells: cells_out,
        });
    }

    let mut row_heights_raw: Vec<i32> = rows_out.iter().map(|r| r.height.0).collect();
    for (r_idx, row) in rows_out.iter().enumerate() {
        for cell in &row.cells {
            if cell.v_merge == Some(VMergeState::Restart) {
                let req_h = cell.content_h.0 + cell.pad_top.0 + cell.pad_bottom.0;
                let mut end_r = r_idx;
                while end_r + 1 < rows_out.len() {
                    let cont = rows_out[end_r + 1].cells.iter().any(|nc| {
                        nc.col_start == cell.col_start && nc.v_merge == Some(VMergeState::Continue)
                    });
                    if cont {
                        end_r += 1;
                    } else {
                        break;
                    }
                }
                crate::table_border_grid_solver::distribute_vmerge_heights(
                    &mut row_heights_raw,
                    r_idx,
                    end_r,
                    req_h,
                );
            }
        }
    }
    for (r_idx, h_val) in row_heights_raw.into_iter().enumerate() {
        rows_out[r_idx].height = Twip(h_val);
    }

    let total_tbl_w = Twip(col_widths.iter().map(|w| w.0).sum());
    let has_direct_tbl_ind = table
        .tbl_pr
        .as_ref()
        .map(|pr| pr.child_elements().any(|c| c.qname == "w:tblInd"))
        .unwrap_or(false);
    let raw_tbl_ind = if has_direct_tbl_ind {
        tp.indent_left
    } else {
        style_tbl.indent_left.unwrap_or(tp.indent_left)
    };
    let has_tbl_ind = has_direct_tbl_ind || style_tbl.indent_left.is_some();
    let mut eff_indent = crate::table_split_engine::compute_table_origin_offset(
        tbl_align,
        raw_tbl_ind,
        total_tbl_w,
        avail_width,
    );
    // ECMA-376 / [MS-DOCX] compatibilityMode <= 14 (Word 2007/2010) aligns table cell text
    // with paragraph margins by shifting implicit style-inherited tables left by cell_margin_left.
    // Word 2013+ (compatibilityMode 15) and explicit w:tblInd anchor the leading table border directly.
    if tbl_align == crate::table_split_engine::TableHorizontalAlign::Start
        && compat_mode != CompatibilityMode::Word2013PlusMode15
        && !has_direct_tbl_ind
        && style_tbl.indent_left.is_some()
        && depth == 0
    {
        eff_indent = Twip(eff_indent.0 - def_left.0);
    }
    let _ = has_tbl_ind;

    ShapedTable {
        col_widths,
        col_x_offsets,
        indent_left: eff_indent,
        rows: rows_out,
        dirty_mask: dirty,
    }
}

pub(crate) fn emit_merged_table_row(
    page: &mut PageDisplayList,
    block_index: usize,
    origin_x: Twip,
    y_top: Twip,
    tbl: &ShapedTable,
    r_idx: usize,
) {
    let base_x = origin_x + tbl.indent_left;
    let row = &tbl.rows[r_idx];
    for (cell_pos, cell) in row.cells.iter().enumerate() {
        if cell.v_merge == Some(VMergeState::Continue) {
            continue;
        }
        let cw: i32 = tbl
            .col_widths
            .iter()
            .skip(cell.col_start)
            .take(cell.col_span)
            .map(|w| w.0)
            .sum();
        let cx_off = if cell.col_start < tbl.col_x_offsets.len() {
            let first_x = tbl.col_x_offsets[cell.col_start].0;
            let last_col = (cell.col_start + cell.col_span - 1).min(tbl.col_x_offsets.len() - 1);
            first_x.min(tbl.col_x_offsets[last_col].0)
        } else {
            tbl.col_widths
                .iter()
                .take(cell.col_start)
                .map(|w| w.0)
                .sum()
        };
        let cell_x = base_x + Twip(cx_off);

        let mut merged_h = row.height.0;
        let mut end_r = r_idx;
        if cell.v_merge == Some(VMergeState::Restart) {
            let mut next_r = r_idx + 1;
            while next_r < tbl.rows.len() {
                let nr = &tbl.rows[next_r];
                let continues = nr.cells.iter().any(|nc| {
                    nc.col_start == cell.col_start && nc.v_merge == Some(VMergeState::Continue)
                });
                if continues {
                    merged_h += nr.height.0;
                    end_r = next_r;
                    next_r += 1;
                } else {
                    break;
                }
            }
        }

        if let Some(fill_hex) = &cell.fill_hex {
            page.commands.push(DrawCmd::FillRect {
                x: cell_x,
                y: y_top,
                w: Twip(cw),
                h: Twip(merged_h),
                rgba_hex: fill_hex.clone(),
            });
        }

        let top_win = if r_idx > 0 {
            if let Some(above) = tbl.rows[r_idx - 1]
                .cells
                .iter()
                .find(|ac| ac.col_start == cell.col_start)
            {
                arbitrate_shared_edge(&above.bottom_bdr, &cell.top_bdr)
            } else {
                &cell.top_bdr
            }
        } else {
            &cell.top_bdr
        };

        let bottom_src = if end_r > r_idx {
            tbl.rows[end_r]
                .cells
                .iter()
                .find(|ec| ec.col_start == cell.col_start)
                .map(|ec| &ec.bottom_bdr)
                .unwrap_or(&cell.bottom_bdr)
        } else {
            &cell.bottom_bdr
        };
        let bottom_win = if end_r + 1 < tbl.rows.len() {
            if let Some(below) = tbl.rows[end_r + 1]
                .cells
                .iter()
                .find(|bc| bc.col_start == cell.col_start)
            {
                arbitrate_shared_edge(bottom_src, &below.top_bdr)
            } else {
                bottom_src
            }
        } else {
            bottom_src
        };

        let left_win = if cell_pos > 0 {
            arbitrate_shared_edge(&row.cells[cell_pos - 1].right_bdr, &cell.left_bdr)
        } else {
            &cell.left_bdr
        };
        let right_win = if cell_pos + 1 < row.cells.len() {
            arbitrate_shared_edge(&cell.right_bdr, &row.cells[cell_pos + 1].left_bdr)
        } else {
            &cell.right_bdr
        };

        let x0 = cell_x;
        let x1 = cell_x + Twip(cw);
        let y0 = y_top;
        let y1 = y_top + Twip(merged_h);
        emit_resolved_border_segment(
            &mut page.commands,
            &top_win.spec,
            &top_win.val_name,
            x0,
            y0,
            x1,
            y0,
        );
        if end_r + 1 == tbl.rows.len() {
            emit_resolved_border_segment(
                &mut page.commands,
                &bottom_win.spec,
                &bottom_win.val_name,
                x0,
                y1,
                x1,
                y1,
            );
        }
        emit_resolved_border_segment(
            &mut page.commands,
            &left_win.spec,
            &left_win.val_name,
            x0,
            y0,
            x0,
            y1,
        );
        if cell_pos + 1 == row.cells.len() {
            emit_resolved_border_segment(
                &mut page.commands,
                &right_win.spec,
                &right_win.val_name,
                x1,
                y0,
                x1,
                y1,
            );
        }

        let avail_inner_h = (merged_h - cell.pad_top.0 - cell.pad_bottom.0).max(0);
        let extra_y = match cell.v_align {
            CellVAlign::Top => 0,
            CellVAlign::Center => ((avail_inner_h - cell.content_h.0).max(0)) / 2,
            CellVAlign::Bottom => (avail_inner_h - cell.content_h.0).max(0),
        };

        let mut cy = y_top + cell.pad_top + Twip(extra_y);
        let mut line_counter = 0usize;
        for item in &cell.items {
            match item {
                CellBlockItem::Line(cb_idx, line) => {
                    let tag =
                        HitContainerTag::table_cell(r_idx as u16, cell.col_start as u8, *cb_idx);
                    emit_line_to_page_tagged(
                        page,
                        block_index,
                        line_counter,
                        tag,
                        cell_x + cell.pad_left,
                        cy,
                        line,
                    );
                    cy += line.height_twip;
                    line_counter += 1;
                }
                CellBlockItem::NestedTable(nt) => {
                    for (nr_i, nrow) in nt.rows.iter().enumerate() {
                        emit_merged_table_row(
                            page,
                            block_index,
                            cell_x + cell.pad_left,
                            cy,
                            nt,
                            nr_i,
                        );
                        cy += nrow.height;
                    }
                }
            }
        }
    }
}
