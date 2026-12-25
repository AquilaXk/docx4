// SPDX-License-Identifier: MIT OR Apache-2.0
//! Stateful handlers for `references.*` (25), `equation.*` (21), and `fields.*` (8) commands.

use crate::cmd::helpers::{
    ensure_paragraph_at, make_simple_field_element, make_text_paragraph, resolve_block_index,
    set_collapsed_caret,
};
use crate::compare_combine::paragraph_plain_text;
use crate::normal_session::{CmdResult, CmdVal, EngineCommandError, ManagedDocumentTab};
use crate::references_bib_formula::{
    generate_index_blocks, generate_toc_blocks, insert_citation_mid_paragraph,
    render_bibliography_list, BibSource, CitationStyle, TocSwitches,
};
use crate::tab_state::{FieldEntry, FootnoteEntry};
use docx4_model::{Block, InlineNode, Paragraph, ParagraphProps, Run, RunItem, RunProps};
use docx4_omml::{parse_latex_math_to_omml, serialize_omath_para_xml, MathJustification, MathPara};
use std::collections::BTreeMap;

/// Dispatches all `references.*`, `equation.*`, and `fields.*` commands.
pub(crate) fn dispatch_references_eq_fields(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    args: &BTreeMap<String, CmdVal>,
) -> Result<CmdResult, EngineCommandError> {
    if cmd_id.starts_with("references.") {
        return dispatch_references(tab, cmd_id, args);
    }
    if cmd_id.starts_with("equation.") {
        return dispatch_equation(tab, cmd_id, args);
    }
    if cmd_id.starts_with("fields.") {
        return dispatch_fields(tab, cmd_id, args);
    }
    Err(EngineCommandError::UnsupportedCommand(cmd_id.to_string()))
}

