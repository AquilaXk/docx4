// SPDX-License-Identifier: MIT OR Apache-2.0
//! Stateful handlers for `review.*` (38), `mailings.*` (23), `developer.*` (16), and `proof.*` (3).

use crate::accessibility::run_accessibility_audit;
use crate::analytics::compute_readability_report;
use crate::cmd::helpers::{
    ensure_paragraph_at, make_sdt_element, make_simple_field_element, make_text_paragraph,
    resolve_block_index, set_collapsed_caret,
};
use crate::compare_combine::{
    combine_documents, compare_documents, paragraph_plain_text, CompareOptions,
};
use crate::mail_merge::{
    build_envelope_document, build_mailing_labels_document, execute_mail_merge, EnvelopePreset,
    LabelSheetPreset,
};
use crate::normal_session::{CmdResult, CmdVal, EngineCommandError, ManagedDocumentTab};
use crate::restrict_protect::{execute_protected_transaction, EditActionKind, ProtectionMode};
use crate::tab_state::{CommentEntry, ContentControlEntry};
use docx4_formats::{parse_delimited_sheet, read_ods_sheets, read_xlsx_sheets, TabularSheet};
use docx4_model::{Block, InlineNode, ParagraphProps, Run, RunItem, RunProps};
use std::collections::BTreeMap;

/// Dispatches all `review.*`, `mailings.*`, `developer.*`, and `proof.*` commands.
pub(crate) fn dispatch_review_mailings_dev(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    args: &BTreeMap<String, CmdVal>,
) -> Result<CmdResult, EngineCommandError> {
    if cmd_id.starts_with("review.") {
        return dispatch_review(tab, cmd_id, args);
    }
    if cmd_id.starts_with("mailings.") {
        return dispatch_mailings(tab, cmd_id, args);
    }
    if cmd_id.starts_with("developer.") {
        return dispatch_developer(tab, cmd_id, args);
    }
    if cmd_id.starts_with("proof.") {
        return dispatch_proof(tab, cmd_id, args);
    }
    Err(EngineCommandError::UnsupportedCommand(cmd_id.to_string()))
}

fn dispatch_review(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    args: &BTreeMap<String, CmdVal>,
) -> Result<CmdResult, EngineCommandError> {
    if let Some(res) = dispatch_review_proofing_and_comments(tab, cmd_id, args)? {
        return Ok(res);
    }
    if let Some(res) = dispatch_review_tracking_and_compare(tab, cmd_id, args)? {
        return Ok(res);
    }
    Err(EngineCommandError::UnsupportedCommand(cmd_id.to_string()))
}

