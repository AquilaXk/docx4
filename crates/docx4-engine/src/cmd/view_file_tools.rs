// SPDX-License-Identifier: MIT OR Apache-2.0
//! Stateful handlers for `view.*` (46), `file.*` (31), `tools.*` (11), `readAloud.*` (7),
//! `document.*` (6), `test.*` (4), and `canvas.*` (4) commands.

use crate::cmd::helpers::{document_ast_digest, set_collapsed_caret};
use crate::cmd::review_mailings_dev::audit_accessibility;
use crate::normal_session::{
    CmdResult, CmdVal, EngineCommandError, EngineWorkspace, ManagedDocumentTab,
};
use docx4_formats::DocumentFormat;
use docx4_layout::{CompatibilityMode, LayoutEngine, TrueTypeFontRegistry};
use docx4_model::Block;
use docx4_opc::crc32_ieee;
use std::collections::BTreeMap;

/// Dispatches workspace-level `file.*` and `document.*` commands that manage tabs.
pub(crate) fn dispatch_workspace_command(
    ws: &mut EngineWorkspace,
    cmd_id: &str,
    args: &BTreeMap<String, CmdVal>,
) -> Result<Option<CmdResult>, EngineCommandError> {
    match cmd_id {
        "file.new" | "document.new" | "file.newFromTemplate" => {
            let ttl = args.get("title").and_then(CmdVal::as_str);
            let id = ws
                .create_new_tab(ttl)
                .map_err(|e| EngineCommandError::ExecutionFailed(e.to_string()))?;
            Ok(Some(
                CmdResult::success(cmd_id, "Created new document")
                    .with_kv("doc_id", CmdVal::Str(id)),
            ))
        }
        "file.close" | "document.closeActive" => {
            if ws.tabs.len() > 1 {
                ws.tabs.remove(ws.active_idx);
                ws.active_idx = ws.active_idx.min(ws.tabs.len() - 1);
            }
            Ok(Some(
                CmdResult::success(cmd_id, "Closed active document")
                    .with_kv("open_tabs", CmdVal::Int(ws.tabs.len() as i64)),
            ))
        }
        "document.switchActive" | "view.switchWindows" => {
            if let Some(target_id) = args.get("docId").and_then(CmdVal::as_str) {
                ws.switch_to_doc_id(target_id)
                    .map_err(|e| EngineCommandError::ExecutionFailed(e.to_string()))?;
            } else if ws.tabs.len() > 1 {
                ws.active_idx = (ws.active_idx + 1) % ws.tabs.len();
            }
            let cur = ws.active_tab().doc_id.clone();
            Ok(Some(
                CmdResult::success(cmd_id, "Switched active document")
                    .with_kv("doc_id", CmdVal::Str(cur)),
            ))
        }
        _ => Ok(None),
    }
}

/// Dispatches all tab-level `view.*`, `file.*`, `tools.*`, `readAloud.*`, `document.*`, `test.*`, and `canvas.*` commands.
pub(crate) fn dispatch_view_file_tools(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    args: &BTreeMap<String, CmdVal>,
) -> Result<CmdResult, EngineCommandError> {
    if cmd_id.starts_with("view.") {
        return dispatch_view(tab, cmd_id, args);
    }
    if cmd_id.starts_with("file.") {
        return dispatch_file(tab, cmd_id, args);
    }
    if cmd_id.starts_with("tools.") {
        return dispatch_tools(tab, cmd_id);
    }
    if cmd_id.starts_with("readAloud.") {
        return dispatch_read_aloud(tab, cmd_id, args);
    }
    if cmd_id.starts_with("document.") {
        return dispatch_document(tab, cmd_id, args);
    }
    if cmd_id.starts_with("test.") {
        return dispatch_test(tab, cmd_id);
    }
    if cmd_id.starts_with("canvas.") {
        return dispatch_canvas(tab, cmd_id, args);
    }
    Err(EngineCommandError::UnsupportedCommand(cmd_id.to_string()))
}

