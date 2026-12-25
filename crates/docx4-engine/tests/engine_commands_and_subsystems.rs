// SPDX-License-Identifier: MIT OR Apache-2.0

use docx4_engine::{
    analyze_document, apply_autofit_widths, apply_banded_shading, apply_style_set_to_stylesheet,
    audit_reference_integrity, audit_runtime_command_parity, build_cover_page_blocks,
    compute_parity_summary, compute_readability_report, extract_cell_text, extract_top_bigrams,
    extract_top_keywords, parse_hex_rgb, parse_macro_script, prepend_cover_page, profile_scripts,
    render_building_block_template, run_accessibility_audit, runtime_implemented_command_count,
    serialize_macro_script, sort_table_multi_key, table_from_delimited, table_to_delimited,
    wcag_contrast_ratio, AccessibilityRule, CmdVal, CommandPipeline, CoverPageSpec,
    EngineCommandError, EngineWorkspace, MacroEngine, MacroError, MacroStep, RecordedMacro,
    StyleSetPreset, TableGridMatrix, TableSortKey, TableSortKind, COMMAND_SPECS_688,
    MAX_MACRO_STEPS,
};
use docx4_model::{Block, CellVAlign, InlineNode, Justification};
use docx4_style::StyleSheet;
use std::collections::BTreeMap;

fn kv(pairs: &[(&str, CmdVal)]) -> BTreeMap<String, CmdVal> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_string(), v.clone()))
        .collect()
}

#[test]
fn runtime_parity_audit_confirms_zero_contradiction_across_688_commands() {
    let audit = audit_runtime_command_parity();
    assert_eq!(audit.total_registered_commands, 688);
    assert_eq!(audit.runtime_routed_commands, 688);
    assert!(audit.unrouted_command_ids.is_empty());
    assert_eq!(audit.catalog_total, 529);
    assert_eq!(audit.catalog_applicable, 518);
    assert_eq!(audit.catalog_verified_runtime, 518);
    assert_eq!(audit.catalog_not_applicable_os, 11);
    assert_eq!(runtime_implemented_command_count(), 688);

    let summary = compute_parity_summary();
    assert_eq!(summary.implemented_headless_features, 518);
    assert!((summary.headless_coverage_percent - 100.0).abs() < 1e-9);
}

#[test]
fn every_single_688_command_executes_without_unsupported_error() {
    let mut ws = EngineWorkspace::new();
    ws.execute_command(
        "text.insert",
        &kv(&[("text", CmdVal::Str("Alpha Beta Gamma".into()))]),
    )
    .unwrap();
    ws.execute_command(
        "table.insert",
        &kv(&[("rows", CmdVal::Int(2)), ("cols", CmdVal::Int(2))]),
    )
    .unwrap();

    for spec in &COMMAND_SPECS_688 {
        if spec.id == "review.restrictEditing" {
            continue;
        }
        let res = ws.execute_command(spec.id, &BTreeMap::new());
        assert!(
            !matches!(res, Err(EngineCommandError::UnsupportedCommand(_))),
            "command '{}' unexpectedly returned UnsupportedCommand",
            spec.id
        );
    }
}

#[test]
fn para_alignment_indents_spacing_borders_tabs_dropcap_and_sort() {
    let mut ws = EngineWorkspace::new();
    ws.execute_command("text.insert", &kv(&[("text", CmdVal::Str("Zebra".into()))]))
        .unwrap();
    ws.execute_command("para.insertBreak", &BTreeMap::new())
        .unwrap();
    ws.execute_command("text.insert", &kv(&[("text", CmdVal::Str("Apple".into()))]))
        .unwrap();

    ws.execute_command("para.alignCenter", &kv(&[("block", CmdVal::Int(0))]))
        .unwrap();
    ws.execute_command("para.indentIncrease", &kv(&[("block", CmdVal::Int(0))]))
        .unwrap();
    ws.execute_command(
        "para.indentFirstLine",
        &kv(&[("block", CmdVal::Int(0)), ("twips", CmdVal::Int(360))]),
    )
    .unwrap();
    ws.execute_command("para.lineSpacingDouble", &kv(&[("block", CmdVal::Int(0))]))
        .unwrap();
    ws.execute_command("para.borderOutside", &kv(&[("block", CmdVal::Int(0))]))
        .unwrap();
    ws.execute_command(
        "para.shadingFill",
        &kv(&[
            ("block", CmdVal::Int(0)),
            ("hex", CmdVal::Str("#E2EFDA".into())),
        ]),
    )
    .unwrap();
    ws.execute_command(
        "para.tabSetRight",
        &kv(&[("block", CmdVal::Int(0)), ("pos", CmdVal::Int(4320))]),
    )
    .unwrap();
    ws.execute_command(
        "para.dropCapDropped",
        &kv(&[("block", CmdVal::Int(0)), ("lines", CmdVal::Int(4))]),
    )
    .unwrap();

    if let Block::Paragraph(p) = &ws.active_tab().session.doc.body.blocks[0] {
        assert_eq!(p.props.justification, Some(Justification::Center));
        assert_eq!(p.props.indent_left.map(|t| t.0), Some(720));
        assert_eq!(p.props.indent_first_line.map(|t| t.0), Some(360));
        assert_eq!(p.props.shading_fill_hex.as_deref(), Some("E2EFDA"));
        assert!(p
            .props
            .borders
            .as_ref()
            .and_then(|b| b.top.as_ref())
            .is_some());
        assert_eq!(p.props.tabs.len(), 1);
        assert_eq!(p.props.frame_pr.as_ref().and_then(|f| f.lines), Some(4));
    } else {
        panic!("expected paragraph at block 0");
    }

    ws.execute_command("para.sortAscending", &BTreeMap::new())
        .unwrap();
    let txt = ws.active_tab().plain_text();
    let lines: Vec<&str> = txt.lines().collect();
    assert_eq!(lines[0], "Apple");
    assert_eq!(lines[1], "Zebra");
}

#[test]
fn format_case_transforms_painter_and_custom_styles() {
    let mut ws = EngineWorkspace::new();
    ws.execute_command(
        "text.insert",
        &kv(&[("text", CmdVal::Str("hello world. second sentence!".into()))]),
    )
    .unwrap();
    ws.execute_command("format.sentenceCase", &BTreeMap::new())
        .unwrap();
    assert_eq!(
        ws.active_tab().plain_text(),
        "Hello world. Second sentence!"
    );

    ws.execute_command("format.capitalizeEachWord", &BTreeMap::new())
        .unwrap();
    assert_eq!(
        ws.active_tab().plain_text(),
        "Hello World. Second Sentence!"
    );

    ws.execute_command("format.bold", &BTreeMap::new()).unwrap();
    ws.execute_command(
        "format.color",
        &kv(&[("hex", CmdVal::Str("C00000".into()))]),
    )
    .unwrap();
    ws.execute_command("format.painterApply", &BTreeMap::new())
        .unwrap();
    ws.execute_command("para.insertBreak", &BTreeMap::new())
        .unwrap();
    ws.execute_command(
        "text.insert",
        &kv(&[("text", CmdVal::Str("Target".into()))]),
    )
    .unwrap();
    ws.execute_command("format.painterApply", &kv(&[("block", CmdVal::Int(1))]))
        .unwrap();

    if let Block::Paragraph(p) = &ws.active_tab().session.doc.body.blocks[1] {
        let has_red = p.inlines.iter().any(|n| match n {
            InlineNode::Run(r) => r.props.color_hex.as_deref() == Some("C00000"),
            _ => false,
        });
        assert!(has_red);
    }

    ws.execute_command(
        "styles.createStyle",
        &kv(&[
            ("styleId", CmdVal::Str("CalloutTitle".into())),
            ("bold", CmdVal::Bool(true)),
            ("hps", CmdVal::Int(32)),
        ]),
    )
    .unwrap();
    assert!(ws
        .active_tab()
        .session
        .styles
        .styles
        .contains_key("CalloutTitle"));

    let res = ws
        .execute_command(
            "styles.manageStyleSet",
            &kv(&[("styleSet", CmdVal::Str("Academic".into()))]),
        )
        .unwrap();
    assert!(
        res.data
            .get("installed_styles")
            .and_then(CmdVal::as_i64)
            .unwrap_or(0)
            >= 10
    );
}