fn dispatch_review_proofing_and_comments(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    args: &BTreeMap<String, CmdVal>,
) -> Result<Option<CmdResult>, EngineCommandError> {
    let blk_idx = resolve_block_index(tab, args);
    match cmd_id {
        "review.spellingGrammar" => {
            let locale = args
                .get("locale")
                .and_then(CmdVal::as_str)
                .unwrap_or(&tab.state.proofing_language)
                .to_string();
            let txt = tab.plain_text();
            let diags = tab.proof.check_paragraph(&txt, &locale);
            Ok(Some(
                CmdResult::success(cmd_id, "Proofing check completed")
                    .with_kv("issues", CmdVal::Int(diags.len() as i64)),
            ))
        }
        "review.thesaurusLookup" => {
            let word = args.get("word").and_then(CmdVal::as_str).unwrap_or("fast");
            let syns = lookup_synonyms(word);
            Ok(Some(
                CmdResult::success(cmd_id, "Thesaurus lookup completed").with_kv(
                    "synonyms",
                    CmdVal::List(syns.into_iter().map(CmdVal::Str).collect()),
                ),
            ))
        }
        "review.wordCount" => {
            let txt = tab.plain_text();
            let words = txt.split_whitespace().count();
            let chars = txt.chars().count();
            let paras = tab
                .session
                .doc
                .body
                .blocks
                .iter()
                .filter(|b| matches!(b, Block::Paragraph(_)))
                .count();
            Ok(Some(
                CmdResult::success(cmd_id, "Computed word count")
                    .with_kv("words", CmdVal::Int(words as i64))
                    .with_kv("characters", CmdVal::Int(chars as i64))
                    .with_kv("paragraphs", CmdVal::Int(paras as i64)),
            ))
        }
        "review.readabilityStats" => {
            let rep = compute_readability_report(&tab.plain_text());
            Ok(Some(
                CmdResult::success(cmd_id, "Computed readability statistics")
                    .with_kv(
                        "flesch_reading_ease",
                        CmdVal::Float(rep.flesch_reading_ease),
                    )
                    .with_kv("fk_grade_level", CmdVal::Float(rep.flesch_kincaid_grade))
                    .with_kv("gunning_fog", CmdVal::Float(rep.gunning_fog_index))
                    .with_kv("coleman_liau", CmdVal::Float(rep.coleman_liau_index)),
            ))
        }
        "review.accessibilityCheck" => {
            let report = run_accessibility_audit(tab);
            Ok(Some(
                CmdResult::success(cmd_id, "Completed accessibility audit")
                    .with_kv("issues", CmdVal::Int(report.issues.len() as i64))
                    .with_kv("errors", CmdVal::Int(report.errors as i64))
                    .with_kv("pdf_ua_compliant", CmdVal::Bool(report.pdf_ua_compliant)),
            ))
        }
        "review.translateSelection" | "review.translateDocument" => {
            let target_lang = args
                .get("targetLang")
                .and_then(CmdVal::as_str)
                .unwrap_or("ko");
            tab.state
                .options
                .insert("lastTranslateLang".to_string(), target_lang.to_string());
            Ok(Some(
                CmdResult::success(cmd_id, "Prepared translation target")
                    .with_kv("target_lang", CmdVal::Str(target_lang.to_string())),
            ))
        }
        "review.setProofingLanguage" | "review.languagePreferences" => {
            let lang = args.get("lang").and_then(CmdVal::as_str).unwrap_or("en-US");
            tab.state.proofing_language = lang.to_string();
            Ok(Some(
                CmdResult::success(cmd_id, "Updated proofing language")
                    .with_kv("language", CmdVal::Str(lang.to_string())),
            ))
        }
        "review.newComment" => {
            let p_idx = ensure_paragraph_at(&mut tab.session.doc, blk_idx);
            let txt = args
                .get("text")
                .and_then(CmdVal::as_str)
                .unwrap_or("Comment");
            tab.push_structural_undo(cmd_id);
            let cid = tab.state.alloc_id().to_string();
            tab.state.comments.push(CommentEntry {
                id: cid.clone(),
                author: tab.session.author.clone(),
                text: txt.to_string(),
                block_index: p_idx,
                resolved: false,
                date_iso: "2026-12-23T00:00:00Z".to_string(),
            });
            if let Some(Block::Paragraph(p)) = tab.session.doc.body.blocks.get_mut(p_idx) {
                p.inlines.insert(
                    0,
                    InlineNode::CommentRangeStart {
                        id: cid.clone(),
                        extra_attrs: Vec::new(),
                    },
                );
                p.inlines.push(InlineNode::CommentRangeEnd {
                    id: cid.clone(),
                    extra_attrs: Vec::new(),
                });
                p.recompute_summary_mask();
            }
            Ok(Some(
                CmdResult::success(cmd_id, "Added comment").with_kv("comment_id", CmdVal::Str(cid)),
            ))
        }
        "review.deleteComment" => {
            tab.push_structural_undo(cmd_id);
            if !tab.state.comments.is_empty() {
                let idx = tab
                    .state
                    .active_comment_cursor
                    .min(tab.state.comments.len() - 1);
                let removed = tab.state.comments.remove(idx);
                strip_comment_markers(&mut tab.session.doc, Some(&removed.id));
            }
            Ok(Some(CmdResult::success(cmd_id, "Deleted comment")))
        }
        "review.deleteAllComments" => {
            tab.push_structural_undo(cmd_id);
            tab.state.comments.clear();
            strip_comment_markers(&mut tab.session.doc, None);
            Ok(Some(CmdResult::success(cmd_id, "Deleted all comments")))
        }
        "review.resolveComment" | "review.reopenComment" => {
            let resolved = cmd_id == "review.resolveComment";
            let idx = tab.state.active_comment_cursor;
            if let Some(c) = tab.state.comments.get_mut(idx) {
                c.resolved = resolved;
            }
            Ok(Some(
                CmdResult::success(cmd_id, "Updated comment resolution")
                    .with_kv("resolved", CmdVal::Bool(resolved)),
            ))
        }
        "review.previousComment" | "review.nextComment" => {
            let len = tab.state.comments.len();
            if len > 0 {
                tab.state.active_comment_cursor = if cmd_id == "review.nextComment" {
                    (tab.state.active_comment_cursor + 1) % len
                } else {
                    (tab.state.active_comment_cursor + len - 1) % len
                };
                let blk = tab.state.comments[tab.state.active_comment_cursor].block_index;
                set_collapsed_caret(tab, blk, 0);
            }
            Ok(Some(CmdResult::success(cmd_id, "Navigated comments")))
        }
        "review.showCommentsToggle" => {
            tab.state.show_comments = !tab.state.show_comments;
            Ok(Some(
                CmdResult::success(cmd_id, "Toggled comments visibility")
                    .with_kv("show_comments", CmdVal::Bool(tab.state.show_comments)),
            ))
        }
        _ => Ok(None),
    }
}

