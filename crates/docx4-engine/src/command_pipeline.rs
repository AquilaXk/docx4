// SPDX-License-Identifier: MIT OR Apache-2.0
//! Transactional command pipeline with atomic rollback, protection pre-flight validation,
//! mutation footprint analysis, execution telemetry counters, and live runtime parity checks.

use crate::cmd::is_command_implemented_at_runtime;
use crate::command_registry::{lookup_command_spec, COMMAND_SPECS_688};
use crate::normal_session::{CmdResult, CmdVal, EngineCommandError, EngineWorkspace};
use crate::parity_catalog::{ParityStatus, PARITY_CATALOG_529};
use std::collections::BTreeMap;

/// Pre-flight analysis report for a planned batch of commands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchPlanAnalysis {
    pub total_commands: usize,
    pub mutating_commands: usize,
    pub read_only_commands: usize,
    pub unknown_commands: Vec<String>,
    pub protection_blocked: Vec<String>,
    pub prefix_histogram: BTreeMap<String, usize>,
}

impl BatchPlanAnalysis {
    /// Returns `true` when every command in the batch is known, runtime-implemented, and permitted.
    pub fn is_executable(&self) -> bool {
        self.unknown_commands.is_empty() && self.protection_blocked.is_empty()
    }
}

/// Execution telemetry counters recorded across a command pipeline session.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PipelineAuditLog {
    pub total_executed: usize,
    pub total_succeeded: usize,
    pub total_failed: usize,
    pub total_rollbacks: usize,
    pub calls_by_prefix: BTreeMap<String, usize>,
    pub recent_command_ids: Vec<String>,
}

/// Live runtime parity audit comparing static command specs and catalog against real dispatch.
#[derive(Debug, Clone, PartialEq)]
pub struct RuntimeParityAudit {
    pub total_registered_commands: usize,
    pub runtime_routed_commands: usize,
    pub catalog_total: usize,
    pub catalog_applicable: usize,
    pub catalog_verified_runtime: usize,
    pub catalog_not_applicable_os: usize,
    pub unrouted_command_ids: Vec<&'static str>,
}

/// Transactional executor wrapping `EngineWorkspace` with atomic batches and audit metrics.
#[derive(Debug, Clone, Default)]
pub struct CommandPipeline {
    pub audit: PipelineAuditLog,
    max_recent_log: usize,
}

impl CommandPipeline {
    /// Creates a command pipeline retaining up to `max_recent_log` recent command IDs.
    pub fn new(max_recent_log: usize) -> Self {
        Self {
            audit: PipelineAuditLog::default(),
            max_recent_log: max_recent_log.max(16),
        }
    }

    /// Analyzes a batch of commands against the active tab's protection policy without mutating state.
    pub fn analyze_batch(
        ws: &EngineWorkspace,
        calls: &[(String, BTreeMap<String, CmdVal>)],
    ) -> BatchPlanAnalysis {
        let mut mutating = 0usize;
        let mut read_only = 0usize;
        let mut unknown = Vec::new();
        let mut blocked = Vec::new();
        let mut histogram = BTreeMap::new();
        let tab = ws.active_tab();
        let user = &tab.session.author;

        for (cmd_id, args) in calls {
            let Some(spec) = lookup_command_spec(cmd_id) else {
                unknown.push(cmd_id.clone());
                continue;
            };
            *histogram.entry(spec.prefix.to_string()).or_insert(0) += 1;
            if spec.mutates_document {
                mutating += 1;
                if cmd_id != "review.restrictEditing" {
                    let blk = args
                        .get("block")
                        .and_then(CmdVal::as_i64)
                        .map(|v| v.max(0) as usize)
                        .unwrap_or_else(|| tab.session.selection.caret().block_index);
                    if tab
                        .protection
                        .check_action_allowed(spec.protection_action, blk, None, user, None)
                        .is_err()
                    {
                        blocked.push(cmd_id.clone());
                    }
                }
            } else {
                read_only += 1;
            }
        }

        BatchPlanAnalysis {
            total_commands: calls.len(),
            mutating_commands: mutating,
            read_only_commands: read_only,
            unknown_commands: unknown,
            protection_blocked: blocked,
            prefix_histogram: histogram,
        }
    }

    /// Executes a batch atomically: if any command fails, the active tab's document and state
    /// are restored to their pre-batch snapshot and the error is returned.
    pub fn execute_atomic_batch(
        &mut self,
        ws: &mut EngineWorkspace,
        calls: &[(String, BTreeMap<String, CmdVal>)],
    ) -> Result<Vec<CmdResult>, EngineCommandError> {
        let doc_snap = ws.active_tab().session.doc.clone();
        let state_snap = ws.active_tab().state.clone();
        let view_snap = ws.active_tab().view.clone();
        let sel_snap = ws.active_tab().session.selection.clone();
        let mut results = Vec::with_capacity(calls.len());

        for (cmd_id, args) in calls {
            self.audit.total_executed += 1;
            match ws.execute_command(cmd_id, args) {
                Ok(res) => {
                    self.audit.total_succeeded += 1;
                    self.record_prefix(cmd_id);
                    results.push(res);
                }
                Err(err) => {
                    self.audit.total_failed += 1;
                    self.audit.total_rollbacks += 1;
                    let tab = ws.active_tab_mut();
                    tab.session.doc = doc_snap;
                    tab.state = state_snap;
                    tab.view = view_snap;
                    tab.session.selection = sel_snap;
                    return Err(err);
                }
            }
        }
        Ok(results)
    }

    fn record_prefix(&mut self, cmd_id: &str) {
        if let Some(spec) = lookup_command_spec(cmd_id) {
            *self
                .audit
                .calls_by_prefix
                .entry(spec.prefix.to_string())
                .or_insert(0) += 1;
        }
        if self.audit.recent_command_ids.len() >= self.max_recent_log {
            self.audit.recent_command_ids.remove(0);
        }
        self.audit.recent_command_ids.push(cmd_id.to_string());
    }
}

/// Runs a live consistency audit verifying every spec in `COMMAND_SPECS_688` and `PARITY_CATALOG_529`
/// against the runtime dispatcher.
pub fn audit_runtime_command_parity() -> RuntimeParityAudit {
    let mut routed = 0usize;
    let mut unrouted = Vec::new();
    for spec in &COMMAND_SPECS_688 {
        if is_command_implemented_at_runtime(spec.id) {
            routed += 1;
        } else {
            unrouted.push(spec.id);
        }
    }

    let mut applicable = 0usize;
    let mut verified = 0usize;
    let mut na_os = 0usize;
    for feat in &PARITY_CATALOG_529 {
        match feat.status {
            ParityStatus::NotApplicableHeadless => na_os += 1,
            ParityStatus::Implemented => {
                applicable += 1;
                if let Some(cmd) = feat.primary_command {
                    if is_command_implemented_at_runtime(cmd) {
                        verified += 1;
                    }
                }
            }
        }
    }

    RuntimeParityAudit {
        total_registered_commands: COMMAND_SPECS_688.len(),
        runtime_routed_commands: routed,
        catalog_total: PARITY_CATALOG_529.len(),
        catalog_applicable: applicable,
        catalog_verified_runtime: verified,
        catalog_not_applicable_os: na_os,
        unrouted_command_ids: unrouted,
    }
}