#[test]
fn table_commands_insert_merge_split_sort_and_convert_to_text() {
    let mut ws = EngineWorkspace::new();
    let ins = ws
        .execute_command(
            "table.insert",
            &kv(&[("rows", CmdVal::Int(3)), ("cols", CmdVal::Int(3))]),
        )
        .unwrap();
    let blk = ins
        .data
        .get("table_block")
        .and_then(CmdVal::as_i64)
        .unwrap();

    ws.execute_command(
        "table.setCellText",
        &kv(&[
            ("block", CmdVal::Int(blk)),
            ("row", CmdVal::Int(0)),
            ("col", CmdVal::Int(0)),
            ("text", CmdVal::Str("Name".into())),
        ]),
    )
    .unwrap();
    ws.execute_command(
        "table.setCellText",
        &kv(&[
            ("block", CmdVal::Int(blk)),
            ("row", CmdVal::Int(1)),
            ("col", CmdVal::Int(0)),
            ("text", CmdVal::Str("Charlie".into())),
        ]),
    )
    .unwrap();
    ws.execute_command(
        "table.setCellText",
        &kv(&[
            ("block", CmdVal::Int(blk)),
            ("row", CmdVal::Int(2)),
            ("col", CmdVal::Int(0)),
            ("text", CmdVal::Str("Alpha".into())),
        ]),
    )
    .unwrap();

    ws.execute_command(
        "table.sortRows",
        &kv(&[
            ("block", CmdVal::Int(blk)),
            ("col", CmdVal::Int(0)),
            ("ascending", CmdVal::Bool(true)),
        ]),
    )
    .unwrap();
    if let Block::Table(t) = &ws.active_tab().session.doc.body.blocks[blk as usize] {
        assert_eq!(extract_cell_text(&t.rows[0].cells[0]), "Name");
        assert_eq!(extract_cell_text(&t.rows[1].cells[0]), "Alpha");
        assert_eq!(extract_cell_text(&t.rows[2].cells[0]), "Charlie");
    } else {
        panic!("expected table");
    }

    ws.execute_command(
        "table.mergeCells",
        &kv(&[
            ("block", CmdVal::Int(blk)),
            ("row", CmdVal::Int(1)),
            ("col", CmdVal::Int(0)),
            ("endCol", CmdVal::Int(1)),
        ]),
    )
    .unwrap();
    ws.execute_command(
        "table.cellAlignCenter",
        &kv(&[
            ("block", CmdVal::Int(blk)),
            ("row", CmdVal::Int(1)),
            ("col", CmdVal::Int(0)),
        ]),
    )
    .unwrap();
    if let Block::Table(t) = &ws.active_tab().session.doc.body.blocks[blk as usize] {
        assert_eq!(t.rows[1].cells[0].grid_span, 2);
        assert_eq!(t.rows[1].cells[0].v_align, CellVAlign::Center);
    }

    ws.execute_command(
        "table.convertToText",
        &kv(&[
            ("block", CmdVal::Int(blk)),
            ("separator", CmdVal::Str("|".into())),
        ]),
    )
    .unwrap();
    assert!(ws.active_tab().plain_text().contains("Alpha|"));
}

#[test]
fn text_unicode_cjk_korean_kana_hanja_and_autocorrect() {
    let mut ws = EngineWorkspace::new();
    ws.execute_command(
        "text.insert",
        &kv(&[(
            "text",
            CmdVal::Str("\u{1112}\u{1161}\u{11AB}\u{1100}\u{1173}\u{11AF}".into()),
        )]),
    )
    .unwrap();
    ws.execute_command("text.hangulJamoCompose", &BTreeMap::new())
        .unwrap();
    assert_eq!(ws.active_tab().plain_text(), "한글");

    ws.execute_command("text.deleteLine", &BTreeMap::new())
        .unwrap();
    ws.execute_command("text.insert", &kv(&[("text", CmdVal::Str("문서".into()))]))
        .unwrap();
    let hanja = ws
        .execute_command(
            "text.hangulHanjaLookup",
            &kv(&[("replace", CmdVal::Bool(true))]),
        )
        .unwrap();
    assert_eq!(
        hanja.data.get("hanja").and_then(CmdVal::as_str),
        Some("文書")
    );
    assert_eq!(ws.active_tab().plain_text(), "文書");

    ws.execute_command("text.deleteLine", &BTreeMap::new())
        .unwrap();
    ws.execute_command(
        "text.insert",
        &kv(&[("text", CmdVal::Str("あいう".into()))]),
    )
    .unwrap();
    ws.execute_command("text.katakanaHiraganaToggle", &BTreeMap::new())
        .unwrap();
    assert_eq!(ws.active_tab().plain_text(), "アイウ");

    ws.execute_command("text.deleteLine", &BTreeMap::new())
        .unwrap();
    ws.execute_command(
        "text.insert",
        &kv(&[("text", CmdVal::Str("ＡＢＣ　１２３".into()))]),
    )
    .unwrap();
    ws.execute_command(
        "text.convertFullwidthHalfwidth",
        &kv(&[("fullwidth", CmdVal::Bool(false))]),
    )
    .unwrap();
    assert_eq!(ws.active_tab().plain_text(), "ABC 123");
}

#[test]
fn edit_clipboard_caret_selection_and_goto_navigation() {
    let mut ws = EngineWorkspace::new();
    ws.execute_command(
        "text.insert",
        &kv(&[("text", CmdVal::Str("First word second".into()))]),
    )
    .unwrap();
    ws.execute_command("select.all", &BTreeMap::new()).unwrap();
    ws.execute_command("edit.copy", &BTreeMap::new()).unwrap();
    assert_eq!(
        ws.active_tab().state.clipboard.plain_text,
        "First word second"
    );

    ws.execute_command("edit.cut", &BTreeMap::new()).unwrap();
    assert_eq!(ws.active_tab().plain_text(), "");

    ws.execute_command("edit.paste", &BTreeMap::new()).unwrap();
    assert_eq!(ws.active_tab().plain_text(), "First word second");

    ws.execute_command("caret.moveStart", &BTreeMap::new())
        .unwrap();
    ws.execute_command("caret.moveWordRight", &BTreeMap::new())
        .unwrap();
    assert_eq!(ws.active_tab().session.selection.caret().utf8_offset, 6);

    ws.execute_command(
        "insert.bookmark",
        &kv(&[("name", CmdVal::Str("AnchorOne".into()))]),
    )
    .unwrap();
    let res = ws
        .execute_command(
            "edit.goToBookmark",
            &kv(&[("name", CmdVal::Str("AnchorOne".into()))]),
        )
        .unwrap();
    assert_eq!(res.data.get("block").and_then(CmdVal::as_i64), Some(0));
}