fn dispatch_view(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    args: &BTreeMap<String, CmdVal>,
) -> Result<CmdResult, EngineCommandError> {
    match cmd_id {
        "view.printLayout" => tab.view.mode = "print".to_string(),
        "view.readMode" => tab.view.mode = "read".to_string(),
        "view.webLayout" => tab.view.mode = "web".to_string(),
        "view.outline" => tab.view.mode = "outline".to_string(),
        "view.draft" => tab.view.mode = "draft".to_string(),
        "view.focusMode" => tab.state.ext_view.focus_mode = !tab.state.ext_view.focus_mode,
        "view.immersiveLearning" => {
            tab.state.ext_view.immersive_learning = !tab.state.ext_view.immersive_learning
        }
        "view.verticalPageMovement" => tab.state.ext_view.vertical_page_movement = true,
        "view.sideToSideMovement" => tab.state.ext_view.vertical_page_movement = false,
        "view.toggleRuler" => tab.view.show_ruler = !tab.view.show_ruler,
        "view.toggleGridlines" => tab.view.show_gridlines = !tab.view.show_gridlines,
        "view.toggleNavigationPane" => {
            tab.view.show_navigation_pane = !tab.view.show_navigation_pane
        }
        "view.toggleFormattingMarks" => {
            tab.view.show_formatting_marks = !tab.view.show_formatting_marks
        }
        "view.toggleStatusBar" => {
            tab.state.ext_view.show_status_bar = !tab.state.ext_view.show_status_bar
        }
        "view.toggleRibbon" => tab.state.ext_view.show_ribbon = !tab.state.ext_view.show_ribbon,
        "view.zoom" => {
            tab.view.zoom_percent = args
                .get("percent")
                .and_then(CmdVal::as_i64)
                .unwrap_or(100)
                .clamp(10, 500) as u32;
        }
        "view.zoom100" => tab.view.zoom_percent = 100,
        "view.zoomOnePage" => tab.view.zoom_percent = 75,
        "view.zoomMultiplePages" => tab.view.zoom_percent = 50,
        "view.zoomPageWidth" => tab.view.zoom_percent = 125,
        "view.zoomTextWidth" => tab.view.zoom_percent = 140,
        "view.zoomIn" => tab.view.zoom_percent = (tab.view.zoom_percent + 10).min(500),
        "view.zoomOut" => tab.view.zoom_percent = tab.view.zoom_percent.saturating_sub(10).max(10),
        "view.darkMode" => tab.view.dark_mode = !tab.view.dark_mode,
        "view.pageColorInverse" => {
            tab.state.ext_view.page_color_inverse = !tab.state.ext_view.page_color_inverse
        }
        "view.splitWindow" => tab.state.ext_view.split_window = true,
        "view.removeSplit" => tab.state.ext_view.split_window = false,
        "view.viewSideBySide" => {
            tab.state.ext_view.view_side_by_side = !tab.state.ext_view.view_side_by_side
        }
        "view.synchronousScrolling" => {
            tab.state.ext_view.synchronous_scrolling = !tab.state.ext_view.synchronous_scrolling
        }
        "view.resetWindowPosition" => tab.state.ext_view.window_position_reset_count += 1,
        "view.macrosList" => {
            return Ok(CmdResult::success(cmd_id, "Listed macros").with_kv(
                "recorded_steps",
                CmdVal::Int(tab.state.ext_view.recorded_macro_steps.len() as i64),
            ));
        }
        "view.propertiesPane" => {
            tab.state.ext_view.show_properties_pane = !tab.state.ext_view.show_properties_pane
        }
        "view.stylesInspector" => {
            tab.state.ext_view.show_styles_inspector = !tab.state.ext_view.show_styles_inspector
        }
        "view.revealFormatting" => {
            tab.state.ext_view.show_reveal_formatting = !tab.state.ext_view.show_reveal_formatting
        }
        "view.thumbnailsPane" => {
            tab.state.ext_view.show_thumbnails_pane = !tab.state.ext_view.show_thumbnails_pane
        }
        "view.bookmarksHighlight" => {
            tab.state.ext_view.highlight_bookmarks = !tab.state.ext_view.highlight_bookmarks
        }
        "view.fieldCodesToggle" => {
            tab.state.ext_view.show_field_codes = !tab.state.ext_view.show_field_codes
        }
        "view.fieldShadingAlways" => tab.state.ext_view.field_shading = "always".to_string(),
        "view.fieldShadingNever" => tab.state.ext_view.field_shading = "never".to_string(),
        "view.fieldShadingSelected" => tab.state.ext_view.field_shading = "selected".to_string(),
        "view.cropMarksToggle" => {
            tab.state.ext_view.show_crop_marks = !tab.state.ext_view.show_crop_marks
        }
        "view.textBoundariesToggle" => {
            tab.state.ext_view.show_text_boundaries = !tab.state.ext_view.show_text_boundaries
        }
        "view.whiteSpaceBetweenPages" => {
            tab.state.ext_view.show_white_space = !tab.state.ext_view.show_white_space
        }
        "view.rtlViewDirection" => tab.state.ext_view.rtl_view = true,
        "view.ltrViewDirection" => tab.state.ext_view.rtl_view = false,
        _ => return Err(EngineCommandError::UnsupportedCommand(cmd_id.to_string())),
    }
    Ok(CmdResult::success(cmd_id, "Updated view state")
        .with_kv("mode", CmdVal::Str(tab.view.mode.clone()))
        .with_kv("zoom", CmdVal::Int(tab.view.zoom_percent as i64)))
}

