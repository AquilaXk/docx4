// SPDX-License-Identifier: MIT OR Apache-2.0
//! Workspace, normal template, and managed document tab runtime for `docx4-engine`.

use docx4_collab::{CollabOp, DocPos, OpId};
use docx4_formats::{
    export_from_docx_bytes, import_to_docx_bytes, ir_to_docx_bytes, DocumentFormat, IntermediateDoc,
};
use docx4_model::OpcPackageModelExt;
use docx4_model::{Block, FontSlots, InlineNode, Paragraph, Run, RunItem, RunProps, WordDocument};
use docx4_opc::{OpcPackage, PackageLimits};
use docx4_proof::ProofEngine;
use docx4_session::EditorSession;
use docx4_style::StyleSheet;
use docx4_units::{HalfPt, Twip};
use std::collections::BTreeMap;

use crate::cmd::{dispatch_tab_level, dispatch_workspace_level};
use crate::compare_combine::paragraph_plain_text;
use crate::find_autocorrect_recovery::AutoCorrectEngine;
use crate::references_bib_formula::{BibSource, CitationStyle};
use crate::restrict_protect::ProtectionPolicy;
use crate::tab_state::EngineTabState;

/// Dynamic command argument or output value.
#[derive(Debug, Clone, PartialEq)]
pub enum CmdVal {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    List(Vec<CmdVal>),
    Obj(BTreeMap<String, CmdVal>),
}

impl CmdVal {
    /// Extracts a string slice if this value is `CmdVal::Str`.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }

    /// Extracts an `i64` from an integer, float, or numeric string.
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Int(v) => Some(*v),
            Self::Float(f) => Some(*f as i64),
            Self::Str(s) => s.parse::<i64>().ok(),
            _ => None,
        }
    }

    /// Extracts an `f64` from a float, integer, or numeric string.
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Float(v) => Some(*v),
            Self::Int(i) => Some(*i as f64),
            Self::Str(s) => s.parse::<f64>().ok(),
            _ => None,
        }
    }

    /// Extracts a `bool` from a boolean or canonical truthy/falsy string.
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(b) => Some(*b),
            Self::Str(s) => match s.to_ascii_lowercase().as_str() {
                "true" | "1" | "on" | "yes" => Some(true),
                "false" | "0" | "off" | "no" => Some(false),
                _ => None,
            },
            _ => None,
        }
    }
}

/// Error returned when dispatching or executing an engine command.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum EngineCommandError {
    UnknownCommand(String),
    UnsupportedCommand(String),
    ProtectionBlocked(String),
    ExecutionFailed(String),
}

impl std::fmt::Display for EngineCommandError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownCommand(c) => write!(f, "Unknown command '{}'", c),
            Self::UnsupportedCommand(c) => write!(f, "UnsupportedCommand: '{}'", c),
            Self::ProtectionBlocked(m) => write!(f, "{}", m),
            Self::ExecutionFailed(m) => write!(f, "{}", m),
        }
    }
}

impl std::error::Error for EngineCommandError {}

impl From<String> for EngineCommandError {
    fn from(s: String) -> Self {
        Self::ExecutionFailed(s)
    }
}

impl From<crate::EngineError> for EngineCommandError {
    fn from(e: crate::EngineError) -> Self {
        Self::ExecutionFailed(e.to_string())
    }
}

impl From<EngineCommandError> for String {
    fn from(e: EngineCommandError) -> Self {
        e.to_string()
    }
}

/// Structured result payload returned by an executed engine command.
#[derive(Debug, Clone, PartialEq)]
pub struct CmdResult {
    pub command_id: String,
    pub ok: bool,
    pub message: String,
    pub data: BTreeMap<String, CmdVal>,
}

impl CmdResult {
    /// Creates a successful command result with a descriptive status message.
    pub fn success(id: &str, msg: impl Into<String>) -> Self {
        Self {
            command_id: id.to_string(),
            ok: true,
            message: msg.into(),
            data: BTreeMap::new(),
        }
    }

    /// Attaches a key-value entry to `data` and returns `self`.
    pub(crate) fn with_kv(mut self, k: &str, v: CmdVal) -> Self {
        self.data.insert(k.to_string(), v);
        self
    }
}

