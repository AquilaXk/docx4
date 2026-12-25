// SPDX-License-Identifier: MIT OR Apache-2.0
//! Stateful handlers for `text.*` (24), `edit.*` (32), `caret.*` (16), and `select.*` (15) commands.

use crate::cmd::helpers::{
    compose_hangul_jamo, convert_width_str, ensure_paragraph_at, insert_text_into_paragraph,
    lookup_hanja_candidate, make_text_paragraph, normalize_basic_nfc, ordered_carets,
    replace_paragraph_text, resolve_block_index, selected_or_paragraph_text, set_collapsed_caret,
    snap_char_boundary, toggle_kana_str, transform_paragraph_runs,
};
use crate::compare_combine::paragraph_plain_text;
use crate::find_autocorrect_recovery::{find_all_in_document, replace_all_in_document};
use crate::normal_session::{CmdResult, CmdVal, EngineCommandError, ManagedDocumentTab};
use docx4_layout::CaretAffinity;
use docx4_model::{Block, InlineNode, ParagraphProps, Run, RunItem, RunProps};
use docx4_session::{CaretPos, Selection};
use docx4_xml::XmlElement;
use std::collections::BTreeMap;

/// Dispatches all `text.*`, `edit.*`, `caret.*`, and `select.*` commands.
pub fn dispatch_text_edit_nav(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    args: &BTreeMap<String, CmdVal>,
) -> Result<CmdResult, EngineCommandError> {
    if cmd_id.starts_with("text.") {
        return dispatch_text(tab, cmd_id, args);
    }
    if cmd_id.starts_with("edit.") {
        return dispatch_edit(tab, cmd_id, args);
    }
    if cmd_id.starts_with("caret.") {
        return dispatch_caret(tab, cmd_id, args);
    }
    if cmd_id.starts_with("select.") {
        return dispatch_select(tab, cmd_id, args);
    }
    Err(EngineCommandError::UnsupportedCommand(cmd_id.to_string()))
}

fn dispatch_text(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    args: &BTreeMap<String, CmdVal>,
) -> Result<CmdResult, EngineCommandError> {
    let blk_idx = resolve_block_index(tab, args);
    let p_idx = ensure_paragraph_at(&mut tab.session.doc, blk_idx);
    tab.push_structural_undo(cmd_id);

    match cmd_id {
        "text.insert" => {
            let txt = args.get("text").and_then(CmdVal::as_str).unwrap_or("");
            tab.session.insert_text(txt, "2026-12-23T00:00:00Z");
            return Ok(CmdResult::success(cmd_id, "Inserted text"));
        }
        "text.insertLineBreak" => insert_run_item(tab, p_idx, RunItem::Break(None)),
        "text.insertNonBreakingSpace" => {
            tab.session.insert_text("\u{00A0}", "2026-12-23T00:00:00Z")
        }
        "text.insertNonBreakingHyphen" => {
            tab.session.insert_text("\u{2011}", "2026-12-23T00:00:00Z")
        }
        "text.insertOptionalHyphen" => tab.session.insert_text("\u{00AD}", "2026-12-23T00:00:00Z"),
        "text.insertEmDash" => tab.session.insert_text("\u{2014}", "2026-12-23T00:00:00Z"),
        "text.insertEnDash" => tab.session.insert_text("\u{2013}", "2026-12-23T00:00:00Z"),
        "text.insertTab" => insert_run_item(tab, p_idx, RunItem::Tab),
        "text.insertAlignmentTab" => {
            let mut ptab = XmlElement::new("w:ptab");
            ptab.set_attr("w:alignment", "right");
            ptab.set_attr("w:relativeTo", "margin");
            ptab.set_attr("w:leader", "none");
            insert_run_item(tab, p_idx, RunItem::Opaque(ptab));
        }
        "text.insertLorem" => {
            tab.session.insert_text(
                "Lorem ipsum dolor sit amet, consectetur adipiscing elit.",
                "2026-12-23T00:00:00Z",
            );
        }
        "text.insertGuid" => {
            let id = tab.state.alloc_id();
            let guid = format!("00000000-0000-4000-8000-{:012x}", id as u64 * 2654435761);
            tab.session.insert_text(&guid, "2026-12-23T00:00:00Z");
            return Ok(
                CmdResult::success(cmd_id, "Inserted GUID").with_kv("guid", CmdVal::Str(guid))
            );
        }
        "text.insertIsoTimestamp" => {
            let ts = args
                .get("timestamp")
                .and_then(CmdVal::as_str)
                .unwrap_or("2026-12-23T00:00:00Z");
            tab.session.insert_text(ts, ts);
        }
        "text.deleteLine" => {
            if let Some(Block::Paragraph(p)) = tab.session.doc.body.blocks.get_mut(p_idx) {
                replace_paragraph_text(p, String::new());
            }
            set_collapsed_caret(tab, p_idx, 0);
        }
        "text.duplicateParagraph" => {
            if let Some(blk) = tab.session.doc.body.blocks.get(p_idx).cloned() {
                tab.session.doc.body.blocks.insert(p_idx + 1, blk);
            }
        }
        _ => return apply_text_transforms(tab, p_idx, cmd_id, args),
    }
    Ok(CmdResult::success(cmd_id, "Applied text command"))
}

