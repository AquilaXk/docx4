// SPDX-License-Identifier: MIT OR Apache-2.0
//! Stateful handlers for `layout.*` (20), `design.*` (12), `outline.*` (26),
//! `list.*` (3), `hf.*` (3), and `defaults.*` (1) commands.

use crate::cmd::helpers::{ensure_paragraph_at, make_border_edge, resolve_block_index};
use crate::normal_session::{
    CmdResult, CmdVal, EngineCommandError, ManagedDocumentTab, NormalTemplate,
};
use docx4_model::{Block, SectionBreakKind, SectionLineNumberSpec, SectionPageBorders};
use docx4_units::Twip;
use std::collections::BTreeMap;

/// Dispatches all `layout.*`, `design.*`, `outline.*`, `list.*`, `hf.*`, and `defaults.*` commands.
pub(crate) fn dispatch_layout_design_outline(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    args: &BTreeMap<String, CmdVal>,
) -> Result<CmdResult, EngineCommandError> {
    if cmd_id.starts_with("layout.") {
        return dispatch_layout(tab, cmd_id, args);
    }
    if cmd_id.starts_with("design.") {
        return dispatch_design(tab, cmd_id, args);
    }
    if cmd_id.starts_with("outline.") {
        return dispatch_outline(tab, cmd_id, args);
    }
    if cmd_id.starts_with("list.") {
        return dispatch_list(tab, cmd_id, args);
    }
    if cmd_id.starts_with("hf.") {
        return dispatch_hf(tab, cmd_id);
    }
    if cmd_id == "defaults.resetNormalTemplate" {
        return reset_normal_template(tab);
    }
    Err(EngineCommandError::UnsupportedCommand(cmd_id.to_string()))
}

fn dispatch_layout(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    args: &BTreeMap<String, CmdVal>,
) -> Result<CmdResult, EngineCommandError> {
    tab.push_structural_undo(cmd_id);
    let mut sect = tab
        .session
        .doc
        .body
        .final_sect_pr
        .clone()
        .unwrap_or_default();
    match cmd_id {
        "layout.marginsNormal" => set_margins(&mut sect, 1440, 1440, 1440, 1440),
        "layout.marginsNarrow" => set_margins(&mut sect, 720, 720, 720, 720),
        "layout.marginsModerate" => set_margins(&mut sect, 1440, 1440, 1080, 1080),
        "layout.marginsWide" => set_margins(&mut sect, 1440, 1440, 2880, 2880),
        "layout.marginsMirrored" => set_margins(&mut sect, 1440, 1440, 1800, 1440),
        "layout.marginsCustom" => {
            let t = args.get("top").and_then(CmdVal::as_i64).unwrap_or(1440) as i32;
            let b = args.get("bottom").and_then(CmdVal::as_i64).unwrap_or(1440) as i32;
            let l = args.get("left").and_then(CmdVal::as_i64).unwrap_or(1440) as i32;
            let r = args.get("right").and_then(CmdVal::as_i64).unwrap_or(1440) as i32;
            set_margins(&mut sect, t, b, l, r);
        }
        "layout.orientationPortrait" => {
            let (w, h) = (
                sect.page_width.0.min(sect.page_height.0),
                sect.page_width.0.max(sect.page_height.0),
            );
            sect.page_width = Twip(w);
            sect.page_height = Twip(h);
        }
        "layout.orientationLandscape" => {
            let (w, h) = (
                sect.page_width.0.max(sect.page_height.0),
                sect.page_width.0.min(sect.page_height.0),
            );
            sect.page_width = Twip(w);
            sect.page_height = Twip(h);
        }
        "layout.sizeLetter" => set_page_size(&mut sect, 12240, 15840),
        "layout.sizeLegal" => set_page_size(&mut sect, 12240, 20160),
        "layout.sizeA4" => set_page_size(&mut sect, 11906, 16838),
        "layout.sizeA3" => set_page_size(&mut sect, 16838, 23811),
        "layout.sizeB5" => set_page_size(&mut sect, 9979, 14175),
        "layout.columnsOne" => {
            sect.cols.num_cols = 1;
            sect.cols.equal_width = true;
            sect.cols.custom_cols.clear();
        }
        "layout.columnsTwo" => {
            sect.cols.num_cols = 2;
            sect.cols.equal_width = true;
            sect.cols.custom_cols.clear();
        }
        "layout.columnsThree" => {
            sect.cols.num_cols = 3;
            sect.cols.equal_width = true;
            sect.cols.custom_cols.clear();
        }
        "layout.columnsLeft" => {
            sect.cols.num_cols = 2;
            sect.cols.equal_width = false;
            sect.cols.custom_cols = vec![(Twip(2880), Twip(720)), (Twip(5760), Twip(0))];
        }
        "layout.columnsRight" => {
            sect.cols.num_cols = 2;
            sect.cols.equal_width = false;
            sect.cols.custom_cols = vec![(Twip(5760), Twip(720)), (Twip(2880), Twip(0))];
        }
        "layout.breakContinuous" => sect.break_kind = SectionBreakKind::Continuous,
        "layout.lineNumbersContinuous" => {
            sect.ln_num_type = Some(SectionLineNumberSpec {
                count_by: 1,
                start: 1,
                distance: Some(Twip(360)),
                restart: "continuous".to_string(),
            });
        }
        _ => return Err(EngineCommandError::UnsupportedCommand(cmd_id.to_string())),
    }
    let pw = sect.page_width.0;
    let ph = sect.page_height.0;
    let nc = sect.cols.num_cols;
    tab.session.doc.body.final_sect_pr = Some(sect);
    Ok(CmdResult::success(cmd_id, "Applied page layout")
        .with_kv("page_width", CmdVal::Int(pw as i64))
        .with_kv("page_height", CmdVal::Int(ph as i64))
        .with_kv("columns", CmdVal::Int(nc as i64)))
}

