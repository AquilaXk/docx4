// SPDX-License-Identifier: MIT OR Apache-2.0
//! Stateful handlers for all 48 `table.*` table authoring, layout, formula, and formatting commands.

use crate::cmd::helpers::{make_text_paragraph, resolve_block_index};
use crate::compare_combine::paragraph_plain_text;
use crate::normal_session::{CmdResult, CmdVal, EngineCommandError, ManagedDocumentTab};
use crate::references_bib_formula::evaluate_table_formula;
use crate::table_engine::{
    apply_autofit_widths, sort_table_multi_key, TableSortKey, TableSortKind,
};
use docx4_model::{
    Block, CellVAlign, Justification, ParagraphProps, RunProps, Table, TableCell, TableRow,
    VMergeState,
};
use docx4_units::Twip;
use docx4_xml::{XmlElement, XmlNode};
use std::collections::BTreeMap;

/// Dispatches all 48 `table.*` commands against the active document tab.
pub(crate) fn dispatch_table(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    args: &BTreeMap<String, CmdVal>,
) -> Result<CmdResult, EngineCommandError> {
    if cmd_id == "table.insert" {
        return insert_table(tab, cmd_id, args);
    }
    let tbl_idx = locate_table_block(tab, args);
    if cmd_id == "table.evaluateFormula" {
        return eval_formula(tab, tbl_idx, args);
    }
    if cmd_id == "table.properties" {
        return inspect_or_update_properties(tab, tbl_idx, args);
    }
    let Some(t_idx) = tbl_idx else {
        return Ok(CmdResult::success(cmd_id, "No active table to modify")
            .with_kv("affected", CmdVal::Bool(false)));
    };
    tab.push_structural_undo(cmd_id);
    match cmd_id {
        "table.deleteTable" => {
            tab.session.doc.body.blocks.remove(t_idx);
            Ok(CmdResult::success(cmd_id, "Deleted table"))
        }
        "table.splitTable" => split_table_at_row(tab, t_idx, args),
        "table.convertToText" => convert_table_to_text(tab, t_idx, args),
        _ => mutate_existing_table(tab, t_idx, cmd_id, args),
    }
}

fn locate_table_block(tab: &ManagedDocumentTab, args: &BTreeMap<String, CmdVal>) -> Option<usize> {
    let explicit = resolve_block_index(tab, args);
    if matches!(
        tab.session.doc.body.blocks.get(explicit),
        Some(Block::Table(_))
    ) {
        return Some(explicit);
    }
    tab.session
        .doc
        .body
        .blocks
        .iter()
        .rposition(|b| matches!(b, Block::Table(_)))
}

fn make_empty_cell(width_twip: i32) -> TableCell {
    TableCell {
        attrs: Vec::new(),
        tc_pr: None,
        width_twip: Some(Twip(width_twip)),
        shading_fill_hex: None,
        grid_span: 1,
        v_merge: None,
        v_align: CellVAlign::Top,
        blocks: vec![Block::Paragraph(make_text_paragraph(
            "",
            ParagraphProps::default(),
            RunProps::default(),
        ))],
    }
}

/// Builds a fresh `Table` of `rows x cols` with equal column widths.
pub(crate) fn build_default_table(rows: usize, cols: usize) -> Table {
    let col_w = (9000 / (cols.max(1) as i32)).max(540);
    let mut tbl = Table {
        tbl_grid: vec![Twip(col_w); cols],
        ..Table::default()
    };
    for r in 0..rows {
        let mut tr = TableRow {
            is_header: r == 0,
            ..TableRow::default()
        };
        for _ in 0..cols {
            tr.cells.push(make_empty_cell(col_w));
        }
        tbl.rows.push(tr);
    }
    tbl.recompute_summary_mask();
    tbl
}

fn insert_table(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    args: &BTreeMap<String, CmdVal>,
) -> Result<CmdResult, EngineCommandError> {
    let rows = args
        .get("rows")
        .and_then(CmdVal::as_i64)
        .unwrap_or(2)
        .clamp(1, 200) as usize;
    let cols = args
        .get("cols")
        .and_then(CmdVal::as_i64)
        .unwrap_or(2)
        .clamp(1, 32) as usize;
    let blk_idx = resolve_block_index(tab, args);
    tab.push_structural_undo(cmd_id);
    let tbl = build_default_table(rows, cols);
    let pos = (blk_idx + 1).min(tab.session.doc.body.blocks.len());
    tab.session.doc.body.blocks.insert(pos, Block::Table(tbl));
    Ok(CmdResult::success(cmd_id, "Inserted table")
        .with_kv("table_block", CmdVal::Int(pos as i64))
        .with_kv("rows", CmdVal::Int(rows as i64))
        .with_kv("cols", CmdVal::Int(cols as i64)))
}