fn dispatch_review_tracking_and_compare(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    args: &BTreeMap<String, CmdVal>,
) -> Result<Option<CmdResult>, EngineCommandError> {
    match cmd_id {
        "review.trackChangesToggle" => {
            tab.view.track_changes = !tab.view.track_changes;
            Ok(Some(
                CmdResult::success(cmd_id, "Toggled track changes")
                    .with_kv("track_changes", CmdVal::Bool(tab.view.track_changes)),
            ))
        }
        "review.lockTracking" => {
            tab.state.lock_tracking = !tab.state.lock_tracking;
            Ok(Some(
                CmdResult::success(cmd_id, "Toggled tracking lock")
                    .with_kv("locked", CmdVal::Bool(tab.state.lock_tracking)),
            ))
        }
        "review.markupAll" => set_markup_mode(tab, cmd_id, "all", true),
        "review.markupSimple" => set_markup_mode(tab, cmd_id, "simple", true),
        "review.markupNone" => set_markup_mode(tab, cmd_id, "none", false),
        "review.markupOriginal" => set_markup_mode(tab, cmd_id, "original", false),
        "review.showInsertionsDeletions" => {
            tab.state.ext_view.show_insertions_deletions =
                !tab.state.ext_view.show_insertions_deletions;
            Ok(Some(CmdResult::success(
                cmd_id,
                "Toggled insertions/deletions display",
            )))
        }
        "review.showFormattingMarkup" => {
            tab.state.ext_view.show_formatting_markup = !tab.state.ext_view.show_formatting_markup;
            Ok(Some(CmdResult::success(
                cmd_id,
                "Toggled formatting markup",
            )))
        }
        "review.reviewingPaneVertical" => {
            tab.state.ext_view.reviewing_pane = "vertical".to_string();
            Ok(Some(CmdResult::success(
                cmd_id,
                "Opened vertical reviewing pane",
            )))
        }
        "review.reviewingPaneHorizontal" => {
            tab.state.ext_view.reviewing_pane = "horizontal".to_string();
            Ok(Some(CmdResult::success(
                cmd_id,
                "Opened horizontal reviewing pane",
            )))
        }
        "review.acceptChange" | "review.acceptAndMoveNext" => {
            tab.push_structural_undo(cmd_id);
            let n = resolve_tracked_revisions(&mut tab.session.doc, true, true);
            Ok(Some(
                CmdResult::success(cmd_id, "Accepted revision")
                    .with_kv("resolved", CmdVal::Int(n as i64)),
            ))
        }
        "review.acceptAllChanges" => {
            tab.push_structural_undo(cmd_id);
            let n = resolve_tracked_revisions(&mut tab.session.doc, true, false);
            Ok(Some(
                CmdResult::success(cmd_id, "Accepted all revisions")
                    .with_kv("resolved", CmdVal::Int(n as i64)),
            ))
        }
        "review.rejectChange" | "review.rejectAndMoveNext" => {
            tab.push_structural_undo(cmd_id);
            let n = resolve_tracked_revisions(&mut tab.session.doc, false, true);
            Ok(Some(
                CmdResult::success(cmd_id, "Rejected revision")
                    .with_kv("resolved", CmdVal::Int(n as i64)),
            ))
        }
        "review.rejectAllChanges" => {
            tab.push_structural_undo(cmd_id);
            let n = resolve_tracked_revisions(&mut tab.session.doc, false, false);
            Ok(Some(
                CmdResult::success(cmd_id, "Rejected all revisions")
                    .with_kv("resolved", CmdVal::Int(n as i64)),
            ))
        }
        "review.previousChange" | "review.nextChange" => {
            let rev_blocks: Vec<usize> = tab
                .session
                .doc
                .body
                .blocks
                .iter()
                .enumerate()
                .filter_map(|(i, b)| match b {
                    Block::Paragraph(p)
                        if p.inlines.iter().any(|n| {
                            matches!(n, InlineNode::Inserted { .. } | InlineNode::Deleted { .. })
                        }) =>
                    {
                        Some(i)
                    }
                    _ => None,
                })
                .collect();
            if !rev_blocks.is_empty() {
                let len = rev_blocks.len();
                tab.state.active_change_cursor = if cmd_id == "review.nextChange" {
                    (tab.state.active_change_cursor + 1) % len
                } else {
                    (tab.state.active_change_cursor + len - 1) % len
                };
                set_collapsed_caret(tab, rev_blocks[tab.state.active_change_cursor], 0);
            }
            Ok(Some(
                CmdResult::success(cmd_id, "Navigated tracked changes")
                    .with_kv("changes", CmdVal::Int(rev_blocks.len() as i64)),
            ))
        }
        "review.compareDocuments" => {
            let revised_text = args.get("revisedText").and_then(CmdVal::as_str);
            let mut revised = tab.session.doc.clone();
            if let Some(rt) = revised_text {
                revised.body.blocks = vec![Block::Paragraph(make_text_paragraph(
                    rt,
                    ParagraphProps::default(),
                    RunProps::default(),
                ))];
            }
            let outcome = compare_documents(&tab.session.doc, &revised, &CompareOptions::default());
            tab.push_structural_undo(cmd_id);
            tab.session.doc = outcome.document;
            Ok(Some(
                CmdResult::success(cmd_id, "Compared documents")
                    .with_kv("insertions", CmdVal::Int(outcome.insertions as i64))
                    .with_kv("deletions", CmdVal::Int(outcome.deletions as i64)),
            ))
        }
        "review.combineDocuments" => {
            let base = tab.session.doc.clone();
            let mut right = tab.session.doc.clone();
            if let Some(rt) = args.get("rightText").and_then(CmdVal::as_str) {
                right.body.blocks.push(Block::Paragraph(make_text_paragraph(
                    rt,
                    ParagraphProps::default(),
                    RunProps::default(),
                )));
            }
            let outcome =
                combine_documents(&base, &tab.session.doc, &right, &CompareOptions::default());
            tab.push_structural_undo(cmd_id);
            tab.session.doc = outcome.document;
            Ok(Some(
                CmdResult::success(cmd_id, "Combined documents")
                    .with_kv("insertions", CmdVal::Int(outcome.insertions as i64)),
            ))
        }
        "review.restrictEditing" => {
            let mode_str = args
                .get("mode")
                .and_then(CmdVal::as_str)
                .unwrap_or("readOnly");
            let pw = args
                .get("password")
                .and_then(CmdVal::as_str)
                .unwrap_or("default");
            let mode = match mode_str {
                "comments" => ProtectionMode::Comments,
                "trackedChanges" => ProtectionMode::TrackedChanges,
                "forms" => ProtectionMode::Forms,
                "none" => ProtectionMode::None,
                _ => ProtectionMode::ReadOnly,
            };
            if mode == ProtectionMode::None {
                tab.protection
                    .unlock_with_password(pw)
                    .map_err(|e| format!("{:?}", e))?;
            } else {
                tab.protection.lock_with_password(mode, pw);
                let _protected_check = execute_protected_transaction(
                    &mut tab.session.doc,
                    &tab.protection,
                    EditActionKind::CommentAnnotation,
                    &tab.session.author,
                    None,
                    |_| {},
                );
            }
            Ok(Some(CmdResult::success(
                cmd_id,
                "Updated document protection",
            )))
        }
        _ => Ok(None),
    }
}

