// SPDX-License-Identifier: MIT OR Apache-2.0
//! Modular stateful command dispatchers covering all 688 commands in `COMMAND_SPECS_688`.

pub mod format_font_styles;
pub mod graphics_draw;
pub mod helpers;
pub mod insert_ops;
pub mod layout_design_outline;
pub mod para;
pub mod references_eq_fields;
pub mod review_mailings_dev;
pub mod table;
pub mod text_edit_nav;
pub mod view_file_tools;

use crate::command_registry::lookup_command_spec;
use crate::normal_session::{
    CmdResult, CmdVal, EngineCommandError, EngineWorkspace, ManagedDocumentTab,
};
use std::collections::BTreeMap;

/// Returns `true` when `cmd_id` is backed by a genuine stateful runtime handler.
pub fn is_command_implemented_at_runtime(cmd_id: &str) -> bool {
    let Some(spec) = lookup_command_spec(cmd_id) else {
        return false;
    };
    matches!(
        spec.prefix,
        "para"
            | "table"
            | "view"
            | "insert"
            | "format"
            | "review"
            | "edit"
            | "file"
            | "outline"
            | "references"
            | "text"
            | "mailings"
            | "equation"
            | "layout"
            | "styles"
            | "caret"
            | "developer"
            | "draw"
            | "select"
            | "arrange"
            | "picture"
            | "design"
            | "shape"
            | "tools"
            | "smartArt"
            | "fields"
            | "readAloud"
            | "document"
            | "chart"
            | "font"
            | "test"
            | "canvas"
            | "wordArt"
            | "list"
            | "proof"
            | "hf"
            | "object"
            | "defaults"
            | "link"
    )
}

/// Dispatches workspace-level tab management commands before tab-level routing.
pub(crate) fn dispatch_workspace_level(
    ws: &mut EngineWorkspace,
    cmd_id: &str,
    args: &BTreeMap<String, CmdVal>,
) -> Result<Option<CmdResult>, EngineCommandError> {
    view_file_tools::dispatch_workspace_command(ws, cmd_id, args)
}

/// Dispatches any tab-level command by its registered prefix into the appropriate subsystem.
pub(crate) fn dispatch_tab_level(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    prefix: &str,
    args: &BTreeMap<String, CmdVal>,
) -> Result<CmdResult, EngineCommandError> {
    if tab.state.ext_view.macro_recording
        && !tab.state.ext_view.macro_paused
        && !matches!(
            cmd_id,
            "tools.macroRecordStart" | "tools.macroRecordStop" | "tools.macroPause"
        )
    {
        tab.state
            .ext_view
            .recorded_macro_steps
            .push(cmd_id.to_string());
    }
    let res = match prefix {
        "para" => para::dispatch_para(tab, cmd_id, args),
        "format" | "font" | "styles" => {
            format_font_styles::dispatch_format_font_styles(tab, cmd_id, args)
        }
        "table" => table::dispatch_table(tab, cmd_id, args),
        "text" | "edit" | "caret" | "select" => {
            text_edit_nav::dispatch_text_edit_nav(tab, cmd_id, args)
        }
        "insert" | "object" | "link" => insert_ops::dispatch_insert_object_link(tab, cmd_id, args),
        "picture" | "shape" | "arrange" | "smartArt" | "chart" | "wordArt" | "draw" => {
            graphics_draw::dispatch_graphics_draw(tab, cmd_id, args)
        }
        "layout" | "design" | "outline" | "list" | "hf" | "defaults" => {
            layout_design_outline::dispatch_layout_design_outline(tab, cmd_id, args)
        }
        "references" | "equation" | "fields" => {
            references_eq_fields::dispatch_references_eq_fields(tab, cmd_id, args)
        }
        "review" | "mailings" | "developer" | "proof" => {
            review_mailings_dev::dispatch_review_mailings_dev(tab, cmd_id, args)
        }
        "view" | "file" | "tools" | "readAloud" | "document" | "test" | "canvas" => {
            view_file_tools::dispatch_view_file_tools(tab, cmd_id, args)
        }
        _ => Err(EngineCommandError::UnsupportedCommand(cmd_id.to_string())),
    };
    if res.is_ok() && cmd_id != "edit.repeatLast" {
        tab.state.last_command_id = Some(cmd_id.to_string());
        if let Some(txt) = args.get("text").and_then(CmdVal::as_str) {
            tab.state.last_command_text = Some(txt.to_string());
        }
    }
    res
}
