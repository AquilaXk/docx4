// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::command_registry::COMMAND_SPECS_688;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommandAuditContract {
    pub id: &'static str,
    pub mutates: bool,
    pub undoable: bool,
}

pub(crate) fn audit_command_contract(command_id: &str) -> Option<CommandAuditContract> {
    COMMAND_SPECS_688
        .iter()
        .find(|s| s.id == command_id)
        .map(|s| CommandAuditContract {
            id: s.id,
            mutates: s.mutates_document,
            undoable: s.mutates_document,
        })
}