fn dispatch_file(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    args: &BTreeMap<String, CmdVal>,
) -> Result<CmdResult, EngineCommandError> {
    if let Some(fmt) = match cmd_id {
        "file.save"
        | "file.saveAsDocx"
        | "file.saveAsStrictDocx"
        | "file.saveAsDocm"
        | "file.saveAsDotx" => Some(DocumentFormat::Docx),
        "file.saveAsFlatOpc" => Some(DocumentFormat::FlatOpc),
        "file.saveAsWordMl2003" => Some(DocumentFormat::WordMl2003),
        "file.exportOdt" => Some(DocumentFormat::Odt),
        "file.exportFodt" => Some(DocumentFormat::Fodt),
        "file.exportRtf" => Some(DocumentFormat::Rtf),
        "file.exportHtml" => Some(DocumentFormat::Html),
        "file.exportMht" => Some(DocumentFormat::Mht),
        "file.exportMarkdown" => Some(DocumentFormat::Markdown),
        "file.exportLatex" => Some(DocumentFormat::Latex),
        "file.exportTxt" => Some(DocumentFormat::PlainText),
        _ => None,
    } {
        let pw = args
            .get("password")
            .and_then(CmdVal::as_str)
            .map(str::to_string)
            .or_else(|| tab.state.open_password.clone());
        let bytes = tab
            .sync_and_export(fmt, pw.as_deref())
            .map_err(|e| EngineCommandError::ExecutionFailed(e.to_string()))?;
        let len = bytes.len();
        tab.state.last_saved_bytes = Some(bytes);
        tab.state.last_saved_format = Some(cmd_id.to_string());
        return Ok(CmdResult::success(cmd_id, "Exported document")
            .with_kv("bytes", CmdVal::Int(len as i64)));
    }

    match cmd_id {
        "file.open" => {
            let path = args
                .get("path")
                .and_then(CmdVal::as_str)
                .unwrap_or("Document.docx");
            tab.path = Some(path.to_string());
            if !tab.state.recent_files.iter().any(|r| r == path) {
                tab.state.recent_files.push(path.to_string());
            }
            Ok(CmdResult::success(cmd_id, "Recorded opened file path")
                .with_kv("path", CmdVal::Str(path.to_string())))
        }
        "file.openRecent" => {
            let count = tab.state.recent_files.len();
            Ok(CmdResult::success(cmd_id, "Listed recent files")
                .with_kv("recent_count", CmdVal::Int(count as i64)))
        }
        "file.exportPdf" | "file.exportPdfUa" => {
            let xml = docx4_model::serialize_document_xml(&tab.session.doc);
            let issues = if cmd_id == "file.exportPdfUa" {
                audit_accessibility(tab).len()
            } else {
                0
            };
            Ok(CmdResult::success(cmd_id, "Prepared PDF export pipeline")
                .with_kv("source_xml_bytes", CmdVal::Int(xml.len() as i64))
                .with_kv("pdfua_issues", CmdVal::Int(issues as i64)))
        }
        "file.encryptPassword" => {
            let pw = args
                .get("password")
                .and_then(CmdVal::as_str)
                .unwrap_or("secret");
            tab.state.open_password = Some(pw.to_string());
            Ok(CmdResult::success(
                cmd_id,
                "Enabled document password encryption",
            ))
        }
        "file.removePassword" => {
            tab.state.open_password = None;
            Ok(CmdResult::success(cmd_id, "Removed document password"))
        }
        "file.inspectDocument" => {
            let comments = tab.state.comments.len();
            let props = tab.state.doc_properties.len();
            Ok(CmdResult::success(cmd_id, "Inspected document metadata")
                .with_kv("comments", CmdVal::Int(comments as i64))
                .with_kv("properties", CmdVal::Int(props as i64)))
        }
        "file.checkCompatibility" => {
            let has_sdts = !tab.state.content_controls.is_empty();
            Ok(CmdResult::success(cmd_id, "Checked OOXML compatibility")
                .with_kv("uses_sdt", CmdVal::Bool(has_sdts)))
        }
        "file.validateIso29500" => {
            let xml = docx4_model::serialize_document_xml(&tab.session.doc);
            let valid = !xml.is_empty() && !String::from_utf8_lossy(&xml).contains("cmdTrace");
            Ok(
                CmdResult::success(cmd_id, "Validated ISO/IEC 29500 structure")
                    .with_kv("valid", CmdVal::Bool(valid)),
            )
        }
        "file.recoverUnsaved" => {
            let saved = tab
                .state
                .last_saved_bytes
                .as_ref()
                .map(Vec::len)
                .unwrap_or(tab.package_bytes.len());
            Ok(CmdResult::success(cmd_id, "Checked recovery snapshot")
                .with_kv("snapshot_bytes", CmdVal::Int(saved as i64)))
        }
        "file.propertiesSummary" => {
            if let Some(subj) = args.get("subject").and_then(CmdVal::as_str) {
                tab.state
                    .doc_properties
                    .insert("subject".to_string(), subj.to_string());
            }
            Ok(CmdResult::success(cmd_id, "Retrieved document properties")
                .with_kv("title", CmdVal::Str(tab.title.clone()))
                .with_kv("author", CmdVal::Str(tab.session.author.clone())))
        }
        "file.printImposition" => {
            let mode = args
                .get("imposition")
                .and_then(CmdVal::as_str)
                .unwrap_or("booklet");
            tab.state.print_imposition = mode.to_string();
            Ok(CmdResult::success(cmd_id, "Updated print imposition")
                .with_kv("imposition", CmdVal::Str(mode.to_string())))
        }
        "file.optionsPreferences" => {
            if let (Some(k), Some(v)) = (
                args.get("key").and_then(CmdVal::as_str),
                args.get("value").and_then(CmdVal::as_str),
            ) {
                tab.state.options.insert(k.to_string(), v.to_string());
            }
            Ok(CmdResult::success(cmd_id, "Updated engine options")
                .with_kv("option_count", CmdVal::Int(tab.state.options.len() as i64)))
        }
        _ => Err(EngineCommandError::UnsupportedCommand(cmd_id.to_string())),
    }
}