fn set_markup_mode(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    mode: &str,
    show: bool,
) -> Result<Option<CmdResult>, EngineCommandError> {
    tab.state.ext_view.markup_mode = mode.to_string();
    tab.view.show_markup = show;
    Ok(Some(
        CmdResult::success(cmd_id, "Updated markup display mode")
            .with_kv("markup", CmdVal::Str(mode.to_string())),
    ))
}

fn strip_comment_markers(doc: &mut docx4_model::WordDocument, target_id: Option<&str>) {
    for blk in &mut doc.body.blocks {
        if let Block::Paragraph(p) = blk {
            p.inlines.retain(|n| match n {
                InlineNode::CommentRangeStart { id, .. }
                | InlineNode::CommentRangeEnd { id, .. } => {
                    target_id.map(|t| t != id).unwrap_or(false)
                }
                _ => true,
            });
            p.recompute_summary_mask();
        }
    }
}

fn resolve_tracked_revisions(
    doc: &mut docx4_model::WordDocument,
    accept: bool,
    only_first: bool,
) -> usize {
    let mut resolved = 0usize;
    for blk in &mut doc.body.blocks {
        if let Block::Paragraph(p) = blk {
            let mut next_inlines = Vec::with_capacity(p.inlines.len());
            for node in std::mem::take(&mut p.inlines) {
                if only_first && resolved > 0 {
                    next_inlines.push(node);
                    continue;
                }
                match node {
                    InlineNode::Inserted { runs, .. } => {
                        resolved += 1;
                        if accept {
                            for r in runs {
                                next_inlines.push(InlineNode::Run(r));
                            }
                        }
                    }
                    InlineNode::Deleted { runs, .. } => {
                        resolved += 1;
                        if !accept {
                            for mut r in runs {
                                for it in &mut r.items {
                                    if let RunItem::DeletedText(t) = it {
                                        *it = RunItem::Text(std::mem::take(t));
                                    }
                                }
                                next_inlines.push(InlineNode::Run(r));
                            }
                        }
                    }
                    other => next_inlines.push(other),
                }
            }
            p.inlines = next_inlines;
            p.recompute_summary_mask();
        }
    }
    resolved
}

