// SPDX-License-Identifier: MIT OR Apache-2.0
//! Stateful handlers for all 60 `para.*` paragraph formatting and structure commands.

use crate::cmd::helpers::{ensure_paragraph_at, make_border_edge, resolve_block_index};
use crate::compare_combine::paragraph_plain_text;
use crate::normal_session::{CmdResult, CmdVal, EngineCommandError, ManagedDocumentTab};
use docx4_model::{
    Block, FrameProps, Justification, LineRule, Paragraph, ParagraphBorders, TabLeaderKind,
    TabStopKind, TabStopSpec,
};
use docx4_units::{Line240, Twip};
use docx4_xml::XmlElement;
use std::collections::BTreeMap;

/// Dispatches every `para.*` command against the active document tab.
pub(crate) fn dispatch_para(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    args: &BTreeMap<String, CmdVal>,
) -> Result<CmdResult, EngineCommandError> {
    if cmd_id == "para.insertBreak" {
        tab.push_structural_undo(cmd_id);
        tab.session.split_paragraph_at_caret("2026-12-23T00:00:00Z");
        return Ok(CmdResult::success(cmd_id, "Inserted paragraph break"));
    }
    if cmd_id == "para.sortAscending" || cmd_id == "para.sortDescending" {
        return apply_para_sort(tab, cmd_id, cmd_id == "para.sortAscending");
    }

    let blk_idx = resolve_block_index(tab, args);
    let p_idx = ensure_paragraph_at(&mut tab.session.doc, blk_idx);
    tab.push_structural_undo(cmd_id);

    let result = if let Some(Block::Paragraph(p)) = tab.session.doc.body.blocks.get_mut(p_idx) {
        p.props.present = true;
        let handled = apply_align_indent_spacing(p, cmd_id, args)
            || apply_pagination_bidi_cjk(p, cmd_id)
            || apply_borders_shading(p, cmd_id, args)
            || apply_tabs_dropcap_frame(p, cmd_id, args);
        if handled {
            p.recompute_summary_mask();
            Ok(CmdResult::success(cmd_id, "Applied paragraph command")
                .with_kv("block", CmdVal::Int(p_idx as i64)))
        } else {
            Err(EngineCommandError::UnsupportedCommand(cmd_id.to_string()))
        }
    } else {
        Err(EngineCommandError::ExecutionFailed(
            "Target block is not a paragraph".to_string(),
        ))
    };
    result
}

fn apply_align_indent_spacing(
    p: &mut Paragraph,
    cmd_id: &str,
    args: &BTreeMap<String, CmdVal>,
) -> bool {
    match cmd_id {
        "para.alignLeft" => p.props.justification = Some(Justification::Start),
        "para.alignCenter" => p.props.justification = Some(Justification::Center),
        "para.alignRight" => p.props.justification = Some(Justification::End),
        "para.alignJustify" => p.props.justification = Some(Justification::Both),
        "para.alignDistribute" => p.props.justification = Some(Justification::Distribute),
        "para.indentIncrease" => {
            let cur = p.props.indent_left.map(|t| t.0).unwrap_or(0);
            p.props.indent_left = Some(Twip(cur + 720));
        }
        "para.indentDecrease" => {
            let cur = p.props.indent_left.map(|t| t.0).unwrap_or(0);
            p.props.indent_left = Some(Twip((cur - 720).max(0)));
        }
        "para.indentFirstLine" => {
            let tw = args.get("twips").and_then(CmdVal::as_i64).unwrap_or(720) as i32;
            p.props.indent_hanging = None;
            p.props.indent_first_line = Some(Twip(tw.max(0)));
        }
        "para.indentHanging" => {
            let tw = args.get("twips").and_then(CmdVal::as_i64).unwrap_or(720) as i32;
            p.props.indent_first_line = None;
            p.props.indent_hanging = Some(Twip(tw.max(0)));
        }
        "para.indentMirror" => {
            let cur = p.props.indent_left.unwrap_or(Twip(720));
            p.props.indent_left = Some(cur);
            p.props.indent_right = Some(cur);
            set_or_toggle_residual_flag(p, "w:mirrorIndents", true);
        }
        "para.spaceBefore" => {
            let tw = args.get("twips").and_then(CmdVal::as_i64).unwrap_or(240) as i32;
            p.props.space_before = Some(Twip(tw.max(0)));
        }
        "para.spaceAfter" => {
            let tw = args.get("twips").and_then(CmdVal::as_i64).unwrap_or(160) as i32;
            p.props.space_after = Some(Twip(tw.max(0)));
        }
        "para.lineSpacingSingle" => set_auto_spacing(p, 240),
        "para.lineSpacing15" => set_auto_spacing(p, 360),
        "para.lineSpacingDouble" => set_auto_spacing(p, 480),
        "para.lineSpacingExact" => {
            let tw = args.get("twips").and_then(CmdVal::as_i64).unwrap_or(280) as i32;
            p.props.line_rule = Some(LineRule::Exact);
            p.props.line_spacing_twip = Some(Twip(tw.max(20)));
            p.props.line_spacing_auto = None;
        }
        "para.lineSpacingAtLeast" => {
            let tw = args.get("twips").and_then(CmdVal::as_i64).unwrap_or(280) as i32;
            p.props.line_rule = Some(LineRule::AtLeast);
            p.props.line_spacing_twip = Some(Twip(tw.max(20)));
            p.props.line_spacing_auto = None;
        }
        "para.lineSpacingMultiple" => {
            let mult = args
                .get("multiple")
                .and_then(CmdVal::as_f64)
                .unwrap_or(1.15);
            let l240 = ((mult.clamp(0.5, 10.0)) * 240.0).round() as i32;
            set_auto_spacing(p, l240);
        }
        "para.contextualSpacing" => {
            let next = p.props.contextual_spacing != Some(true);
            p.props.contextual_spacing = Some(next);
        }
        _ => return false,
    }
    true
}