fn insert_run_item(tab: &mut ManagedDocumentTab, p_idx: usize, item: RunItem) {
    if let Some(Block::Paragraph(p)) = tab.session.doc.body.blocks.get_mut(p_idx) {
        p.inlines.push(InlineNode::Run(Run {
            attrs: Vec::new(),
            props: RunProps::default(),
            items: vec![item],
        }));
        p.recompute_summary_mask();
    }
}

fn apply_text_transforms(
    tab: &mut ManagedDocumentTab,
    p_idx: usize,
    cmd_id: &str,
    args: &BTreeMap<String, CmdVal>,
) -> Result<CmdResult, EngineCommandError> {
    let caret_off = tab.session.selection.caret().utf8_offset;
    let ac = tab.autocorrect.clone();
    let mut hanja_found: Option<String> = None;
    if let Some(Block::Paragraph(p)) = tab.session.doc.body.blocks.get_mut(p_idx) {
        match cmd_id {
            "text.transposeChars" => {
                let txt = paragraph_plain_text(p);
                let mut chars: Vec<char> = txt.chars().collect();
                if chars.len() >= 2 {
                    let ci = txt[..snap_char_boundary(&txt, caret_off)].chars().count();
                    let swap_pos = ci.saturating_sub(1).min(chars.len() - 2);
                    chars.swap(swap_pos, swap_pos + 1);
                    replace_paragraph_text(p, chars.into_iter().collect());
                }
            }
            "text.transposeWords" => {
                let txt = paragraph_plain_text(p);
                let mut words: Vec<&str> = txt.split_whitespace().collect();
                if words.len() >= 2 {
                    let last = words.len() - 1;
                    words.swap(last - 1, last);
                    replace_paragraph_text(p, words.join(" "));
                }
            }
            "text.trimTrailingSpace" => {
                let trimmed = paragraph_plain_text(p).trim_end().to_string();
                replace_paragraph_text(p, trimmed);
            }
            "text.normalizeUnicodeNfc" => transform_paragraph_runs(p, normalize_basic_nfc),
            "text.convertFullwidthHalfwidth" => {
                let to_fw = args
                    .get("fullwidth")
                    .and_then(CmdVal::as_bool)
                    .unwrap_or(false);
                transform_paragraph_runs(p, |s| convert_width_str(s, to_fw));
            }
            "text.hangulJamoCompose" => transform_paragraph_runs(p, compose_hangul_jamo),
            "text.hangulHanjaLookup" => {
                let txt = paragraph_plain_text(p);
                let query = args
                    .get("word")
                    .and_then(CmdVal::as_str)
                    .unwrap_or(txt.trim());
                if let Some(h) = lookup_hanja_candidate(query) {
                    hanja_found = Some(h.to_string());
                    if args
                        .get("replace")
                        .and_then(CmdVal::as_bool)
                        .unwrap_or(false)
                    {
                        replace_paragraph_text(p, txt.replace(query, h));
                    }
                }
            }
            "text.katakanaHiraganaToggle" => transform_paragraph_runs(p, toggle_kana_str),
            "text.autoCorrectApply" => transform_paragraph_runs(p, |s| ac.apply_to_line(s)),
            "text.autoFormatApply" => {
                transform_paragraph_runs(p, |s| ac.apply_to_line(s).replace("...", "\u{2026}"))
            }
            _ => return Err(EngineCommandError::UnsupportedCommand(cmd_id.to_string())),
        }
    }
    let mut res = CmdResult::success(cmd_id, "Applied text transform");
    if let Some(h) = hanja_found {
        res = res.with_kv("hanja", CmdVal::Str(h));
    }
    Ok(res)
}