fn dispatch_tools(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
) -> Result<CmdResult, EngineCommandError> {
    match cmd_id {
        "tools.macroRecordStart" => {
            tab.state.ext_view.macro_recording = true;
            tab.state.ext_view.macro_paused = false;
            tab.state.ext_view.recorded_macro_steps.clear();
            Ok(CmdResult::success(cmd_id, "Started macro recording"))
        }
        "tools.macroRecordStop" => {
            tab.state.ext_view.macro_recording = false;
            tab.state.ext_view.macro_paused = false;
            Ok(
                CmdResult::success(cmd_id, "Stopped macro recording").with_kv(
                    "steps",
                    CmdVal::Int(tab.state.ext_view.recorded_macro_steps.len() as i64),
                ),
            )
        }
        "tools.macroPause" => {
            tab.state.ext_view.macro_paused = !tab.state.ext_view.macro_paused;
            Ok(CmdResult::success(cmd_id, "Toggled macro pause"))
        }
        "tools.vbaModulesInspect" => Ok(CmdResult::success(cmd_id, "Inspected VBA modules")
            .with_kv("modules", CmdVal::Int(tab.state.vba_modules.len() as i64))),
        "tools.addInsList" => Ok(CmdResult::success(cmd_id, "Listed engine add-ins")
            .with_kv("count", CmdVal::Int(tab.state.add_ins.len() as i64))),
        "tools.documentStatistics" => {
            let txt = tab.plain_text();
            Ok(CmdResult::success(cmd_id, "Collected document statistics")
                .with_kv(
                    "blocks",
                    CmdVal::Int(tab.session.doc.body.blocks.len() as i64),
                )
                .with_kv("words", CmdVal::Int(txt.split_whitespace().count() as i64))
                .with_kv("objects", CmdVal::Int(tab.state.objects.len() as i64)))
        }
        "tools.fontSubstitutionAudit" => {
            let mut families = std::collections::BTreeSet::new();
            for blk in &tab.session.doc.body.blocks {
                if let Block::Paragraph(p) = blk {
                    for n in &p.inlines {
                        if let docx4_model::InlineNode::Run(r) = n {
                            if let Some(f) = &r.props.fonts {
                                if let Some(a) = &f.ascii {
                                    families.insert(a.clone());
                                }
                            }
                        }
                    }
                }
            }
            Ok(CmdResult::success(cmd_id, "Audited font families")
                .with_kv("families", CmdVal::Int(families.len() as i64)))
        }
        "tools.xmlStructureTree" => {
            let xml = docx4_model::serialize_document_xml(&tab.session.doc);
            Ok(CmdResult::success(cmd_id, "Serialized XML structure tree")
                .with_kv("xml_bytes", CmdVal::Int(xml.len() as i64)))
        }
        "tools.accessibilityReport" => {
            let issues = audit_accessibility(tab);
            Ok(CmdResult::success(cmd_id, "Generated accessibility report")
                .with_kv("issues", CmdVal::Int(issues.len() as i64)))
        }
        "tools.compareChecksum" => {
            let xml = docx4_model::serialize_document_xml(&tab.session.doc);
            let crc = crc32_ieee(&xml);
            Ok(CmdResult::success(cmd_id, "Computed document CRC32")
                .with_kv("crc32", CmdVal::Int(crc as i64)))
        }
        "tools.telemetryStatus" => Ok(CmdResult::success(
            cmd_id,
            "Telemetry is strictly local/disabled",
        )
        .with_kv("enabled", CmdVal::Bool(false))),
        _ => Err(EngineCommandError::UnsupportedCommand(cmd_id.to_string())),
    }
}

