use crate::accessibility_wcag_checker::{
    validate_wcag_and_pdfua_accessibility, WcagAccessibilityAudit,
};
use crate::altchunk_subdoc_merge_rules::{
    validate_altchunks_and_subdocuments, AltChunkSubDocAudit,
};
use crate::bibliography_citation_validator::{
    validate_bibliography_and_citations, BibliographyAuditSummary,
};
use crate::budget_tracker::{
    audit_package_candidate_budgets, CandidateBudgetAccounting, CandidateBudgetLimits,
};
use crate::chart_data_formula_rules::{
    validate_chart_series_axes_and_formulas, ChartDataFormulaAudit,
};
use crate::chart_diagram_validator::{
    validate_package_charts_and_diagrams, ChartDiagramAuditSummary,
};
use crate::content_types_manifest_rules::{
    validate_content_types_manifest_deep, ContentTypesManifestAudit,
};
use crate::custom_xml_schema_binding_rules::{
    validate_custom_xml_schema_and_bindings, CustomXmlSchemaBindingAudit,
};
use crate::dml_anchor_wrap_validator::{validate_dml_anchors_and_wrapping, DmlAnchorWrapAudit};
use crate::dml_effect_3d_validator::{validate_dml_effects_and_3d, DmlEffects3dAudit};
use crate::dml_preset_geom_validator::{validate_dml_geometries_in_package, DmlGeometryAudit};
use crate::docprops_metadata_validator::{validate_docprops_metadata_parts, DocPropsMetadataAudit};
use crate::drawingml_fill_line_rules::{
    validate_drawingml_fills_and_lines, DrawingMlFillLineAudit,
};
use crate::drawingml_shape_text_rules::{
    validate_drawingml_shape_text_bodies, DrawingMlShapeTextAudit,
};
use crate::drawingml_table_style_rules::{
    validate_drawingml_tables_and_styles, DrawingMlTableAudit,
};
use crate::field_switch_syntax_validator::{
    validate_field_switches_and_pictures, FieldSwitchSyntaxAudit,
};
use crate::font_odttf_validator::{validate_package_fonts_and_odttf, FontTableAuditSummary};
use crate::font_panose_unicode_sig_rules::{
    validate_font_panose_and_signatures, FontPanoseSigAudit,
};
use crate::footnote_numbering_restart_rules::{
    validate_note_numbering_schedules, NoteNumberingScheduleAudit,
};
use crate::glossary_isolation_rules::{validate_package_glossary_isolation, GlossaryAuditSummary};
use crate::header_footer_field_page_rules::{
    validate_header_footer_pagination_fields, HeaderFooterPaginationFieldAudit,
};
use crate::hyperlink_bookmark_anchor_rules::{
    validate_hyperlinks_bookmarks_and_crossrefs, HyperlinkBookmarkAudit,
};
use crate::link_accessibility_audit::{
    audit_package_links_and_accessibility, LinkAndAccessibilityAudit,
};
use crate::list_numbering_fsm_validator::{
    validate_list_numbering_state_machine, ListNumberingFsmAudit,
};
use crate::list_override_counter_simulator::{
    simulate_and_audit_list_counters, ListCounterSimulationReport,
};
use crate::macro_vba_signature_validator::{
    validate_macros_vba_and_signatures, MacroVbaSignatureAudit,
};
use crate::math_font_unicode_range_rules::{
    validate_math_unicode_and_sym_elements, MathUnicodeFontAudit,
};
use crate::mc_alternate_content_rules::{validate_markup_compatibility_rules, MarkupCompatAudit};
use crate::media_exif_dpi_icc_validator::{
    audit_package_media_exif_dpi_and_icc, ImageColorDpiMetadata,
};
use crate::media_workspace_crossref::{validate_media_workspace_crossrefs, MediaWorkspaceAudit};
use crate::notes_endnotes_rules::{validate_footnotes_and_endnotes, NotesEndnotesAudit};
use crate::numbering_style_crossref::{
    validate_styles_and_numbering_crossrefs, StyleNumberingCrossRefSummary,
};
use crate::ole_compound_inspector::{validate_embedded_ole_containers, CfbDeepInspection};
use crate::omml_math_validator::{validate_package_omml_math, OmmlAuditSummary};
use crate::omml_structural_arity_rules::{
    validate_omml_structural_arity, OmmlStructuralArityAudit,
};
use crate::page_geometry_column_solver_audit::{
    solve_and_audit_section_page_geometries, ResolvedSectionGeometry,
};
use crate::paragraph_run_prop_validator::{
    validate_paragraph_and_run_properties, ParagraphRunPropAudit,
};
use crate::part_ownership::{audit_package_part_ownership, OwnershipAuditSummary};
use crate::png_jpeg_gif_bmp_probe::{validate_package_raster_streams, RasterStreamDiagnostic};
use crate::relationship_graph_invariants::{
    validate_relationship_graph_invariants, RelationshipInvariantsAudit,
};
use crate::revision_comment_people_rules::{
    validate_revisions_comments_and_people, RevisionCommentPeopleAudit,
};
use crate::ruby_bidi_eastasian_rules::{
    validate_ruby_bidi_and_east_asian_rules, RubyBidiEastAsianAudit,
};
use crate::sdt_customxml_validator::{
    validate_package_sdts_and_customxml, SdtCustomXmlAuditSummary,
};
use crate::sect_header_footer_rules::{audit_package_sections_and_headers, SectionChainAudit};
use crate::section_page_border_grid_rules::{
    validate_section_page_borders_and_grids, SectionPageBorderGridAudit,
};
use crate::settings_compat_validator::{validate_settings_and_web_settings, SettingsCompatAudit};
use crate::shape_connector_routing_rules::{
    validate_shape_connectors_and_routing, ConnectorRoutingAudit,
};
use crate::smartart_diagram_graph_rules::{
    validate_smartart_diagram_graphs, SmartArtDiagramGraphAudit,
};
use crate::strict_iso29500_fsm::{validate_iso29500_strict_automaton, StrictIso29500Audit};
use crate::strict_transitional_migration_auditor::{
    audit_strict_migration_readiness, StrictMigrationReadiness,
};
use crate::style_conditional_cascade_rules::{
    validate_style_conditional_cascade, StyleConditionalCascadeAudit,
};
use crate::table_cell_formula_eval_rules::{
    validate_table_formula_expressions_in_package, TableFormulaEvalAudit,
};
use crate::table_grid_border_validator::{validate_table_grids_and_borders, TableGridBorderAudit};
use crate::textbox_shape_story_rules::{
    validate_textbox_and_shape_stories, TextboxShapeStoryAudit,
};
use crate::theme_color_validator::{validate_package_themes_and_colors, ThemeAuditSummary};
use crate::tiff_bigtiff_probe::{validate_tiff_media_part, TiffAdmissionProbe};
use crate::transitional_wml_fsm::{validate_transitional_wml_automaton, TransitionalFsmAudit};
use crate::uri_resolution::{audit_package_uri_resolution, UriResolutionAudit};
use crate::vml_ole_form_rules::{validate_vml_ole_and_legacy_forms, VmlOleFormAudit};
use crate::webp_emf_wmf_cgm_probe::{validate_package_vector_and_webp_streams, VectorOrWebpProbe};
use crate::wml_drawing_zorder_overlap_audit::{
    validate_drawing_zorder_and_overlaps, DrawingZOrderAudit,
};
use crate::word_extensions_w14_w16_rules::{
    validate_word_w14_to_w16_extensions, WordExtensionsAudit,
};
use crate::xml_namespace_lexical_rules::{
    validate_xml_lexical_and_namespace_hygiene, XmlLexicalHygieneAudit,
};
use crate::{ValidationProfile, ValidationReport, WordConformanceTier};
use docx4_opc::{OpcPackage, PackageLimits};
use docx4_xml::XmlLimits;