fn dispatch_edit(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    args: &BTreeMap<String, CmdVal>,
) -> Result<CmdResult, EngineCommandError> {
    if cmd_id.starts_with("edit.goTo") {
        return dispatch_edit_goto(tab, cmd_id, args);
    }
    if cmd_id.starts_with("edit.find")
        || cmd_id == "edit.advancedFind"
        || cmd_id.starts_with("edit.replace")
    {
        return dispatch_edit_find_replace(tab, cmd_id, args);
    }
    match cmd_id {
        "edit.undo" => {
            let ok = tab.undo_any();
            Ok(CmdResult::success(cmd_id, "Undo executed").with_kv("undone", CmdVal::Bool(ok)))
        }
        "edit.redo" => {
            let ok = tab.redo_any();
            Ok(CmdResult::success(cmd_id, "Redo executed").with_kv("redone", CmdVal::Bool(ok)))
        }
        "edit.repeatLast" => {
            let repeated = tab.state.last_command_id.clone().unwrap_or_default();
            if let Some(txt) = tab.state.last_command_text.clone() {
                tab.push_structural_undo(cmd_id);
                tab.session.insert_text(&txt, "2026-12-23T00:00:00Z");
            }
            Ok(CmdResult::success(cmd_id, "Repeated last action")
                .with_kv("repeated", CmdVal::Str(repeated)))
        }
        "edit.copy" => {
            copy_current_to_clipboard(tab);
            Ok(CmdResult::success(cmd_id, "Copied selection").with_kv(
                "length",
                CmdVal::Int(tab.state.clipboard.plain_text.len() as i64),
            ))
        }
        "edit.cut" => {
            copy_current_to_clipboard(tab);
            tab.push_structural_undo(cmd_id);
            delete_active_selection(tab);
            Ok(CmdResult::success(cmd_id, "Cut selection").with_kv(
                "length",
                CmdVal::Int(tab.state.clipboard.plain_text.len() as i64),
            ))
        }
        "edit.paste"
        | "edit.pasteText"
        | "edit.pasteMergeFormatting"
        | "edit.pasteKeepSource"
        | "edit.pasteSpecial" => apply_paste(tab, cmd_id, args),
        "edit.deleteBackward"
        | "edit.deleteForward"
        | "edit.deleteWordBackward"
        | "edit.deleteWordForward"
        | "edit.deleteSelection" => apply_delete(tab, cmd_id),
        _ => Err(EngineCommandError::UnsupportedCommand(cmd_id.to_string())),
    }
}

fn copy_current_to_clipboard(tab: &mut ManagedDocumentTab) {
    let txt = selected_or_paragraph_text(tab);
    let blk = tab.session.selection.caret().block_index;
    let props = tab.session.doc.body.blocks.get(blk).and_then(|b| match b {
        Block::Paragraph(p) => p.inlines.iter().find_map(|n| match n {
            InlineNode::Run(r) => Some(r.props.clone()),
            _ => None,
        }),
        _ => None,
    });
    tab.state.clipboard.plain_text = txt;
    tab.state.clipboard.source_props = props;
}