fn dispatch_references(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    args: &BTreeMap<String, CmdVal>,
) -> Result<CmdResult, EngineCommandError> {
    let blk_idx = resolve_block_index(tab, args);
    match cmd_id {
        "references.insertToc" | "references.updateToc" => {
            tab.push_structural_undo(cmd_id);
            if cmd_id == "references.updateToc" {
                remove_toc_blocks(tab);
            }
            let toc_blocks = generate_toc_blocks(&tab.session.doc, &TocSwitches::default());
            let cnt = toc_blocks.len();
            let pos = blk_idx.min(tab.session.doc.body.blocks.len());
            for (off, b) in toc_blocks.into_iter().enumerate() {
                tab.session.doc.body.blocks.insert(pos + off, b);
            }
            Ok(CmdResult::success(cmd_id, "Updated TOC")
                .with_kv("entries", CmdVal::Int(cnt as i64)))
        }
        "references.removeToc" => {
            tab.push_structural_undo(cmd_id);
            let removed = remove_toc_blocks(tab);
            Ok(CmdResult::success(cmd_id, "Removed TOC")
                .with_kv("removed", CmdVal::Int(removed as i64)))
        }
        "references.addTextLevel1" | "references.addTextLevel2" | "references.addTextLevel3" => {
            let lvl = match cmd_id {
                "references.addTextLevel1" => 0u8,
                "references.addTextLevel2" => 1u8,
                _ => 2u8,
            };
            let p_idx = ensure_paragraph_at(&mut tab.session.doc, blk_idx);
            tab.push_structural_undo(cmd_id);
            if let Some(Block::Paragraph(p)) = tab.session.doc.body.blocks.get_mut(p_idx) {
                p.props.present = true;
                p.props.outline_lvl = Some(lvl);
                p.props.style_id = Some(format!("Heading{}", lvl + 1));
                p.recompute_summary_mask();
            }
            Ok(CmdResult::success(cmd_id, "Assigned TOC outline level"))
        }
        "references.insertFootnote" | "references.insertEndnote" => insert_note(
            tab,
            cmd_id,
            blk_idx,
            cmd_id == "references.insertEndnote",
            args,
        ),
        "references.nextFootnote" | "references.previousFootnote" => {
            navigate_note(tab, cmd_id, cmd_id == "references.nextFootnote")
        }
        "references.showNotes" => Ok(CmdResult::success(cmd_id, "Listed document notes")
            .with_kv("count", CmdVal::Int(tab.state.footnotes.len() as i64))),
        "references.convertNotes" => {
            tab.push_structural_undo(cmd_id);
            for n in &mut tab.state.footnotes {
                n.is_endnote = !n.is_endnote;
            }
            Ok(CmdResult::success(cmd_id, "Converted footnotes/endnotes")
                .with_kv("converted", CmdVal::Int(tab.state.footnotes.len() as i64)))
        }
        "references.insertCitation" => insert_citation_cmd(tab, blk_idx, args),
        "references.manageSources" => {
            Ok(CmdResult::success(cmd_id, "Inspected bibliography sources")
                .with_kv("sources", CmdVal::Int(tab.bibliography.len() as i64)))
        }
        "references.setCitationStyle" => {
            if let Some(st_name) = args.get("style").and_then(CmdVal::as_str) {
                if let Some(st) = CitationStyle::from_name(st_name) {
                    tab.citation_style = st;
                }
            }
            Ok(
                CmdResult::success(cmd_id, "Updated citation style").with_kv(
                    "style",
                    CmdVal::Str(tab.citation_style.display_name().to_string()),
                ),
            )
        }
        "references.insertBibliography" | "references.updateBibliography" => {
            tab.push_structural_undo(cmd_id);
            let entries = render_bibliography_list(&tab.bibliography, tab.citation_style);
            for line in &entries {
                let p = make_text_paragraph(
                    line.clone(),
                    ParagraphProps::default(),
                    RunProps::default(),
                );
                tab.session.doc.body.blocks.push(Block::Paragraph(p));
            }
            Ok(CmdResult::success(cmd_id, "Updated bibliography")
                .with_kv("count", CmdVal::Int(entries.len() as i64)))
        }
        "references.insertCaption" => insert_caption_cmd(tab, blk_idx, args),
        "references.insertTableOfFigures" | "references.updateTableOfFigures" => {
            tab.push_structural_undo(cmd_id);
            let entries: Vec<String> = tab
                .state
                .captions
                .iter()
                .enumerate()
                .map(|(i, (lbl, txt, blk))| format!("{} {}: {} (block {})", lbl, i + 1, txt, blk))
                .collect();
            for line in &entries {
                let p = make_text_paragraph(
                    line.clone(),
                    ParagraphProps::default(),
                    RunProps::default(),
                );
                tab.session.doc.body.blocks.push(Block::Paragraph(p));
            }
            Ok(CmdResult::success(cmd_id, "Updated table of figures")
                .with_kv("entries", CmdVal::Int(entries.len() as i64)))
        }
        "references.crossReferenceInsert" => {
            let target = args
                .get("target")
                .and_then(CmdVal::as_str)
                .unwrap_or("Heading1");
            let p_idx = ensure_paragraph_at(&mut tab.session.doc, blk_idx);
            tab.push_structural_undo(cmd_id);
            append_field(tab, p_idx, &format!("REF {} \\h", target), target);
            Ok(CmdResult::success(cmd_id, "Inserted cross-reference"))
        }
        "references.markIndexEntry" => {
            let term = args
                .get("term")
                .and_then(CmdVal::as_str)
                .unwrap_or("IndexTerm")
                .to_string();
            let page = args
                .get("page")
                .and_then(CmdVal::as_i64)
                .unwrap_or(1)
                .max(1) as usize;
            tab.state.index_entries.push((term.clone(), page));
            let p_idx = ensure_paragraph_at(&mut tab.session.doc, blk_idx);
            tab.push_structural_undo(cmd_id);
            append_field(tab, p_idx, &format!("XE \"{}\"", term), "");
            Ok(CmdResult::success(cmd_id, "Marked index entry"))
        }
        "references.insertIndex" | "references.updateIndex" => {
            tab.push_structural_undo(cmd_id);
            let blocks = generate_index_blocks(&tab.state.index_entries);
            let cnt = blocks.len();
            tab.session.doc.body.blocks.extend(blocks);
            Ok(CmdResult::success(cmd_id, "Updated document index")
                .with_kv("blocks", CmdVal::Int(cnt as i64)))
        }
        "references.markTableOfAuthorities" => {
            let citation = args
                .get("citation")
                .and_then(CmdVal::as_str)
                .unwrap_or("Case v. Standard (2026)")
                .to_string();
            tab.state.toa_entries.push(citation.clone());
            let p_idx = ensure_paragraph_at(&mut tab.session.doc, blk_idx);
            tab.push_structural_undo(cmd_id);
            append_field(tab, p_idx, &format!("TA \\l \"{}\"", citation), "");
            Ok(CmdResult::success(
                cmd_id,
                "Marked Table of Authorities entry",
            ))
        }
        _ => Err(EngineCommandError::UnsupportedCommand(cmd_id.to_string())),
    }
}