fn eval_formula(
    tab: &ManagedDocumentTab,
    tbl_idx: Option<usize>,
    args: &BTreeMap<String, CmdVal>,
) -> Result<CmdResult, EngineCommandError> {
    let r = args.get("row").and_then(CmdVal::as_i64).unwrap_or(0).max(0) as usize;
    let c = args.get("col").and_then(CmdVal::as_i64).unwrap_or(0).max(0) as usize;
    let formula = args
        .get("formula")
        .and_then(CmdVal::as_str)
        .unwrap_or("=SUM(ABOVE)");
    if let Some(Block::Table(t)) = tbl_idx.and_then(|i| tab.session.doc.body.blocks.get(i)) {
        let val = evaluate_table_formula(t, r, c, formula)?;
        return Ok(
            CmdResult::success("table.evaluateFormula", "Evaluated table formula")
                .with_kv("value", CmdVal::Float(val)),
        );
    }
    Err(EngineCommandError::ExecutionFailed(
        "Target block is not a table".to_string(),
    ))
}

fn inspect_or_update_properties(
    tab: &mut ManagedDocumentTab,
    tbl_idx: Option<usize>,
    args: &BTreeMap<String, CmdVal>,
) -> Result<CmdResult, EngineCommandError> {
    let Some(t_idx) = tbl_idx else {
        return Ok(CmdResult::success("table.properties", "No active table")
            .with_kv("rows", CmdVal::Int(0))
            .with_kv("cols", CmdVal::Int(0)));
    };
    if let Some(width) = args.get("widthTwip").and_then(CmdVal::as_i64) {
        tab.push_structural_undo("table.properties");
        if let Some(Block::Table(t)) = tab.session.doc.body.blocks.get_mut(t_idx) {
            let pr = ensure_tbl_pr(t);
            set_child_attr(pr, "w:tblW", "w:w", &width.max(360).to_string());
            set_child_attr(pr, "w:tblW", "w:type", "dxa");
        }
    }
    let (rows, cols) = match tab.session.doc.body.blocks.get(t_idx) {
        Some(Block::Table(t)) => (t.rows.len(), t.tbl_grid.len()),
        _ => (0, 0),
    };
    Ok(
        CmdResult::success("table.properties", "Table properties inspected")
            .with_kv("rows", CmdVal::Int(rows as i64))
            .with_kv("cols", CmdVal::Int(cols as i64)),
    )
}

fn split_table_at_row(
    tab: &mut ManagedDocumentTab,
    t_idx: usize,
    args: &BTreeMap<String, CmdVal>,
) -> Result<CmdResult, EngineCommandError> {
    let split_row = args.get("row").and_then(CmdVal::as_i64).unwrap_or(1).max(1) as usize;
    let second_table = if let Some(Block::Table(t)) = tab.session.doc.body.blocks.get_mut(t_idx) {
        if split_row < t.rows.len() {
            let tail_rows = t.rows.split_off(split_row);
            let mut t2 = Table {
                tbl_pr: t.tbl_pr.clone(),
                tbl_grid: t.tbl_grid.clone(),
                tbl_grid_raw: t.tbl_grid_raw.clone(),
                rows: tail_rows,
                extra_children: Vec::new(),
                child_slots: Vec::new(),
                summary_mask: Default::default(),
                content_hash: 0,
            };
            t.recompute_summary_mask();
            t2.recompute_summary_mask();
            Some(t2)
        } else {
            None
        }
    } else {
        None
    };
    if let Some(t2) = second_table {
        let sep = make_text_paragraph("", ParagraphProps::default(), RunProps::default());
        tab.session
            .doc
            .body
            .blocks
            .insert(t_idx + 1, Block::Paragraph(sep));
        tab.session
            .doc
            .body
            .blocks
            .insert(t_idx + 2, Block::Table(t2));
    }
    Ok(CmdResult::success("table.splitTable", "Split table"))
}

