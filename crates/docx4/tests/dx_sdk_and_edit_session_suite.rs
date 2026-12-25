// SPDX-License-Identifier: MIT OR Apache-2.0

use docx4::prelude::*;
use docx4::{default_heading_props, Docx, PdfExportOptions, TrueTypeFontRegistry};

#[test]
fn paragraph_builder_populates_props_runs_and_summary_mask() {
    let para = ParagraphBuilder::new()
        .style_id("Heading1")
        .align(docx4::Justification::Center)
        .spacing(240, 120)
        .indent_left(360)
        .keep_next(true)
        .page_break_before(true)
        .text("Intro ")
        .styled_run("Bold Accent", true, true, Some(28), Some("#1F4E79"))
        .build();

    assert!(para.props.present);
    assert_eq!(para.props.style_id.as_deref(), Some("Heading1"));
    assert_eq!(para.props.justification, Some(docx4::Justification::Center));
    assert_eq!(para.props.space_before, Some(Twip(240)));
    assert_eq!(para.props.space_after, Some(Twip(120)));
    assert_eq!(para.props.indent_left, Some(Twip(360)));
    assert_eq!(para.props.keep_next, Some(true));
    assert_eq!(para.props.page_break_before, Some(true));
    assert_eq!(para.inlines.len(), 2);
}

#[test]
fn table_builder_constructs_header_rows_and_column_grid() {
    let tbl = TableBuilder::new(&[2400, 3600, 3000])
        .style_id("TableGrid")
        .header_row(&["Metric", "Value", "Unit"])
        .row(&["Throughput", "490", "MB/s"])
        .row(&["Latency", "0.18", "ms"])
        .build();

    assert_eq!(tbl.extract_props().style_id.as_deref(), Some("TableGrid"));
    assert_eq!(tbl.tbl_grid, vec![Twip(2400), Twip(3600), Twip(3000)]);
    assert_eq!(tbl.rows.len(), 3);
    assert!(tbl.rows[0].is_header);
    assert!(!tbl.rows[1].is_header);
    assert_eq!(tbl.rows[1].cells.len(), 3);
}

#[test]
fn edit_session_supports_undo_redo_relayout_render_pdf_and_save() {
    let base = Docx::builder()
        .heading1("Initial Heading")
        .paragraph("Initial body text.")
        .build()
        .expect("build base docx");

    let mut session = EditSession::from_docx(base);
    let initial_blocks = session.docx().document.body.blocks.len();
    assert!(!session.can_undo());
    assert!(!session.can_redo());

    let p_idx = session.append_paragraph(
        ParagraphBuilder::new()
            .text("Appended paragraph via EditSession")
            .build(),
    );
    assert_eq!(p_idx, initial_blocks);
    assert!(session.can_undo());
    assert!(!session.can_redo());

    let t_idx = session.append_table(
        TableBuilder::new(&[3000, 3000])
            .header_row(&["ColA", "ColB"])
            .row(&["1", "2"])
            .build(),
    );
    assert_eq!(t_idx, initial_blocks + 1);

    session
        .replace_paragraph_text(p_idx, "Updated paragraph text")
        .expect("replace text");
    assert!(session
        .docx()
        .plain_text_body()
        .contains("Updated paragraph text"));

    assert!(session.undo());
    assert!(session
        .docx()
        .plain_text_body()
        .contains("Appended paragraph via EditSession"));
    assert!(session.can_redo());

    assert!(session.redo());
    assert!(session
        .docx()
        .plain_text_body()
        .contains("Updated paragraph text"));

    let removed = session.remove_block(t_idx);
    assert!(removed.is_some());
    assert_eq!(
        session.docx().document.body.blocks.len(),
        initial_blocks + 1
    );
    assert!(session.undo());
    assert_eq!(
        session.docx().document.body.blocks.len(),
        initial_blocks + 2
    );

    let err_oor = session.replace_paragraph_text(999, "boom").unwrap_err();
    assert_eq!(err_oor.code, "E_EDIT_OUT_OF_RANGE");

    let err_not_p = session.replace_paragraph_text(t_idx, "boom").unwrap_err();
    assert_eq!(err_not_p.code, "E_EDIT_NOT_PARAGRAPH");

    let fonts = TrueTypeFontRegistry::load_system_word_compatible_defaults();
    let laid = session.relayout(&fonts, MarkupViewMode::AllMarkup);
    assert!(!laid.pages.is_empty());

    let opts = RenderOptions::default()
        .dpi(96)
        .threads(2)
        .markup_mode(MarkupViewMode::AllMarkup)
        .page_range(0, 1);
    let pix = session.render_pixmaps(&fonts, opts);
    assert_eq!(pix.len(), 1);
    assert!(pix[0].width > 100 && pix[0].height > 100);

    let pdf = session
        .export_pdf_bytes(&fonts, &PdfExportOptions::default())
        .expect("pdf export");
    assert!(pdf.starts_with(b"%PDF-1.7\n"));

    let saved = session.save_bytes().expect("save edited docx");
    let reopened = Docx::open_bytes(&saved).expect("reopen edited docx");
    assert!(reopened
        .plain_text_body()
        .contains("Updated paragraph text"));
}