fn remove_toc_blocks(tab: &mut ManagedDocumentTab) -> usize {
    let before = tab.session.doc.body.blocks.len();
    tab.session.doc.body.blocks.retain(|b| match b {
        Block::Paragraph(p) => !p
            .props
            .style_id
            .as_deref()
            .map(|s| s.starts_with("TOC"))
            .unwrap_or(false),
        _ => true,
    });
    before.saturating_sub(tab.session.doc.body.blocks.len())
}

fn insert_note(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    blk_idx: usize,
    is_endnote: bool,
    args: &BTreeMap<String, CmdVal>,
) -> Result<CmdResult, EngineCommandError> {
    let p_idx = ensure_paragraph_at(&mut tab.session.doc, blk_idx);
    let text = args
        .get("text")
        .and_then(CmdVal::as_str)
        .unwrap_or("Note text")
        .to_string();
    let id = tab.state.alloc_id() as i32;
    tab.push_structural_undo(cmd_id);
    tab.state.footnotes.push(FootnoteEntry {
        id,
        is_endnote,
        block_index: p_idx,
        text,
    });
    if let Some(Block::Paragraph(p)) = tab.session.doc.body.blocks.get_mut(p_idx) {
        let item = if is_endnote {
            RunItem::EndnoteReference {
                id,
                extra_attrs: Vec::new(),
            }
        } else {
            RunItem::FootnoteReference {
                id,
                extra_attrs: Vec::new(),
            }
        };
        p.inlines.push(InlineNode::Run(Run {
            attrs: Vec::new(),
            props: RunProps::default(),
            items: vec![item],
        }));
        p.recompute_summary_mask();
    }
    Ok(CmdResult::success(cmd_id, "Inserted note reference")
        .with_kv("note_id", CmdVal::Int(id as i64)))
}

fn navigate_note(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    forward: bool,
) -> Result<CmdResult, EngineCommandError> {
    let len = tab.state.footnotes.len();
    if len > 0 {
        tab.state.active_footnote_cursor = if forward {
            (tab.state.active_footnote_cursor + 1) % len
        } else {
            (tab.state.active_footnote_cursor + len - 1) % len
        };
        let blk = tab.state.footnotes[tab.state.active_footnote_cursor].block_index;
        set_collapsed_caret(tab, blk, 0);
    }
    Ok(CmdResult::success(cmd_id, "Navigated note").with_kv(
        "cursor",
        CmdVal::Int(tab.state.active_footnote_cursor as i64),
    ))
}