fn set_auto_spacing(p: &mut Paragraph, line240: i32) {
    p.props.line_rule = Some(LineRule::Auto);
    p.props.line_spacing_auto = Some(Line240(line240));
    p.props.line_spacing_twip = None;
}

fn apply_pagination_bidi_cjk(p: &mut Paragraph, cmd_id: &str) -> bool {
    match cmd_id {
        "para.keepWithNext" => p.props.keep_next = Some(p.props.keep_next != Some(true)),
        "para.keepLinesTogether" => p.props.keep_lines = Some(p.props.keep_lines != Some(true)),
        "para.pageBreakBefore" => {
            p.props.page_break_before = Some(p.props.page_break_before != Some(true))
        }
        "para.widowControl" => p.props.widow_control = Some(p.props.widow_control != Some(true)),
        "para.suppressLineNumbers" => {
            p.props.suppress_line_numbers = Some(p.props.suppress_line_numbers != Some(true))
        }
        "para.dontHyphenate" => {
            p.props.suppress_auto_hyphens = Some(p.props.suppress_auto_hyphens != Some(true))
        }
        "para.bidiRtl" => p.props.bidi = Some(true),
        "para.bidiLtr" => p.props.bidi = Some(false),
        "para.kinsokuStrict" => p.props.kinsoku = Some(true),
        "para.overflowPunct" => p.props.overflow_punct = Some(p.props.overflow_punct != Some(true)),
        "para.topLinePunct" => p.props.top_line_punct = Some(p.props.top_line_punct != Some(true)),
        "para.autoSpaceDE" => p.props.auto_space_de = Some(p.props.auto_space_de != Some(true)),
        "para.autoSpaceDN" => p.props.auto_space_dn = Some(p.props.auto_space_dn != Some(true)),
        "para.textAlignBaseline" => set_residual_val(p, "w:textAlignment", "baseline"),
        "para.textAlignTop" => set_residual_val(p, "w:textAlignment", "top"),
        "para.textAlignCenter" => set_residual_val(p, "w:textAlignment", "center"),
        "para.textAlignBottom" => set_residual_val(p, "w:textAlignment", "bottom"),
        _ => return false,
    }
    true
}

fn apply_borders_shading(p: &mut Paragraph, cmd_id: &str, args: &BTreeMap<String, CmdVal>) -> bool {
    let color = args
        .get("color")
        .and_then(CmdVal::as_str)
        .unwrap_or("000000");
    let sz = args
        .get("size")
        .and_then(CmdVal::as_i64)
        .unwrap_or(6)
        .clamp(2, 96) as u16;
    let edge = || Some(make_border_edge("single", sz, color));
    match cmd_id {
        "para.borderTop" => {
            let b = p
                .props
                .borders
                .get_or_insert_with(ParagraphBorders::default);
            b.top = edge();
        }
        "para.borderBottom" => {
            let b = p
                .props
                .borders
                .get_or_insert_with(ParagraphBorders::default);
            b.bottom = edge();
        }
        "para.borderLeft" => {
            let b = p
                .props
                .borders
                .get_or_insert_with(ParagraphBorders::default);
            b.left = edge();
        }
        "para.borderRight" => {
            let b = p
                .props
                .borders
                .get_or_insert_with(ParagraphBorders::default);
            b.right = edge();
        }
        "para.borderOutside" => {
            let b = p
                .props
                .borders
                .get_or_insert_with(ParagraphBorders::default);
            b.top = edge();
            b.bottom = edge();
            b.left = edge();
            b.right = edge();
        }
        "para.borderInside" => {
            let b = p
                .props
                .borders
                .get_or_insert_with(ParagraphBorders::default);
            b.between = edge();
        }
        "para.borderNone" => {
            p.props.borders = None;
        }
        "para.shadingFill" => {
            let hex = args.get("hex").and_then(CmdVal::as_str).unwrap_or("F2F2F2");
            p.props.shading_fill_hex = Some(hex.trim_start_matches('#').to_string());
        }
        "para.shadingClear" => {
            p.props.shading_fill_hex = None;
        }
        _ => return false,
    }
    true
}