fn convert_table_to_text(
    tab: &mut ManagedDocumentTab,
    t_idx: usize,
    args: &BTreeMap<String, CmdVal>,
) -> Result<CmdResult, EngineCommandError> {
    let sep = args
        .get("separator")
        .and_then(CmdVal::as_str)
        .unwrap_or("\t");
    let removed = tab.session.doc.body.blocks.remove(t_idx);
    let mut lines = Vec::new();
    if let Block::Table(t) = removed {
        for r in &t.rows {
            let cells: Vec<String> = r.cells.iter().map(cell_plain_text).collect();
            lines.push(cells.join(sep));
        }
    }
    for (off, line) in lines.into_iter().enumerate() {
        let p = make_text_paragraph(line, ParagraphProps::default(), RunProps::default());
        tab.session
            .doc
            .body
            .blocks
            .insert(t_idx + off, Block::Paragraph(p));
    }
    Ok(CmdResult::success(
        "table.convertToText",
        "Converted table to paragraphs",
    ))
}

fn cell_plain_text(cell: &TableCell) -> String {
    let mut out = String::new();
    for b in &cell.blocks {
        if let Block::Paragraph(p) = b {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(&paragraph_plain_text(p));
        }
    }
    out
}

fn mutate_existing_table(
    tab: &mut ManagedDocumentTab,
    t_idx: usize,
    cmd_id: &str,
    args: &BTreeMap<String, CmdVal>,
) -> Result<CmdResult, EngineCommandError> {
    let r = args.get("row").and_then(CmdVal::as_i64).unwrap_or(0).max(0) as usize;
    let c = args.get("col").and_then(CmdVal::as_i64).unwrap_or(0).max(0) as usize;
    let Some(Block::Table(t)) = tab.session.doc.body.blocks.get_mut(t_idx) else {
        return Err(EngineCommandError::ExecutionFailed(
            "Expected table block".to_string(),
        ));
    };
    let handled = apply_table_structure(t, cmd_id, r, c, args)
        || apply_table_layout_and_align(t, cmd_id, r, c, args)
        || apply_table_borders_shading_style(t, cmd_id, r, c, args);
    if !handled {
        return Err(EngineCommandError::UnsupportedCommand(cmd_id.to_string()));
    }
    t.recompute_summary_mask();
    Ok(CmdResult::success(cmd_id, "Applied table command")
        .with_kv("rows", CmdVal::Int(t.rows.len() as i64))
        .with_kv("cols", CmdVal::Int(t.tbl_grid.len() as i64)))
}

fn apply_table_structure(
    t: &mut Table,
    cmd_id: &str,
    r: usize,
    c: usize,
    args: &BTreeMap<String, CmdVal>,
) -> bool {
    let cols = t.tbl_grid.len().max(1);
    let col_w = t.tbl_grid.first().map(|w| w.0).unwrap_or(2400);
    match cmd_id {
        "table.deleteRow" => {
            if t.rows.len() > 1 && r < t.rows.len() {
                t.rows.remove(r);
            }
        }
        "table.deleteColumn" => {
            if cols > 1 && c < cols {
                if c < t.tbl_grid.len() {
                    t.tbl_grid.remove(c);
                }
                for row in &mut t.rows {
                    if c < row.cells.len() {
                        row.cells.remove(c);
                    }
                }
            }
        }
        "table.insertRowAbove" => {
            let pos = r.min(t.rows.len());
            let mut tr = TableRow::default();
            for _ in 0..cols {
                tr.cells.push(make_empty_cell(col_w));
            }
            t.rows.insert(pos, tr);
        }
        "table.insertRowBelow" => {
            let pos = (r + 1).min(t.rows.len());
            let mut tr = TableRow::default();
            for _ in 0..cols {
                tr.cells.push(make_empty_cell(col_w));
            }
            t.rows.insert(pos, tr);
        }
        "table.insertColumnLeft" => insert_column_at(t, c.min(cols), col_w),
        "table.insertColumnRight" => insert_column_at(t, (c + 1).min(cols), col_w),
        "table.mergeCells" => merge_cells_range(t, r, c, args),
        "table.splitCells" => split_cell_at(t, r, c, args),
        "table.setCellText" => {
            let txt = args.get("text").and_then(CmdVal::as_str).unwrap_or("");
            if let Some(cell) = t.rows.get_mut(r).and_then(|row| row.cells.get_mut(c)) {
                let p = make_text_paragraph(txt, ParagraphProps::default(), RunProps::default());
                cell.blocks = vec![Block::Paragraph(p)];
            }
        }
        "table.sortRows" => sort_table_rows(t, c, args),
        _ => return false,
    }
    true
}