fn set_margins(sect: &mut docx4_model::SectPr, top: i32, bottom: i32, left: i32, right: i32) {
    sect.margin_top = Twip(top.max(0));
    sect.margin_bottom = Twip(bottom.max(0));
    sect.margin_left = Twip(left.max(0));
    sect.margin_right = Twip(right.max(0));
}

fn set_page_size(sect: &mut docx4_model::SectPr, w: i32, h: i32) {
    sect.page_width = Twip(w);
    sect.page_height = Twip(h);
}

fn dispatch_design(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    args: &BTreeMap<String, CmdVal>,
) -> Result<CmdResult, EngineCommandError> {
    tab.push_structural_undo(cmd_id);
    match cmd_id {
        "design.themeOffice" => tab.state.theme_name = "Office".to_string(),
        "design.themeFacet" => tab.state.theme_name = "Facet".to_string(),
        "design.themeIntegral" => tab.state.theme_name = "Integral".to_string(),
        "design.colorsPaletteSet" => {
            tab.state.color_palette = args
                .get("palette")
                .and_then(CmdVal::as_str)
                .unwrap_or("BlueWarm")
                .to_string();
        }
        "design.fontsThemeSet" => {
            tab.state.font_theme = args
                .get("fonts")
                .and_then(CmdVal::as_str)
                .unwrap_or("Georgia")
                .to_string();
        }
        "design.paragraphSpacingCompact" => {
            tab.state.paragraph_spacing_preset = "Compact".to_string();
            apply_global_para_spacing(tab, 0, 80);
        }
        "design.paragraphSpacingRelaxed" => {
            tab.state.paragraph_spacing_preset = "Relaxed".to_string();
            apply_global_para_spacing(tab, 120, 240);
        }
        "design.setAsDefaultDesign" => {
            tab.state
                .options
                .insert("defaultTheme".to_string(), tab.state.theme_name.clone());
        }
        "design.watermarkConfidential" => {
            tab.state.watermark_text = Some("CONFIDENTIAL".to_string());
        }
        "design.watermarkCustomText" => {
            let txt = args.get("text").and_then(CmdVal::as_str).unwrap_or("DRAFT");
            tab.state.watermark_text = Some(txt.to_string());
        }
        "design.pageColorFill" => {
            let hex = args.get("hex").and_then(CmdVal::as_str).unwrap_or("FFF2CC");
            tab.state.page_color_hex = Some(hex.trim_start_matches('#').to_string());
        }
        "design.pageBordersBox" => {
            let mut sect = tab
                .session
                .doc
                .body
                .final_sect_pr
                .clone()
                .unwrap_or_default();
            let edge = Some(make_border_edge("single", 12, "2F5597"));
            sect.pg_borders = Some(SectionPageBorders {
                offset_from: "page".to_string(),
                display: "allPages".to_string(),
                top: edge.clone(),
                bottom: edge.clone(),
                left: edge.clone(),
                right: edge,
            });
            tab.session.doc.body.final_sect_pr = Some(sect);
        }
        _ => return Err(EngineCommandError::UnsupportedCommand(cmd_id.to_string())),
    }
    Ok(CmdResult::success(cmd_id, "Applied document design")
        .with_kv("theme", CmdVal::Str(tab.state.theme_name.clone())))
}

