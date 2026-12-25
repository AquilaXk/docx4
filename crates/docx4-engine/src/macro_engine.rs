// SPDX-License-Identifier: MIT OR Apache-2.0
//! Deterministic headless command macro recorder, serializer, validator, and transactional replayer.

use crate::command_registry::lookup_command_spec;
use crate::normal_session::{CmdResult, CmdVal, EngineCommandError, EngineWorkspace};
use std::collections::BTreeMap;

/// Maximum number of command steps allowed in a single macro playback (Fail-Closed DoS guard).
pub const MAX_MACRO_STEPS: usize = 4_096;

/// A single recorded command invocation inside a macro.
#[derive(Debug, Clone, PartialEq)]
pub struct MacroStep {
    pub command_id: String,
    pub args: BTreeMap<String, CmdVal>,
}

/// A named, reusable sequence of engine commands with optional parameter placeholders.
#[derive(Debug, Clone, PartialEq)]
pub struct RecordedMacro {
    pub name: String,
    pub description: String,
    pub steps: Vec<MacroStep>,
}

/// Execution summary returned after replaying a macro against a workspace.
#[derive(Debug, Clone, PartialEq)]
pub struct MacroReplayOutcome {
    pub macro_name: String,
    pub steps_executed: usize,
    pub results: Vec<CmdResult>,
}

/// Errors raised during macro definition, parsing, or Fail-Closed playback.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum MacroError {
    StepLimitExceeded {
        limit: usize,
        actual: usize,
    },
    UnknownCommand(String),
    NotFound(String),
    InvalidSyntax(String),
    PlaybackFailed {
        step_index: usize,
        error: EngineCommandError,
    },
}

impl std::fmt::Display for MacroError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::StepLimitExceeded { limit, actual } => {
                write!(f, "macro step count {} exceeds limit {}", actual, limit)
            }
            Self::UnknownCommand(cmd) => write!(f, "unknown macro command: {}", cmd),
            Self::NotFound(name) => write!(f, "macro not found: {}", name),
            Self::InvalidSyntax(msg) => write!(f, "invalid macro syntax: {}", msg),
            Self::PlaybackFailed { step_index, error } => {
                write!(f, "macro playback failed at step {}: {}", step_index, error)
            }
        }
    }
}

impl std::error::Error for MacroError {}

/// Stateful macro recorder and named macro library.
#[derive(Debug, Clone, Default)]
pub struct MacroEngine {
    recording: bool,
    paused: bool,
    active_name: String,
    buffer: Vec<MacroStep>,
    library: BTreeMap<String, RecordedMacro>,
}

impl MacroEngine {
    /// Starts recording a new named macro, clearing any previous capture buffer.
    pub fn start_recording(&mut self, name: impl Into<String>) {
        self.recording = true;
        self.paused = false;
        self.active_name = name.into();
        self.buffer.clear();
    }

    /// Pauses or resumes an active recording session.
    pub fn toggle_pause(&mut self) -> bool {
        if self.recording {
            self.paused = !self.paused;
        }
        self.paused
    }

    /// Captures a command step if recording is active and not paused.
    pub fn capture_step(
        &mut self,
        command_id: &str,
        args: &BTreeMap<String, CmdVal>,
    ) -> Result<(), MacroError> {
        if !self.recording || self.paused {
            return Ok(());
        }
        if self.buffer.len() >= MAX_MACRO_STEPS {
            return Err(MacroError::StepLimitExceeded {
                limit: MAX_MACRO_STEPS,
                actual: self.buffer.len() + 1,
            });
        }
        self.buffer.push(MacroStep {
            command_id: command_id.to_string(),
            args: args.clone(),
        });
        Ok(())
    }

    /// Stops recording and saves the captured macro into the library.
    pub fn stop_recording(&mut self, description: impl Into<String>) -> Option<RecordedMacro> {
        if !self.recording {
            return None;
        }
        self.recording = false;
        self.paused = false;
        let name = if self.active_name.is_empty() {
            format!("Macro{}", self.library.len() + 1)
        } else {
            std::mem::take(&mut self.active_name)
        };
        let mac = RecordedMacro {
            name: name.clone(),
            description: description.into(),
            steps: std::mem::take(&mut self.buffer),
        };
        self.library.insert(name, mac.clone());
        Some(mac)
    }

    /// Inserts a pre-validated macro directly into the library.
    pub fn register_macro(&mut self, mac: RecordedMacro) -> Result<(), MacroError> {
        validate_macro(&mac)?;
        self.library.insert(mac.name.clone(), mac);
        Ok(())
    }

    /// Returns a list of all registered macro names.
    pub fn list_names(&self) -> Vec<String> {
        self.library.keys().cloned().collect()
    }

    /// Looks up a registered macro by name.
    pub fn get(&self, name: &str) -> Option<&RecordedMacro> {
        self.library.get(name)
    }

    /// Replays a named macro atomically; rolls back document state if any step fails.
    pub fn replay_atomic(
        &self,
        ws: &mut EngineWorkspace,
        name: &str,
        params: &BTreeMap<String, String>,
    ) -> Result<MacroReplayOutcome, MacroError> {
        let mac = self
            .library
            .get(name)
            .ok_or_else(|| MacroError::NotFound(name.to_string()))?;
        validate_macro(mac)?;

        let snapshot_doc = ws.active_tab().session.doc.clone();
        let snapshot_state = ws.active_tab().state.clone();
        let mut results = Vec::with_capacity(mac.steps.len());

        for (idx, step) in mac.steps.iter().enumerate() {
            let bound = bind_step_params(&step.args, params);
            match ws.execute_command(&step.command_id, &bound) {
                Ok(res) => results.push(res),
                Err(error) => {
                    ws.active_tab_mut().session.doc = snapshot_doc;
                    ws.active_tab_mut().state = snapshot_state;
                    return Err(MacroError::PlaybackFailed {
                        step_index: idx,
                        error,
                    });
                }
            }
        }

        Ok(MacroReplayOutcome {
            macro_name: mac.name.clone(),
            steps_executed: results.len(),
            results,
        })
    }
}

