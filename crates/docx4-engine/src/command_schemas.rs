// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::command_registry::COMMAND_SPECS_688;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionPrecondition {
    Any,
    RequiresParagraph,
    RequiresTableContext,
    RequiresRangeSelection,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommandUiDescriptor {
    pub id: &'static str,
    pub prefix: &'static str,
    pub ribbon_tab: &'static str,
    pub precondition: SelectionPrecondition,
    pub default_shortcut: Option<&'static str>,
}

pub fn default_shortcut_for_command(id: &str) -> Option<&'static str> {
    match id {
        "format.bold" => Some("Ctrl+B"),
        "format.italic" => Some("Ctrl+I"),
        "format.underline" => Some("Ctrl+U"),
        "edit.undo" => Some("Ctrl+Z"),
        "edit.redo" => Some("Ctrl+Y"),
        "edit.copy" => Some("Ctrl+C"),
        "edit.cut" => Some("Ctrl+X"),
        "edit.paste" => Some("Ctrl+V"),
        "edit.selectAll" => Some("Ctrl+A"),
        "edit.find" => Some("Ctrl+F"),
        "edit.replace" => Some("Ctrl+H"),
        "file.save" => Some("Ctrl+S"),
        "file.new" => Some("Ctrl+N"),
        "file.open" => Some("Ctrl+O"),
        "file.print" => Some("Ctrl+P"),
        "para.alignLeft" => Some("Ctrl+L"),
        "para.alignCenter" => Some("Ctrl+E"),
        "para.alignRight" => Some("Ctrl+R"),
        "para.alignJustify" => Some("Ctrl+J"),
        _ => None,
    }
}

pub fn lookup_command_ui_descriptor(id: &str) -> Option<CommandUiDescriptor> {
    COMMAND_SPECS_688.iter().find(|s| s.id == id).map(|s| {
        let precondition = if s.prefix == "table" && s.id != "table.insert" {
            SelectionPrecondition::RequiresTableContext
        } else if s.prefix == "para" {
            SelectionPrecondition::RequiresParagraph
        } else {
            SelectionPrecondition::Any
        };
        CommandUiDescriptor {
            id: s.id,
            prefix: s.prefix,
            ribbon_tab: s.ribbon_tab,
            precondition,
            default_shortcut: default_shortcut_for_command(s.id),
        }
    })
}

pub fn lookup_command_by_shortcut(chord: &str) -> Option<&'static str> {
    for spec in &COMMAND_SPECS_688 {
        if default_shortcut_for_command(spec.id) == Some(chord) {
            return Some(spec.id);
        }
    }
    None
}