fn apply_global_para_spacing(tab: &mut ManagedDocumentTab, before: i32, after: i32) {
    for blk in &mut tab.session.doc.body.blocks {
        if let Block::Paragraph(p) = blk {
            p.props.present = true;
            p.props.space_before = Some(Twip(before));
            p.props.space_after = Some(Twip(after));
            p.recompute_summary_mask();
        }
    }
}

fn dispatch_outline(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    args: &BTreeMap<String, CmdVal>,
) -> Result<CmdResult, EngineCommandError> {
    let blk_idx = resolve_block_index(tab, args);
    match cmd_id {
        "outline.promote"
        | "outline.promoteToHeading1"
        | "outline.demote"
        | "outline.demoteToBodyText" => apply_outline_level_edit(tab, cmd_id, blk_idx),
        "outline.moveUp" => {
            tab.push_structural_undo(cmd_id);
            if blk_idx > 0 && blk_idx < tab.session.doc.body.blocks.len() {
                tab.session.doc.body.blocks.swap(blk_idx - 1, blk_idx);
            }
            Ok(CmdResult::success(cmd_id, "Moved block up in outline"))
        }
        "outline.moveDown" => {
            tab.push_structural_undo(cmd_id);
            if blk_idx + 1 < tab.session.doc.body.blocks.len() {
                tab.session.doc.body.blocks.swap(blk_idx, blk_idx + 1);
            }
            Ok(CmdResult::success(cmd_id, "Moved block down in outline"))
        }
        "outline.expand" => {
            tab.state.ext_view.outline_collapsed_blocks.remove(&blk_idx);
            Ok(CmdResult::success(cmd_id, "Expanded outline node"))
        }
        "outline.collapse" => {
            tab.state.ext_view.outline_collapsed_blocks.insert(blk_idx);
            Ok(CmdResult::success(cmd_id, "Collapsed outline node"))
        }
        "outline.expandAll" => {
            tab.state.ext_view.outline_collapsed_blocks.clear();
            Ok(CmdResult::success(cmd_id, "Expanded all outline nodes"))
        }
        "outline.collapseAll" => {
            for i in 0..tab.session.doc.body.blocks.len() {
                tab.state.ext_view.outline_collapsed_blocks.insert(i);
            }
            Ok(CmdResult::success(cmd_id, "Collapsed all outline nodes"))
        }
        "outline.showLevel1" => set_outline_level(tab, cmd_id, 1),
        "outline.showLevel2" => set_outline_level(tab, cmd_id, 2),
        "outline.showLevel3" => set_outline_level(tab, cmd_id, 3),
        "outline.showLevel4" => set_outline_level(tab, cmd_id, 4),
        "outline.showLevel5" => set_outline_level(tab, cmd_id, 5),
        "outline.showLevel6" => set_outline_level(tab, cmd_id, 6),
        "outline.showLevel7" => set_outline_level(tab, cmd_id, 7),
        "outline.showLevel8" => set_outline_level(tab, cmd_id, 8),
        "outline.showLevel9" | "outline.showAllLevels" => set_outline_level(tab, cmd_id, 9),
        "outline.showFirstLineOnly" => {
            tab.state.ext_view.outline_first_line_only =
                !tab.state.ext_view.outline_first_line_only;
            Ok(CmdResult::success(cmd_id, "Toggled first line only"))
        }
        "outline.showTextFormatting" => {
            tab.state.ext_view.outline_show_formatting =
                !tab.state.ext_view.outline_show_formatting;
            Ok(CmdResult::success(
                cmd_id,
                "Toggled outline text formatting",
            ))
        }
        "outline.masterDocumentShow" => {
            tab.state.ext_view.master_document_shown = !tab.state.ext_view.master_document_shown;
            Ok(CmdResult::success(cmd_id, "Toggled master document view"))
        }
        "outline.subdocumentCreate" | "outline.subdocumentInsert" => {
            let name = args
                .get("name")
                .and_then(CmdVal::as_str)
                .unwrap_or("subdoc1.docx")
                .to_string();
            tab.state.ext_view.subdocuments.push(name.clone());
            Ok(CmdResult::success(cmd_id, "Added subdocument")
                .with_kv("subdocument", CmdVal::Str(name)))
        }
        "outline.subdocumentUnlink" => {
            tab.state.ext_view.subdocuments.pop();
            Ok(CmdResult::success(cmd_id, "Unlinked subdocument"))
        }
        _ => Err(EngineCommandError::UnsupportedCommand(cmd_id.to_string())),
    }
}