/// Validates that every step in `mac` references a known command and respects the step ceiling.
pub fn validate_macro(mac: &RecordedMacro) -> Result<(), MacroError> {
    if mac.steps.len() > MAX_MACRO_STEPS {
        return Err(MacroError::StepLimitExceeded {
            limit: MAX_MACRO_STEPS,
            actual: mac.steps.len(),
        });
    }
    for step in &mac.steps {
        if lookup_command_spec(&step.command_id).is_none() {
            return Err(MacroError::UnknownCommand(step.command_id.clone()));
        }
    }
    Ok(())
}

fn bind_step_params(
    args: &BTreeMap<String, CmdVal>,
    params: &BTreeMap<String, String>,
) -> BTreeMap<String, CmdVal> {
    if params.is_empty() {
        return args.clone();
    }
    let mut out = BTreeMap::new();
    for (k, v) in args {
        let nv = match v {
            CmdVal::Str(s) => CmdVal::Str(interpolate_params(s, params)),
            other => other.clone(),
        };
        out.insert(k.clone(), nv);
    }
    out
}

fn interpolate_params(template: &str, params: &BTreeMap<String, String>) -> String {
    let mut out = template.to_string();
    for (k, v) in params {
        let needle = format!("${{{}}}", k);
        out = out.replace(&needle, v);
    }
    out
}

/// Serializes a `RecordedMacro` into a deterministic line-oriented text format.
pub fn serialize_macro_script(mac: &RecordedMacro) -> String {
    let mut out = format!("MACRO {}\nDESC {}\n", mac.name, mac.description);
    for step in &mac.steps {
        out.push_str("CMD ");
        out.push_str(&step.command_id);
        for (k, v) in &step.args {
            out.push(' ');
            out.push_str(k);
            out.push('=');
            out.push_str(&encode_cmd_val(v));
        }
        out.push('\n');
    }
    out
}

/// Parses a serialized macro script back into a `RecordedMacro` with Fail-Closed step limits.
pub fn parse_macro_script(script: &str) -> Result<RecordedMacro, MacroError> {
    let mut name = String::new();
    let mut description = String::new();
    let mut steps = Vec::new();
    for raw_line in script.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("MACRO ") {
            name = rest.trim().to_string();
        } else if let Some(rest) = line.strip_prefix("DESC ") {
            description = rest.trim().to_string();
        } else if let Some(rest) = line.strip_prefix("CMD ") {
            if steps.len() >= MAX_MACRO_STEPS {
                return Err(MacroError::StepLimitExceeded {
                    limit: MAX_MACRO_STEPS,
                    actual: steps.len() + 1,
                });
            }
            steps.push(parse_cmd_line(rest)?);
        } else {
            return Err(MacroError::InvalidSyntax(format!(
                "Unexpected directive: {}",
                line
            )));
        }
    }
    if name.is_empty() {
        return Err(MacroError::InvalidSyntax(
            "Missing MACRO header".to_string(),
        ));
    }
    let mac = RecordedMacro {
        name,
        description,
        steps,
    };
    validate_macro(&mac)?;
    Ok(mac)
}

fn encode_cmd_val(v: &CmdVal) -> String {
    match v {
        CmdVal::Bool(b) => format!("b:{}", b),
        CmdVal::Int(i) => format!("i:{}", i),
        CmdVal::Float(f) => format!("f:{}", f),
        CmdVal::Str(s) => format!("s:{}", s.replace('%', "%25").replace(' ', "%20")),
        _ => "n:".to_string(),
    }
}

fn parse_cmd_line(rest: &str) -> Result<MacroStep, MacroError> {
    let mut parts = rest.split_whitespace();
    let command_id = parts
        .next()
        .ok_or_else(|| MacroError::InvalidSyntax("Empty CMD line".to_string()))?
        .to_string();
    let mut args = BTreeMap::new();
    for kv in parts {
        let (k, raw_v) = kv
            .split_once('=')
            .ok_or_else(|| MacroError::InvalidSyntax(format!("Invalid arg token: {}", kv)))?;
        let val = decode_cmd_val(raw_v)?;
        args.insert(k.to_string(), val);
    }
    Ok(MacroStep { command_id, args })
}

fn decode_cmd_val(raw: &str) -> Result<CmdVal, MacroError> {
    if let Some(b) = raw.strip_prefix("b:") {
        return Ok(CmdVal::Bool(b == "true"));
    }
    if let Some(i) = raw.strip_prefix("i:") {
        let parsed = i
            .parse::<i64>()
            .map_err(|_| MacroError::InvalidSyntax(format!("Bad int: {}", i)))?;
        return Ok(CmdVal::Int(parsed));
    }
    if let Some(f) = raw.strip_prefix("f:") {
        let parsed = f
            .parse::<f64>()
            .map_err(|_| MacroError::InvalidSyntax(format!("Bad float: {}", f)))?;
        return Ok(CmdVal::Float(parsed));
    }
    if let Some(s) = raw.strip_prefix("s:") {
        return Ok(CmdVal::Str(s.replace("%20", " ").replace("%25", "%")));
    }
    if raw == "n:" {
        return Ok(CmdVal::Null);
    }
    Err(MacroError::InvalidSyntax(format!(
        "Unknown typed value: {}",
        raw
    )))
}