fn insert_citation_cmd(
    tab: &mut ManagedDocumentTab,
    blk_idx: usize,
    args: &BTreeMap<String, CmdVal>,
) -> Result<CmdResult, EngineCommandError> {
    let tag = args
        .get("tag")
        .and_then(CmdVal::as_str)
        .unwrap_or("Ref2026");
    let author = args.get("author").and_then(CmdVal::as_str).unwrap_or("Kim");
    let year = args.get("year").and_then(CmdVal::as_str).unwrap_or("2026");
    let title = args
        .get("title")
        .and_then(CmdVal::as_str)
        .unwrap_or("Core Engine");
    tab.push_structural_undo("references.insertCitation");
    let src = BibSource {
        tag: tag.to_string(),
        source_type: "JournalArticle".to_string(),
        author_last: author.to_string(),
        author_first: "A".to_string(),
        title: title.to_string(),
        year: year.to_string(),
        journal_or_publisher: "Proceedings".to_string(),
        ..BibSource::default()
    };
    if !tab.bibliography.iter().any(|s| s.tag == src.tag) {
        tab.bibliography.push(src.clone());
    }
    let ord = tab.bibliography.len();
    let off = tab.session.selection.caret().utf8_offset;
    let p_idx = ensure_paragraph_at(&mut tab.session.doc, blk_idx);
    if let Some(Block::Paragraph(p)) = tab.session.doc.body.blocks.get_mut(p_idx) {
        insert_citation_mid_paragraph(p, off, &src, tab.citation_style, ord);
    }
    Ok(CmdResult::success(
        "references.insertCitation",
        "Inserted citation",
    ))
}

fn insert_caption_cmd(
    tab: &mut ManagedDocumentTab,
    blk_idx: usize,
    args: &BTreeMap<String, CmdVal>,
) -> Result<CmdResult, EngineCommandError> {
    let label = args
        .get("label")
        .and_then(CmdVal::as_str)
        .unwrap_or("Figure")
        .to_string();
    let text = args
        .get("text")
        .and_then(CmdVal::as_str)
        .unwrap_or("Caption")
        .to_string();
    tab.push_structural_undo("references.insertCaption");
    let num = tab
        .state
        .captions
        .iter()
        .filter(|(l, _, _)| l == &label)
        .count()
        + 1;
    let pos = (blk_idx + 1).min(tab.session.doc.body.blocks.len());
    tab.state.captions.push((label.clone(), text.clone(), pos));
    let props = ParagraphProps {
        present: true,
        style_id: Some("Caption".to_string()),
        ..ParagraphProps::default()
    };
    let p = make_text_paragraph(
        format!("{} {}: {}", label, num, text),
        props,
        RunProps::default(),
    );
    tab.session.doc.body.blocks.insert(pos, Block::Paragraph(p));
    Ok(CmdResult::success(
        "references.insertCaption",
        "Inserted caption",
    ))
}

fn dispatch_equation(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    args: &BTreeMap<String, CmdVal>,
) -> Result<CmdResult, EngineCommandError> {
    let blk_idx = resolve_block_index(tab, args);
    match cmd_id {
        "equation.convertToProfessional" | "equation.convertAllProfessional" => {
            tab.state.equation_display_mode = "professional".to_string();
            return Ok(CmdResult::success(
                cmd_id,
                "Set equation mode to professional",
            ));
        }
        "equation.convertToLinear" | "equation.convertAllLinear" => {
            tab.state.equation_display_mode = "linear".to_string();
            return Ok(CmdResult::success(cmd_id, "Set equation mode to linear"));
        }
        "equation.justifyCenterGroup" => {
            tab.state.equation_justification = "centerGroup".to_string();
            return Ok(CmdResult::success(cmd_id, "Centered equation group"));
        }
        "equation.justifyLeft" => {
            tab.state.equation_justification = "left".to_string();
            return Ok(CmdResult::success(cmd_id, "Left-aligned equation"));
        }
        _ => {}
    }

    let default_latex = match cmd_id {
        "equation.insertLatex" => "x^2 + y^2 = z^2",
        "equation.insertUnicodeMath" => "a/b + c^2",
        "equation.insertMathMl" => "\\frac{a}{b}",
        "equation.insertFraction" => "\\frac{a}{b}",
        "equation.insertScript" => "x_i^n",
        "equation.insertRadical" => "\\sqrt{x^2 + 1}",
        "equation.insertIntegral" => "\\int_0^1 x dx",
        "equation.insertLargeOperator" => "\\sum_{i=1}^n x_i",
        "equation.insertBracket" => "\\left( x + y \\right)",
        "equation.insertTrigFunction" => "\\sin(\\theta) + \\cos(\\theta)",
        "equation.insertAccent" => "\\hat{x}",
        "equation.insertLimitLog" => "\\lim_{x \\to 0} \\log(1+x)",
        "equation.insertOperator" => "a \\pm b = c",
        "equation.insertMatrix2x2" => "\\begin{matrix} a & b \\\\ c & d \\end{matrix}",
        "equation.insertMatrix3x3" => {
            "\\begin{matrix} 1 & 0 & 0 \\\\ 0 & 1 & 0 \\\\ 0 & 0 & 1 \\end{matrix}"
        }
        _ => return Err(EngineCommandError::UnsupportedCommand(cmd_id.to_string())),
    };
    let latex = args
        .get("latex")
        .and_then(CmdVal::as_str)
        .unwrap_or(default_latex);
    tab.push_structural_undo(cmd_id);
    let expr = parse_latex_math_to_omml(latex);
    let justification = if tab.state.equation_justification == "left" {
        MathJustification::Left
    } else {
        MathJustification::CenterGroup
    };
    let mp = MathPara {
        justification,
        expressions: vec![expr],
    };
    let el = serialize_omath_para_xml(&mp);
    let mut p = Paragraph::default();
    p.inlines.push(InlineNode::Opaque(el));
    p.recompute_summary_mask();
    let pos = (blk_idx + 1).min(tab.session.doc.body.blocks.len());
    tab.session.doc.body.blocks.insert(pos, Block::Paragraph(p));
    Ok(CmdResult::success(cmd_id, "Inserted OMML equation")
        .with_kv("latex", CmdVal::Str(latex.to_string())))
}