#[test]
fn graphics_shapes_arrange_smartart_charts_wordart_and_draw() {
    let mut ws = EngineWorkspace::new();
    ws.execute_command("shape.insertOval", &BTreeMap::new())
        .unwrap();
    ws.execute_command(
        "shape.addShapeText",
        &kv(&[("text", CmdVal::Str("Core".into()))]),
    )
    .unwrap();
    ws.execute_command(
        "shape.fillSolidColor",
        &kv(&[("hex", CmdVal::Str("4472C4".into()))]),
    )
    .unwrap();
    ws.execute_command("arrange.wrapSquare", &BTreeMap::new())
        .unwrap();
    ws.execute_command("arrange.rotate90Right", &BTreeMap::new())
        .unwrap();
    ws.execute_command("arrange.bringToFront", &BTreeMap::new())
        .unwrap();

    let obj = ws.active_tab().state.objects.last().unwrap();
    assert_eq!(obj.preset, "ellipse");
    assert_eq!(obj.text, "Core");
    assert_eq!(obj.rotation_deg, 90);

    ws.execute_command("smartArt.insertHierarchy", &BTreeMap::new())
        .unwrap();
    ws.execute_command(
        "smartArt.addBulletNode",
        &kv(&[("text", CmdVal::Str("Leaf".into()))]),
    )
    .unwrap();
    ws.execute_command("smartArt.demoteNode", &BTreeMap::new())
        .unwrap();

    ws.execute_command("chart.insertColumnChart", &BTreeMap::new())
        .unwrap();
    ws.execute_command(
        "chart.updateSeriesValues",
        &kv(&[
            ("series", CmdVal::Str("Q1".into())),
            (
                "values",
                CmdVal::List(vec![CmdVal::Float(10.0), CmdVal::Float(25.0)]),
            ),
        ]),
    )
    .unwrap();
    ws.execute_command(
        "chart.changeChartType",
        &kv(&[("type", CmdVal::Str("line".into()))]),
    )
    .unwrap();

    ws.execute_command("draw.penBlue", &BTreeMap::new())
        .unwrap();
    let rep = ws
        .execute_command("draw.inkReplay", &BTreeMap::new())
        .unwrap();
    assert_eq!(rep.data.get("strokes").and_then(CmdVal::as_i64), Some(1));
    ws.execute_command("draw.flattenInkToDrawing", &BTreeMap::new())
        .unwrap();
    assert!(ws.active_tab().state.ink_strokes.is_empty());
}

#[test]
fn layout_design_outline_list_and_header_footer_commands() {
    let mut ws = EngineWorkspace::new();
    ws.execute_command("layout.sizeA4", &BTreeMap::new())
        .unwrap();
    ws.execute_command("layout.orientationLandscape", &BTreeMap::new())
        .unwrap();
    ws.execute_command("layout.columnsTwo", &BTreeMap::new())
        .unwrap();
    ws.execute_command("layout.marginsNarrow", &BTreeMap::new())
        .unwrap();

    let sect = ws
        .active_tab()
        .session
        .doc
        .body
        .final_sect_pr
        .as_ref()
        .unwrap();
    assert_eq!(sect.page_width.0, 16838);
    assert_eq!(sect.page_height.0, 11906);
    assert_eq!(sect.cols.num_cols, 2);
    assert_eq!(sect.margin_left.0, 720);

    ws.execute_command("design.themeFacet", &BTreeMap::new())
        .unwrap();
    ws.execute_command("design.watermarkConfidential", &BTreeMap::new())
        .unwrap();
    ws.execute_command("design.pageBordersBox", &BTreeMap::new())
        .unwrap();
    assert_eq!(
        ws.active_tab().state.watermark_text.as_deref(),
        Some("CONFIDENTIAL")
    );
    assert!(ws
        .active_tab()
        .session
        .doc
        .body
        .final_sect_pr
        .as_ref()
        .unwrap()
        .pg_borders
        .is_some());

    ws.execute_command("hf.differentFirstPageToggle", &BTreeMap::new())
        .unwrap();
    assert!(
        ws.active_tab()
            .session
            .doc
            .body
            .final_sect_pr
            .as_ref()
            .unwrap()
            .title_pg
    );

    ws.execute_command(
        "list.defineMultilevelList",
        &kv(&[("numId", CmdVal::Int(5)), ("level", CmdVal::Int(2))]),
    )
    .unwrap();
    ws.execute_command("outline.promoteToHeading1", &BTreeMap::new())
        .unwrap();
    if let Block::Paragraph(p) = &ws.active_tab().session.doc.body.blocks[0] {
        assert_eq!(p.props.num_id, Some(5));
        assert_eq!(p.props.outline_lvl, Some(0));
    }
}

#[test]
fn review_comments_revisions_accept_reject_and_compare() {
    let mut ws = EngineWorkspace::new();
    ws.execute_command(
        "text.insert",
        &kv(&[("text", CmdVal::Str("Original clause text.".into()))]),
    )
    .unwrap();
    ws.execute_command(
        "review.newComment",
        &kv(&[("text", CmdVal::Str("Verify legal wording".into()))]),
    )
    .unwrap();
    assert_eq!(ws.active_tab().state.comments.len(), 1);
    ws.execute_command("review.resolveComment", &BTreeMap::new())
        .unwrap();
    assert!(ws.active_tab().state.comments[0].resolved);

    let cmp = ws
        .execute_command(
            "review.compareDocuments",
            &kv(&[(
                "revisedText",
                CmdVal::Str("Original updated clause text.".into()),
            )]),
        )
        .unwrap();
    assert!(
        cmp.data
            .get("insertions")
            .and_then(CmdVal::as_i64)
            .unwrap_or(0)
            >= 1
    );

    let acc = ws
        .execute_command("review.acceptAllChanges", &BTreeMap::new())
        .unwrap();
    assert!(
        acc.data
            .get("resolved")
            .and_then(CmdVal::as_i64)
            .unwrap_or(0)
            >= 1
    );
    assert!(ws.active_tab().plain_text().contains("updated"));

    let wc = ws
        .execute_command("review.wordCount", &BTreeMap::new())
        .unwrap();
    assert!(wc.data.get("words").and_then(CmdVal::as_i64).unwrap_or(0) >= 4);
}