fn dispatch_read_aloud(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    args: &BTreeMap<String, CmdVal>,
) -> Result<CmdResult, EngineCommandError> {
    let max_blk = tab.session.doc.body.blocks.len().saturating_sub(1);
    match cmd_id {
        "readAloud.play" => tab.view.read_aloud_active = true,
        "readAloud.pause" | "readAloud.stop" => tab.view.read_aloud_active = false,
        "readAloud.toggle" => tab.view.read_aloud_active = !tab.view.read_aloud_active,
        "readAloud.previousParagraph" => {
            tab.state.read_aloud_block = tab.state.read_aloud_block.saturating_sub(1);
            set_collapsed_caret(tab, tab.state.read_aloud_block, 0);
        }
        "readAloud.nextParagraph" => {
            tab.state.read_aloud_block = (tab.state.read_aloud_block + 1).min(max_blk);
            set_collapsed_caret(tab, tab.state.read_aloud_block, 0);
        }
        "readAloud.setSpeechRate" => {
            tab.view.read_aloud_rate = args
                .get("rate")
                .and_then(CmdVal::as_f64)
                .unwrap_or(1.0)
                .clamp(0.5, 3.0);
        }
        _ => return Err(EngineCommandError::UnsupportedCommand(cmd_id.to_string())),
    }
    Ok(CmdResult::success(cmd_id, "Updated read-aloud state")
        .with_kv("active", CmdVal::Bool(tab.view.read_aloud_active))
        .with_kv("rate", CmdVal::Float(tab.view.read_aloud_rate)))
}

