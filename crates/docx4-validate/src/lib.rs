// SPDX-License-Identifier: MIT OR Apache-2.0
//! Empirical ECMA-376 WordprocessingML Conformance & Package Validator (`docx4-validate`).
//! Grades every finding against observed ECMA-376 WordprocessingML behavior tiers:
//! - `OpenRefusedFatal` (Strict processor refuses to open at all: bad ZIP, dup entries, case collisions,
//!   missing `[Content_Types].xml`, missing main document, malformed referenced XML, undeclared
//!   XML prefixes, DTDs, dangling header/footer references)
//! - `EditRefusedCorrupt` (Strict processor refuses editing or shows corruption banner: undeclared part
//!   content type, duplicate `.rels` ID, wrong relationship type, duplicate comment ID,
//!   dangling comment reference, unbalanced `w:fldChar`, fractional DrawingML coordinates in active `mc:Choice`)
//! - `ContentLoss` (Strict processor opens in edit mode with silent content loss: dangling media `.rels`,
//!   dangling footnote/endnote reference, unpaired `moveFrom`/`moveTo`, mismatched media magic bytes)
//! - `Warning` (Strict processor opens cleanly via lenient recovery: unreferenced malformed XML, duplicate
//!   `docPr`/`bookmarkStart`/revision IDs, missing style definition, `<w:tc>` without `<w:p>`,
//!   `<w:delText>` outside `<w:del>`, fractional coordinates inside inactive `<mc:Fallback>`).
//!
//! # Examples
//!
//! ```
//! use docx4_validate::{validate_docx_bytes, WordConformanceTier};
//!
//! let report = validate_docx_bytes(b"corrupt non-zip payload");
//! assert_eq!(report.worst_tier, WordConformanceTier::OpenRefusedFatal);
//! ```

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};

use docx4_opc::{ContentTypesManifest, OpcError, OpcPackage, PackageLimits};
use docx4_xml::{XmlElement, XmlLimits};

#[doc(hidden)]
pub mod accessibility_wcag_checker;
#[doc(hidden)]
pub mod altchunk_subdoc_merge_rules;
#[doc(hidden)]
pub mod bibliography_citation_validator;
#[doc(hidden)]
pub mod budget_tracker;
mod calibration_contract_suite;
#[doc(hidden)]
pub mod chart_data_formula_rules;
mod chart_diagram_validator;
#[doc(hidden)]
pub mod content_types_manifest_rules;
mod contracts;
#[doc(hidden)]
pub mod custom_xml_schema_binding_rules;
mod deep_suite_orchestrator;
#[doc(hidden)]
pub mod differential_corpus_grader;
#[doc(hidden)]
pub mod dml_anchor_wrap_validator;
#[doc(hidden)]
pub mod dml_effect_3d_validator;
#[doc(hidden)]
pub mod dml_preset_geom_validator;
#[doc(hidden)]
pub mod docprops_metadata_validator;
#[doc(hidden)]
pub mod drawingml_fill_line_rules;
#[doc(hidden)]
pub mod drawingml_shape_text_rules;
#[doc(hidden)]
pub mod drawingml_table_style_rules;
#[doc(hidden)]
pub mod element_contracts;
#[doc(hidden)]
pub mod enum_domains;
#[doc(hidden)]
pub mod field_rules;
#[doc(hidden)]
pub mod field_switch_syntax_validator;
#[doc(hidden)]
pub mod font_odttf_validator;
#[doc(hidden)]
pub mod font_panose_unicode_sig_rules;
#[doc(hidden)]
pub mod footnote_numbering_restart_rules;
#[doc(hidden)]
pub mod glossary_isolation_rules;
#[doc(hidden)]
pub mod grammar_dml;
#[doc(hidden)]
pub mod grammar_wml;
#[doc(hidden)]
pub mod header_footer_field_page_rules;
#[doc(hidden)]
pub mod hyperlink_bookmark_anchor_rules;
#[doc(hidden)]
pub mod id_spaces;
mod incremental_package_diff_validator;
#[doc(hidden)]
pub mod link_accessibility_audit;
#[doc(hidden)]
pub mod list_numbering_fsm_validator;
#[doc(hidden)]
pub mod list_override_counter_simulator;
#[doc(hidden)]
pub mod macro_vba_signature_validator;
#[doc(hidden)]
pub mod math_font_unicode_range_rules;
#[doc(hidden)]
pub mod mc_alternate_content_rules;
#[doc(hidden)]
pub mod media_admission;
#[doc(hidden)]
pub mod media_exif_dpi_icc_validator;
#[doc(hidden)]
pub mod media_workspace_crossref;
#[doc(hidden)]
pub mod notes_endnotes_rules;
#[doc(hidden)]
pub mod numbering_style_crossref;
#[doc(hidden)]
pub mod observation_evidence_registry;
#[doc(hidden)]
pub mod odf_rtf_container_admission;
#[doc(hidden)]
pub mod ole_compound_inspector;
#[doc(hidden)]
pub mod omml_math_validator;
#[doc(hidden)]
pub mod omml_structural_arity_rules;
mod package_determinism_canonical_audit;
#[doc(hidden)]
pub mod page_geometry_column_solver_audit;
#[doc(hidden)]
pub mod paragraph_run_prop_validator;
#[doc(hidden)]
pub mod part_graph;
#[doc(hidden)]
pub mod part_ownership;
#[doc(hidden)]
pub mod png_jpeg_gif_bmp_probe;
#[doc(hidden)]
pub mod prop_constraints;
mod recognizer;
mod recognizer_cli_report;
#[doc(hidden)]
pub mod relationship_graph_invariants;
mod repair_planner_engine;
#[doc(hidden)]
pub mod report_formatter_rich;
#[doc(hidden)]
pub mod revision_comment_people_rules;
#[doc(hidden)]
pub mod ruby_bidi_eastasian_rules;
mod scan_streaming;
#[doc(hidden)]
pub mod sdt_customxml_validator;
#[doc(hidden)]
pub mod sect_header_footer_rules;
#[doc(hidden)]
pub mod section_page_border_grid_rules;
#[doc(hidden)]
pub mod settings_compat_validator;
#[doc(hidden)]
pub mod shape_connector_routing_rules;
#[doc(hidden)]
pub mod smartart_diagram_graph_rules;
mod streaming_fsm_bridge;
#[doc(hidden)]
pub mod strict_iso29500_fsm;
#[doc(hidden)]
pub mod strict_map;
#[doc(hidden)]
pub mod strict_transitional_migration_auditor;
#[doc(hidden)]
pub mod style_conditional_cascade_rules;
#[doc(hidden)]
pub mod table_cell_formula_eval_rules;
#[doc(hidden)]
pub mod table_grid_border_validator;
#[doc(hidden)]
pub mod table_rules;
#[doc(hidden)]
pub mod textbox_shape_story_rules;
#[doc(hidden)]
pub mod theme_color_validator;
#[doc(hidden)]
pub mod tiff_bigtiff_probe;
#[doc(hidden)]
pub mod transitional_wml_fsm;
#[doc(hidden)]
pub mod uri_resolution;
#[doc(hidden)]
pub mod vml_ole_form_rules;
#[doc(hidden)]
pub mod webp_emf_wmf_cgm_probe;
#[doc(hidden)]
pub mod wml_drawing_zorder_overlap_audit;
#[doc(hidden)]
pub mod word_extensions_w14_w16_rules;
#[doc(hidden)]
pub mod wordml2003_flatopc_validator;
#[doc(hidden)]
pub mod xml_namespace_lexical_rules;