#[test]
fn mailings_workflow_csv_filter_sort_and_execute_merge() {
    let mut ws = EngineWorkspace::new();
    ws.execute_command(
        "text.insert",
        &kv(&[(
            "text",
            CmdVal::Str("Hello {{ MERGEFIELD Name }} in {{ MERGEFIELD City }}".into()),
        )]),
    )
    .unwrap();
    ws.execute_command(
        "mailings.loadCsvRecipients",
        &kv(&[(
            "data",
            CmdVal::Str("Name,City\nKim,Seoul\nLee,Busan\nPark,Seoul".into()),
        )]),
    )
    .unwrap();
    ws.execute_command(
        "mailings.filterRecipients",
        &kv(&[
            ("column", CmdVal::Str("City".into())),
            ("value", CmdVal::Str("Seoul".into())),
        ]),
    )
    .unwrap();
    ws.execute_command(
        "mailings.sortRecipients",
        &kv(&[
            ("column", CmdVal::Str("Name".into())),
            ("ascending", CmdVal::Bool(true)),
        ]),
    )
    .unwrap();

    let merged = ws
        .execute_command("mailings.executeMerge", &BTreeMap::new())
        .unwrap();
    assert_eq!(merged.data.get("emitted").and_then(CmdVal::as_i64), Some(2));
    let txt = ws.active_tab().plain_text();
    assert!(txt.contains("Hello Kim in Seoul"));
    assert!(txt.contains("Hello Park in Seoul"));
    assert!(!txt.contains("Busan"));
}

#[test]
fn developer_sdts_equations_fields_and_file_exports() {
    let mut ws = EngineWorkspace::new();
    ws.execute_command(
        "text.insert",
        &kv(&[("text", CmdVal::Str("Section 1".into()))]),
    )
    .unwrap();
    ws.execute_command(
        "developer.insertCheckboxSdt",
        &kv(&[("tag", CmdVal::Str("agree".into()))]),
    )
    .unwrap();
    let tog = ws
        .execute_command("developer.sdtToggleCheckbox", &BTreeMap::new())
        .unwrap();
    assert_eq!(
        tog.data.get("checked").and_then(CmdVal::as_bool),
        Some(true)
    );
    ws.execute_command(
        "developer.xmlMappingBindXPath",
        &kv(&[("xpath", CmdVal::Str("/form/agree".into()))]),
    )
    .unwrap();

    ws.execute_command("equation.insertMatrix2x2", &BTreeMap::new())
        .unwrap();
    let f = ws
        .execute_command(
            "fields.insertFieldCode",
            &kv(&[("instruction", CmdVal::Str("AUTHOR".into()))]),
        )
        .unwrap();
    assert_eq!(
        f.data.get("result").and_then(CmdVal::as_str),
        Some("Docx4 User")
    );
    ws.execute_command("fields.lockField", &BTreeMap::new())
        .unwrap();
    assert!(ws.active_tab().state.fields[0].locked);

    let md = ws
        .execute_command("file.exportMarkdown", &BTreeMap::new())
        .unwrap();
    assert!(md.data.get("bytes").and_then(CmdVal::as_i64).unwrap_or(0) > 0);
    let rtf = ws
        .execute_command("file.exportRtf", &BTreeMap::new())
        .unwrap();
    assert!(rtf.data.get("bytes").and_then(CmdVal::as_i64).unwrap_or(0) > 0);
    let val = ws
        .execute_command("file.validateIso29500", &BTreeMap::new())
        .unwrap();
    assert_eq!(val.data.get("valid").and_then(CmdVal::as_bool), Some(true));
}

#[test]
fn view_tools_canvas_readaloud_and_multi_tab_lifecycle() {
    let mut ws = EngineWorkspace::new();
    ws.execute_command("view.zoomPageWidth", &BTreeMap::new())
        .unwrap();
    assert_eq!(ws.active_tab().view.zoom_percent, 125);
    ws.execute_command("view.darkMode", &BTreeMap::new())
        .unwrap();
    assert!(ws.active_tab().view.dark_mode);

    ws.execute_command(
        "canvas.resizeViewport",
        &kv(&[("width", CmdVal::Int(1440)), ("height", CmdVal::Int(900))]),
    )
    .unwrap();
    let layout = ws
        .execute_command("test.measureIncrementalRelayout", &BTreeMap::new())
        .unwrap();
    assert!(
        layout
            .data
            .get("pages")
            .and_then(CmdVal::as_i64)
            .unwrap_or(0)
            >= 1
    );
    let crc = ws
        .execute_command("tools.compareChecksum", &BTreeMap::new())
        .unwrap();
    assert!(crc.data.get("crc32").and_then(CmdVal::as_i64).is_some());

    let new_doc = ws
        .execute_command(
            "document.new",
            &kv(&[("title", CmdVal::Str("SecondDoc".into()))]),
        )
        .unwrap();
    let id2 = new_doc
        .data
        .get("doc_id")
        .and_then(CmdVal::as_str)
        .unwrap()
        .to_string();
    assert_eq!(ws.tabs.len(), 2);
    ws.execute_command(
        "document.switchActive",
        &kv(&[("docId", CmdVal::Str("doc-1".into()))]),
    )
    .unwrap();
    assert_eq!(ws.active_tab().doc_id, "doc-1");
    ws.execute_command("document.switchActive", &kv(&[("docId", CmdVal::Str(id2))]))
        .unwrap();
    ws.execute_command("document.closeActive", &BTreeMap::new())
        .unwrap();
    assert_eq!(ws.tabs.len(), 1);
}

#[test]
fn document_analytics_readability_scripts_outline_and_reference_integrity() {
    let mut ws = EngineWorkspace::new();
    ws.execute_command(
        "text.insert",
        &kv(&[("text", CmdVal::Str("Chapter One".into()))]),
    )
    .unwrap();
    ws.execute_command("styles.applyHeading1", &kv(&[("block", CmdVal::Int(0))]))
        .unwrap();
    ws.execute_command("para.insertBreak", &BTreeMap::new())
        .unwrap();
    ws.execute_command(
        "text.insert",
        &kv(&[("text", CmdVal::Str("Section Details".into()))]),
    )
    .unwrap();
    ws.execute_command("styles.applyHeading2", &kv(&[("block", CmdVal::Int(1))]))
        .unwrap();
    ws.execute_command("para.insertBreak", &BTreeMap::new())
        .unwrap();
    ws.execute_command("styles.applyNormal", &kv(&[("block", CmdVal::Int(2))]))
        .unwrap();
    ws.execute_command(
        "text.insert",
        &kv(&[(
            "text",
            CmdVal::Str(
                "Clear sentences improve readability. Clean engines process 한글 text rapidly."
                    .into(),
            ),
        )]),
    )
    .unwrap();
    ws.execute_command(
        "insert.hyperlink",
        &kv(&[
            ("block", CmdVal::Int(2)),
            ("url", CmdVal::Str("#MissingAnchor".into())),
            ("text", CmdVal::Str("Jump".into())),
        ]),
    )
    .unwrap();

    let report = analyze_document(&ws.active_tab().session.doc);
    assert_eq!(report.paragraph_count, 3);
    assert_eq!(report.outline_roots.len(), 1);
    assert_eq!(report.outline_roots[0].children.len(), 1);
    assert!(report.script_profile.latin_chars > 20);
    assert!(report.script_profile.hangul_chars >= 2);
    assert!(report.readability.words >= 10);
    assert!(report.readability.flesch_kincaid_grade >= 0.0);
    assert_eq!(report.reference_integrity.broken_anchors.len(), 1);
    assert_eq!(
        report.reference_integrity.broken_anchors[0].1,
        "MissingAnchor"
    );

    let prof = profile_scripts("Hello 한글 漢字 カナ 123");
    assert_eq!(prof.dominant_script(), "Latin");
    let kw = extract_top_keywords("engine engine layout parser layout engine", 2);
    assert_eq!(kw[0], ("engine".to_string(), 3));
    let bg = extract_top_bigrams("layout engine layout engine fast parser", 1);
    assert_eq!(bg[0], ("layout engine".to_string(), 2));
    let rd = compute_readability_report("The cat sat on the mat. The dog ran fast.");
    assert!(rd.flesch_reading_ease > 80.0);
    let integrity = audit_reference_integrity(&ws.active_tab().session.doc);
    assert_eq!(integrity.broken_anchors.len(), 1);
}