/// Default Normal.dotx template configuration for newly created documents.
#[derive(Debug, Clone)]
pub struct NormalTemplate {
    pub default_font_latin: String,
    pub default_font_east_asia: String,
    pub default_size_hps: i32,
    pub default_margin_twip: i32,
    pub building_blocks: BTreeMap<String, String>,
}

impl Default for NormalTemplate {
    fn default() -> Self {
        let mut bb = BTreeMap::new();
        bb.insert(
            "confidential".to_string(),
            "CONFIDENTIAL - INTERNAL USE ONLY".to_string(),
        );
        bb.insert(
            "signature".to_string(),
            "Sincerely,\nDocx4 Core Engine".to_string(),
        );
        Self {
            default_font_latin: "Carlito".to_string(),
            default_font_east_asia: "Malgun Gothic".to_string(),
            default_size_hps: 22,
            default_margin_twip: 1440,
            building_blocks: bb,
        }
    }
}

/// Primary document view state flags exposed on `ManagedDocumentTab`.
#[derive(Debug, Clone)]
pub struct EngineViewState {
    pub mode: String,
    pub zoom_percent: u32,
    pub show_ruler: bool,
    pub show_gridlines: bool,
    pub show_navigation_pane: bool,
    pub show_formatting_marks: bool,
    pub dark_mode: bool,
    pub read_aloud_active: bool,
    pub read_aloud_rate: f64,
    pub track_changes: bool,
    pub show_markup: bool,
}

impl Default for EngineViewState {
    fn default() -> Self {
        Self {
            mode: "print".to_string(),
            zoom_percent: 100,
            show_ruler: true,
            show_gridlines: false,
            show_navigation_pane: false,
            show_formatting_marks: false,
            dark_mode: false,
            read_aloud_active: false,
            read_aloud_rate: 1.0,
            track_changes: false,
            show_markup: true,
        }
    }
}

/// An open document tab combining OOXML package, editor session, protection, view, and subsystems.
pub struct ManagedDocumentTab {
    pub doc_id: String,
    pub title: String,
    pub path: Option<String>,
    pub package_bytes: Vec<u8>,
    pub session: EditorSession,
    pub protection: ProtectionPolicy,
    pub view: EngineViewState,
    pub bibliography: Vec<BibSource>,
    pub citation_style: CitationStyle,
    pub autocorrect: AutoCorrectEngine,
    pub proof: ProofEngine,
    pub model3d_previews: Vec<(u32, u32, Vec<u8>)>,
    pub state: EngineTabState,
    structural_undo: Vec<WordDocument>,
    structural_redo: Vec<WordDocument>,
    next_op_seq: u32,
}

impl ManagedDocumentTab {
    /// Creates a new blank document initialized from `NormalTemplate`.
    pub(crate) fn new_blank(
        doc_id: &str,
        title: &str,
        normal: &NormalTemplate,
    ) -> Result<Self, crate::EngineError> {
        Self::new_blank_inner(doc_id, title, normal).map_err(crate::EngineError::from)
    }

    fn new_blank_inner(doc_id: &str, title: &str, normal: &NormalTemplate) -> Result<Self, String> {
        let ir = IntermediateDoc::default();
        let bytes = ir_to_docx_bytes(&ir)?;
        let lim = PackageLimits::word_reader_compatible();
        let pkg = OpcPackage::open(&bytes, &lim).map_err(|e| e.to_string())?;
        let mut wdoc = pkg
            .load_main_document(&lim.xml_limits)
            .map_err(|e| e.to_string())?;
        if wdoc.body.blocks.is_empty() {
            wdoc.body
                .blocks
                .push(Block::Paragraph(build_initial_paragraph(normal)));
        }
        let mut sect = wdoc.body.final_sect_pr.clone().unwrap_or_default();
        sect.margin_top = Twip(normal.default_margin_twip);
        sect.margin_bottom = Twip(normal.default_margin_twip);
        sect.margin_left = Twip(normal.default_margin_twip);
        sect.margin_right = Twip(normal.default_margin_twip);
        wdoc.body.final_sect_pr = Some(sect);

        let session = EditorSession::new(wdoc, StyleSheet::default(), "Docx4 User");
        Ok(Self::from_parts(doc_id, title, bytes, session))
    }