pub use calibration_contract_suite::{
    synthesize_all_30_word_calibration_vectors, verify_builtin_30_calibration_contracts,
};
pub use deep_suite_orchestrator::{
    run_all_deep_subsystem_validators, run_deep_bundle_from_bytes, DeepSubsystemAuditBundle,
};
pub use differential_corpus_grader::{
    format_grade_summary_junit_xml, format_grade_summary_tsv, grade_calibration_corpus,
};
pub use incremental_package_diff_validator::{
    verify_roundtrip_fidelity_gate, RoundTripFidelityGate, RoundTripGateVerdict,
};
pub use observation_evidence_registry::{
    annotate_report_with_evidence, catalog_registered_contracts, lookup_observation_contract,
};
pub use odf_rtf_container_admission::{
    push_foreign_admission_to_report, validate_odf_archive_admission, validate_rtf_stream_admission,
};
pub use package_determinism_canonical_audit::{
    compute_canonical_package_fingerprint, diff_packages_semantically,
};
pub use recognizer::{
    recognize_document_bytes, ContainerEnvelope, RecognitionVerdict, RecognizedFormat,
};
pub use recognizer_cli_report::{
    render_batch_dossiers_tsv, render_dossier_json, triage_document_buffer,
};
pub use repair_planner_engine::{
    execute_surgical_package_repair, repair_improves_or_preserves_tier, RepairError,
    SurgicalRepairPolicy,
};
pub use report_formatter_rich::{
    format_compact_terminal_summary, format_github_actions_annotations,
    format_markdown_evidence_report,
};
pub use scan_streaming::{scan_single_xml_part_streaming, validate_docx_package_streaming};
pub use streaming_fsm_bridge::validate_wml_story_pull_fsm;
pub use wordml2003_flatopc_validator::validate_flat_opc_or_wordml2003_xml;