#[derive(Debug, Clone)]
pub struct DeepSubsystemAuditBundle {
    pub budgets: CandidateBudgetAccounting,
    pub ownership: OwnershipAuditSummary,
    pub uri_resolution: UriResolutionAudit,
    pub content_types: ContentTypesManifestAudit,
    pub rel_invariants: RelationshipInvariantsAudit,
    pub xml_lexical: XmlLexicalHygieneAudit,
    pub sections: SectionChainAudit,
    pub page_borders_grids: SectionPageBorderGridAudit,
    pub section_geometries: Vec<ResolvedSectionGeometry>,
    pub hdr_ftr_fields: HeaderFooterPaginationFieldAudit,
    pub glossary: GlossaryAuditSummary,
    pub sdts_customxml: SdtCustomXmlAuditSummary,
    pub customxml_schemas: CustomXmlSchemaBindingAudit,
    pub revisions_comments: RevisionCommentPeopleAudit,
    pub notes_endnotes: NotesEndnotesAudit,
    pub note_schedules: NoteNumberingScheduleAudit,
    pub vml_ole_forms: VmlOleFormAudit,
    pub settings_compat: SettingsCompatAudit,
    pub styles_numbering_xref: StyleNumberingCrossRefSummary,
    pub style_cascade: StyleConditionalCascadeAudit,
    pub list_fsm: ListNumberingFsmAudit,
    pub list_simulation: ListCounterSimulationReport,
    pub ppr_rpr: ParagraphRunPropAudit,
    pub ruby_bidi: RubyBidiEastAsianAudit,
    pub table_grids: TableGridBorderAudit,
    pub table_formulas: TableFormulaEvalAudit,
    pub field_switches: FieldSwitchSyntaxAudit,
    pub hyperlinks_bookmarks: HyperlinkBookmarkAudit,
    pub bibliography: BibliographyAuditSummary,
    pub themes: ThemeAuditSummary,
    pub dml_anchors: DmlAnchorWrapAudit,
    pub dml_geoms: DmlGeometryAudit,
    pub dml_effects_3d: DmlEffects3dAudit,
    pub dml_fills_lines: DrawingMlFillLineAudit,
    pub dml_shape_text: DrawingMlShapeTextAudit,
    pub dml_tables: DrawingMlTableAudit,
    pub dml_connectors: ConnectorRoutingAudit,
    pub dml_zorder: DrawingZOrderAudit,
    pub textboxes: TextboxShapeStoryAudit,
    pub charts_diagrams: ChartDiagramAuditSummary,
    pub chart_formulas: ChartDataFormulaAudit,
    pub smartart_graphs: SmartArtDiagramGraphAudit,
    pub omml_math: OmmlAuditSummary,
    pub omml_arity: OmmlStructuralArityAudit,
    pub math_unicode: MathUnicodeFontAudit,
    pub fonts_odttf: FontTableAuditSummary,
    pub font_panose: FontPanoseSigAudit,
    pub altchunks: AltChunkSubDocAudit,
    pub docprops: DocPropsMetadataAudit,
    pub macros_dsig: MacroVbaSignatureAudit,
    pub transitional_fsm: TransitionalFsmAudit,
    pub strict_fsm: StrictIso29500Audit,
    pub strict_migration: StrictMigrationReadiness,
    pub markup_compat: MarkupCompatAudit,
    pub w14_w16_ext: WordExtensionsAudit,
    pub media_workspace: MediaWorkspaceAudit,
    pub raster_probes: Vec<(String, RasterStreamDiagnostic)>,
    pub vector_webp_probes: Vec<(String, VectorOrWebpProbe)>,
    pub tiff_probes: Vec<(String, TiffAdmissionProbe)>,
    pub media_exif_dpi: Vec<ImageColorDpiMetadata>,
    pub embedded_cfb: Vec<(String, CfbDeepInspection)>,
    pub links_a11y: LinkAndAccessibilityAudit,
    pub wcag: WcagAccessibilityAudit,
}