fn apply_outline_level_edit(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    blk_idx: usize,
) -> Result<CmdResult, EngineCommandError> {
    let p_idx = ensure_paragraph_at(&mut tab.session.doc, blk_idx);
    tab.push_structural_undo(cmd_id);
    if let Some(Block::Paragraph(p)) = tab.session.doc.body.blocks.get_mut(p_idx) {
        p.props.present = true;
        match cmd_id {
            "outline.promote" => {
                let cur = p.props.outline_lvl.unwrap_or(1);
                p.props.outline_lvl = Some(cur.saturating_sub(1));
            }
            "outline.promoteToHeading1" => {
                p.props.outline_lvl = Some(0);
                p.props.style_id = Some("Heading1".to_string());
            }
            "outline.demote" => {
                let cur = p.props.outline_lvl.unwrap_or(0);
                p.props.outline_lvl = Some((cur + 1).min(8));
            }
            "outline.demoteToBodyText" => {
                p.props.outline_lvl = None;
                p.props.style_id = Some("Normal".to_string());
            }
            _ => {}
        }
        p.recompute_summary_mask();
    }
    Ok(CmdResult::success(cmd_id, "Updated outline level"))
}

fn set_outline_level(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    lvl: u8,
) -> Result<CmdResult, EngineCommandError> {
    tab.state.ext_view.outline_max_level = lvl;
    Ok(CmdResult::success(cmd_id, "Updated visible outline depth")
        .with_kv("max_level", CmdVal::Int(lvl as i64)))
}