#[test]
fn docx_error_span_and_heading_props_format_cleanly() {
    let err = DocxError::new(
        "E_SCHEMA_BAD_ATTR",
        "negative extent attribute",
        "Use positive EMU extents.",
    )
    .with_span(
        "word/document.xml",
        Some(1024),
        Some("w:document/w:body/w:p[1]/w:r[1]/w:drawing".to_string()),
    );
    let rendered = err.to_string();
    assert!(rendered.contains("[E_SCHEMA_BAD_ATTR]"));
    assert!(rendered.contains("word/document.xml@1024"));
    assert!(rendered.contains("<w:document/w:body/w:p[1]/w:r[1]/w:drawing>"));
    assert!(rendered.contains("Use positive EMU extents."));

    let hp = default_heading_props("Heading2");
    assert!(hp.present);
    assert_eq!(hp.keep_next, Some(true));
    assert_eq!(hp.style_id.as_deref(), Some("Heading2"));
}

#[test]
fn render_options_clamps_dpi_and_threads() {
    let lo = RenderOptions::default().dpi(10).threads(0);
    assert_eq!(lo.dpi, 36);
    assert_eq!(lo.threads, 1);

    let hi = RenderOptions::default().dpi(2400).threads(8);
    assert_eq!(hi.dpi, 600);
    assert_eq!(hi.threads, 8);
}

#[test]
fn diff_and_three_way_merge_detect_modifications_and_resolve_conflicts() {
    let base = Docx::builder()
        .heading1("Contract Agreement")
        .paragraph("Clause 1: Delivery shall occur within 30 calendar days.")
        .paragraph("Clause 2: Governing law is the Republic of Korea.")
        .build()
        .unwrap();

    let ours = Docx::builder()
        .heading1("Contract Agreement")
        .paragraph("Clause 1: Delivery shall occur within 15 business days.")
        .paragraph("Clause 2: Governing law is the Republic of Korea.")
        .paragraph("Clause 3: Confidentiality survives for 5 years.")
        .build()
        .unwrap();

    let theirs = Docx::builder()
        .heading1("Contract Agreement")
        .paragraph("Clause 1: Delivery shall occur within 45 calendar days.")
        .paragraph("Clause 2: Governing law is Singapore.")
        .build()
        .unwrap();

    let diff = base.diff_against(&ours);
    assert!(!diff.is_identical());
    assert_eq!(diff.modified_blocks, 1);
    assert_eq!(diff.inserted_blocks, 1);
    assert!(diff.equal_blocks >= 2);

    let same = base.diff_against(&base);
    assert!(same.is_identical());

    let merged_ours = docx4::three_way_merge(
        &base.document,
        &ours.document,
        &theirs.document,
        docx4::ConflictPolicy::PreferOurs,
    );
    assert_eq!(merged_ours.conflicts.len(), 1);
    assert_eq!(merged_ours.conflicts[0].base_index, 1);
    let combined_text: String = merged_ours
        .merged_blocks
        .iter()
        .map(docx4::block_plain_text)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(combined_text.contains("15 business days"));
    assert!(combined_text.contains("Singapore"));
    assert!(combined_text.contains("Confidentiality"));

    let merged_markers = docx4::three_way_merge(
        &base.document,
        &ours.document,
        &theirs.document,
        docx4::ConflictPolicy::EmitConflictMarkers,
    );
    let marker_text: String = merged_markers
        .merged_blocks
        .iter()
        .map(docx4::block_plain_text)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(marker_text.contains("<<<<<<< OURS"));
    assert!(marker_text.contains(">>>>>>> THEIRS"));
}

