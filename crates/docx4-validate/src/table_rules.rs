// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::{ValidationReport, WordConformanceTier};
use docx4_xml::XmlElement;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CellVMergeKind {
    None,
    Restart,
    Continue,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditedCellSpan {
    pub col_start: usize,
    pub col_span: usize,
    pub vmerge: CellVMergeKind,
    pub has_block_child: bool,
    pub width_dxa: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditedTableTopology {
    pub nesting_depth: usize,
    pub grid_col_widths: Vec<i64>,
    pub row_effective_spans: Vec<usize>,
    pub jagged_rows: Vec<(usize, usize, usize)>,
    pub invalid_vmerge_continuations: Vec<(usize, usize)>,
    pub non_prefix_header_rows: Vec<usize>,
    pub empty_rows: Vec<usize>,
    pub cells_without_block: usize,
}

#[derive(Debug, Clone, Default)]
pub struct StoryTableAuditSummary {
    pub tables: Vec<AuditedTableTopology>,
    pub max_nesting_depth: usize,
}

pub fn audit_story_tables(
    root: &XmlElement,
    part_name: &str,
    strict_mode: bool,
    emit_cell_no_p_warning: bool,
    rep: &mut ValidationReport,
) -> StoryTableAuditSummary {
    let mut summary = StoryTableAuditSummary::default();
    walk_for_tables(
        root,
        0,
        part_name,
        strict_mode,
        emit_cell_no_p_warning,
        &mut summary,
        rep,
    );
    summary
}

fn walk_for_tables(
    el: &XmlElement,
    current_table_depth: usize,
    part_name: &str,
    strict_mode: bool,
    emit_cell_no_p_warning: bool,
    summary: &mut StoryTableAuditSummary,
    rep: &mut ValidationReport,
) {
    if el.local_name() == "tbl" && (el.qname == "w:tbl" || el.qname == "tbl") {
        let depth = current_table_depth + 1;
        if depth > summary.max_nesting_depth {
            summary.max_nesting_depth = depth;
        }
        if depth > 20 {
            rep.push(
                "TABLE_EXCESSIVE_NESTING",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                format!(
                    "table nesting depth {} exceeds ECMA-376 safety ceiling (20)",
                    depth
                ),
            );
        }
        let topo = audit_single_table(
            el,
            depth,
            part_name,
            strict_mode,
            emit_cell_no_p_warning,
            rep,
        );
        summary.tables.push(topo);
        for ch in el.child_elements() {
            walk_for_tables(
                ch,
                depth,
                part_name,
                strict_mode,
                emit_cell_no_p_warning,
                summary,
                rep,
            );
        }
    } else {
        for ch in el.child_elements() {
            walk_for_tables(
                ch,
                current_table_depth,
                part_name,
                strict_mode,
                emit_cell_no_p_warning,
                summary,
                rep,
            );
        }
    }
}

fn audit_single_table(
    tbl: &XmlElement,
    depth: usize,
    part_name: &str,
    strict_mode: bool,
    emit_cell_no_p_warning: bool,
    rep: &mut ValidationReport,
) -> AuditedTableTopology {
    let mut grid_col_widths = Vec::new();
    let mut rows: Vec<&XmlElement> = Vec::new();

    collect_table_direct_parts(tbl, &mut grid_col_widths, &mut rows);

    if rows.is_empty() {
        rep.push(
            "TABLE_NO_ROWS",
            WordConformanceTier::EditRefusedCorrupt,
            Some(part_name.to_string()),
            "<w:tbl> contains zero <w:tr> rows",
        );
    }

    let declared_cols = grid_col_widths.len();
    if declared_cols == 0 && strict_mode {
        rep.push(
            "TABLE_MISSING_TBLGRID",
            WordConformanceTier::Warning,
            Some(part_name.to_string()),
            "<w:tbl> has empty or missing <w:tblGrid>",
        );
    }

    let mut row_effective_spans = Vec::with_capacity(rows.len());
    let mut jagged_rows = Vec::new();
    let mut invalid_vmerge_continuations = Vec::new();
    let mut non_prefix_header_rows = Vec::new();
    let mut empty_rows = Vec::new();
    let mut cells_without_block = 0usize;

    let mut prev_row_spans: Vec<AuditedCellSpan> = Vec::new();
    let mut header_prefix_broken = false;

    for (row_idx, tr) in rows.iter().enumerate() {
        let (grid_before, grid_after, is_header_row) =
            extract_row_props(tr, part_name, strict_mode, rep);
        if is_header_row {
            if header_prefix_broken {
                non_prefix_header_rows.push(row_idx);
                if strict_mode {
                    rep.push(
                        "TABLE_NON_CONTIGUOUS_HEADER_ROW",
                        WordConformanceTier::Warning,
                        Some(part_name.to_string()),
                        format!(
                            "row {} sets w:tblHeader after non-header row; strict processors will not repeat it",
                            row_idx
                        ),
                    );
                }
            }
        } else {
            header_prefix_broken = true;
        }

        let mut tcs = Vec::new();
        collect_row_cells(tr, &mut tcs);
        if tcs.is_empty() {
            empty_rows.push(row_idx);
            rep.push(
                "TABLE_EMPTY_ROW",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                format!("<w:tr> at index {} contains zero <w:tc> cells", row_idx),
            );
        }

        let mut col_cursor = grid_before;
        let mut current_spans = Vec::with_capacity(tcs.len());
        for tc in tcs {
            let (span, vmerge, width_dxa) = extract_cell_props(tc, part_name, strict_mode, rep);
            let has_block = tc.child_elements().any(|c| {
                matches!(
                    c.local_name(),
                    "p" | "tbl"
                        | "sdt"
                        | "altChunk"
                        | "customXml"
                        | "ins"
                        | "del"
                        | "moveFrom"
                        | "moveTo"
                )
            });
            if !has_block {
                cells_without_block += 1;
                if emit_cell_no_p_warning {
                    rep.push(
                        "TABLE_TC_NO_PARAGRAPH",
                        WordConformanceTier::Warning,
                        Some(part_name.to_string()),
                        "<w:tc> contains no <w:p> or block content",
                    );
                }
            }
            if vmerge == CellVMergeKind::Continue {
                let valid_above = prev_row_spans.iter().any(|above| {
                    above.col_start == col_cursor
                        && above.col_span == span
                        && above.vmerge != CellVMergeKind::None
                });
                if !valid_above {
                    invalid_vmerge_continuations.push((row_idx, col_cursor));
                    if strict_mode {
                        rep.push(
                            "TABLE_ORPHAN_VMERGE_CONTINUE",
                            WordConformanceTier::Warning,
                            Some(part_name.to_string()),
                            format!(
                                "row {} col {} has w:vMerge continue without matching merged cell above",
                                row_idx, col_cursor
                            ),
                        );
                    }
                }
            }
            current_spans.push(AuditedCellSpan {
                col_start: col_cursor,
                col_span: span,
                vmerge,
                has_block_child: has_block,
                width_dxa,
            });
            col_cursor += span;
        }
        col_cursor += grid_after;
        row_effective_spans.push(col_cursor);

        if declared_cols > 0 && col_cursor != declared_cols {
            jagged_rows.push((row_idx, col_cursor, declared_cols));
            if col_cursor > declared_cols && strict_mode {
                rep.push(
                    "TABLE_ROW_EXCEEDS_TBLGRID",
                    WordConformanceTier::Warning,
                    Some(part_name.to_string()),
                    format!(
                        "row {} spans {} grid columns, exceeding tblGrid count {}",
                        row_idx, col_cursor, declared_cols
                    ),
                );
            } else if strict_mode {
                rep.push(
                    "TABLE_JAGGED_ROW_SPAN",
                    WordConformanceTier::Warning,
                    Some(part_name.to_string()),
                    format!(
                        "row {} spans {} grid columns vs tblGrid count {}",
                        row_idx, col_cursor, declared_cols
                    ),
                );
            }
        }

        prev_row_spans = current_spans;
    }

    AuditedTableTopology {
        nesting_depth: depth,
        grid_col_widths,
        row_effective_spans,
        jagged_rows,
        invalid_vmerge_continuations,
        non_prefix_header_rows,
        empty_rows,
        cells_without_block,
    }
}

fn collect_table_direct_parts<'a>(
    container: &'a XmlElement,
    grid_cols: &mut Vec<i64>,
    rows: &mut Vec<&'a XmlElement>,
) {
    for ch in container.child_elements() {
        match ch.local_name() {
            "tblGrid" => {
                for gc in ch.child_elements() {
                    if gc.local_name() == "gridCol" {
                        let w = gc
                            .attr("w:w")
                            .or_else(|| gc.attr("w"))
                            .and_then(|s| s.parse::<i64>().ok())
                            .unwrap_or(0);
                        grid_cols.push(w);
                    }
                }
            }
            "tr" => rows.push(ch),
            "sdt" | "customXml" => {
                for sub in ch.child_elements() {
                    if sub.local_name() == "sdtContent" || ch.local_name() == "customXml" {
                        collect_table_direct_parts(sub, grid_cols, rows);
                    }
                }
            }
            _ => {}
        }
    }
}

fn collect_row_cells<'a>(container: &'a XmlElement, cells: &mut Vec<&'a XmlElement>) {
    for ch in container.child_elements() {
        match ch.local_name() {
            "tc" => cells.push(ch),
            "sdt" => {
                for sub in ch.child_elements() {
                    if sub.local_name() == "sdtContent" {
                        collect_row_cells(sub, cells);
                    }
                }
            }
            "customXml" | "ins" | "del" => collect_row_cells(ch, cells),
            _ => {}
        }
    }
}