fn apply_paste(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    args: &BTreeMap<String, CmdVal>,
) -> Result<CmdResult, EngineCommandError> {
    let text = args
        .get("text")
        .and_then(CmdVal::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| tab.state.clipboard.plain_text.clone());
    tab.push_structural_undo(cmd_id);
    if cmd_id == "edit.pasteKeepSource" {
        let props = tab.state.clipboard.source_props.clone().unwrap_or_default();
        let p_idx = ensure_paragraph_at(
            &mut tab.session.doc,
            tab.session.selection.caret().block_index,
        );
        if let Some(Block::Paragraph(p)) = tab.session.doc.body.blocks.get_mut(p_idx) {
            p.inlines.push(InlineNode::Run(Run {
                attrs: Vec::new(),
                props,
                items: vec![RunItem::Text(text)],
            }));
            p.recompute_summary_mask();
        }
    } else {
        tab.session.insert_text(&text, "2026-12-23T00:00:00Z");
    }
    Ok(CmdResult::success(cmd_id, "Pasted content"))
}

fn delete_active_selection(tab: &mut ManagedDocumentTab) {
    let (start, end) = match &tab.session.selection {
        Selection::Collapsed(c) => (c.clone(), c.clone()),
        Selection::TextRange { anchor, focus } => ordered_carets(anchor.clone(), focus.clone()),
    };
    if start.block_index == end.block_index {
        if let Some(Block::Paragraph(p)) = tab.session.doc.body.blocks.get_mut(start.block_index) {
            let mut txt = paragraph_plain_text(p);
            let a = snap_char_boundary(&txt, start.utf8_offset);
            let b = snap_char_boundary(&txt, end.utf8_offset);
            if a < b {
                txt.drain(a..b);
                replace_paragraph_text(p, txt);
            }
        }
        set_collapsed_caret(tab, start.block_index, start.utf8_offset);
    } else {
        let head = tab
            .session
            .doc
            .body
            .blocks
            .get(start.block_index)
            .and_then(|b| match b {
                Block::Paragraph(p) => {
                    let t = paragraph_plain_text(p);
                    Some(t[..snap_char_boundary(&t, start.utf8_offset)].to_string())
                }
                _ => None,
            })
            .unwrap_or_default();
        let tail = tab
            .session
            .doc
            .body
            .blocks
            .get(end.block_index)
            .and_then(|b| match b {
                Block::Paragraph(p) => {
                    let t = paragraph_plain_text(p);
                    Some(t[snap_char_boundary(&t, end.utf8_offset)..].to_string())
                }
                _ => None,
            })
            .unwrap_or_default();
        let clamped_end = end
            .block_index
            .min(tab.session.doc.body.blocks.len().saturating_sub(1));
        if clamped_end > start.block_index {
            tab.session
                .doc
                .body
                .blocks
                .drain((start.block_index + 1)..=clamped_end);
        }
        if let Some(Block::Paragraph(p)) = tab.session.doc.body.blocks.get_mut(start.block_index) {
            replace_paragraph_text(p, format!("{}{}", head, tail));
        }
        set_collapsed_caret(tab, start.block_index, head.len());
    }
}

fn apply_delete(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
) -> Result<CmdResult, EngineCommandError> {
    tab.push_structural_undo(cmd_id);
    if cmd_id == "edit.deleteSelection"
        || matches!(tab.session.selection, Selection::TextRange { .. })
    {
        delete_active_selection(tab);
        return Ok(CmdResult::success(cmd_id, "Deleted selection"));
    }
    let c = tab.session.selection.caret();
    let p_idx = ensure_paragraph_at(&mut tab.session.doc, c.block_index);
    let mut new_off = c.utf8_offset;
    if let Some(Block::Paragraph(p)) = tab.session.doc.body.blocks.get_mut(p_idx) {
        let mut txt = paragraph_plain_text(p);
        let pos = snap_char_boundary(&txt, c.utf8_offset);
        match cmd_id {
            "edit.deleteBackward" if pos > 0 => {
                if let Some((prev_i, _)) = txt[..pos].char_indices().next_back() {
                    txt.drain(prev_i..pos);
                    new_off = prev_i;
                }
            }
            "edit.deleteForward" if pos < txt.len() => {
                if let Some(ch) = txt[pos..].chars().next() {
                    txt.drain(pos..(pos + ch.len_utf8()));
                }
            }
            "edit.deleteWordBackward" if pos > 0 => {
                let start = prev_word_boundary(&txt, pos);
                txt.drain(start..pos);
                new_off = start;
            }
            "edit.deleteWordForward" if pos < txt.len() => {
                let end = next_word_boundary(&txt, pos);
                txt.drain(pos..end);
            }
            _ => {}
        }
        replace_paragraph_text(p, txt);
    }
    set_collapsed_caret(tab, p_idx, new_off);
    Ok(CmdResult::success(cmd_id, "Deleted text"))
}