#[test]
fn wcag_accessibility_audit_contrast_heading_skip_and_alt_text() {
    let white = parse_hex_rgb("#FFFFFF").unwrap();
    let black = parse_hex_rgb("000000").unwrap();
    assert!((wcag_contrast_ratio(black, white) - 21.0).abs() < 0.05);
    let light_gray = parse_hex_rgb("DDDDDD").unwrap();
    assert!(wcag_contrast_ratio(light_gray, white) < 2.0);

    let mut ws = EngineWorkspace::new();
    ws.execute_command(
        "document.setTitle",
        &kv(&[("title", CmdVal::Str("Untitled".into()))]),
    )
    .unwrap();
    ws.execute_command(
        "text.insert",
        &kv(&[("text", CmdVal::Str("Heading One".into()))]),
    )
    .unwrap();
    ws.execute_command("styles.applyHeading1", &BTreeMap::new())
        .unwrap();
    ws.execute_command("para.insertBreak", &BTreeMap::new())
        .unwrap();
    ws.execute_command(
        "text.insert",
        &kv(&[("text", CmdVal::Str("Skipped to H3".into()))]),
    )
    .unwrap();
    ws.execute_command("styles.applyHeading3", &kv(&[("block", CmdVal::Int(1))]))
        .unwrap();
    ws.execute_command(
        "format.color",
        &kv(&[
            ("block", CmdVal::Int(1)),
            ("hex", CmdVal::Str("EEEEEE".into())),
        ]),
    )
    .unwrap();
    ws.execute_command("insert.pictureFromBytes", &BTreeMap::new())
        .unwrap();

    let report = run_accessibility_audit(ws.active_tab());
    assert!(!report.pdf_ua_compliant);
    assert!(report
        .issues
        .iter()
        .any(|i| i.rule == AccessibilityRule::MissingDocumentTitle));
    assert!(report
        .issues
        .iter()
        .any(|i| i.rule == AccessibilityRule::MissingAltText));
    assert!(report
        .issues
        .iter()
        .any(|i| i.rule == AccessibilityRule::HeadingHierarchySkip));
    assert!(report
        .issues
        .iter()
        .any(|i| i.rule == AccessibilityRule::LowColorContrast));
}

#[test]
fn macro_engine_record_serialize_parse_replay_and_atomic_rollback() {
    let mut engine = MacroEngine::default();
    engine.start_recording("InsertGreeting");
    engine
        .capture_step(
            "text.insert",
            &kv(&[("text", CmdVal::Str("Hello ${user}!".into()))]),
        )
        .unwrap();
    engine
        .capture_step("format.bold", &BTreeMap::new())
        .unwrap();
    let mac = engine.stop_recording("Greets named user").unwrap();
    assert_eq!(mac.steps.len(), 2);

    let script = serialize_macro_script(&mac);
    let parsed = parse_macro_script(&script).unwrap();
    assert_eq!(parsed.name, "InsertGreeting");
    assert_eq!(parsed.steps.len(), 2);

    let mut ws = EngineWorkspace::new();
    let mut params = BTreeMap::new();
    params.insert("user".to_string(), "Docx4".to_string());
    let outcome = engine
        .replay_atomic(&mut ws, "InsertGreeting", &params)
        .unwrap();
    assert_eq!(outcome.steps_executed, 2);
    assert_eq!(ws.active_tab().plain_text(), "Hello Docx4!");

    let bad_macro = RecordedMacro {
        name: "WillRollback".to_string(),
        description: "Fails at step 2".to_string(),
        steps: vec![
            MacroStep {
                command_id: "text.insert".to_string(),
                args: kv(&[("text", CmdVal::Str("SHOULD_NOT_PERSIST".into()))]),
            },
            MacroStep {
                command_id: "table.evaluateFormula".to_string(),
                args: BTreeMap::new(),
            },
        ],
    };
    engine.register_macro(bad_macro).unwrap();
    let err = engine.replay_atomic(&mut ws, "WillRollback", &BTreeMap::new());
    assert!(matches!(
        err,
        Err(MacroError::PlaybackFailed { step_index: 1, .. })
    ));
    assert!(!ws.active_tab().plain_text().contains("SHOULD_NOT_PERSIST"));

    let huge = RecordedMacro {
        name: "TooBig".to_string(),
        description: String::new(),
        steps: vec![
            MacroStep {
                command_id: "test.pingEngine".to_string(),
                args: BTreeMap::new()
            };
            MAX_MACRO_STEPS + 1
        ],
    };
    assert!(matches!(
        engine.register_macro(huge),
        Err(MacroError::StepLimitExceeded { .. })
    ));
}

#[test]
fn table_engine_grid_matrix_multikey_sort_autofit_and_csv_roundtrip() {
    let csv =
        "Region,Score,Date\nSeoul,$120,2026-05-01\nBusan,$45,2026-01-15\nSeoul,$95,2026-02-20";
    let mut tbl = table_from_delimited(csv, ',', true);
    let grid = TableGridMatrix::from_table(&tbl);
    assert!(grid.is_rectangular());
    assert_eq!((grid.num_rows, grid.num_cols), (4, 3));

    sort_table_multi_key(
        &mut tbl,
        &[
            TableSortKey {
                col_index: 0,
                kind: TableSortKind::TextCaseInsensitive,
                ascending: true,
            },
            TableSortKey {
                col_index: 1,
                kind: TableSortKind::Numeric,
                ascending: true,
            },
        ],
        true,
    );
    assert_eq!(extract_cell_text(&tbl.rows[1].cells[0]), "Busan");
    assert_eq!(extract_cell_text(&tbl.rows[2].cells[1]), "$95");
    assert_eq!(extract_cell_text(&tbl.rows[3].cells[1]), "$120");

    apply_autofit_widths(&mut tbl, 9000);
    assert_eq!(tbl.tbl_grid.len(), 3);
    apply_banded_shading(&mut tbl, Some("1F4E79"), "F2F2F2", None);
    assert_eq!(
        tbl.rows[0].cells[0].shading_fill_hex.as_deref(),
        Some("1F4E79")
    );
    assert_eq!(
        tbl.rows[1].cells[0].shading_fill_hex.as_deref(),
        Some("F2F2F2")
    );

    let roundtrip = table_to_delimited(&tbl, ',');
    assert!(roundtrip.contains("Busan,$45,2026-01-15"));
}