pub fn run_all_deep_subsystem_validators(
    pkg: &OpcPackage,
    profile: ValidationProfile,
    rep: &mut ValidationReport,
) -> DeepSubsystemAuditBundle {
    let strict_mode = matches!(
        profile,
        ValidationProfile::IsoStrictConformance | ValidationProfile::AuthoringPreSave
    );
    let force_iso_strict = profile == ValidationProfile::IsoStrictConformance
        && docx4_opc::is_strict_ooxml_package(pkg);
    let emit_a11y = profile == ValidationProfile::AuthoringPreSave;

    let xml_limits = XmlLimits::default();
    let budget_limits = if strict_mode {
        CandidateBudgetLimits::strict_conformance_profile()
    } else {
        CandidateBudgetLimits::word_desktop_default()
    };

    let budgets = audit_package_candidate_budgets(pkg, &xml_limits, &budget_limits, rep);
    let ownership = audit_package_part_ownership(pkg, strict_mode, rep);
    let uri_resolution = audit_package_uri_resolution(pkg, strict_mode, rep);
    let content_types = validate_content_types_manifest_deep(pkg, &xml_limits, strict_mode, rep);
    let rel_invariants = validate_relationship_graph_invariants(pkg, &xml_limits, strict_mode, rep);
    let xml_lexical =
        validate_xml_lexical_and_namespace_hygiene(pkg, &xml_limits, strict_mode, rep);
    let sections = audit_package_sections_and_headers(pkg, &xml_limits, strict_mode, rep);
    let page_borders_grids = validate_section_page_borders_and_grids(pkg, &xml_limits, rep);
    let section_geometries = solve_and_audit_section_page_geometries(pkg, &xml_limits, rep);
    let hdr_ftr_fields = validate_header_footer_pagination_fields(pkg, &xml_limits, rep);
    let glossary = validate_package_glossary_isolation(pkg, &xml_limits, strict_mode, rep);
    let sdts_customxml = validate_package_sdts_and_customxml(pkg, &xml_limits, strict_mode, rep);
    let customxml_schemas =
        validate_custom_xml_schema_and_bindings(pkg, &xml_limits, strict_mode, rep);
    let revisions_comments =
        validate_revisions_comments_and_people(pkg, &xml_limits, strict_mode, rep);
    let notes_endnotes = validate_footnotes_and_endnotes(pkg, &xml_limits, strict_mode, rep);
    let note_schedules = validate_note_numbering_schedules(pkg, &xml_limits, rep);
    let vml_ole_forms = validate_vml_ole_and_legacy_forms(pkg, &xml_limits, force_iso_strict, rep);
    let settings_compat =
        validate_settings_and_web_settings(pkg, &xml_limits, force_iso_strict, rep);
    let styles_numbering_xref = validate_styles_and_numbering_crossrefs(pkg, &xml_limits, rep);
    let style_cascade = validate_style_conditional_cascade(pkg, &xml_limits, strict_mode, rep);
    let list_fsm = validate_list_numbering_state_machine(pkg, &xml_limits, strict_mode, rep);
    let list_simulation = simulate_and_audit_list_counters(pkg, &xml_limits, strict_mode, rep);
    let ppr_rpr = validate_paragraph_and_run_properties(pkg, &xml_limits, strict_mode, rep);
    let ruby_bidi = validate_ruby_bidi_and_east_asian_rules(pkg, &xml_limits, rep);
    let table_grids = validate_table_grids_and_borders(pkg, &xml_limits, strict_mode, rep);
    let table_formulas = validate_table_formula_expressions_in_package(pkg, &xml_limits, rep);
    let field_switches = validate_field_switches_and_pictures(pkg, &xml_limits, strict_mode, rep);
    let hyperlinks_bookmarks =
        validate_hyperlinks_bookmarks_and_crossrefs(pkg, &xml_limits, strict_mode, rep);
    let bibliography = validate_bibliography_and_citations(pkg, &xml_limits, strict_mode, rep);
    let themes = validate_package_themes_and_colors(pkg, &xml_limits, strict_mode, rep);
    let dml_anchors = validate_dml_anchors_and_wrapping(pkg, &xml_limits, strict_mode, rep);
    let dml_geoms = validate_dml_geometries_in_package(pkg, &xml_limits, rep);
    let dml_effects_3d = validate_dml_effects_and_3d(pkg, &xml_limits, rep);
    let dml_fills_lines = validate_drawingml_fills_and_lines(pkg, &xml_limits, strict_mode, rep);
    let dml_shape_text = validate_drawingml_shape_text_bodies(pkg, &xml_limits, rep);
    let dml_tables = validate_drawingml_tables_and_styles(pkg, &xml_limits, rep);
    let dml_connectors = validate_shape_connectors_and_routing(pkg, &xml_limits, strict_mode, rep);
    let dml_zorder = validate_drawing_zorder_and_overlaps(pkg, &xml_limits, strict_mode, rep);
    let textboxes = validate_textbox_and_shape_stories(pkg, &xml_limits, strict_mode, rep);
    let charts_diagrams = validate_package_charts_and_diagrams(pkg, &xml_limits, rep);
    let chart_formulas =
        validate_chart_series_axes_and_formulas(pkg, &xml_limits, strict_mode, rep);
    let smartart_graphs = validate_smartart_diagram_graphs(pkg, &xml_limits, strict_mode, rep);
    let omml_math = validate_package_omml_math(pkg, &xml_limits, rep);
    let omml_arity = validate_omml_structural_arity(pkg, &xml_limits, strict_mode, rep);
    let math_unicode = validate_math_unicode_and_sym_elements(pkg, &xml_limits, rep);
    let fonts_odttf = validate_package_fonts_and_odttf(pkg, &xml_limits, rep);
    let font_panose = validate_font_panose_and_signatures(pkg, &xml_limits, rep);
    let altchunks = validate_altchunks_and_subdocuments(pkg, &xml_limits, force_iso_strict, rep);
    let docprops = validate_docprops_metadata_parts(pkg, &xml_limits, strict_mode, rep);
    let macros_dsig = validate_macros_vba_and_signatures(pkg, &xml_limits, rep);
    let transitional_fsm = validate_transitional_wml_automaton(pkg, &xml_limits, strict_mode, rep);
    let strict_fsm = validate_iso29500_strict_automaton(pkg, &xml_limits, force_iso_strict, rep);
    let strict_migration = audit_strict_migration_readiness(pkg, &xml_limits, rep);
    let markup_compat = validate_markup_compatibility_rules(pkg, &xml_limits, strict_mode, rep);
    let w14_w16_ext = validate_word_w14_to_w16_extensions(pkg, &xml_limits, strict_mode, rep);
    let media_workspace = validate_media_workspace_crossrefs(pkg, &xml_limits, strict_mode, rep);
    let raster_probes = validate_package_raster_streams(pkg, rep);
    let vector_webp_probes = validate_package_vector_and_webp_streams(pkg, rep);

    let mut tiff_probes = Vec::new();
    for (part_name, payload) in &pkg.entries {
        let low = part_name.to_ascii_lowercase();
        if low.ends_with(".tif") || low.ends_with(".tiff") {
            if let Some(tp) = validate_tiff_media_part(part_name, payload.bytes(), rep) {
                tiff_probes.push((part_name.clone(), tp));
            }
        }
    }

    let media_exif_dpi = audit_package_media_exif_dpi_and_icc(pkg, rep);
    let embedded_cfb = validate_embedded_ole_containers(pkg, strict_mode, rep);
    let links_a11y = audit_package_links_and_accessibility(pkg, &xml_limits, rep);
    let wcag = validate_wcag_and_pdfua_accessibility(pkg, &xml_limits, emit_a11y, rep);

    DeepSubsystemAuditBundle {
        budgets,
        ownership,
        uri_resolution,
        content_types,
        rel_invariants,
        xml_lexical,
        sections,
        page_borders_grids,
        section_geometries,
        hdr_ftr_fields,
        glossary,
        sdts_customxml,
        customxml_schemas,
        revisions_comments,
        notes_endnotes,
        note_schedules,
        vml_ole_forms,
        settings_compat,
        styles_numbering_xref,
        style_cascade,
        list_fsm,
        list_simulation,
        ppr_rpr,
        ruby_bidi,
        table_grids,
        table_formulas,
        field_switches,
        hyperlinks_bookmarks,
        bibliography,
        themes,
        dml_anchors,
        dml_geoms,
        dml_effects_3d,
        dml_fills_lines,
        dml_shape_text,
        dml_tables,
        dml_connectors,
        dml_zorder,
        textboxes,
        charts_diagrams,
        chart_formulas,
        smartart_graphs,
        omml_math,
        omml_arity,
        math_unicode,
        fonts_odttf,
        font_panose,
        altchunks,
        docprops,
        macros_dsig,
        transitional_fsm,
        strict_fsm,
        strict_migration,
        markup_compat,
        w14_w16_ext,
        media_workspace,
        raster_probes,
        vector_webp_probes,
        tiff_probes,
        media_exif_dpi,
        embedded_cfb,
        links_a11y,
        wcag,
    }
}

pub fn run_deep_bundle_from_bytes(
    bytes: &[u8],
    profile: ValidationProfile,
) -> (ValidationReport, Option<DeepSubsystemAuditBundle>) {
    let mut rep = crate::validate_docx_bytes(bytes);
    let pkg = match OpcPackage::open(bytes, &PackageLimits::word_reader_compatible()) {
        Ok(p) => p,
        Err(_) => return (rep, None),
    };
    let mut extra = ValidationReport {
        worst_tier: WordConformanceTier::Clean,
        findings: Vec::new(),
    };
    let bundle = run_all_deep_subsystem_validators(&pkg, profile, &mut extra);
    if profile != ValidationProfile::WordDesktopEmpirical {
        for f in extra.findings {
            let dup = rep
                .findings
                .iter()
                .any(|e| e.code == f.code && e.part == f.part && e.detail == f.detail);
            if !dup {
                rep.push(f.code, f.tier, f.part, f.detail);
            }
        }
    }
    (rep, Some(bundle))
}