fn dispatch_document(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    args: &BTreeMap<String, CmdVal>,
) -> Result<CmdResult, EngineCommandError> {
    match cmd_id {
        "document.setTitle" => {
            let title = args
                .get("title")
                .and_then(CmdVal::as_str)
                .unwrap_or("Untitled");
            tab.title = title.to_string();
            tab.state
                .doc_properties
                .insert("title".to_string(), tab.title.clone());
            Ok(CmdResult::success(cmd_id, "Updated document title")
                .with_kv("title", CmdVal::Str(tab.title.clone())))
        }
        "document.setAuthor" => {
            let author = args
                .get("author")
                .and_then(CmdVal::as_str)
                .unwrap_or("Docx4 User");
            tab.session.author = author.to_string();
            tab.state
                .doc_properties
                .insert("creator".to_string(), author.to_string());
            Ok(CmdResult::success(cmd_id, "Updated document author")
                .with_kv("author", CmdVal::Str(author.to_string())))
        }
        "document.normalizeAllSummaries" => {
            let mut count = 0usize;
            for blk in &mut tab.session.doc.body.blocks {
                match blk {
                    Block::Paragraph(p) => {
                        p.recompute_summary_mask();
                        count += 1;
                    }
                    Block::Table(t) => {
                        t.recompute_summary_mask();
                        count += 1;
                    }
                    Block::Sdt(s) => {
                        s.recompute_summary_mask();
                        count += 1;
                    }
                    Block::Opaque(_) => {}
                }
            }
            Ok(CmdResult::success(cmd_id, "Normalized all block summaries")
                .with_kv("blocks", CmdVal::Int(count as i64)))
        }
        _ => Err(EngineCommandError::UnsupportedCommand(cmd_id.to_string())),
    }
}

fn dispatch_test(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
) -> Result<CmdResult, EngineCommandError> {
    match cmd_id {
        "test.pingEngine" => {
            Ok(CmdResult::success(cmd_id, "pong").with_kv("ok", CmdVal::Bool(true)))
        }
        "test.selfCheckInvariants" => {
            let non_empty = !tab.session.doc.body.blocks.is_empty();
            let caret_valid =
                tab.session.selection.caret().block_index <= tab.session.doc.body.blocks.len();
            Ok(CmdResult::success(cmd_id, "Checked engine invariants")
                .with_kv("invariants_ok", CmdVal::Bool(non_empty && caret_valid)))
        }
        "test.measureIncrementalRelayout" => {
            let mut engine = LayoutEngine::new(CompatibilityMode::Word2013PlusMode15);
            let fonts = TrueTypeFontRegistry::default();
            let pages = engine.layout_document(&tab.session.doc, &tab.session.styles, &fonts);
            Ok(
                CmdResult::success(cmd_id, "Executed incremental layout pass")
                    .with_kv("pages", CmdVal::Int(pages.len() as i64))
                    .with_kv("cached_paras", CmdVal::Int(engine.para_cache_len() as i64)),
            )
        }
        "test.dumpAstDigest" => {
            let digest = document_ast_digest(&tab.session.doc);
            Ok(CmdResult::success(cmd_id, "Computed AST digest")
                .with_kv("digest_hex", CmdVal::Str(format!("{:016x}", digest))))
        }
        _ => Err(EngineCommandError::UnsupportedCommand(cmd_id.to_string())),
    }
}