#[test]
fn template_engine_style_sets_cover_page_and_building_blocks() {
    for preset in [
        StyleSetPreset::Modern,
        StyleSetPreset::Classic,
        StyleSetPreset::Formal,
        StyleSetPreset::Minimalist,
        StyleSetPreset::Academic,
        StyleSetPreset::KoreanReport,
    ] {
        assert_eq!(
            StyleSetPreset::from_name(preset.display_name()),
            Some(preset)
        );
        let mut sheet = StyleSheet::default();
        let installed = apply_style_set_to_stylesheet(&mut sheet, preset);
        assert_eq!(installed, 11);
        assert!(sheet.styles.contains_key("Normal"));
        assert!(sheet.styles.contains_key("Heading1"));
        assert!(sheet.styles.contains_key("Code"));
    }

    let spec = CoverPageSpec {
        title: "Architecture Spec".to_string(),
        subtitle: "Spec-Compliant Document Engine".to_string(),
        author: "Docx4 Team".to_string(),
        date_label: "2026-12-25".to_string(),
        organization: "Core Lab".to_string(),
    };
    let blocks = build_cover_page_blocks(&spec);
    assert_eq!(blocks.len(), 3);

    let mut ws = EngineWorkspace::new();
    let inserted = prepend_cover_page(&mut ws.active_tab_mut().session.doc, &spec);
    assert_eq!(inserted, 3);
    assert!(ws.active_tab().plain_text().contains("Architecture Spec"));

    let mut vars = BTreeMap::new();
    vars.insert("org".to_string(), "Docx4".to_string());
    assert_eq!(
        render_building_block_template("Copyright {{org}}", &vars),
        "Copyright Docx4"
    );
}

#[test]
fn command_pipeline_preflight_protection_and_atomic_batch_rollback() {
    let mut ws = EngineWorkspace::new();
    let mut pipe = CommandPipeline::new(32);

    let good_batch = vec![
        (
            "text.insert".to_string(),
            kv(&[("text", CmdVal::Str("Batch OK".into()))]),
        ),
        ("format.bold".to_string(), BTreeMap::new()),
    ];
    let plan = CommandPipeline::analyze_batch(&ws, &good_batch);
    assert!(plan.is_executable());
    assert_eq!(plan.mutating_commands, 2);

    let res = pipe.execute_atomic_batch(&mut ws, &good_batch).unwrap();
    assert_eq!(res.len(), 2);
    assert_eq!(pipe.audit.total_succeeded, 2);

    let failing_batch = vec![
        (
            "text.insert".to_string(),
            kv(&[("text", CmdVal::Str(" TEMP".into()))]),
        ),
        ("unknown.doesNotExist".to_string(), BTreeMap::new()),
    ];
    let bad_plan = CommandPipeline::analyze_batch(&ws, &failing_batch);
    assert!(!bad_plan.is_executable());
    assert_eq!(
        bad_plan.unknown_commands,
        vec!["unknown.doesNotExist".to_string()]
    );

    let err = pipe.execute_atomic_batch(&mut ws, &failing_batch);
    assert!(matches!(err, Err(EngineCommandError::UnknownCommand(_))));
    assert_eq!(pipe.audit.total_rollbacks, 1);
    assert_eq!(ws.active_tab().plain_text(), "Batch OK");

    ws.execute_command(
        "review.restrictEditing",
        &kv(&[
            ("mode", CmdVal::Str("readOnly".into())),
            ("password", CmdVal::Str("lock123".into())),
        ]),
    )
    .unwrap();
    let locked_plan = CommandPipeline::analyze_batch(&ws, &good_batch);
    assert!(!locked_plan.is_executable());
    assert_eq!(locked_plan.protection_blocked.len(), 2);
}

#[test]
fn export_after_rich_command_session_yields_valid_ooxml_and_roundtrips() {
    let mut ws = EngineWorkspace::new();
    ws.execute_command(
        "text.insert",
        &kv(&[("text", CmdVal::Str("Executive Summary".into()))]),
    )
    .unwrap();
    ws.execute_command("styles.applyHeading1", &kv(&[("block", CmdVal::Int(0))]))
        .unwrap();
    ws.execute_command("para.borderBottom", &kv(&[("block", CmdVal::Int(0))]))
        .unwrap();
    ws.execute_command(
        "table.insert",
        &kv(&[("rows", CmdVal::Int(2)), ("cols", CmdVal::Int(2))]),
    )
    .unwrap();
    ws.execute_command(
        "table.setCellText",
        &kv(&[
            ("block", CmdVal::Int(1)),
            ("row", CmdVal::Int(0)),
            ("col", CmdVal::Int(0)),
            ("text", CmdVal::Str("KPI".into())),
        ]),
    )
    .unwrap();
    ws.execute_command(
        "insert.bookmark",
        &kv(&[
            ("block", CmdVal::Int(0)),
            ("name", CmdVal::Str("ExecSum".into())),
        ]),
    )
    .unwrap();
    ws.execute_command(
        "insert.hyperlink",
        &kv(&[
            ("block", CmdVal::Int(0)),
            ("url", CmdVal::Str("#ExecSum".into())),
            ("text", CmdVal::Str("Top".into())),
        ]),
    )
    .unwrap();
    ws.execute_command(
        "developer.insertPlainTextSdt",
        &kv(&[
            ("block", CmdVal::Int(0)),
            ("tag", CmdVal::Str("owner".into())),
            ("value", CmdVal::Str("Core".into())),
        ]),
    )
    .unwrap();

    let docx_bytes = ws
        .active_tab_mut()
        .sync_and_export(docx4_formats::DocumentFormat::Docx, None)
        .expect("export rich docx");
    assert!(docx_bytes.starts_with(b"PK\x03\x04"));
    let lim = docx4_opc::PackageLimits::word_reader_compatible();
    let pkg = docx4_opc::OpcPackage::open(&docx_bytes, &lim).unwrap();
    let xml = String::from_utf8_lossy(pkg.part_bytes("word/document.xml").unwrap()).to_string();
    assert!(!xml.contains("cmdTrace"));
    assert!(xml.contains("Executive Summary"));
    assert!(xml.contains("KPI"));
    assert!(xml.contains("w:sdt"));
}

#[test]
fn undo_redo_restores_table_style_and_layout_mutations() {
    let mut ws = EngineWorkspace::new();
    ws.execute_command("text.insert", &kv(&[("text", CmdVal::Str("Base".into()))]))
        .unwrap();
    ws.execute_command("layout.sizeA3", &BTreeMap::new())
        .unwrap();
    assert_eq!(
        ws.active_tab()
            .session
            .doc
            .body
            .final_sect_pr
            .as_ref()
            .unwrap()
            .page_width
            .0,
        16838
    );

    ws.execute_command("edit.undo", &BTreeMap::new()).unwrap();
    assert_ne!(
        ws.active_tab()
            .session
            .doc
            .body
            .final_sect_pr
            .as_ref()
            .unwrap()
            .page_width
            .0,
        16838
    );

    ws.execute_command("edit.redo", &BTreeMap::new()).unwrap();
    assert_eq!(
        ws.active_tab()
            .session
            .doc
            .body
            .final_sect_pr
            .as_ref()
            .unwrap()
            .page_width
            .0,
        16838
    );
}