fn dispatch_mailings(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    args: &BTreeMap<String, CmdVal>,
) -> Result<CmdResult, EngineCommandError> {
    let blk_idx = resolve_block_index(tab, args);
    match cmd_id {
        "mailings.createEnvelope" => {
            tab.push_structural_undo(cmd_id);
            let ret = args
                .get("returnAddress")
                .and_then(CmdVal::as_str)
                .unwrap_or("Sender\nSeoul");
            let del = args
                .get("deliveryAddress")
                .and_then(CmdVal::as_str)
                .unwrap_or("Recipient\nBusan");
            tab.session.doc =
                build_envelope_document(&tab.session.doc, EnvelopePreset::Com10, ret, del);
            Ok(CmdResult::success(cmd_id, "Created envelope document"))
        }
        "mailings.createLabels" => {
            tab.push_structural_undo(cmd_id);
            let sheet = tab
                .state
                .mail_merge
                .recipients
                .clone()
                .unwrap_or_else(default_sample_sheet);
            let tpl = args
                .get("template")
                .and_then(CmdVal::as_str)
                .unwrap_or("\u{00AB}Name\u{00BB}");
            tab.session.doc = build_mailing_labels_document(
                &tab.session.doc,
                LabelSheetPreset::Avery5160,
                tpl,
                &sheet,
            );
            Ok(CmdResult::success(
                cmd_id,
                "Created mailing labels document",
            ))
        }
        "mailings.startLetters" => set_merge_kind(tab, cmd_id, "letters"),
        "mailings.startEmailMessages" => set_merge_kind(tab, cmd_id, "email"),
        "mailings.startDirectory" => set_merge_kind(tab, cmd_id, "directory"),
        "mailings.startNormalWordDoc" => set_merge_kind(tab, cmd_id, "normal"),
        "mailings.loadCsvRecipients" | "mailings.loadTsvRecipients" => {
            let delim = if cmd_id == "mailings.loadTsvRecipients" {
                '\t'
            } else {
                ','
            };
            let raw = args
                .get("data")
                .and_then(CmdVal::as_str)
                .unwrap_or("Name,City\nKim,Seoul");
            let sheet = parse_delimited_sheet(raw.as_bytes(), delim, "Recipients");
            let rows = sheet.rows.len();
            tab.state.mail_merge.recipients = Some(sheet);
            Ok(CmdResult::success(cmd_id, "Loaded recipients")
                .with_kv("rows", CmdVal::Int(rows as i64)))
        }
        "mailings.loadXlsxRecipients" | "mailings.loadOdsRecipients" => {
            if let Some(raw_str) = args.get("bytes").and_then(CmdVal::as_str) {
                let sheets = if cmd_id == "mailings.loadXlsxRecipients" {
                    read_xlsx_sheets(raw_str.as_bytes()).unwrap_or_default()
                } else {
                    read_ods_sheets(raw_str.as_bytes()).unwrap_or_default()
                };
                if let Some(first) = sheets.into_iter().next() {
                    let rows = first.rows.len();
                    tab.state.mail_merge.recipients = Some(first);
                    return Ok(CmdResult::success(cmd_id, "Loaded spreadsheet recipients")
                        .with_kv("rows", CmdVal::Int(rows as i64)));
                }
            }
            let sample = default_sample_sheet();
            let rows = sample.rows.len();
            tab.state.mail_merge.recipients = Some(sample);
            Ok(CmdResult::success(cmd_id, "Loaded default recipients")
                .with_kv("rows", CmdVal::Int(rows as i64)))
        }
        "mailings.filterRecipients" => {
            let col = args
                .get("column")
                .and_then(CmdVal::as_str)
                .unwrap_or("City")
                .to_string();
            let val = args
                .get("value")
                .and_then(CmdVal::as_str)
                .unwrap_or("Seoul")
                .to_string();
            tab.state.mail_merge.filter_column = Some(col.clone());
            tab.state.mail_merge.filter_value = Some(val.clone());
            if let Some(sheet) = &mut tab.state.mail_merge.recipients {
                if let Some(ci) = sheet
                    .headers
                    .iter()
                    .position(|h| h.eq_ignore_ascii_case(&col))
                {
                    sheet
                        .rows
                        .retain(|r| r.get(ci).map(|v| v == &val).unwrap_or(false));
                }
            }
            Ok(CmdResult::success(cmd_id, "Filtered recipients"))
        }
        "mailings.sortRecipients" => {
            let col = args
                .get("column")
                .and_then(CmdVal::as_str)
                .unwrap_or("Name")
                .to_string();
            let asc = args
                .get("ascending")
                .and_then(CmdVal::as_bool)
                .unwrap_or(true);
            tab.state.mail_merge.sort_column = Some(col.clone());
            tab.state.mail_merge.sort_ascending = asc;
            if let Some(sheet) = &mut tab.state.mail_merge.recipients {
                if let Some(ci) = sheet
                    .headers
                    .iter()
                    .position(|h| h.eq_ignore_ascii_case(&col))
                {
                    sheet.rows.sort_by(|a, b| {
                        let sa = a.get(ci).map(String::as_str).unwrap_or("");
                        let sb = b.get(ci).map(String::as_str).unwrap_or("");
                        if asc {
                            sa.cmp(sb)
                        } else {
                            sb.cmp(sa)
                        }
                    });
                }
            }
            Ok(CmdResult::success(cmd_id, "Sorted recipients"))
        }
        "mailings.highlightMergeFields" => {
            tab.state.mail_merge.highlight_fields = !tab.state.mail_merge.highlight_fields;
            Ok(CmdResult::success(cmd_id, "Toggled merge field highlight"))
        }
        "mailings.insertAddressBlock" => {
            insert_merge_token(tab, cmd_id, blk_idx, "{{ MERGEFIELD AddressBlock }}")
        }
        "mailings.insertGreetingLine" => {
            insert_merge_token(tab, cmd_id, blk_idx, "Dear {{ MERGEFIELD Name }},")
        }
        "mailings.insertMergeField" => {
            let name = args.get("field").and_then(CmdVal::as_str).unwrap_or("Name");
            insert_merge_token(
                tab,
                cmd_id,
                blk_idx,
                &format!("{{{{ MERGEFIELD {} }}}}", name),
            )
        }
        "mailings.ruleAsk" => {
            insert_merge_rule(tab, cmd_id, blk_idx, "{{ ASK Prompt \"Enter value\" }}")
        }
        "mailings.ruleFillIn" => insert_merge_rule(tab, cmd_id, blk_idx, "{{ FILLIN \"Value\" }}"),
        "mailings.ruleIfThenElse" => insert_merge_rule(
            tab,
            cmd_id,
            blk_idx,
            "{{ IF City = \"Seoul\" \"HQ\" \"Branch\" }}",
        ),
        "mailings.ruleMergeRec" => insert_merge_rule(tab, cmd_id, blk_idx, "{{ MERGEREC }}"),
        "mailings.ruleNextRecord" => insert_merge_rule(tab, cmd_id, blk_idx, "{{ NEXT }}"),
        "mailings.ruleSkipRecordIf" => {
            insert_merge_rule(tab, cmd_id, blk_idx, "{{ SKIPIF Status = \"Skip\" }}")
        }
        "mailings.executeMerge" => {
            let sheet = tab
                .state
                .mail_merge
                .recipients
                .clone()
                .unwrap_or_else(default_sample_sheet);
            let res = execute_mail_merge(&tab.session.doc, &sheet);
            tab.push_structural_undo(cmd_id);
            tab.session.doc = res.merged_document;
            tab.state.mail_merge.last_merged_count = res.records_emitted;
            Ok(CmdResult::success(cmd_id, "Executed mail merge")
                .with_kv("emitted", CmdVal::Int(res.records_emitted as i64))
                .with_kv("skipped", CmdVal::Int(res.records_skipped as i64)))
        }
        _ => Err(EngineCommandError::UnsupportedCommand(cmd_id.to_string())),
    }
}