fn insert_column_at(t: &mut Table, pos: usize, col_w: i32) {
    let idx = pos.min(t.tbl_grid.len());
    t.tbl_grid.insert(idx, Twip(col_w));
    for row in &mut t.rows {
        let cidx = idx.min(row.cells.len());
        row.cells.insert(cidx, make_empty_cell(col_w));
    }
}

fn merge_cells_range(t: &mut Table, r: usize, c: usize, args: &BTreeMap<String, CmdVal>) {
    let end_r = args
        .get("endRow")
        .and_then(CmdVal::as_i64)
        .unwrap_or(r as i64)
        .max(r as i64) as usize;
    let end_c = args
        .get("endCol")
        .and_then(CmdVal::as_i64)
        .unwrap_or((c + 1) as i64)
        .max(c as i64) as usize;
    if let Some(row) = t.rows.get_mut(r) {
        let clamped_end_c = end_c.min(row.cells.len().saturating_sub(1));
        if c < clamped_end_c {
            let mut merged_text = cell_plain_text(&row.cells[c]);
            let mut span = row.cells[c].grid_span;
            for _ in (c + 1)..=clamped_end_c {
                let removed = row.cells.remove(c + 1);
                span += removed.grid_span;
                let extra = cell_plain_text(&removed);
                if !extra.is_empty() {
                    if !merged_text.is_empty() {
                        merged_text.push(' ');
                    }
                    merged_text.push_str(&extra);
                }
            }
            row.cells[c].grid_span = span;
            row.cells[c].blocks = vec![Block::Paragraph(make_text_paragraph(
                merged_text,
                ParagraphProps::default(),
                RunProps::default(),
            ))];
        }
    }
    if end_r > r && end_r < t.rows.len() {
        for (offset, row) in t.rows[r..=end_r].iter_mut().enumerate() {
            if let Some(cell) = row.cells.get_mut(c) {
                cell.v_merge = Some(if offset == 0 {
                    VMergeState::Restart
                } else {
                    VMergeState::Continue
                });
            }
        }
    }
}

fn split_cell_at(t: &mut Table, r: usize, c: usize, args: &BTreeMap<String, CmdVal>) {
    let parts = args
        .get("cols")
        .and_then(CmdVal::as_i64)
        .unwrap_or(2)
        .clamp(2, 8) as usize;
    if let Some(row) = t.rows.get_mut(r) {
        if let Some(cell) = row.cells.get_mut(c) {
            let half_w = cell
                .width_twip
                .map(|w| (w.0 / parts as i32).max(360))
                .unwrap_or(1200);
            cell.width_twip = Some(Twip(half_w));
            cell.grid_span = 1;
            for off in 1..parts {
                row.cells.insert(c + off, make_empty_cell(half_w));
            }
        }
    }
}

fn sort_table_rows(t: &mut Table, col: usize, args: &BTreeMap<String, CmdVal>) {
    let asc = args
        .get("ascending")
        .and_then(CmdVal::as_bool)
        .unwrap_or(true);
    let kind = match args.get("sortKind").and_then(CmdVal::as_str) {
        Some("numeric") => TableSortKind::Numeric,
        Some("date") => TableSortKind::IsoDate,
        _ => TableSortKind::TextCaseInsensitive,
    };
    sort_table_multi_key(
        t,
        &[TableSortKey {
            col_index: col,
            kind,
            ascending: asc,
        }],
        true,
    );
}