#[test]
fn outline_promote_demote_move_and_collapse_state() {
    let mut ws = EngineWorkspace::new();
    ws.execute_command("text.insert", &kv(&[("text", CmdVal::Str("First".into()))]))
        .unwrap();
    ws.execute_command("para.insertBreak", &BTreeMap::new())
        .unwrap();
    ws.execute_command(
        "text.insert",
        &kv(&[("text", CmdVal::Str("Second".into()))]),
    )
    .unwrap();

    ws.execute_command("outline.moveUp", &kv(&[("block", CmdVal::Int(1))]))
        .unwrap();
    let lines: Vec<String> = ws
        .active_tab()
        .plain_text()
        .lines()
        .map(str::to_string)
        .collect();
    assert_eq!(lines[0], "Second");
    assert_eq!(lines[1], "First");

    ws.execute_command("outline.collapse", &kv(&[("block", CmdVal::Int(0))]))
        .unwrap();
    assert!(ws
        .active_tab()
        .state
        .ext_view
        .outline_collapsed_blocks
        .contains(&0));
    ws.execute_command("outline.expandAll", &BTreeMap::new())
        .unwrap();
    assert!(ws
        .active_tab()
        .state
        .ext_view
        .outline_collapsed_blocks
        .is_empty());
    ws.execute_command("outline.showLevel3", &BTreeMap::new())
        .unwrap();
    assert_eq!(ws.active_tab().state.ext_view.outline_max_level, 3);
}

#[test]
fn headers_footers_and_page_number_lifecycle() {
    let mut ws = EngineWorkspace::new();
    ws.execute_command(
        "insert.headerDefault",
        &kv(&[("text", CmdVal::Str("Acme Corp".into()))]),
    )
    .unwrap();
    ws.execute_command(
        "insert.headerFirst",
        &kv(&[("text", CmdVal::Str("Cover Header".into()))]),
    )
    .unwrap();
    ws.execute_command(
        "insert.footerDefault",
        &kv(&[("text", CmdVal::Str("Confidential".into()))]),
    )
    .unwrap();
    ws.execute_command("insert.pageNumberBottom", &BTreeMap::new())
        .unwrap();
    ws.execute_command(
        "insert.pageNumberFormat",
        &kv(&[("format", CmdVal::Str("upperRoman".into()))]),
    )
    .unwrap();

    assert_eq!(
        ws.active_tab()
            .state
            .headers
            .get("default")
            .map(String::as_str),
        Some("Acme Corp")
    );
    assert_eq!(
        ws.active_tab()
            .state
            .footers
            .get("default")
            .map(String::as_str),
        Some("Confidential")
    );
    assert_eq!(
        ws.active_tab().state.page_number_position.as_deref(),
        Some("bottom")
    );
    assert_eq!(ws.active_tab().state.page_number_format, "upperRoman");
    assert!(
        ws.active_tab()
            .session
            .doc
            .body
            .final_sect_pr
            .as_ref()
            .unwrap()
            .title_pg
    );

    ws.execute_command("insert.pageNumberRemove", &BTreeMap::new())
        .unwrap();
    assert!(ws.active_tab().state.page_number_position.is_none());
}

#[test]
fn fields_insert_update_lock_toggle_and_unlink() {
    let mut ws = EngineWorkspace::new();
    ws.execute_command(
        "document.setTitle",
        &kv(&[("title", CmdVal::Str("Spec v1".into()))]),
    )
    .unwrap();
    ws.execute_command(
        "fields.insertFieldCode",
        &kv(&[("instruction", CmdVal::Str("TITLE".into()))]),
    )
    .unwrap();
    assert_eq!(ws.active_tab().state.fields[0].cached_result, "Spec v1");

    ws.execute_command(
        "document.setTitle",
        &kv(&[("title", CmdVal::Str("Spec v2".into()))]),
    )
    .unwrap();
    ws.execute_command("fields.updateAllFields", &BTreeMap::new())
        .unwrap();
    assert_eq!(ws.active_tab().state.fields[0].cached_result, "Spec v2");

    ws.execute_command("fields.lockField", &BTreeMap::new())
        .unwrap();
    ws.execute_command(
        "document.setTitle",
        &kv(&[("title", CmdVal::Str("Spec v3".into()))]),
    )
    .unwrap();
    ws.execute_command("fields.updateAllFields", &BTreeMap::new())
        .unwrap();
    assert_eq!(ws.active_tab().state.fields[0].cached_result, "Spec v2");

    ws.execute_command("fields.unlockField", &BTreeMap::new())
        .unwrap();
    ws.execute_command("fields.updateField", &BTreeMap::new())
        .unwrap();
    assert_eq!(ws.active_tab().state.fields[0].cached_result, "Spec v3");

    let unlinked = ws
        .execute_command("fields.unlinkField", &BTreeMap::new())
        .unwrap();
    assert_eq!(
        unlinked.data.get("unlinked").and_then(CmdVal::as_bool),
        Some(true)
    );
    assert!(ws.active_tab().state.fields.is_empty());
}

#[test]
fn picture_adjustments_crop_alt_text_and_reset() {
    let mut ws = EngineWorkspace::new();
    ws.execute_command(
        "insert.pictureFromBytes",
        &kv(&[("bytes", CmdVal::Str("PNGDATA".into()))]),
    )
    .unwrap();
    ws.execute_command(
        "picture.correctionsBrightness",
        &kv(&[("delta", CmdVal::Int(25))]),
    )
    .unwrap();
    ws.execute_command("picture.colorGrayscale", &BTreeMap::new())
        .unwrap();
    ws.execute_command(
        "picture.transparencySet",
        &kv(&[("percent", CmdVal::Int(40))]),
    )
    .unwrap();
    ws.execute_command(
        "picture.altTextSet",
        &kv(&[("alt", CmdVal::Str("Architecture diagram".into()))]),
    )
    .unwrap();
    ws.execute_command(
        "picture.cropRect",
        &kv(&[("left", CmdVal::Float(0.1)), ("right", CmdVal::Float(0.9))]),
    )
    .unwrap();

    let pic = ws.active_tab().state.objects.last().unwrap();
    assert_eq!(pic.brightness, 25);
    assert!(pic.grayscale);
    assert_eq!(pic.transparency_pct, 40);
    assert_eq!(pic.alt_text, "Architecture diagram");
    assert!((pic.crop_rect[0] - 0.1).abs() < 1e-6);

    ws.execute_command("picture.resetPictureAndSize", &BTreeMap::new())
        .unwrap();
    let pic2 = ws.active_tab().state.objects.last().unwrap();
    assert_eq!(pic2.brightness, 0);
    assert!(!pic2.grayscale);
    assert!((pic2.crop_rect[0] - 0.0).abs() < 1e-6);
}