fn apply_tabs_dropcap_frame(
    p: &mut Paragraph,
    cmd_id: &str,
    args: &BTreeMap<String, CmdVal>,
) -> bool {
    let pos_twip = Twip(args.get("pos").and_then(CmdVal::as_i64).unwrap_or(1440) as i32);
    match cmd_id {
        "para.tabSetLeft" => upsert_tab(p, pos_twip, TabStopKind::Left),
        "para.tabSetCenter" => upsert_tab(p, pos_twip, TabStopKind::Center),
        "para.tabSetRight" => upsert_tab(p, pos_twip, TabStopKind::Right),
        "para.tabSetDecimal" => upsert_tab(p, pos_twip, TabStopKind::Decimal),
        "para.tabSetBar" => upsert_tab(p, pos_twip, TabStopKind::Bar),
        "para.tabClear" => {
            p.props.tabs.retain(|t| t.pos != pos_twip);
        }
        "para.tabClearAll" => {
            p.props.tabs.clear();
        }
        "para.dropCapDropped" => {
            let lines = args
                .get("lines")
                .and_then(CmdVal::as_i64)
                .unwrap_or(3)
                .clamp(1, 10) as u8;
            p.props.frame_pr = Some(FrameProps {
                drop_cap: Some("drop".to_string()),
                lines: Some(lines),
                wrap: Some("around".to_string()),
                ..FrameProps::default()
            });
        }
        "para.dropCapInMargin" => {
            let lines = args
                .get("lines")
                .and_then(CmdVal::as_i64)
                .unwrap_or(3)
                .clamp(1, 10) as u8;
            p.props.frame_pr = Some(FrameProps {
                drop_cap: Some("margin".to_string()),
                lines: Some(lines),
                wrap: Some("around".to_string()),
                ..FrameProps::default()
            });
        }
        "para.dropCapNone" => {
            if let Some(fp) = &mut p.props.frame_pr {
                fp.drop_cap = None;
                fp.lines = None;
                if fp.w.is_none() && fp.h.is_none() {
                    p.props.frame_pr = None;
                }
            }
        }
        "para.frameInsert" => {
            let w = args.get("width").and_then(CmdVal::as_i64).unwrap_or(3600) as i32;
            let h = args.get("height").and_then(CmdVal::as_i64).unwrap_or(1440) as i32;
            p.props.frame_pr = Some(FrameProps {
                w: Some(Twip(w)),
                h: Some(Twip(h)),
                wrap: Some("around".to_string()),
                ..FrameProps::default()
            });
        }
        "para.frameRemove" => {
            p.props.frame_pr = None;
        }
        _ => return false,
    }
    true
}

fn upsert_tab(p: &mut Paragraph, pos: Twip, kind: TabStopKind) {
    if let Some(existing) = p.props.tabs.iter_mut().find(|t| t.pos == pos) {
        existing.kind = kind;
    } else {
        p.props.tabs.push(TabStopSpec {
            pos,
            kind,
            leader: TabLeaderKind::None,
        });
        p.props.tabs.sort_by_key(|t| t.pos.0);
    }
}

fn set_residual_val(p: &mut Paragraph, qname: &str, val: &str) {
    p.props.residual_children.retain(|e| e.qname != qname);
    let mut el = XmlElement::new(qname);
    el.set_attr("w:val", val);
    p.props.residual_children.push(el);
}

fn set_or_toggle_residual_flag(p: &mut Paragraph, qname: &str, on: bool) {
    p.props.residual_children.retain(|e| e.qname != qname);
    if on {
        p.props.residual_children.push(XmlElement::new(qname));
    }
}

fn apply_para_sort(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    ascending: bool,
) -> Result<CmdResult, EngineCommandError> {
    tab.push_structural_undo(cmd_id);
    let mut paras: Vec<(usize, String, Paragraph)> = Vec::new();
    for (idx, blk) in tab.session.doc.body.blocks.iter().enumerate() {
        if let Block::Paragraph(p) = blk {
            paras.push((idx, paragraph_plain_text(p).to_lowercase(), p.clone()));
        }
    }
    let indices: Vec<usize> = paras.iter().map(|(i, _, _)| *i).collect();
    if ascending {
        paras.sort_by(|a, b| a.1.cmp(&b.1));
    } else {
        paras.sort_by(|a, b| b.1.cmp(&a.1));
    }
    for (slot_idx, (_, _, p)) in indices.into_iter().zip(paras) {
        tab.session.doc.body.blocks[slot_idx] = Block::Paragraph(p);
    }
    Ok(CmdResult::success(cmd_id, "Sorted paragraphs")
        .with_kv("ascending", CmdVal::Bool(ascending)))
}