    /// Opens an existing document from any format supported by `docx4-formats`.
    pub(crate) fn from_any_bytes(
        doc_id: &str,
        title: &str,
        raw_bytes: &[u8],
        format: Option<DocumentFormat>,
        password: Option<&str>,
    ) -> Result<Self, crate::EngineError> {
        Self::from_any_bytes_inner(doc_id, title, raw_bytes, format, password)
            .map_err(crate::EngineError::from)
    }

    fn from_any_bytes_inner(
        doc_id: &str,
        title: &str,
        raw_bytes: &[u8],
        format: Option<DocumentFormat>,
        password: Option<&str>,
    ) -> Result<Self, String> {
        let docx_bytes = import_to_docx_bytes(raw_bytes, format, password)?;
        let lim = PackageLimits::word_reader_compatible();
        let pkg = OpcPackage::open(&docx_bytes, &lim).map_err(|e| e.to_string())?;
        let wdoc = pkg
            .load_main_document(&lim.xml_limits)
            .map_err(|e| e.to_string())?;
        let session = EditorSession::new(wdoc, StyleSheet::default(), "Docx4 User");
        Ok(Self::from_parts(doc_id, title, docx_bytes, session))
    }

    fn from_parts(
        doc_id: &str,
        title: &str,
        package_bytes: Vec<u8>,
        session: EditorSession,
    ) -> Self {
        let mut state = EngineTabState::default();
        state
            .doc_properties
            .insert("title".to_string(), title.to_string());
        Self {
            doc_id: doc_id.to_string(),
            title: title.to_string(),
            path: None,
            package_bytes,
            session,
            protection: ProtectionPolicy::default(),
            view: EngineViewState::default(),
            bibliography: Vec::new(),
            citation_style: CitationStyle::Apa,
            autocorrect: AutoCorrectEngine::default(),
            proof: ProofEngine::new(),
            model3d_previews: Vec::new(),
            state,
            structural_undo: Vec::new(),
            structural_redo: Vec::new(),
            next_op_seq: 1,
        }
    }

    /// Synchronizes the in-memory `WordDocument` into the OPC package and exports to `target_format`.
    pub fn sync_and_export(
        &mut self,
        target_format: DocumentFormat,
        password: Option<&str>,
    ) -> Result<Vec<u8>, crate::EngineError> {
        self.sync_and_export_inner(target_format, password)
            .map_err(crate::EngineError::from)
    }

    fn sync_and_export_inner(
        &mut self,
        target_format: DocumentFormat,
        password: Option<&str>,
    ) -> Result<Vec<u8>, String> {
        let lim = PackageLimits::word_reader_compatible();
        let mut pkg = OpcPackage::open(&self.package_bytes, &lim).map_err(|e| e.to_string())?;
        let main_part = pkg.main_document_part_name();
        let xml = docx4_model::serialize_document_xml(&self.session.doc);
        pkg.update_part(&main_part, xml)
            .map_err(|e| e.to_string())?;
        let fresh_docx = pkg.save().map_err(|e| e.to_string())?;
        self.package_bytes = fresh_docx.clone();
        export_from_docx_bytes(&fresh_docx, target_format, password).map_err(String::from)
    }

    /// Extracts concatenated plain text across all paragraphs and tables.
    pub fn plain_text(&self) -> String {
        let mut out = String::new();
        for blk in &self.session.doc.body.blocks {
            match blk {
                Block::Paragraph(p) => {
                    if !out.is_empty() {
                        out.push('\n');
                    }
                    out.push_str(&paragraph_plain_text(p));
                }
                Block::Table(t) => append_table_plain_text(t, &mut out),
                Block::Sdt(s) => {
                    let t = s.plain_text();
                    if !t.is_empty() {
                        if !out.is_empty() {
                            out.push('\n');
                        }
                        out.push_str(&t);
                    }
                }
                Block::Opaque(_) => {}
            }
        }
        out
    }