fn set_merge_kind(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    kind: &str,
) -> Result<CmdResult, EngineCommandError> {
    tab.state.mail_merge.document_kind = kind.to_string();
    Ok(
        CmdResult::success(cmd_id, "Updated mail merge document type")
            .with_kv("kind", CmdVal::Str(kind.to_string())),
    )
}

fn insert_merge_token(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    blk_idx: usize,
    token: &str,
) -> Result<CmdResult, EngineCommandError> {
    let p_idx = ensure_paragraph_at(&mut tab.session.doc, blk_idx);
    tab.push_structural_undo(cmd_id);
    if let Some(Block::Paragraph(p)) = tab.session.doc.body.blocks.get_mut(p_idx) {
        p.inlines.push(InlineNode::Run(Run {
            attrs: Vec::new(),
            props: RunProps::default(),
            items: vec![RunItem::Text(token.to_string())],
        }));
        p.recompute_summary_mask();
    }
    Ok(CmdResult::success(cmd_id, "Inserted mail merge field"))
}

fn insert_merge_rule(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    blk_idx: usize,
    rule: &str,
) -> Result<CmdResult, EngineCommandError> {
    tab.state.mail_merge.rules_applied.push(rule.to_string());
    insert_merge_token(tab, cmd_id, blk_idx, rule)
}