fn apply_table_layout_and_align(
    t: &mut Table,
    cmd_id: &str,
    r: usize,
    c: usize,
    args: &BTreeMap<String, CmdVal>,
) -> bool {
    match cmd_id {
        "table.autoFitContents" => {
            apply_autofit_widths(t, 9360);
            set_tbl_layout(t, "autofit", "auto");
        }
        "table.autoFitWindow" => set_tbl_layout(t, "autofit", "pct"),
        "table.fixedColumnWidth" => set_tbl_layout(t, "fixed", "dxa"),
        "table.distributeRows" => {
            let h = args
                .get("heightTwip")
                .and_then(CmdVal::as_i64)
                .unwrap_or(480)
                .max(120);
            for row in &mut t.rows {
                let pr = row.tr_pr.get_or_insert_with(|| XmlElement::new("w:trPr"));
                set_child_attr(pr, "w:trHeight", "w:val", &h.to_string());
            }
        }
        "table.distributeColumns" => {
            let total: i32 = t.tbl_grid.iter().map(|w| w.0).sum::<i32>().max(9000);
            let n = t.tbl_grid.len().max(1) as i32;
            let each = (total / n).max(540);
            t.tbl_grid.fill(Twip(each));
            for row in &mut t.rows {
                for cell in &mut row.cells {
                    cell.width_twip = Some(Twip(each));
                }
            }
        }
        "table.headerRowRepeat" => {
            if let Some(row) = t.rows.get_mut(r) {
                row.is_header = !row.is_header;
            }
        }
        "table.cantSplitRow" => {
            if let Some(row) = t.rows.get_mut(r) {
                row.cant_split = !row.cant_split;
            }
        }
        "table.cellAlignTopLeft" => set_cell_align(t, r, c, CellVAlign::Top, Justification::Start),
        "table.cellAlignTopCenter" => {
            set_cell_align(t, r, c, CellVAlign::Top, Justification::Center)
        }
        "table.cellAlignTopRight" => set_cell_align(t, r, c, CellVAlign::Top, Justification::End),
        "table.cellAlignCenterLeft" => {
            set_cell_align(t, r, c, CellVAlign::Center, Justification::Start)
        }
        "table.cellAlignCenter" => {
            set_cell_align(t, r, c, CellVAlign::Center, Justification::Center)
        }
        "table.cellAlignCenterRight" => {
            set_cell_align(t, r, c, CellVAlign::Center, Justification::End)
        }
        "table.cellAlignBottomLeft" => {
            set_cell_align(t, r, c, CellVAlign::Bottom, Justification::Start)
        }
        "table.cellAlignBottomCenter" => {
            set_cell_align(t, r, c, CellVAlign::Bottom, Justification::Center)
        }
        "table.cellAlignBottomRight" => {
            set_cell_align(t, r, c, CellVAlign::Bottom, Justification::End)
        }
        "table.textDirectionHorizontal" => set_cell_text_dir(t, r, c, "lrTb"),
        "table.textDirectionTbRl" => set_cell_text_dir(t, r, c, "tbRl"),
        "table.textDirectionBtLr" => set_cell_text_dir(t, r, c, "btLr"),
        "table.cellMargins" => {
            let tw = args
                .get("twips")
                .and_then(CmdVal::as_i64)
                .unwrap_or(108)
                .max(0);
            let pr = ensure_tbl_pr(t);
            let mut cm = XmlElement::new("w:tblCellMar");
            for side in ["w:top", "w:bottom", "w:left", "w:right"] {
                let mut el = XmlElement::new(side);
                el.set_attr("w:w", tw.to_string());
                el.set_attr("w:type", "dxa");
                cm.children.push(XmlNode::Element(el));
            }
            replace_child_el(pr, cm);
        }
        "table.cellSpacing" => {
            let tw = args
                .get("twips")
                .and_then(CmdVal::as_i64)
                .unwrap_or(40)
                .max(0);
            let pr = ensure_tbl_pr(t);
            set_child_attr(pr, "w:tblCellSpacing", "w:w", &tw.to_string());
            set_child_attr(pr, "w:tblCellSpacing", "w:type", "dxa");
        }
        _ => return false,
    }
    true
}

fn apply_table_borders_shading_style(
    t: &mut Table,
    cmd_id: &str,
    r: usize,
    c: usize,
    args: &BTreeMap<String, CmdVal>,
) -> bool {
    match cmd_id {
        "table.bordersAll" => set_table_borders(t, "single", "4", "000000"),
        "table.bordersNone" => set_table_borders(t, "none", "0", "auto"),
        "table.bordersGrid" => set_table_borders(t, "single", "6", "4472C4"),
        "table.shadingCell" => {
            let hex = args.get("hex").and_then(CmdVal::as_str).unwrap_or("D9E2F3");
            if let Some(cell) = t.rows.get_mut(r).and_then(|row| row.cells.get_mut(c)) {
                cell.shading_fill_hex = Some(hex.trim_start_matches('#').to_string());
            }
        }
        "table.shadingRow" => {
            let hex = args.get("hex").and_then(CmdVal::as_str).unwrap_or("EDEDED");
            if let Some(row) = t.rows.get_mut(r) {
                for cell in &mut row.cells {
                    cell.shading_fill_hex = Some(hex.trim_start_matches('#').to_string());
                }
            }
        }
        "table.styleHeaderRow" => toggle_tbl_look(t, "w:firstRow"),
        "table.styleTotalRow" => toggle_tbl_look(t, "w:lastRow"),
        "table.styleBandedRows" => toggle_tbl_look(t, "w:noHBand"),
        "table.styleFirstColumn" => toggle_tbl_look(t, "w:firstColumn"),
        "table.styleLastColumn" => toggle_tbl_look(t, "w:lastColumn"),
        "table.styleBandedColumns" => toggle_tbl_look(t, "w:noVBand"),
        _ => return false,
    }
    true
}