    /// Pushes a structural undo checkpoint and records it in the session undo tree.
    pub fn push_structural_undo(&mut self, op_desc: &str) {
        self.structural_undo.push(self.session.doc.clone());
        self.structural_redo.clear();
        let seq = self.next_op_seq;
        self.next_op_seq = self.next_op_seq.saturating_add(1);
        let caret = self.session.selection.caret().to_doc_pos();
        self.session.undo_tree.record_edit(
            OpId::pack(1, seq, 0),
            self.session.author.clone(),
            "2026-12-23T00:00:00Z",
            CollabOp::InsertText {
                pos: caret,
                text: format!("[{}]", op_desc),
            },
            caret,
            DocPos::new(caret.block, caret.utf8_offset),
            seq as usize,
        );
    }

    /// Undoes either the latest structural snapshot or fine-grained session edit.
    pub(crate) fn undo_any(&mut self) -> bool {
        if let Some(prev) = self.structural_undo.pop() {
            let cur = std::mem::replace(&mut self.session.doc, prev);
            self.structural_redo.push(cur);
            return true;
        }
        self.session.undo()
    }

    /// Redoes either the latest structural snapshot or fine-grained session edit.
    pub(crate) fn redo_any(&mut self) -> bool {
        if let Some(nxt) = self.structural_redo.pop() {
            let cur = std::mem::replace(&mut self.session.doc, nxt);
            self.structural_undo.push(cur);
            return true;
        }
        self.session.redo()
    }
}

fn build_initial_paragraph(normal: &NormalTemplate) -> Paragraph {
    let mut p = Paragraph::default();
    let mut rp = RunProps {
        present: true,
        size_hps: Some(HalfPt(normal.default_size_hps)),
        ..RunProps::default()
    };
    let fs = FontSlots {
        ascii: Some(normal.default_font_latin.clone()),
        east_asia: Some(normal.default_font_east_asia.clone()),
        ..FontSlots::default()
    };
    rp.fonts = Some(fs);
    p.inlines.push(InlineNode::Run(Run {
        attrs: Vec::new(),
        props: rp,
        items: vec![RunItem::Text(String::new())],
    }));
    p.recompute_summary_mask();
    p
}

fn append_table_plain_text(t: &docx4_model::Table, out: &mut String) {
    for r in &t.rows {
        if !out.is_empty() {
            out.push('\n');
        }
        for (ci, c) in r.cells.iter().enumerate() {
            if ci > 0 {
                out.push('\t');
            }
            for cb in &c.blocks {
                if let Block::Paragraph(cp) = cb {
                    out.push_str(&paragraph_plain_text(cp));
                }
            }
        }
    }
}

/// Multi-tab headless authoring workspace managing documents and command execution.
pub struct EngineWorkspace {
    pub normal_template: NormalTemplate,
    pub tabs: Vec<ManagedDocumentTab>,
    pub active_idx: usize,
    next_doc_num: usize,
}

impl Default for EngineWorkspace {
    fn default() -> Self {
        Self::new()
    }
}

impl EngineWorkspace {
    /// Creates a workspace with one blank initial document tab.
    pub fn new() -> Self {
        let normal = NormalTemplate::default();
        let first = match ManagedDocumentTab::new_blank("doc-1", "Document1", &normal) {
            Ok(tab) => tab,
            Err(_) => build_fallback_tab(),
        };
        Self {
            normal_template: normal,
            tabs: vec![first],
            active_idx: 0,
            next_doc_num: 2,
        }
    }

    /// Returns a shared reference to the currently active tab.
    pub fn active_tab(&self) -> &ManagedDocumentTab {
        &self.tabs[self.active_idx]
    }

    /// Returns a mutable reference to the currently active tab.
    pub fn active_tab_mut(&mut self) -> &mut ManagedDocumentTab {
        &mut self.tabs[self.active_idx]
    }

    /// Creates and activates a new blank tab.
    pub fn create_new_tab(&mut self, title: Option<&str>) -> Result<String, crate::EngineError> {
        self.create_new_tab_inner(title)
            .map_err(crate::EngineError::from)
    }

    fn create_new_tab_inner(&mut self, title: Option<&str>) -> Result<String, String> {
        let n = self.next_doc_num;
        self.next_doc_num += 1;
        let id = format!("doc-{}", n);
        let ttl = title
            .map(str::to_string)
            .unwrap_or_else(|| format!("Document{}", n));
        let tab = ManagedDocumentTab::new_blank(&id, &ttl, &self.normal_template)?;
        self.tabs.push(tab);
        self.active_idx = self.tabs.len() - 1;
        Ok(id)
    }