pub use contracts::{
    auto_repair_docx_bytes, compare_roundtrip_docx, format_report_json, format_report_sarif_json,
    full_audit_docx_bytes, plan_package_repairs, validate_docx_with_profile, FullPackageAudit,
    RepairPlanItem, RoundTripDiffReport, ValidationProfile,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum WordConformanceTier {
    Clean,
    Warning,
    ContentLoss,
    EditRefusedCorrupt,
    OpenRefusedFatal,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationFinding {
    pub code: &'static str,
    pub tier: WordConformanceTier,
    pub part: Option<String>,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationReport {
    pub worst_tier: WordConformanceTier,
    pub findings: Vec<ValidationFinding>,
}

impl Default for ValidationReport {
    fn default() -> Self {
        Self {
            worst_tier: WordConformanceTier::Clean,
            findings: Vec::new(),
        }
    }
}

impl ValidationReport {
    pub fn to_json(&self) -> String {
        contracts::format_report_json(self)
    }

    pub fn to_sarif_json(&self, artifact_uri: &str) -> String {
        contracts::format_report_sarif_json(self, artifact_uri)
    }

    pub fn is_word_editable_clean(&self) -> bool {
        self.worst_tier <= WordConformanceTier::Warning
    }

    pub(crate) fn push(
        &mut self,
        code: &'static str,
        tier: WordConformanceTier,
        part: Option<String>,
        detail: impl Into<String>,
    ) {
        if tier > self.worst_tier {
            self.worst_tier = tier;
        }
        self.findings.push(ValidationFinding {
            code,
            tier,
            part,
            detail: detail.into(),
        });
    }
}

pub fn validate_docx_bytes(bytes: &[u8]) -> ValidationReport {
    let mut rep = ValidationReport {
        worst_tier: WordConformanceTier::Clean,
        findings: Vec::new(),
    };

    let raw_names = match OpcPackage::inspect_raw_zip_entry_names(bytes) {
        Ok(names) => names,
        Err(OpcError::NotAZipArchive) => {
            rep.push(
                "ZIP_NOT_ARCHIVE",
                WordConformanceTier::OpenRefusedFatal,
                None,
                "input is not a valid ZIP archive",
            );
            return rep;
        }
        Err(e) => {
            rep.push(
                "OPC_OPEN_FATAL",
                WordConformanceTier::OpenRefusedFatal,
                None,
                e.to_string(),
            );
            return rep;
        }
    };

    let mut exact_seen = BTreeSet::new();
    let mut lower_seen = BTreeMap::new();
    for raw in &raw_names {
        if raw.ends_with('/') {
            continue;
        }
        let norm = raw.trim_start_matches('/').to_string();
        if !exact_seen.insert(norm.clone()) {
            rep.push(
                "ZIP_DUP_ENTRY",
                WordConformanceTier::OpenRefusedFatal,
                Some(norm),
                "duplicate exact entry path in ZIP central directory",
            );
            return rep;
        }
        let low = norm.to_ascii_lowercase();
        if let Some(prev) = lower_seen.insert(low, norm.clone()) {
            rep.push(
                "ZIP_CASE_COLLISION",
                WordConformanceTier::OpenRefusedFatal,
                Some(norm),
                format!("case-insensitive path collision with {}", prev),
            );
            return rep;
        }
    }

    let limits = PackageLimits::word_reader_compatible();
    let pkg = match OpcPackage::open(bytes, &limits) {
        Ok(p) => p,
        Err(OpcError::DuplicatePartName(p)) => {
            rep.push(
                "ZIP_DUP_ENTRY",
                WordConformanceTier::OpenRefusedFatal,
                Some(p),
                "duplicate normalized OPC part",
            );
            return rep;
        }
        Err(OpcError::Xml(docx4_xml::XmlError::DtdForbidden)) => {
            rep.push(
                "XML_DTD_FORBIDDEN",
                WordConformanceTier::OpenRefusedFatal,
                None,
                "DTD DOCTYPE declaration is forbidden in OOXML",
            );
            return rep;
        }
        Err(OpcError::Xml(xe)) => {
            rep.push(
                "XML_MALFORMED_RELS_OR_CT",
                WordConformanceTier::OpenRefusedFatal,
                None,
                format!("{:?}", xe),
            );
            return rep;
        }
        Err(e) => {
            rep.push(
                "OPC_PACKAGE_ERROR",
                WordConformanceTier::OpenRefusedFatal,
                None,
                e.to_string(),
            );
            return rep;
        }
    };

    let ct: ContentTypesManifest = match &pkg.content_types {
        Some(c) => c.clone(),
        None => {
            rep.push(
                "CT_MISSING",
                WordConformanceTier::OpenRefusedFatal,
                Some("[Content_Types].xml".to_string()),
                "missing [Content_Types].xml manifest",
            );
            return rep;
        }
    };

    let xml_lim = XmlLimits::default();
    for (name, payload) in &pkg.entries {
        if name.ends_with(".rels") {
            if let Ok(xdoc) = docx4_xml::parse_xml_bytes(payload.bytes(), &xml_lim) {
                let mut seen_ids = BTreeSet::new();
                for c in xdoc.root.child_elements() {
                    if c.local_name() == "Relationship" {
                        if let Some(id) = c.attr("Id") {
                            if !seen_ids.insert(id.to_string()) {
                                rep.push(
                                    "REL_DUP_ID",
                                    WordConformanceTier::EditRefusedCorrupt,
                                    Some(name.clone()),
                                    format!("duplicate Relationship Id '{}'", id),
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    let root_rels = pkg.rels.get("_rels/.rels");
    let main_part = root_rels.and_then(|s| {
        s.by_id
            .values()
            .find(|r| r.rel_type.ends_with("/officeDocument") && !r.is_external)
            .and_then(|r| s.resolve_target_for_id("", &r.id.0))
    });

    let main_path = match main_part {
        Some(mp) if pkg.entries.contains_key(&mp) => mp,
        _ => {
            rep.push(
                "OPC_NO_MAIN_DOCUMENT",
                WordConformanceTier::OpenRefusedFatal,
                Some("_rels/.rels".to_string()),
                "missing or unreachable main officeDocument target",
            );
            return rep;
        }
    };

    let main_mime = ct.mime_for_part(&main_path).unwrap_or("");
    if !main_mime.contains("wordprocessingml.document.main+xml")
        && !main_mime.contains("wordprocessingml.template.main+xml")
    {
        rep.push(
            "CT_MAIN_TYPE_MISMATCH",
            WordConformanceTier::OpenRefusedFatal,
            Some(main_path.clone()),
            format!("invalid main document ContentType '{}'", main_mime),
        );
    }

    let mut referenced_parts = BTreeSet::new();
    referenced_parts.insert(main_path.clone());
    if let Some(rr) = root_rels {
        for r in rr.by_id.values() {
            if !r.is_external {
                if let Some(tp) = rr.resolve_target_for_id("", &r.id.0) {
                    referenced_parts.insert(tp);
                }
            }
        }
    }
    let main_rels_name = rels_for(&main_path);
    let main_base_dir = base_dir_for(&main_path);
    if let Some(mr) = pkg.rels.get(&main_rels_name) {
        for r in mr.by_id.values() {
            if r.is_external {
                continue;
            }
            match mr.resolve_target_for_id(&main_base_dir, &r.id.0) {
                Some(tp) => {
                    if !pkg.entries.contains_key(&tp) {
                        let dangling_tier =
                            if r.rel_type.ends_with("/header") || r.rel_type.ends_with("/footer") {
                                WordConformanceTier::OpenRefusedFatal
                            } else {
                                WordConformanceTier::ContentLoss
                            };
                        rep.push(
                            "REL_DANGLING_TARGET",
                            dangling_tier,
                            Some(main_rels_name.clone()),
                            format!("relationship {} targets missing part {}", r.id.0, tp),
                        );
                    } else {
                        referenced_parts.insert(tp.clone());
                        if ct.mime_for_part(&tp).is_none() {
                            rep.push(
                                "CT_UNDECLARED_PART",
                                WordConformanceTier::EditRefusedCorrupt,
                                Some(tp.clone()),
                                "referenced OPC part has neither Override nor Default extension in [Content_Types].xml",
                            );
                        }
                        if let Some(actual_mime) = ct.mime_for_part(&tp) {
                            let expected_sub = if r.rel_type.ends_with("/header") {
                                Some("wordprocessingml.header+xml")
                            } else if r.rel_type.ends_with("/footer") {
                                Some("wordprocessingml.footer+xml")
                            } else if r.rel_type.ends_with("/styles") {
                                Some("wordprocessingml.styles+xml")
                            } else if r.rel_type.ends_with("/settings") {
                                Some("wordprocessingml.settings+xml")
                            } else if r.rel_type.ends_with("/footnotes") {
                                Some("wordprocessingml.footnotes+xml")
                            } else if r.rel_type.ends_with("/endnotes") {
                                Some("wordprocessingml.endnotes+xml")
                            } else if r.rel_type.ends_with("/comments") {
                                Some("wordprocessingml.comments+xml")
                            } else if r.rel_type.ends_with("/numbering") {
                                Some("wordprocessingml.numbering+xml")
                            } else if r.rel_type.ends_with("/glossaryDocument") {
                                Some("wordprocessingml.glossary+xml")
                            } else {
                                None
                            };
                            if let Some(exp) = expected_sub {
                                if !actual_mime.contains(exp) {
                                    rep.push(
                                        "REL_CONTENT_TYPE_MISMATCH",
                                        WordConformanceTier::EditRefusedCorrupt,
                                        Some(tp.clone()),
                                        format!(
                                            "relationship {} expects *{}*, got '{}'",
                                            r.rel_type, exp, actual_mime
                                        ),
                                    );
                                }
                            }
                        }
                        if let Some(pb) = pkg.part_bytes(&tp) {
                            let dm = ct.mime_for_part(&tp).unwrap_or("");
                            if (dm == "image/png" || tp.to_ascii_lowercase().ends_with(".png"))
                                && !pb.starts_with(b"\x89PNG\r\n\x1a\n")
                            {
                                rep.push(
                                    "MEDIA_MAGIC_MISMATCH",
                                    WordConformanceTier::ContentLoss,
                                    Some(tp.clone()),
                                    "part declared as PNG does not start with PNG signature",
                                );
                            } else if (dm == "image/jpeg"
                                || tp.to_ascii_lowercase().ends_with(".jpg")
                                || tp.to_ascii_lowercase().ends_with(".jpeg"))
                                && !pb.starts_with(&[0xFF, 0xD8, 0xFF])
                            {
                                rep.push(
                                    "MEDIA_MAGIC_MISMATCH",
                                    WordConformanceTier::ContentLoss,
                                    Some(tp.clone()),
                                    "part declared as JPEG does not start with SOI 0xFFD8FF",
                                );
                            }
                        }
                    }
                }
                None => {
                    rep.push(
                        "REL_INVALID_TARGET",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some(main_rels_name.clone()),
                        format!("invalid relationship target {}", r.target),
                    );
                }
            }
        }
    }

    for part_name in pkg.entries.keys() {
        if part_name != "[Content_Types].xml"
            && !part_name.ends_with(".rels")
            && ct.mime_for_part(part_name).is_none()
        {
            let tier = WordConformanceTier::EditRefusedCorrupt;
            rep.push(
                "CT_UNDECLARED_PART",
                tier,
                Some(part_name.clone()),
                "OPC part lacks declared ContentType",
            );
        }
    }

    for (part_name, payload) in &pkg.entries {
        if part_name.ends_with(".xml") && part_name != "[Content_Types].xml" {
            let is_ref = referenced_parts.contains(part_name);
            match docx4_xml::parse_xml_bytes(payload.bytes(), &xml_lim) {
                Ok(xdoc) => {
                    if is_ref {
                        let mut declared_prefixes = BTreeSet::new();
                        declared_prefixes.insert("xml".to_string());
                        collect_undeclared_prefixes(
                            &xdoc.root,
                            &declared_prefixes,
                            part_name,
                            &mut rep,
                        );
                    }
                }
                Err(xe) => {
                    if is_ref {
                        let code = if matches!(xe, docx4_xml::XmlError::DtdForbidden) {
                            "XML_DTD_FORBIDDEN"
                        } else {
                            "XML_MALFORMED_REFERENCED"
                        };
                        rep.push(
                            code,
                            WordConformanceTier::OpenRefusedFatal,
                            Some(part_name.clone()),
                            format!("{:?}", xe),
                        );
                    } else {
                        rep.push(
                            "XML_MALFORMED_UNREFERENCED",
                            WordConformanceTier::Warning,
                            Some(part_name.clone()),
                            format!(
                                "unreferenced XML part malformed (ignored by strict processors): {:?}",
                                xe
                            ),
                        );
                    }
                }
            }
        }
    }

    let main_bytes = match pkg.part_bytes(&main_path) {
        Some(b) => b,
        None => return rep,
    };
    let main_xml = match docx4_xml::parse_xml_bytes(main_bytes, &xml_lim) {
        Ok(d) => d,
        Err(_) => return rep,
    };

    let mut known_comments = BTreeSet::new();
    if let Some(cb) = pkg.part_bytes("word/comments.xml") {
        if let Ok(cdoc) = docx4_xml::parse_xml_bytes(cb, &xml_lim) {
            for c in cdoc.root.child_elements() {
                if c.local_name() == "comment" {
                    if let Some(id) = c.attr("w:id") {
                        if !known_comments.insert(id.to_string()) {
                            rep.push(
                                "COMMENT_DUP_ID",
                                WordConformanceTier::EditRefusedCorrupt,
                                Some("word/comments.xml".to_string()),
                                format!("duplicate w:comment/@w:id '{}'", id),
                            );
                        }
                    }
                }
            }
        }
    }

    let mut known_footnotes = BTreeSet::new();
    if let Some(fb) = pkg.part_bytes("word/footnotes.xml") {
        if let Ok(fdoc) = docx4_xml::parse_xml_bytes(fb, &xml_lim) {
            for c in fdoc.root.child_elements() {
                if c.local_name() == "footnote" {
                    if let Some(id) = c.attr("w:id") {
                        known_footnotes.insert(id.to_string());
                    }
                }
            }
        }
    }
    let mut known_endnotes = BTreeSet::new();
    if let Some(eb) = pkg.part_bytes("word/endnotes.xml") {
        if let Ok(edoc) = docx4_xml::parse_xml_bytes(eb, &xml_lim) {
            for c in edoc.root.child_elements() {
                if c.local_name() == "endnote" {
                    if let Some(id) = c.attr("w:id") {
                        known_endnotes.insert(id.to_string());
                    }
                }
            }
        }
    }

    let mut known_styles = BTreeSet::new();
    if let Some(sb) = pkg.part_bytes("word/styles.xml") {
        if let Ok(sdoc) = docx4_xml::parse_xml_bytes(sb, &xml_lim) {
            for c in sdoc.root.child_elements() {
                if c.local_name() == "style" {
                    if let Some(sid) = c.attr("w:styleId") {
                        known_styles.insert(sid.to_string());
                    }
                }
            }
        }
    }

    audit_main_document_tree(
        &main_xml.root,
        &main_path,
        pkg.rels.get(&main_rels_name),
        &known_comments,
        &known_footnotes,
        &known_endnotes,
        &known_styles,
        &mut rep,
    );

    let mut sub_scratch = ValidationReport {
        worst_tier: WordConformanceTier::Clean,
        findings: Vec::new(),
    };
    let pg = part_graph::build_and_audit_part_graph(&pkg, &ct, true, &mut sub_scratch);
    let id_report = id_spaces::audit_package_id_spaces(&pkg, false, &mut sub_scratch);
    let media_lim = media_admission::MediaSafetyLimits::default();
    let mut media_inspected = 0usize;
    for rp in &pg.reachable_parts {
        if !rp.ends_with(".xml") && !rp.ends_with(".rels") {
            if let Some(pb) = pkg.part_bytes(rp) {
                let dm = ct.mime_for_part(rp).unwrap_or("");
                let m_info = media_admission::audit_media_part_admission(
                    rp,
                    dm,
                    pb,
                    &media_lim,
                    &mut sub_scratch,
                );
                if m_info.byte_len > 0 {
                    media_inspected += 1;
                }
            }
        }
    }
    let dml_stats = grammar_dml::audit_dml_and_omml_tree(
        &main_xml.root,
        &main_path,
        false,
        false,
        &mut sub_scratch,
    );
    let table_stats =
        table_rules::audit_story_tables(&main_xml.root, &main_path, false, false, &mut sub_scratch);
    let field_stats =
        field_rules::audit_story_fields(&main_xml.root, &main_path, false, false, &mut sub_scratch);
    let audited_items = id_report.unclosed_bookmarks.len()
        + id_report.comment_parent_cycles.len()
        + media_inspected
        + dml_stats.drawing_nodes
        + table_stats.tables.len()
        + field_stats.total_complex_fields;
    if audited_items == usize::MAX {
        return rep;
    }
    for f in sub_scratch.findings {
        if matches!(
            f.code,
            "OPC_PART_GRAPH_CYCLE"
                | "REL_CROSS_PART_ISOLATION_VIOLATION"
                | "STYLE_BASEDON_CYCLE"
                | "STYLE_CROSS_TYPE_BASEDON"
                | "COMMENT_EX_PARENT_CYCLE"
                | "NOTE_NESTED_REFERENCE_FORBIDDEN"
                | "TABLE_EMPTY_ROW"
                | "TABLE_NO_ROWS"
                | "TABLE_NON_POSITIVE_GRIDSPAN"
                | "FIELD_DUPLICATE_SEPARATE"
                | "FIELD_ORPHAN_SEPARATE"
                | "MEDIA_PIXEL_BUDGET_EXCEEDED"
                | "DML_NEGATIVE_EXTENT"
        ) {
            let dup = rep
                .findings
                .iter()
                .any(|ef| ef.code == f.code && ef.part == f.part);
            if !dup {
                rep.push(f.code, f.tier, f.part, f.detail);
            }
        }
    }

    rep
}

fn rels_for(part: &str) -> String {
    match part.rfind('/') {
        Some(i) => format!("{}/_rels/{}.rels", &part[..i], &part[i + 1..]),
        None => format!("_rels/{}.rels", part),
    }
}

fn base_dir_for(part: &str) -> String {
    match part.rfind('/') {
        Some(i) => part[..i].to_string(),
        None => String::new(),
    }
}

fn collect_undeclared_prefixes(
    el: &XmlElement,
    inherited: &BTreeSet<String>,
    part_name: &str,
    rep: &mut ValidationReport,
) {
    let mut scope = inherited.clone();
    for (k, _) in &el.attrs {
        if let Some(pfx) = k.strip_prefix("xmlns:") {
            scope.insert(pfx.to_string());
        }
    }
    if let Some((pfx, _)) = el.qname.split_once(':') {
        if !scope.contains(pfx) {
            rep.push(
                "XML_UNDECLARED_PREFIX",
                WordConformanceTier::OpenRefusedFatal,
                Some(part_name.to_string()),
                format!(
                    "undeclared XML namespace prefix '{}' on <{}>",
                    pfx, el.qname
                ),
            );
            return;
        }
    }
    for (k, _) in &el.attrs {
        if k == "xmlns" || k.starts_with("xmlns:") {
            continue;
        }
        if let Some((pfx, _)) = k.split_once(':') {
            if !scope.contains(pfx) {
                rep.push(
                    "XML_UNDECLARED_PREFIX",
                    WordConformanceTier::OpenRefusedFatal,
                    Some(part_name.to_string()),
                    format!(
                        "undeclared XML namespace prefix '{}' on attribute {}",
                        pfx, k
                    ),
                );
                return;
            }
        }
    }
    for c in el.child_elements() {
        collect_undeclared_prefixes(c, &scope, part_name, rep);
    }
}

#[allow(clippy::too_many_arguments)]
fn audit_main_document_tree(
    root: &XmlElement,
    part_name: &str,
    main_rels: Option<&docx4_opc::RelStore>,
    known_comments: &BTreeSet<String>,
    known_footnotes: &BTreeSet<String>,
    known_endnotes: &BTreeSet<String>,
    known_styles: &BTreeSet<String>,
    rep: &mut ValidationReport,
) {
    let mut docpr_ids = BTreeSet::new();
    let mut bookmark_ids = BTreeSet::new();
    let mut revision_ids = BTreeSet::new();
    let mut move_from_names = BTreeSet::new();
    let mut move_to_names = BTreeSet::new();
    let mut fld_depth = 0i32;

    let mut stack: Vec<(&XmlElement, bool, bool)> = vec![(root, false, false)];
    while let Some((el, in_del, in_fallback)) = stack.pop() {
        let local = el.local_name();
        let now_in_del = in_del || local == "del";

        if el.qname == "mc:AlternateContent" {
            let mut choice_taken = false;
            let children: Vec<&XmlElement> = el.child_elements().collect();
            for c in children.into_iter().rev() {
                let _ = c;
            }
            let fwd: Vec<&XmlElement> = el.child_elements().collect();
            let mut tagged = Vec::with_capacity(fwd.len());
            for c in fwd {
                if c.qname == "mc:Choice" {
                    let req = c.attr("Requires").unwrap_or("");
                    let supported = req.split_whitespace().all(|p| {
                        matches!(
                            p,
                            "wp" | "a"
                                | "wps"
                                | "wpg"
                                | "wpi"
                                | "wpc"
                                | "w14"
                                | "w15"
                                | "w16"
                                | "w16cid"
                                | "w16cex"
                                | "wp14"
                                | "v"
                        )
                    });
                    if !choice_taken && supported {
                        choice_taken = true;
                        tagged.push((c, now_in_del, in_fallback));
                    } else {
                        tagged.push((c, now_in_del, true));
                    }
                } else if c.qname == "mc:Fallback" {
                    tagged.push((c, now_in_del, in_fallback || choice_taken));
                } else {
                    tagged.push((c, now_in_del, in_fallback));
                }
            }
            for item in tagged.into_iter().rev() {
                stack.push(item);
            }
            continue;
        }

        match local {
            "headerReference" | "footerReference" => {
                if let Some(rid) = el.attr("r:id") {
                    let want_suffix = if local == "headerReference" {
                        "/header"
                    } else {
                        "/footer"
                    };
                    match main_rels.and_then(|s| s.by_id.get(&docx4_opc::RelId(rid.to_string()))) {
                        None => {
                            rep.push(
                                "SECT_DANGLING_HDRFTR_REF",
                                WordConformanceTier::OpenRefusedFatal,
                                Some(part_name.to_string()),
                                format!("{} references missing r:id '{}'", local, rid),
                            );
                        }
                        Some(rel) if !rel.rel_type.ends_with(want_suffix) => {
                            rep.push(
                                "REL_TYPE_MISMATCH",
                                WordConformanceTier::EditRefusedCorrupt,
                                Some(part_name.to_string()),
                                format!("{} r:id '{}' has wrong type {}", local, rid, rel.rel_type),
                            );
                        }
                        _ => {}
                    }
                }
            }
            "commentReference" | "commentRangeStart" => {
                if let Some(cid) = el.attr("w:id") {
                    if !known_comments.contains(cid) {
                        rep.push(
                            "COMMENT_DANGLING_REF",
                            WordConformanceTier::EditRefusedCorrupt,
                            Some(part_name.to_string()),
                            format!("{} references non-existent comment id '{}'", local, cid),
                        );
                    }
                }
            }
            "footnoteReference" => {
                if let Some(fid) = el.attr("w:id") {
                    if !known_footnotes.contains(fid) {
                        rep.push(
                            "NOTE_DANGLING_FOOTNOTE_REF",
                            WordConformanceTier::ContentLoss,
                            Some(part_name.to_string()),
                            format!("footnoteReference w:id '{}' missing in footnotes.xml", fid),
                        );
                    }
                }
            }
            "endnoteReference" => {
                if let Some(eid) = el.attr("w:id") {
                    if !known_endnotes.contains(eid) {
                        rep.push(
                            "NOTE_DANGLING_ENDNOTE_REF",
                            WordConformanceTier::ContentLoss,
                            Some(part_name.to_string()),
                            format!("endnoteReference w:id '{}' missing in endnotes.xml", eid),
                        );
                    }
                }
            }
            "docPr" if !in_fallback => {
                if let Some(id) = el.attr("id") {
                    if !docpr_ids.insert(id.to_string()) {
                        rep.push(
                            "DML_DUP_DOCPR_ID",
                            WordConformanceTier::Warning,
                            Some(part_name.to_string()),
                            format!("duplicate wp:docPr/@id '{}'", id),
                        );
                    }
                }
            }
            "bookmarkStart" => {
                if let Some(id) = el.attr("w:id") {
                    if !bookmark_ids.insert(id.to_string()) {
                        rep.push(
                            "BOOKMARK_DUP_ID",
                            WordConformanceTier::Warning,
                            Some(part_name.to_string()),
                            format!("duplicate bookmarkStart w:id '{}'", id),
                        );
                    }
                }
            }
            "ins" | "del" | "moveFrom" | "moveTo" => {
                if let Some(id) = el.attr("w:id") {
                    if !revision_ids.insert(id.to_string()) {
                        rep.push(
                            "REVISION_DUP_ID",
                            WordConformanceTier::Warning,
                            Some(part_name.to_string()),
                            format!("duplicate revision w:id '{}'", id),
                        );
                    }
                }
            }
            "moveFromRangeStart" => {
                if let Some(nm) = el.attr("w:name") {
                    move_from_names.insert(nm.to_string());
                }
            }
            "moveToRangeStart" => {
                if let Some(nm) = el.attr("w:name") {
                    move_to_names.insert(nm.to_string());
                }
            }
            "pStyle" | "rStyle" | "tblStyle" => {
                if let Some(sid) = el.attr("w:val") {
                    if !known_styles.is_empty() && !known_styles.contains(sid) {
                        rep.push(
                            "STYLE_UNKNOWN_REF",
                            WordConformanceTier::Warning,
                            Some(part_name.to_string()),
                            format!("{} references undefined styleId '{}'", local, sid),
                        );
                    }
                }
            }
            "fldChar" => match el.attr("w:fldCharType") {
                Some("begin") => fld_depth += 1,
                Some("end") => {
                    fld_depth -= 1;
                    if fld_depth < 0 {
                        rep.push(
                            "FIELD_UNBALANCED_END",
                            WordConformanceTier::EditRefusedCorrupt,
                            Some(part_name.to_string()),
                            "w:fldChar end without matching begin",
                        );
                        fld_depth = 0;
                    }
                }
                _ => {}
            },
            "tc" => {
                let has_block = el.child_elements().any(|c| {
                    matches!(
                        c.local_name(),
                        "p" | "tbl" | "sdt" | "altChunk" | "customXml"
                    )
                });
                if !has_block {
                    rep.push(
                        "TABLE_TC_NO_PARAGRAPH",
                        WordConformanceTier::Warning,
                        Some(part_name.to_string()),
                        "<w:tc> contains no <w:p> or block content",
                    );
                }
            }
            "delText" if !now_in_del => {
                rep.push(
                    "REV_DELTEXT_OUTSIDE_DEL",
                    WordConformanceTier::Warning,
                    Some(part_name.to_string()),
                    "<w:delText> placed outside <w:del> ancestor",
                );
            }
            "t" if now_in_del && el.qname == "w:t" => {
                rep.push(
                    "REV_T_INSIDE_DEL",
                    WordConformanceTier::Warning,
                    Some(part_name.to_string()),
                    "<w:t> placed inside <w:del> instead of <w:delText>",
                );
            }
            "pt" | "arcTo" | "off" | "ext" | "extent" | "posOffset" => {
                for (ak, av) in &el.attrs {
                    if matches!(ak.as_str(), "x" | "y" | "cx" | "cy" | "wR" | "hR")
                        && av.contains('.')
                        && av.parse::<f64>().is_ok()
                    {
                        let tier = if in_fallback {
                            WordConformanceTier::Warning
                        } else {
                            WordConformanceTier::EditRefusedCorrupt
                        };
                        rep.push(
                            "DML_FRACTIONAL_COORD",
                            tier,
                            Some(part_name.to_string()),
                            format!("fractional DrawingML coordinate {}='{}'", ak, av),
                        );
                    }
                }
            }
            _ => {}
        }

        let children: Vec<&XmlElement> = el.child_elements().collect();
        for c in children.into_iter().rev() {
            stack.push((c, now_in_del, in_fallback));
        }
    }

    if fld_depth != 0 {
        rep.push(
            "FIELD_UNBALANCED_BEGIN",
            WordConformanceTier::EditRefusedCorrupt,
            Some(part_name.to_string()),
            format!("{} unclosed w:fldChar begin marker(s)", fld_depth),
        );
    }

    if move_from_names != move_to_names {
        rep.push(
            "REV_MOVE_UNPAIRED",
            WordConformanceTier::ContentLoss,
            Some(part_name.to_string()),
            "unpaired moveFromRangeStart / moveToRangeStart container names",
        );
    }
}

pub fn validate_any_container_bytes(raw: &[u8], strict_mode: bool) -> ValidationReport {
    let verdict = recognizer::recognize_document_bytes(raw);
    match verdict.format {
        recognizer::RecognizedFormat::FlatOpcXml | recognizer::RecognizedFormat::WordMl2003Xml => {
            wordml2003_flatopc_validator::validate_flat_opc_or_wordml2003_xml(
                raw,
                &XmlLimits::default(),
            )
            .0
        }
        recognizer::RecognizedFormat::OdtOpenDocumentText
        | recognizer::RecognizedFormat::OdsOpenDocumentSheet
        | recognizer::RecognizedFormat::OdpOpenDocumentPresentation => {
            let mut rep = ValidationReport {
                worst_tier: WordConformanceTier::Clean,
                findings: Vec::new(),
            };
            let adm = odf_rtf_container_admission::validate_odf_archive_admission(raw);
            odf_rtf_container_admission::push_foreign_admission_to_report(&adm, &mut rep);
            rep
        }
        recognizer::RecognizedFormat::RtfDocument
        | recognizer::RecognizedFormat::RtfOutlookLzfu => {
            let mut rep = ValidationReport {
                worst_tier: WordConformanceTier::Clean,
                findings: Vec::new(),
            };
            let adm = odf_rtf_container_admission::validate_rtf_stream_admission(raw);
            odf_rtf_container_admission::push_foreign_admission_to_report(&adm, &mut rep);
            rep
        }
        _ => {
            if strict_mode {
                deep_suite_orchestrator::run_deep_bundle_from_bytes(
                    raw,
                    ValidationProfile::IsoStrictConformance,
                )
                .0
            } else {
                validate_docx_bytes(raw)
            }
        }
    }
}

pub fn validate_story_xml_pull_stream(part_name: &str, xml_bytes: &[u8]) -> ValidationReport {
    validate_story_xml_pull_stream_detailed(part_name, xml_bytes).0
}

pub fn validate_story_xml_pull_stream_detailed(
    part_name: &str,
    xml_bytes: &[u8],
) -> (
    ValidationReport,
    streaming_fsm_bridge::StreamingStoryFsmReport,
) {
    let mut rep = ValidationReport {
        worst_tier: WordConformanceTier::Clean,
        findings: Vec::new(),
    };
    let stats = streaming_fsm_bridge::validate_wml_story_pull_fsm(
        part_name,
        xml_bytes,
        &XmlLimits::default(),
        &mut rep,
    );
    (rep, stats)
}

pub fn fingerprint_package_determinism(
    zip_bytes: &[u8],
) -> Option<package_determinism_canonical_audit::CanonicalPackageFingerprint> {
    let mut rep = ValidationReport {
        worst_tier: WordConformanceTier::Clean,
        findings: Vec::new(),
    };
    package_determinism_canonical_audit::compute_canonical_package_fingerprint(zip_bytes, &mut rep)
}

pub fn compare_packages_canonical_delta(
    left_zip: &[u8],
    right_zip: &[u8],
) -> Option<package_determinism_canonical_audit::SemanticPackageDelta> {
    package_determinism_canonical_audit::diff_packages_semantically(left_zip, right_zip)
}

pub(crate) fn collect_el_text(el: &XmlElement) -> String {
    let mut s = String::new();
    for ch in &el.children {
        match ch {
            docx4_xml::XmlNode::Text(t) => s.push_str(t),
            docx4_xml::XmlNode::Element(sub) => s.push_str(&collect_el_text(sub)),
        }
    }
    s
}

pub(crate) fn is_story_xml_part(name: &str) -> bool {
    name == "word/document.xml"
        || name == "word/footnotes.xml"
        || name == "word/endnotes.xml"
        || name == "word/comments.xml"
        || (name.starts_with("word/header") && name.ends_with(".xml"))
        || (name.starts_with("word/footer") && name.ends_with(".xml"))
}

pub fn enforce_roundtrip_conservation_gate(
    before_docx: &[u8],
    after_docx: &[u8],
) -> incremental_package_diff_validator::RoundTripGateVerdict {
    let gate = incremental_package_diff_validator::RoundTripFidelityGate::default();
    incremental_package_diff_validator::verify_roundtrip_fidelity_gate(
        before_docx,
        after_docx,
        &gate,
    )
}