fn dispatch_edit_find_replace(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    args: &BTreeMap<String, CmdVal>,
) -> Result<CmdResult, EngineCommandError> {
    let pat = args.get("pattern").and_then(CmdVal::as_str).unwrap_or("");
    let rep = args
        .get("replacement")
        .and_then(CmdVal::as_str)
        .unwrap_or("");
    let wild = args
        .get("wildcards")
        .and_then(CmdVal::as_bool)
        .unwrap_or(false);
    let cs = args
        .get("case_sensitive")
        .and_then(CmdVal::as_bool)
        .unwrap_or(false);

    match cmd_id {
        "edit.find" | "edit.advancedFind" => {
            let hits = if pat.is_empty() {
                Vec::new()
            } else {
                find_all_in_document(&tab.session.doc, pat, wild, cs)?
            };
            tab.state.active_find_matches = hits
                .iter()
                .map(|m| (m.block_index, m.byte_start, m.byte_end))
                .collect();
            tab.state.active_find_cursor = 0;
            if let Some(&(bi, s, e)) = tab.state.active_find_matches.first() {
                select_range(tab, bi, s, bi, e);
            }
            Ok(CmdResult::success(cmd_id, "Find completed")
                .with_kv("matches", CmdVal::Int(hits.len() as i64)))
        }
        "edit.findNext" | "edit.findPrevious" => {
            let len = tab.state.active_find_matches.len();
            if len > 0 {
                tab.state.active_find_cursor = if cmd_id == "edit.findNext" {
                    (tab.state.active_find_cursor + 1) % len
                } else {
                    (tab.state.active_find_cursor + len - 1) % len
                };
                let (bi, s, e) = tab.state.active_find_matches[tab.state.active_find_cursor];
                select_range(tab, bi, s, bi, e);
            }
            Ok(CmdResult::success(cmd_id, "Moved find cursor")
                .with_kv("cursor", CmdVal::Int(tab.state.active_find_cursor as i64)))
        }
        "edit.replace" => {
            tab.push_structural_undo(cmd_id);
            let mut replaced = false;
            if let Some(&(bi, s, e)) = tab
                .state
                .active_find_matches
                .get(tab.state.active_find_cursor)
            {
                if let Some(Block::Paragraph(p)) = tab.session.doc.body.blocks.get_mut(bi) {
                    let mut txt = paragraph_plain_text(p);
                    let a = snap_char_boundary(&txt, s);
                    let b = snap_char_boundary(&txt, e);
                    if a <= b {
                        txt.replace_range(a..b, rep);
                        replace_paragraph_text(p, txt);
                        replaced = true;
                    }
                }
            } else if !pat.is_empty() {
                let count = replace_all_in_document(&mut tab.session.doc, pat, rep, wild, cs)?;
                replaced = count > 0;
            }
            Ok(CmdResult::success(cmd_id, "Replaced match")
                .with_kv("replaced", CmdVal::Bool(replaced)))
        }
        "edit.replaceAll" => {
            tab.push_structural_undo(cmd_id);
            let count = if pat.is_empty() {
                0
            } else {
                replace_all_in_document(&mut tab.session.doc, pat, rep, wild, cs)?
            };
            Ok(CmdResult::success(cmd_id, "Replace all completed")
                .with_kv("replaced", CmdVal::Int(count as i64)))
        }
        _ => Err(EngineCommandError::UnsupportedCommand(cmd_id.to_string())),
    }
}

