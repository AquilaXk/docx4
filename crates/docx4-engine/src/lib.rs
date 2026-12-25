// SPDX-License-Identifier: MIT OR Apache-2.0
//! High-level ECMA-376 document command pipeline (`688` commands), multi-tab workspace state,
//! diff/3-way merge, template rendering, mail merge, macro replay, and WCAG 2.1 AA / PDF/UA-1
//! accessibility auditing.

#![forbid(unsafe_code)]

pub mod accessibility;
pub mod accessibility_ua;
pub mod analytics;
pub mod autocorrect_lexicon;
pub mod cmd;
pub mod cmd_ast_processors;
pub mod command_pipeline;
pub mod command_registry;
pub mod command_schemas;
pub mod compare_combine;
pub mod diff_merge;
pub mod doc_template;
pub mod find_autocorrect_recovery;
pub mod macro_engine;
pub mod mail_merge;
pub mod model3d;
pub mod normal_session;
pub mod parity_catalog;
pub mod references_bib_formula;
pub mod restrict_protect;
pub mod tab_state;
pub mod table_engine;
pub mod template_engine;

/// Typed error returned by high-level `docx4-engine` workspace, recovery, and formula operations.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum EngineError {
    Operation(String),
}

impl EngineError {
    pub fn as_str(&self) -> &str {
        match self {
            Self::Operation(s) => s.as_str(),
        }
    }

    pub fn contains(&self, pat: &str) -> bool {
        self.as_str().contains(pat)
    }
}

impl std::fmt::Display for EngineError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

impl std::error::Error for EngineError {}

impl From<EngineError> for String {
    fn from(e: EngineError) -> Self {
        e.to_string()
    }
}

impl From<String> for EngineError {
    fn from(s: String) -> Self {
        Self::Operation(s)
    }
}

impl From<&str> for EngineError {
    fn from(s: &str) -> Self {
        Self::Operation(s.to_string())
    }
}

pub use accessibility::{
    parse_hex_rgb, relative_luminance, run_accessibility_audit, wcag_contrast_ratio,
    AccessibilityIssue, AccessibilityReport, AccessibilityRule, AccessibilitySeverity,
};
pub use analytics::{
    analyze_document, audit_reference_integrity, build_outline_tree, compute_readability_report,
    count_word_syllables, detect_heading_level, extract_top_bigrams, extract_top_keywords,
    profile_scripts, DocumentAnalyticsReport, OutlineNode, ReadabilityReport,
    ReferenceIntegrityReport, ScriptProfile,
};
pub use cmd::is_command_implemented_at_runtime;
pub use command_pipeline::{
    audit_runtime_command_parity, BatchPlanAnalysis, CommandPipeline, PipelineAuditLog,
    RuntimeParityAudit,
};
pub use command_registry::{
    command_counts_by_prefix, lookup_command_spec, CommandSpec, COMMAND_SPECS_688,
};
pub use compare_combine::{
    combine_documents, compare_documents, paragraph_plain_text, tokenize_for_compare,
    CompareOptions, CompareOutcome,
};
pub use find_autocorrect_recovery::{
    find_all_in_document, replace_all_in_document, AutoCorrectEngine, RecoveryJournal,
    RecoveryRecord, WildcardMatch, WildcardPattern, MAX_RECOVERY_JOURNAL_BYTES,
};
pub use macro_engine::{
    parse_macro_script, serialize_macro_script, validate_macro, MacroEngine, MacroError,
    MacroReplayOutcome, MacroStep, RecordedMacro, MAX_MACRO_STEPS,
};
pub use mail_merge::{
    build_envelope_document, build_mailing_labels_document, evaluate_field_instruction,
    execute_mail_merge, EnvelopePreset, LabelGeometry, LabelSheetPreset, MailMergeResult,
};
pub use model3d::{parse_model3d_bytes, render_mesh3d_headless_rgba8, Mesh3d, Vec3f};
pub use normal_session::{
    CmdResult, CmdVal, EngineCommandError, EngineCommandError::UnsupportedCommand, EngineViewState,
    EngineWorkspace, ManagedDocumentTab, NormalTemplate,
};
pub use parity_catalog::{
    compute_parity_summary, runtime_implemented_command_count, ParityFeature, ParityStatus,
    ParitySummary, PARITY_CATALOG_529,
};
pub use references_bib_formula::{
    evaluate_table_formula, generate_index_blocks, generate_toc_blocks,
    insert_citation_mid_paragraph, parse_sources_xml, render_bibliography_list,
    serialize_sources_xml, BibSource, CitationStyle, TocSwitches,
};
pub use restrict_protect::{
    execute_protected_transaction, EditActionKind, EditableRegion, ProtectionError, ProtectionMode,
    ProtectionPolicy,
};
pub use table_engine::{
    apply_autofit_widths, apply_banded_shading, compute_logical_column_count, extract_cell_text,
    parse_loose_number, solve_autofit_column_widths, sort_table_multi_key, table_from_delimited,
    table_to_delimited, GridCellRef, TableGridMatrix, TableSortKey, TableSortKind,
};
pub use template_engine::{
    apply_style_set_to_stylesheet, build_cover_page_blocks, prepend_cover_page,
    render_building_block_template, style_set_spec, CoverPageSpec, StyleSetPreset, StyleSetSpec,
};

pub fn engine_subsystems_ready() -> usize {
    runtime_implemented_command_count()
}

pub fn resolve_engine_command_metadata(
    command_id: &str,
) -> Option<(
    crate::command_schemas::CommandUiDescriptor,
    crate::cmd_ast_processors::CommandAuditContract,
)> {
    let ui = crate::command_schemas::lookup_command_ui_descriptor(command_id)?;
    let audit = crate::cmd_ast_processors::audit_command_contract(command_id)?;
    Some((ui, audit))
}

pub fn normalize_typed_input_with_lexicon(locale: &str, text: &str) -> String {
    let expanded = crate::autocorrect_lexicon::expand_math_autocorrect(text);
    if let Some(auto) =
        crate::autocorrect_lexicon::lookup_autotext_expansion(locale, expanded.trim())
    {
        return auto.to_string();
    }
    expanded
}