    /// Imports raw document bytes into a new active tab.
    pub fn open_bytes_in_new_tab(
        &mut self,
        title: &str,
        bytes: &[u8],
        format: Option<DocumentFormat>,
        password: Option<&str>,
    ) -> Result<String, crate::EngineError> {
        self.open_bytes_in_new_tab_inner(title, bytes, format, password)
            .map_err(crate::EngineError::from)
    }

    fn open_bytes_in_new_tab_inner(
        &mut self,
        title: &str,
        bytes: &[u8],
        format: Option<DocumentFormat>,
        password: Option<&str>,
    ) -> Result<String, String> {
        let n = self.next_doc_num;
        self.next_doc_num += 1;
        let id = format!("doc-{}", n);
        let tab = ManagedDocumentTab::from_any_bytes(&id, title, bytes, format, password)?;
        self.tabs.push(tab);
        self.active_idx = self.tabs.len() - 1;
        Ok(id)
    }

    /// Switches active focus to the tab matching `doc_id`.
    pub fn switch_to_doc_id(&mut self, doc_id: &str) -> Result<(), crate::EngineError> {
        self.switch_to_doc_id_inner(doc_id)
            .map_err(crate::EngineError::from)
    }

    fn switch_to_doc_id_inner(&mut self, doc_id: &str) -> Result<(), String> {
        if let Some(pos) = self.tabs.iter().position(|t| t.doc_id == doc_id) {
            self.active_idx = pos;
            Ok(())
        } else {
            Err(format!("No open document with id '{}'", doc_id))
        }
    }

    /// Executes a sequence of commands in order, failing fast on the first error.
    pub fn execute_batch(
        &mut self,
        calls: &[(String, BTreeMap<String, CmdVal>)],
    ) -> Result<Vec<CmdResult>, EngineCommandError> {
        let mut out = Vec::with_capacity(calls.len());
        for (cmd_id, args) in calls {
            out.push(self.execute_command(cmd_id, args)?);
        }
        Ok(out)
    }

    /// Dispatches a registered command ID with protection enforcement and stateful execution.
    pub fn execute_command(
        &mut self,
        cmd_id: &str,
        args: &BTreeMap<String, CmdVal>,
    ) -> Result<CmdResult, EngineCommandError> {
        let spec = crate::command_registry::lookup_command_spec(cmd_id)
            .ok_or_else(|| EngineCommandError::UnknownCommand(cmd_id.to_string()))?;

        if let Some(res) = dispatch_workspace_level(self, cmd_id, args)? {
            return Ok(res);
        }

        let tab = self.active_tab_mut();
        let target_blk = args
            .get("block")
            .and_then(CmdVal::as_i64)
            .map(|v| v.max(0) as usize)
            .unwrap_or_else(|| tab.session.selection.caret().block_index);
        let user = tab.session.author.clone();

        if spec.mutates_document && cmd_id != "review.restrictEditing" {
            tab.protection
                .check_action_allowed(spec.protection_action, target_blk, None, &user, None)
                .map_err(|e| {
                    EngineCommandError::ProtectionBlocked(format!(
                        "Protection blocked '{}': {:?}",
                        cmd_id, e
                    ))
                })?;
        }

        dispatch_tab_level(tab, spec.id, spec.prefix, args)
    }
}

fn build_fallback_tab() -> ManagedDocumentTab {
    let mut wdoc = WordDocument {
        declaration: None,
        root_qname: "w:document".to_string(),
        root_attrs: Vec::new(),
        namespaces: Default::default(),
        pre_body_elements: Vec::new(),
        body: Default::default(),
        post_body_elements: Vec::new(),
    };
    wdoc.body
        .blocks
        .push(Block::Paragraph(Paragraph::default()));
    wdoc.body.final_sect_pr = Some(docx4_model::SectPr::default());
    let session = EditorSession::new(wdoc, StyleSheet::default(), "Docx4 User");
    ManagedDocumentTab::from_parts("doc-1", "Document1", Vec::new(), session)
}