fn dispatch_edit_goto(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    args: &BTreeMap<String, CmdVal>,
) -> Result<CmdResult, EngineCommandError> {
    let n = args
        .get("index")
        .and_then(CmdVal::as_i64)
        .unwrap_or(1)
        .max(1) as usize;
    let target_blk = match cmd_id {
        "edit.goToPage" => ((n - 1) * 10).min(tab.session.doc.body.blocks.len().saturating_sub(1)),
        "edit.goToSection" => tab
            .session
            .doc
            .body
            .blocks
            .iter()
            .enumerate()
            .filter(|(_, b)| matches!(b, Block::Paragraph(p) if p.props.sect_pr.is_some()))
            .nth(n.saturating_sub(1))
            .map(|(i, _)| i)
            .unwrap_or(0),
        "edit.goToLine" => (n - 1).min(tab.session.doc.body.blocks.len().saturating_sub(1)),
        "edit.goToBookmark" => {
            let name = args.get("name").and_then(CmdVal::as_str);
            find_block_with_inline(&tab.session.doc, |node| match node {
                InlineNode::BookmarkStart { name: bn, .. } => name.map(|q| q == bn).unwrap_or(true),
                _ => false,
            })
        }
        "edit.goToComment" => tab
            .state
            .comments
            .get(n - 1)
            .map(|c| c.block_index)
            .unwrap_or(0),
        "edit.goToFootnote" => tab
            .state
            .footnotes
            .iter()
            .filter(|f| !f.is_endnote)
            .nth(n - 1)
            .map(|f| f.block_index)
            .unwrap_or(0),
        "edit.goToEndnote" => tab
            .state
            .footnotes
            .iter()
            .filter(|f| f.is_endnote)
            .nth(n - 1)
            .map(|f| f.block_index)
            .unwrap_or(0),
        "edit.goToField" => tab
            .state
            .fields
            .get(n - 1)
            .map(|f| f.block_index)
            .unwrap_or(0),
        "edit.goToTable" => tab
            .session
            .doc
            .body
            .blocks
            .iter()
            .enumerate()
            .filter(|(_, b)| matches!(b, Block::Table(_)))
            .nth(n - 1)
            .map(|(i, _)| i)
            .unwrap_or(0),
        "edit.goToGraphic" => tab
            .state
            .objects
            .get(n - 1)
            .map(|o| o.block_index)
            .unwrap_or(0),
        "edit.goToEquation" => find_block_with_inline(
            &tab.session.doc,
            |node| matches!(node, InlineNode::Opaque(el) if el.qname.contains("oMath")),
        ),
        _ => return Err(EngineCommandError::UnsupportedCommand(cmd_id.to_string())),
    };
    set_collapsed_caret(tab, target_blk, 0);
    Ok(CmdResult::success(cmd_id, "Moved caret to target")
        .with_kv("block", CmdVal::Int(target_blk as i64)))
}

fn find_block_with_inline<F: Fn(&InlineNode) -> bool>(
    doc: &docx4_model::WordDocument,
    pred: F,
) -> usize {
    for (idx, blk) in doc.body.blocks.iter().enumerate() {
        if let Block::Paragraph(p) = blk {
            if p.inlines.iter().any(&pred) {
                return idx;
            }
        }
    }
    0
}