fn ensure_tbl_pr(t: &mut Table) -> &mut XmlElement {
    t.tbl_pr.get_or_insert_with(|| XmlElement::new("w:tblPr"))
}

fn set_tbl_layout(t: &mut Table, layout_type: &str, w_type: &str) {
    let pr = ensure_tbl_pr(t);
    set_child_attr(pr, "w:tblLayout", "w:type", layout_type);
    set_child_attr(pr, "w:tblW", "w:type", w_type);
    if w_type == "pct" {
        set_child_attr(pr, "w:tblW", "w:w", "5000");
    }
}

fn set_cell_align(t: &mut Table, r: usize, c: usize, v: CellVAlign, h: Justification) {
    if let Some(cell) = t.rows.get_mut(r).and_then(|row| row.cells.get_mut(c)) {
        cell.v_align = v;
        for b in &mut cell.blocks {
            if let Block::Paragraph(p) = b {
                p.props.present = true;
                p.props.justification = Some(h);
                p.recompute_summary_mask();
            }
        }
    }
}

fn set_cell_text_dir(t: &mut Table, r: usize, c: usize, dir: &str) {
    if let Some(cell) = t.rows.get_mut(r).and_then(|row| row.cells.get_mut(c)) {
        let tc_pr = cell.tc_pr.get_or_insert_with(|| XmlElement::new("w:tcPr"));
        set_child_attr(tc_pr, "w:textDirection", "w:val", dir);
    }
}

fn set_table_borders(t: &mut Table, val: &str, sz: &str, color: &str) {
    let pr = ensure_tbl_pr(t);
    let mut borders = XmlElement::new("w:tblBorders");
    for side in [
        "w:top",
        "w:left",
        "w:bottom",
        "w:right",
        "w:insideH",
        "w:insideV",
    ] {
        let mut el = XmlElement::new(side);
        el.set_attr("w:val", val);
        el.set_attr("w:sz", sz);
        el.set_attr("w:space", "0");
        el.set_attr("w:color", color);
        borders.children.push(XmlNode::Element(el));
    }
    replace_child_el(pr, borders);
}

fn toggle_tbl_look(t: &mut Table, attr_name: &str) {
    let pr = ensure_tbl_pr(t);
    let existing = pr.children.iter_mut().find_map(|n| match n {
        XmlNode::Element(e) if e.qname == "w:tblLook" => Some(e),
        _ => None,
    });
    if let Some(look) = existing {
        let cur = look.attr(attr_name).unwrap_or("0");
        let nxt = if cur == "1" { "0" } else { "1" };
        look.set_attr(attr_name, nxt);
    } else {
        let mut look = XmlElement::new("w:tblLook");
        look.set_attr(attr_name, "1");
        pr.children.push(XmlNode::Element(look));
    }
}

fn set_child_attr(parent: &mut XmlElement, qname: &str, key: &str, val: &str) {
    if let Some(el) = parent.children.iter_mut().find_map(|n| match n {
        XmlNode::Element(e) if e.qname == qname => Some(e),
        _ => None,
    }) {
        el.set_attr(key, val);
    } else {
        let mut el = XmlElement::new(qname);
        el.set_attr(key, val);
        parent.children.push(XmlNode::Element(el));
    }
}

fn replace_child_el(parent: &mut XmlElement, new_el: XmlElement) {
    parent
        .children
        .retain(|n| !matches!(n, XmlNode::Element(e) if e.qname == new_el.qname));
    parent.children.push(XmlNode::Element(new_el));
}