fn dispatch_list(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    args: &BTreeMap<String, CmdVal>,
) -> Result<CmdResult, EngineCommandError> {
    let blk_idx = resolve_block_index(tab, args);
    let p_idx = ensure_paragraph_at(&mut tab.session.doc, blk_idx);
    tab.push_structural_undo(cmd_id);
    match cmd_id {
        "list.toggleBullets" => {
            if let Some(Block::Paragraph(p)) = tab.session.doc.body.blocks.get_mut(p_idx) {
                p.props.present = true;
                p.props.num_id = if p.props.num_id == Some(2) {
                    None
                } else {
                    Some(2)
                };
                p.props.num_ilvl = p.props.num_id.map(|_| 0);
                p.recompute_summary_mask();
            }
        }
        "list.toggleNumbering" => {
            if let Some(Block::Paragraph(p)) = tab.session.doc.body.blocks.get_mut(p_idx) {
                p.props.present = true;
                p.props.num_id = if p.props.num_id == Some(1) {
                    None
                } else {
                    Some(1)
                };
                p.props.num_ilvl = p.props.num_id.map(|_| 0);
                p.recompute_summary_mask();
            }
        }
        "list.defineMultilevelList" => {
            let num_id = args.get("numId").and_then(CmdVal::as_i64).unwrap_or(3) as i32;
            let levels = vec![
                "%1.".to_string(),
                "%1.%2.".to_string(),
                "%1.%2.%3.".to_string(),
            ];
            tab.state.multi_level_list_templates.insert(num_id, levels);
            if let Some(Block::Paragraph(p)) = tab.session.doc.body.blocks.get_mut(p_idx) {
                p.props.present = true;
                p.props.num_id = Some(num_id);
                p.props.num_ilvl = Some(
                    args.get("level")
                        .and_then(CmdVal::as_i64)
                        .unwrap_or(0)
                        .clamp(0, 8) as u8,
                );
                p.recompute_summary_mask();
            }
        }
        _ => return Err(EngineCommandError::UnsupportedCommand(cmd_id.to_string())),
    }
    Ok(CmdResult::success(cmd_id, "Applied list command"))
}

fn dispatch_hf(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
) -> Result<CmdResult, EngineCommandError> {
    tab.push_structural_undo(cmd_id);
    match cmd_id {
        "hf.differentFirstPageToggle" => {
            let mut sect = tab
                .session
                .doc
                .body
                .final_sect_pr
                .clone()
                .unwrap_or_default();
            sect.title_pg = !sect.title_pg;
            let val = sect.title_pg;
            tab.session.doc.body.final_sect_pr = Some(sect);
            Ok(CmdResult::success(cmd_id, "Toggled different first page")
                .with_kv("title_pg", CmdVal::Bool(val)))
        }
        "hf.differentOddEvenToggle" => {
            tab.state.different_odd_even = !tab.state.different_odd_even;
            Ok(
                CmdResult::success(cmd_id, "Toggled different odd/even headers").with_kv(
                    "different_odd_even",
                    CmdVal::Bool(tab.state.different_odd_even),
                ),
            )
        }
        "hf.linkToPreviousToggle" => {
            tab.state.link_to_previous = !tab.state.link_to_previous;
            Ok(CmdResult::success(cmd_id, "Toggled link to previous")
                .with_kv("link_to_previous", CmdVal::Bool(tab.state.link_to_previous)))
        }
        _ => Err(EngineCommandError::UnsupportedCommand(cmd_id.to_string())),
    }
}

fn reset_normal_template(tab: &mut ManagedDocumentTab) -> Result<CmdResult, EngineCommandError> {
    tab.push_structural_undo("defaults.resetNormalTemplate");
    let def = NormalTemplate::default();
    let mut sect = tab
        .session
        .doc
        .body
        .final_sect_pr
        .clone()
        .unwrap_or_default();
    set_margins(
        &mut sect,
        def.default_margin_twip,
        def.default_margin_twip,
        def.default_margin_twip,
        def.default_margin_twip,
    );
    tab.session.doc.body.final_sect_pr = Some(sect);
    tab.state.theme_name = "Office".to_string();
    tab.state.font_theme = def.default_font_latin;
    Ok(CmdResult::success(
        "defaults.resetNormalTemplate",
        "Reset document to Normal template defaults",
    ))
}