fn dispatch_caret(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    _args: &BTreeMap<String, CmdVal>,
) -> Result<CmdResult, EngineCommandError> {
    let c = tab.session.selection.caret();
    let max_blk = tab.session.doc.body.blocks.len().saturating_sub(1);
    let cur_text = block_text(tab, c.block_index);
    let pos = snap_char_boundary(&cur_text, c.utf8_offset);

    let (nb, no) = match cmd_id {
        "caret.moveLeft" => {
            if pos > 0 {
                let prev = cur_text[..pos]
                    .char_indices()
                    .next_back()
                    .map(|(i, _)| i)
                    .unwrap_or(0);
                (c.block_index, prev)
            } else if c.block_index > 0 {
                let pb = c.block_index - 1;
                (pb, block_text(tab, pb).len())
            } else {
                (0, 0)
            }
        }
        "caret.moveRight" => {
            if pos < cur_text.len() {
                let step = cur_text[pos..]
                    .chars()
                    .next()
                    .map(char::len_utf8)
                    .unwrap_or(0);
                (c.block_index, pos + step)
            } else if c.block_index < max_blk {
                (c.block_index + 1, 0)
            } else {
                (c.block_index, pos)
            }
        }
        "caret.moveUp" => (c.block_index.saturating_sub(1), pos),
        "caret.moveDown" => ((c.block_index + 1).min(max_blk), pos),
        "caret.moveWordLeft" => (c.block_index, prev_word_boundary(&cur_text, pos)),
        "caret.moveWordRight" => (c.block_index, next_word_boundary(&cur_text, pos)),
        "caret.moveLineStart" | "caret.moveParaStart" => (c.block_index, 0),
        "caret.moveLineEnd" | "caret.moveParaEnd" => (c.block_index, cur_text.len()),
        "caret.movePageUp" => (c.block_index.saturating_sub(10), 0),
        "caret.movePageDown" => ((c.block_index + 10).min(max_blk), 0),
        "caret.moveStart" | "caret.docHome" => (0, 0),
        "caret.moveEnd" | "caret.docEnd" => (max_blk, block_text(tab, max_blk).len()),
        _ => return Err(EngineCommandError::UnsupportedCommand(cmd_id.to_string())),
    };
    set_collapsed_caret(tab, nb, no);
    Ok(CmdResult::success(cmd_id, "Moved caret")
        .with_kv("block", CmdVal::Int(nb as i64))
        .with_kv(
            "offset",
            CmdVal::Int(tab.session.selection.caret().utf8_offset as i64),
        ))
}

fn dispatch_select(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    _args: &BTreeMap<String, CmdVal>,
) -> Result<CmdResult, EngineCommandError> {
    let c = tab.session.selection.caret();
    let max_blk = tab.session.doc.body.blocks.len().saturating_sub(1);
    let txt = block_text(tab, c.block_index);
    let pos = snap_char_boundary(&txt, c.utf8_offset);

    match cmd_id {
        "select.all" | "select.section" => {
            select_range(tab, 0, 0, max_blk, block_text(tab, max_blk).len());
        }
        "select.none" => set_collapsed_caret(tab, c.block_index, pos),
        "select.word" => {
            let s = prev_word_boundary(&txt, pos);
            let e = next_word_boundary(&txt, pos);
            select_range(tab, c.block_index, s, c.block_index, e);
        }
        "select.sentence" => {
            let s = txt[..pos]
                .rfind(['.', '!', '?'])
                .map(|i| i + 1)
                .unwrap_or(0);
            let e = txt[pos..]
                .find(['.', '!', '?'])
                .map(|i| pos + i + 1)
                .unwrap_or(txt.len());
            select_range(tab, c.block_index, s, c.block_index, e);
        }
        "select.paragraph" | "select.line" => {
            select_range(tab, c.block_index, 0, c.block_index, txt.len());
        }
        "select.table" | "select.tableRow" | "select.tableColumn" | "select.tableCell" => {
            let tbl_b = tab
                .session
                .doc
                .body
                .blocks
                .iter()
                .position(|b| matches!(b, Block::Table(_)))
                .unwrap_or(c.block_index);
            select_range(tab, tbl_b, 0, tbl_b, 0);
        }
        "select.extendLeft" | "select.extendRight" | "select.extendUp" | "select.extendDown" => {
            extend_selection(tab, cmd_id, max_blk);
        }
        _ => return Err(EngineCommandError::UnsupportedCommand(cmd_id.to_string())),
    }
    Ok(CmdResult::success(cmd_id, "Updated selection"))
}