#[test]
fn footnotes_endnotes_index_captions_and_bibliography_commands() {
    let mut ws = EngineWorkspace::new();
    ws.execute_command(
        "text.insert",
        &kv(&[("text", CmdVal::Str("Body claim".into()))]),
    )
    .unwrap();
    ws.execute_command(
        "references.insertFootnote",
        &kv(&[("text", CmdVal::Str("Footnote 1".into()))]),
    )
    .unwrap();
    ws.execute_command(
        "references.insertEndnote",
        &kv(&[("text", CmdVal::Str("Endnote 1".into()))]),
    )
    .unwrap();
    assert_eq!(ws.active_tab().state.footnotes.len(), 2);
    assert!(!ws.active_tab().state.footnotes[0].is_endnote);
    assert!(ws.active_tab().state.footnotes[1].is_endnote);

    ws.execute_command("references.convertNotes", &BTreeMap::new())
        .unwrap();
    assert!(ws.active_tab().state.footnotes[0].is_endnote);
    assert!(!ws.active_tab().state.footnotes[1].is_endnote);

    ws.execute_command(
        "references.markIndexEntry",
        &kv(&[
            ("term", CmdVal::Str("Typography".into())),
            ("page", CmdVal::Int(4)),
        ]),
    )
    .unwrap();
    let idx = ws
        .execute_command("references.insertIndex", &BTreeMap::new())
        .unwrap();
    assert!(idx.data.get("blocks").and_then(CmdVal::as_i64).unwrap_or(0) >= 2);

    ws.execute_command(
        "references.insertCaption",
        &kv(&[
            ("label", CmdVal::Str("Table".into())),
            ("text", CmdVal::Str("Metrics".into())),
        ]),
    )
    .unwrap();
    let tof = ws
        .execute_command("references.insertTableOfFigures", &BTreeMap::new())
        .unwrap();
    assert_eq!(tof.data.get("entries").and_then(CmdVal::as_i64), Some(1));
}

#[test]
fn wordart_ole_object_and_hyperlink_edit_remove() {
    let mut ws = EngineWorkspace::new();
    ws.execute_command("wordArt.applyWarpArchUp", &BTreeMap::new())
        .unwrap();
    ws.execute_command(
        "wordArt.applyTextFill",
        &kv(&[("hex", CmdVal::Str("ED7D31".into()))]),
    )
    .unwrap();
    assert_eq!(
        ws.active_tab()
            .state
            .objects
            .last()
            .unwrap()
            .wordart_warp
            .as_deref(),
        Some("textArchUp")
    );
    ws.execute_command("wordArt.clearWarp", &BTreeMap::new())
        .unwrap();
    assert!(ws
        .active_tab()
        .state
        .objects
        .last()
        .unwrap()
        .wordart_warp
        .is_none());

    ws.execute_command(
        "object.insertOlePackage",
        &kv(&[
            ("name", CmdVal::Str("sheet.bin".into())),
            ("payload", CmdVal::Str("PAYLOAD123".into())),
        ]),
    )
    .unwrap();
    let ext = ws
        .execute_command("object.extractEmbeddedPayload", &BTreeMap::new())
        .unwrap();
    assert_eq!(ext.data.get("bytes").and_then(CmdVal::as_i64), Some(10));

    ws.execute_command(
        "insert.hyperlink",
        &kv(&[
            ("url", CmdVal::Str("https://old.example".into())),
            ("text", CmdVal::Str("Old".into())),
        ]),
    )
    .unwrap();
    let ed = ws
        .execute_command(
            "link.editOrRemoveHyperlink",
            &kv(&[("url", CmdVal::Str("https://new.example".into()))]),
        )
        .unwrap();
    assert_eq!(ed.data.get("updated").and_then(CmdVal::as_i64), Some(1));
    let rm = ws
        .execute_command(
            "link.editOrRemoveHyperlink",
            &kv(&[("remove", CmdVal::Bool(true))]),
        )
        .unwrap();
    assert_eq!(rm.data.get("updated").and_then(CmdVal::as_i64), Some(1));
}

#[test]
fn macro_recording_pause_and_invalid_script_fail_closed() {
    let mut ws = EngineWorkspace::new();
    ws.execute_command("tools.macroRecordStart", &BTreeMap::new())
        .unwrap();
    ws.execute_command("text.insert", &kv(&[("text", CmdVal::Str("A".into()))]))
        .unwrap();
    ws.execute_command("tools.macroPause", &BTreeMap::new())
        .unwrap();
    ws.execute_command("format.bold", &BTreeMap::new()).unwrap();
    ws.execute_command("tools.macroPause", &BTreeMap::new())
        .unwrap();
    ws.execute_command("format.italic", &BTreeMap::new())
        .unwrap();
    let stopped = ws
        .execute_command("tools.macroRecordStop", &BTreeMap::new())
        .unwrap();
    assert_eq!(stopped.data.get("steps").and_then(CmdVal::as_i64), Some(2));

    assert!(matches!(
        parse_macro_script("INVALID LINE"),
        Err(MacroError::InvalidSyntax(_))
    ));
    assert!(matches!(
        parse_macro_script("MACRO Bad\nCMD unknown.op\n"),
        Err(MacroError::UnknownCommand(_))
    ));
}

#[test]
fn proofing_hyphenation_custom_dictionary_and_defaults_reset() {
    let mut ws = EngineWorkspace::new();
    ws.execute_command(
        "text.insert",
        &kv(&[(
            "text",
            CmdVal::Str("internationalization documentation".into()),
        )]),
    )
    .unwrap();
    let hyph = ws
        .execute_command("proof.hyphenateParagraph", &BTreeMap::new())
        .unwrap();
    assert!(
        hyph.data
            .get("points")
            .and_then(CmdVal::as_i64)
            .unwrap_or(0)
            >= 1
    );

    let dict = ws
        .execute_command(
            "proof.addCustomDictionaryWord",
            &kv(&[("word", CmdVal::Str("docx4core".into()))]),
        )
        .unwrap();
    assert_eq!(
        dict.data.get("dictionary_size").and_then(CmdVal::as_i64),
        Some(1)
    );

    ws.execute_command("layout.marginsNarrow", &BTreeMap::new())
        .unwrap();
    assert_eq!(
        ws.active_tab()
            .session
            .doc
            .body
            .final_sect_pr
            .as_ref()
            .unwrap()
            .margin_left
            .0,
        720
    );
    ws.execute_command("defaults.resetNormalTemplate", &BTreeMap::new())
        .unwrap();
    assert_eq!(
        ws.active_tab()
            .session
            .doc
            .body
            .final_sect_pr
            .as_ref()
            .unwrap()
            .margin_left
            .0,
        1440
    );
}

#[test]
fn protection_policy_blocks_mutations_until_unlocked() {
    let mut ws = EngineWorkspace::new();
    ws.execute_command(
        "review.restrictEditing",
        &kv(&[
            ("mode", CmdVal::Str("readOnly".into())),
            ("password", CmdVal::Str("pw2026".into())),
        ]),
    )
    .unwrap();

    let blocked = ws.execute_command(
        "text.insert",
        &kv(&[("text", CmdVal::Str("Blocked".into()))]),
    );
    assert!(matches!(
        blocked,
        Err(EngineCommandError::ProtectionBlocked(_))
    ));

    let wrong = ws.execute_command(
        "review.restrictEditing",
        &kv(&[
            ("mode", CmdVal::Str("none".into())),
            ("password", CmdVal::Str("wrong".into())),
        ]),
    );
    assert!(wrong.is_err());

    ws.execute_command(
        "review.restrictEditing",
        &kv(&[
            ("mode", CmdVal::Str("none".into())),
            ("password", CmdVal::Str("pw2026".into())),
        ]),
    )
    .unwrap();
    ws.execute_command(
        "text.insert",
        &kv(&[("text", CmdVal::Str("Unlocked".into()))]),
    )
    .unwrap();
    assert_eq!(ws.active_tab().plain_text(), "Unlocked");
}