#[test]
fn accessibility_auditor_checks_contrast_headings_and_table_headers() {
    assert!((docx4::wcag_contrast_ratio([0, 0, 0], [255, 255, 255]) - 21.0).abs() < 0.01);
    assert!((docx4::wcag_contrast_ratio([255, 255, 255], [255, 255, 255]) - 1.0).abs() < 0.01);

    let base = Docx::builder().build().unwrap();
    let mut session = EditSession::from_docx(base);
    session.append_paragraph(
        ParagraphBuilder::new()
            .style_id("Heading1")
            .text("Top Heading")
            .build(),
    );
    session.append_paragraph(
        ParagraphBuilder::new()
            .style_id("Heading3")
            .styled_run(
                "Low contrast skipped heading",
                false,
                false,
                Some(22),
                Some("EEEEEE"),
            )
            .build(),
    );
    session.append_table(
        TableBuilder::new(&[2400, 2400])
            .row(&["A", "B"])
            .row(&["1", "2"])
            .build(),
    );

    let rep = session.docx().audit_accessibility();
    assert!(!rep.is_wcag_aa_compliant());
    assert!(rep
        .issues
        .iter()
        .any(|i| i.code == "WCAG_1_3_1_HEADING_SKIP"));
    assert!(rep
        .issues
        .iter()
        .any(|i| i.code == "WCAG_1_4_3_LOW_CONTRAST"));
    assert!(rep
        .issues
        .iter()
        .any(|i| i.code == "WCAG_1_3_1_MISSING_TBL_HEADER"));
    assert!(rep.score_percent < 100);
    assert!(rep.structure_tree.iter().any(|n| n.role == "H1"));
    assert!(rep.structure_tree.iter().any(|n| n.role == "Table"));
}

#[test]
fn template_engine_expands_scalars_pipes_conditionals_and_repeating_table_rows() {
    use docx4::{TemplateContext, TemplateValue};
    use std::collections::BTreeMap;

    let base = Docx::builder().build().unwrap();
    let mut session = EditSession::from_docx(base);
    session.append_paragraph(
        ParagraphBuilder::new()
            .text("Invoice for {{customer | upper}} — Total: {{total | currency}} ({{note | default:N/A}})")
            .build(),
    );
    session.append_paragraph(
        ParagraphBuilder::new()
            .text("{{#if show_discount}}")
            .build(),
    );
    session.append_paragraph(
        ParagraphBuilder::new()
            .text("VIP Discount Applied: {{discount}}%")
            .build(),
    );
    session.append_paragraph(ParagraphBuilder::new().text("{{/if}}").build());
    session.append_paragraph(ParagraphBuilder::new().text("{{#if hide_footer}}").build());
    session.append_paragraph(ParagraphBuilder::new().text("SHOULD BE REMOVED").build());
    session.append_paragraph(ParagraphBuilder::new().text("{{/if}}").build());
    session.append_table(
        TableBuilder::new(&[3200, 2000])
            .header_row(&["Item", "Price"])
            .row(&["{{#each items}}{{name}}", "{{price | currency}}{{/each}}"])
            .build(),
    );

    let mut item1 = BTreeMap::new();
    item1.insert(
        "name".to_string(),
        TemplateValue::Text("Engine Core".to_string()),
    );
    item1.insert("price".to_string(), TemplateValue::Number(120.0));
    let mut item2 = BTreeMap::new();
    item2.insert(
        "name".to_string(),
        TemplateValue::Text("PDF Module".to_string()),
    );
    item2.insert("price".to_string(), TemplateValue::Number(80.5));

    let ctx = TemplateContext::new()
        .set_str("customer", "acme corp")
        .set_number("total", 200.5)
        .set_bool("show_discount", true)
        .set_number("discount", 15.0)
        .set_bool("hide_footer", false)
        .set_value(
            "items",
            TemplateValue::List(vec![TemplateValue::Map(item1), TemplateValue::Map(item2)]),
        );

    let mut docx = session.into_docx();
    let stats = docx.render_template(&ctx);
    assert_eq!(stats.rows_expanded, 2);
    assert!(stats.placeholders_replaced >= 7);
    assert!(stats.blocks_removed >= 2);

    let plain = docx.plain_text_body();
    assert!(plain.contains("ACME CORP"));
    assert!(plain.contains("$200.50"));
    assert!(plain.contains("(N/A)"));
    assert!(plain.contains("VIP Discount Applied: 15%"));
    assert!(!plain.contains("SHOULD BE REMOVED"));
    assert!(plain.contains("Engine Core"));
    assert!(plain.contains("$120.00"));
    assert!(plain.contains("PDF Module"));
    assert!(plain.contains("$80.50"));
}