fn extend_selection(tab: &mut ManagedDocumentTab, cmd_id: &str, max_blk: usize) {
    let (anchor, focus) = match &tab.session.selection {
        Selection::Collapsed(c) => (c.clone(), c.clone()),
        Selection::TextRange { anchor, focus } => (anchor.clone(), focus.clone()),
    };
    let ftxt = block_text(tab, focus.block_index);
    let fpos = snap_char_boundary(&ftxt, focus.utf8_offset);
    let (nb, no) = match cmd_id {
        "select.extendLeft" => {
            let prev = ftxt[..fpos]
                .char_indices()
                .next_back()
                .map(|(i, _)| i)
                .unwrap_or(0);
            (focus.block_index, prev)
        }
        "select.extendRight" => {
            let step = ftxt[fpos..].chars().next().map(char::len_utf8).unwrap_or(0);
            (focus.block_index, (fpos + step).min(ftxt.len()))
        }
        "select.extendUp" => (focus.block_index.saturating_sub(1), fpos),
        _ => ((focus.block_index + 1).min(max_blk), fpos),
    };
    let clamped = snap_char_boundary(&block_text(tab, nb), no);
    tab.session.selection = Selection::TextRange {
        anchor,
        focus: CaretPos {
            block_index: nb,
            utf8_offset: clamped,
            affinity: CaretAffinity::Downstream,
        },
    };
}

fn select_range(tab: &mut ManagedDocumentTab, sb: usize, so: usize, eb: usize, eo: usize) {
    tab.session.selection = Selection::TextRange {
        anchor: CaretPos {
            block_index: sb,
            utf8_offset: so,
            affinity: CaretAffinity::Downstream,
        },
        focus: CaretPos {
            block_index: eb,
            utf8_offset: eo,
            affinity: CaretAffinity::Upstream,
        },
    };
}

fn block_text(tab: &ManagedDocumentTab, idx: usize) -> String {
    tab.session
        .doc
        .body
        .blocks
        .get(idx)
        .and_then(|b| match b {
            Block::Paragraph(p) => Some(paragraph_plain_text(p)),
            _ => None,
        })
        .unwrap_or_default()
}

fn prev_word_boundary(s: &str, pos: usize) -> usize {
    let mut cur = snap_char_boundary(s, pos);
    while cur > 0 {
        let (prev_i, ch) = match s[..cur].char_indices().next_back() {
            Some(v) => v,
            None => break,
        };
        if !ch.is_whitespace() {
            break;
        }
        cur = prev_i;
    }
    while cur > 0 {
        let (prev_i, ch) = match s[..cur].char_indices().next_back() {
            Some(v) => v,
            None => break,
        };
        if ch.is_whitespace() {
            break;
        }
        cur = prev_i;
    }
    cur
}

fn next_word_boundary(s: &str, pos: usize) -> usize {
    let mut cur = snap_char_boundary(s, pos);
    let mut iter = s[cur..].char_indices().peekable();
    while let Some((_, ch)) = iter.peek().copied() {
        if ch.is_whitespace() {
            break;
        }
        cur += ch.len_utf8();
        iter.next();
    }
    while let Some((_, ch)) = iter.peek().copied() {
        if !ch.is_whitespace() {
            break;
        }
        cur += ch.len_utf8();
        iter.next();
    }
    cur
}

/// Inserts text directly into the target paragraph block (used by helper callers).
pub fn insert_text_into_block(tab: &mut ManagedDocumentTab, blk_idx: usize, text: &str) {
    let p_idx = ensure_paragraph_at(&mut tab.session.doc, blk_idx);
    if let Some(Block::Paragraph(p)) = tab.session.doc.body.blocks.get_mut(p_idx) {
        let off = paragraph_plain_text(p).len();
        insert_text_into_paragraph(p, off, text);
    }
}

/// Creates a blank paragraph block ready for insertion.
pub fn blank_paragraph_block() -> Block {
    Block::Paragraph(make_text_paragraph(
        "",
        ParagraphProps::default(),
        RunProps::default(),
    ))
}