fn dispatch_fields(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    args: &BTreeMap<String, CmdVal>,
) -> Result<CmdResult, EngineCommandError> {
    let blk_idx = resolve_block_index(tab, args);
    match cmd_id {
        "fields.insertFieldCode" => {
            let instr = args
                .get("instruction")
                .and_then(CmdVal::as_str)
                .unwrap_or("PAGE");
            let p_idx = ensure_paragraph_at(&mut tab.session.doc, blk_idx);
            tab.push_structural_undo(cmd_id);
            let evaluated = evaluate_simple_field_value(tab, instr);
            let fid = append_field(tab, p_idx, instr, &evaluated);
            Ok(CmdResult::success(cmd_id, "Inserted field code")
                .with_kv("field_id", CmdVal::Int(fid as i64))
                .with_kv("result", CmdVal::Str(evaluated)))
        }
        "fields.updateField" => {
            let idx = tab
                .state
                .active_field_cursor
                .min(tab.state.fields.len().saturating_sub(1));
            let val = if let Some(f) = tab.state.fields.get(idx) {
                if !f.locked {
                    Some(evaluate_simple_field_value(tab, &f.instruction))
                } else {
                    None
                }
            } else {
                None
            };
            if let (Some(new_val), Some(f)) = (val, tab.state.fields.get_mut(idx)) {
                f.cached_result = new_val;
            }
            Ok(CmdResult::success(cmd_id, "Updated field"))
        }
        "fields.updateAllFields" => {
            let evaluated: Vec<(usize, String)> = tab
                .state
                .fields
                .iter()
                .enumerate()
                .filter(|(_, f)| !f.locked)
                .map(|(i, f)| (i, evaluate_simple_field_value(tab, &f.instruction)))
                .collect();
            let updated = evaluated.len();
            for (i, val) in evaluated {
                tab.state.fields[i].cached_result = val;
            }
            Ok(CmdResult::success(cmd_id, "Updated all fields")
                .with_kv("updated", CmdVal::Int(updated as i64)))
        }
        "fields.unlinkField" => {
            tab.push_structural_undo(cmd_id);
            let removed = if !tab.state.fields.is_empty() {
                let idx = tab
                    .state
                    .active_field_cursor
                    .min(tab.state.fields.len() - 1);
                let f = tab.state.fields.remove(idx);
                if let Some(Block::Paragraph(p)) =
                    tab.session.doc.body.blocks.get_mut(f.block_index)
                {
                    p.inlines.retain(
                        |n| !matches!(n, InlineNode::Opaque(el) if el.qname == "w:fldSimple"),
                    );
                    p.inlines.push(InlineNode::Run(Run {
                        attrs: Vec::new(),
                        props: RunProps::default(),
                        items: vec![RunItem::Text(f.cached_result)],
                    }));
                    p.recompute_summary_mask();
                }
                true
            } else {
                false
            };
            Ok(CmdResult::success(cmd_id, "Unlinked field")
                .with_kv("unlinked", CmdVal::Bool(removed)))
        }
        "fields.toggleFieldCode" => {
            let idx = tab.state.active_field_cursor;
            if let Some(f) = tab.state.fields.get_mut(idx) {
                f.show_code = !f.show_code;
            } else {
                tab.state.ext_view.show_field_codes = !tab.state.ext_view.show_field_codes;
            }
            Ok(CmdResult::success(cmd_id, "Toggled field code display"))
        }
        "fields.lockField" | "fields.unlockField" => {
            let lock = cmd_id == "fields.lockField";
            let idx = tab.state.active_field_cursor;
            if let Some(f) = tab.state.fields.get_mut(idx) {
                f.locked = lock;
            }
            Ok(CmdResult::success(cmd_id, "Updated field lock")
                .with_kv("locked", CmdVal::Bool(lock)))
        }
        "fields.nextField" => {
            let len = tab.state.fields.len();
            if len > 0 {
                tab.state.active_field_cursor = (tab.state.active_field_cursor + 1) % len;
                let blk = tab.state.fields[tab.state.active_field_cursor].block_index;
                set_collapsed_caret(tab, blk, 0);
            }
            Ok(CmdResult::success(cmd_id, "Moved to next field")
                .with_kv("cursor", CmdVal::Int(tab.state.active_field_cursor as i64)))
        }
        _ => Err(EngineCommandError::UnsupportedCommand(cmd_id.to_string())),
    }
}