fn default_sample_sheet() -> TabularSheet {
    TabularSheet {
        name: "Default".to_string(),
        headers: vec!["Name".to_string(), "City".to_string()],
        rows: vec![vec!["Docx4 User".to_string(), "Seoul".to_string()]],
    }
}

fn dispatch_developer(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    args: &BTreeMap<String, CmdVal>,
) -> Result<CmdResult, EngineCommandError> {
    let blk_idx = resolve_block_index(tab, args);
    if let Some(kind) = match cmd_id {
        "developer.insertRichTextSdt" => Some("richText"),
        "developer.insertPlainTextSdt" => Some("plainText"),
        "developer.insertPictureSdt" => Some("picture"),
        "developer.insertBuildingBlockSdt" => Some("buildingBlock"),
        "developer.insertCheckboxSdt" => Some("checkbox"),
        "developer.insertComboBoxSdt" => Some("comboBox"),
        "developer.insertDropDownSdt" => Some("dropDown"),
        "developer.insertDatePickerSdt" => Some("datePicker"),
        "developer.insertRepeatingSectionSdt" => Some("repeatingSection"),
        _ => None,
    } {
        let p_idx = ensure_paragraph_at(&mut tab.session.doc, blk_idx);
        tab.push_structural_undo(cmd_id);
        let id = tab.state.alloc_id();
        let tag = args
            .get("tag")
            .and_then(CmdVal::as_str)
            .unwrap_or(kind)
            .to_string();
        let title = args
            .get("title")
            .and_then(CmdVal::as_str)
            .unwrap_or(kind)
            .to_string();
        let val = args
            .get("value")
            .and_then(CmdVal::as_str)
            .unwrap_or("Click here to enter text")
            .to_string();
        tab.state.content_controls.push(ContentControlEntry {
            id,
            kind: kind.to_string(),
            tag: tag.clone(),
            title: title.clone(),
            block_index: p_idx,
            value: val.clone(),
            checked: false,
            options: vec!["Option 1".to_string(), "Option 2".to_string()],
            xpath_binding: None,
            grouped: false,
        });
        tab.state.active_sdt_id = Some(id);
        if let Some(Block::Paragraph(p)) = tab.session.doc.body.blocks.get_mut(p_idx) {
            p.inlines.push(InlineNode::Opaque(make_sdt_element(
                id, kind, &tag, &title, &val,
            )));
            p.recompute_summary_mask();
        }
        return Ok(CmdResult::success(cmd_id, "Inserted content control")
            .with_kv("sdt_id", CmdVal::Int(id as i64)));
    }

    match cmd_id {
        "developer.sdtProperties" => {
            if let Some(sdt) = tab.state.content_controls.last_mut() {
                if let Some(t) = args.get("title").and_then(CmdVal::as_str) {
                    sdt.title = t.to_string();
                }
                if let Some(tg) = args.get("tag").and_then(CmdVal::as_str) {
                    sdt.tag = tg.to_string();
                }
            }
            Ok(CmdResult::success(
                cmd_id,
                "Updated content control properties",
            ))
        }
        "developer.sdtGroup" => {
            for sdt in &mut tab.state.content_controls {
                sdt.grouped = true;
            }
            Ok(CmdResult::success(cmd_id, "Grouped content controls"))
        }
        "developer.sdtToggleCheckbox" => {
            let mut next_state = false;
            if let Some(sdt) = tab
                .state
                .content_controls
                .iter_mut()
                .rev()
                .find(|s| s.kind == "checkbox")
            {
                sdt.checked = !sdt.checked;
                next_state = sdt.checked;
            }
            Ok(CmdResult::success(cmd_id, "Toggled checkbox SDT")
                .with_kv("checked", CmdVal::Bool(next_state)))
        }
        "developer.legacyTextFormField" | "developer.legacyCheckBoxFormField" => {
            let instr = if cmd_id == "developer.legacyTextFormField" {
                "FORMTEXT"
            } else {
                "FORMCHECKBOX"
            };
            let p_idx = ensure_paragraph_at(&mut tab.session.doc, blk_idx);
            tab.push_structural_undo(cmd_id);
            if let Some(Block::Paragraph(p)) = tab.session.doc.body.blocks.get_mut(p_idx) {
                p.inlines
                    .push(InlineNode::Opaque(make_simple_field_element(instr, "")));
                p.recompute_summary_mask();
            }
            Ok(CmdResult::success(cmd_id, "Inserted legacy form field"))
        }
        "developer.xmlMappingBindXPath" => {
            let xpath = args
                .get("xpath")
                .and_then(CmdVal::as_str)
                .unwrap_or("/root/item[1]");
            if let Some(sdt) = tab.state.content_controls.last_mut() {
                sdt.xpath_binding = Some(xpath.to_string());
            }
            Ok(CmdResult::success(cmd_id, "Bound XML XPath mapping")
                .with_kv("xpath", CmdVal::Str(xpath.to_string())))
        }
        "developer.designModeToggle" => {
            tab.state.ext_view.design_mode = !tab.state.ext_view.design_mode;
            Ok(CmdResult::success(cmd_id, "Toggled developer design mode")
                .with_kv("design_mode", CmdVal::Bool(tab.state.ext_view.design_mode)))
        }
        _ => Err(EngineCommandError::UnsupportedCommand(cmd_id.to_string())),
    }
}