fn extract_row_props(
    tr: &XmlElement,
    part_name: &str,
    strict_mode: bool,
    rep: &mut ValidationReport,
) -> (usize, usize, bool) {
    let mut before = 0usize;
    let mut after = 0usize;
    let mut is_hdr = false;
    for ch in tr.child_elements() {
        if ch.local_name() == "trPr" {
            for prop in ch.child_elements() {
                match prop.local_name() {
                    "gridBefore" => {
                        before = prop
                            .attr("w:val")
                            .or_else(|| prop.attr("val"))
                            .and_then(|s| s.parse::<usize>().ok())
                            .unwrap_or(0);
                    }
                    "gridAfter" => {
                        after = prop
                            .attr("w:val")
                            .or_else(|| prop.attr("val"))
                            .and_then(|s| s.parse::<usize>().ok())
                            .unwrap_or(0);
                    }
                    "tblHeader" => {
                        let v = prop
                            .attr("w:val")
                            .or_else(|| prop.attr("val"))
                            .unwrap_or("1");
                        is_hdr = !matches!(v, "0" | "false" | "off");
                    }
                    "cnfStyle" => {
                        if let Some(mask) = prop.attr("w:val").or_else(|| prop.attr("val")) {
                            if (mask.len() != 12 || !mask.bytes().all(|b| b == b'0' || b == b'1'))
                                && strict_mode
                            {
                                rep.push(
                                    "TABLE_INVALID_CNFSTYLE",
                                    WordConformanceTier::Warning,
                                    Some(part_name.to_string()),
                                    format!("invalid 12-bit cnfStyle '{}'", mask),
                                );
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    (before, after, is_hdr)
}

fn extract_cell_props(
    tc: &XmlElement,
    part_name: &str,
    _strict_mode: bool,
    rep: &mut ValidationReport,
) -> (usize, CellVMergeKind, Option<i64>) {
    let mut span = 1usize;
    let mut vmerge = CellVMergeKind::None;
    let mut width_dxa = None;

    for ch in tc.child_elements() {
        if ch.local_name() == "tcPr" {
            for prop in ch.child_elements() {
                match prop.local_name() {
                    "gridSpan" => {
                        match prop
                            .attr("w:val")
                            .or_else(|| prop.attr("val"))
                            .and_then(|s| s.parse::<i64>().ok())
                        {
                            Some(v) if v >= 1 => span = v as usize,
                            Some(v) => {
                                rep.push(
                                    "TABLE_NON_POSITIVE_GRIDSPAN",
                                    WordConformanceTier::EditRefusedCorrupt,
                                    Some(part_name.to_string()),
                                    format!("w:gridSpan '{}' must be >= 1", v),
                                );
                            }
                            None => {}
                        }
                    }
                    "vMerge" => match prop.attr("w:val").or_else(|| prop.attr("val")) {
                        Some("restart") => vmerge = CellVMergeKind::Restart,
                        _ => vmerge = CellVMergeKind::Continue,
                    },
                    "tcW" => {
                        width_dxa = prop
                            .attr("w:w")
                            .or_else(|| prop.attr("w"))
                            .and_then(|s| s.parse::<i64>().ok());
                    }
                    _ => {}
                }
            }
        }
    }
    (span, vmerge, width_dxa)
}