fn append_field(tab: &mut ManagedDocumentTab, p_idx: usize, instr: &str, cached: &str) -> u32 {
    let id = tab.state.alloc_id();
    tab.state.fields.push(FieldEntry {
        id,
        block_index: p_idx,
        instruction: instr.to_string(),
        cached_result: cached.to_string(),
        locked: false,
        show_code: tab.state.ext_view.show_field_codes,
    });
    if let Some(Block::Paragraph(p)) = tab.session.doc.body.blocks.get_mut(p_idx) {
        p.inlines
            .push(InlineNode::Opaque(make_simple_field_element(instr, cached)));
        p.recompute_summary_mask();
    }
    id
}

fn evaluate_simple_field_value(tab: &ManagedDocumentTab, instr: &str) -> String {
    let up = instr.trim().to_ascii_uppercase();
    let kw = up.split_whitespace().next().unwrap_or("");
    match kw {
        "PAGE" | "NUMPAGES" | "SECTIONPAGES" => {
            let pages = (tab.session.doc.body.blocks.len() / 25).max(1);
            pages.to_string()
        }
        "AUTHOR" => tab.session.author.clone(),
        "TITLE" => tab.title.clone(),
        "NUMWORDS" => tab.plain_text().split_whitespace().count().to_string(),
        "NUMCHARS" => tab.plain_text().chars().count().to_string(),
        "DATE" => "2026-12-23".to_string(),
        "TIME" => "00:00:00".to_string(),
        "REF" => {
            let bm = instr.split_whitespace().nth(1).unwrap_or("");
            for blk in &tab.session.doc.body.blocks {
                if let Block::Paragraph(p) = blk {
                    if p.inlines
                        .iter()
                        .any(|n| matches!(n, InlineNode::BookmarkStart { name, .. } if name == bm))
                    {
                        return paragraph_plain_text(p);
                    }
                }
            }
            bm.to_string()
        }
        _ => instr.trim().to_string(),
    }
}