fn dispatch_proof(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    args: &BTreeMap<String, CmdVal>,
) -> Result<CmdResult, EngineCommandError> {
    let blk_idx = resolve_block_index(tab, args);
    match cmd_id {
        "proof.checkDocument" => {
            let locale = args
                .get("locale")
                .and_then(CmdVal::as_str)
                .unwrap_or("en_US");
            let txt = tab.plain_text();
            let diags = tab.proof.check_paragraph(&txt, locale);
            Ok(CmdResult::success(cmd_id, "Proofed document")
                .with_kv("issues", CmdVal::Int(diags.len() as i64)))
        }
        "proof.hyphenateParagraph" => {
            let p_idx = ensure_paragraph_at(&mut tab.session.doc, blk_idx);
            let txt = match tab.session.doc.body.blocks.get(p_idx) {
                Some(Block::Paragraph(p)) => paragraph_plain_text(p),
                _ => String::new(),
            };
            let mut breaks = 0usize;
            for word in txt.split_whitespace() {
                breaks += tab.proof.hyphenate_word(word).len();
            }
            Ok(CmdResult::success(cmd_id, "Computed hyphenation points")
                .with_kv("points", CmdVal::Int(breaks as i64)))
        }
        "proof.addCustomDictionaryWord" => {
            let word = args.get("word").and_then(CmdVal::as_str).unwrap_or("docx4");
            tab.state.custom_dictionary.insert(word.to_string());
            Ok(
                CmdResult::success(cmd_id, "Added word to custom dictionary").with_kv(
                    "dictionary_size",
                    CmdVal::Int(tab.state.custom_dictionary.len() as i64),
                ),
            )
        }
        _ => Err(EngineCommandError::UnsupportedCommand(cmd_id.to_string())),
    }
}

fn lookup_synonyms(word: &str) -> Vec<String> {
    match word.to_ascii_lowercase().as_str() {
        "fast" => vec!["quick", "rapid", "swift"],
        "big" => vec!["large", "substantial", "extensive"],
        "good" => vec!["strong", "effective", "solid"],
        "document" => vec!["report", "manuscript", "record"],
        _ => vec!["related", "equivalent"],
    }
    .into_iter()
    .map(str::to_string)
    .collect()
}

/// Audits document accessibility using the WCAG 2.1 / PDF/UA engine.
pub fn audit_accessibility(tab: &ManagedDocumentTab) -> Vec<String> {
    run_accessibility_audit(tab)
        .issues
        .into_iter()
        .map(|i| i.message)
        .collect()
}