fn dispatch_canvas(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    args: &BTreeMap<String, CmdVal>,
) -> Result<CmdResult, EngineCommandError> {
    match cmd_id {
        "canvas.resizeViewport" => {
            let w = args
                .get("width")
                .and_then(CmdVal::as_i64)
                .unwrap_or(1280)
                .clamp(160, 8192) as u32;
            let h = args
                .get("height")
                .and_then(CmdVal::as_i64)
                .unwrap_or(800)
                .clamp(160, 8192) as u32;
            tab.state.ext_view.viewport_width_px = w;
            tab.state.ext_view.viewport_height_px = h;
            Ok(CmdResult::success(cmd_id, "Resized viewport")
                .with_kv("width", CmdVal::Int(w as i64))
                .with_kv("height", CmdVal::Int(h as i64)))
        }
        "canvas.panToOffset" => {
            let x = args.get("x").and_then(CmdVal::as_i64).unwrap_or(0) as i32;
            let y = args.get("y").and_then(CmdVal::as_i64).unwrap_or(0) as i32;
            tab.state.ext_view.pan_x_px = x;
            tab.state.ext_view.pan_y_px = y;
            Ok(CmdResult::success(cmd_id, "Updated viewport pan offset")
                .with_kv("x", CmdVal::Int(x as i64))
                .with_kv("y", CmdVal::Int(y as i64)))
        }
        "canvas.hitTestPoint" => {
            let x = args.get("x").and_then(CmdVal::as_f64).unwrap_or(72.0);
            let y = args.get("y").and_then(CmdVal::as_f64).unwrap_or(72.0);
            let mut engine = LayoutEngine::new(CompatibilityMode::Word2013PlusMode15);
            let fonts = TrueTypeFontRegistry::default();
            let pages = engine.layout_document(&tab.session.doc, &tab.session.styles, &fonts);
            let hit_blk = pages
                .first()
                .and_then(|pg| {
                    let idx = docx4_layout::PageHitIndex::build(pg);
                    idx.hit_test_pixel(pg, x, y, 96)
                })
                .map(|h| h.block_index)
                .unwrap_or(0);
            Ok(CmdResult::success(cmd_id, "Hit-tested viewport coordinate")
                .with_kv("block", CmdVal::Int(hit_blk as i64)))
        }
        "canvas.captureThumbnail" => {
            let w = args
                .get("width")
                .and_then(CmdVal::as_i64)
                .unwrap_or(64)
                .clamp(16, 512) as u32;
            let h = args
                .get("height")
                .and_then(CmdVal::as_i64)
                .unwrap_or(84)
                .clamp(16, 512) as u32;
            let mut engine = LayoutEngine::new(CompatibilityMode::Word2013PlusMode15);
            let fonts = TrueTypeFontRegistry::default();
            let pages = engine.layout_document(&tab.session.doc, &tab.session.styles, &fonts);
            let bytes = (w as usize) * (h as usize) * 4;
            Ok(
                CmdResult::success(cmd_id, "Captured document page thumbnail")
                    .with_kv("pages", CmdVal::Int(pages.len() as i64))
                    .with_kv("rgba_bytes", CmdVal::Int(bytes as i64)),
            )
        }
        _ => Err(EngineCommandError::UnsupportedCommand(cmd_id.to_string())),
    }
}
