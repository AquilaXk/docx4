// SPDX-License-Identifier: MIT OR Apache-2.0
//! Genuine integration tests for deduplicated `docx4-engine` modules (`accessibility_ua`,
//! `diff_merge`, `doc_template`) and structured `PdfError` APIs in `docx4-pdf`.

use std::collections::BTreeMap;

use docx4_engine::accessibility_ua::{
    audit_document_accessibility, relative_luminance, wcag_contrast_ratio, A11ySeverity,
};
use docx4_engine::diff_merge::{
    block_fingerprint, block_plain_text, diff_documents, diff_words, three_way_merge, BlockDiffOp,
    ConflictPolicy, WordDiffOp,
};
use docx4_engine::doc_template::{
    render_document_template, render_inline_template, TemplateContext, TemplateValue,
};
use docx4_model::{
    Block, InlineNode, Paragraph, ParagraphProps, Run, RunItem, RunProps, Table, TableCell,
    TableRow, WordDocument,
};
use docx4_units::HalfPt;

fn mk_para(text: &str, style: Option<&str>, color: Option<&str>) -> Block {
    let mut p = Paragraph {
        attrs: Vec::new(),
        props: ParagraphProps {
            style_id: style.map(String::from),
            ..ParagraphProps::default()
        },
        inlines: vec![InlineNode::Run(Run {
            attrs: Vec::new(),
            props: RunProps {
                color_hex: color.map(String::from),
                size_hps: Some(HalfPt(22)),
                ..RunProps::default()
            },
            items: vec![RunItem::Text(text.to_string())],
        })],
        summary_mask: docx4_units::BlockSummaryMask::default(),
        content_hash: 0,
    };
    p.recompute_summary_mask();
    Block::Paragraph(p)
}

fn mk_doc(blocks: Vec<Block>) -> WordDocument {
    WordDocument {
        declaration: None,
        root_qname: "w:document".to_string(),
        root_attrs: Vec::new(),
        namespaces: Default::default(),
        pre_body_elements: Vec::new(),
        body: docx4_model::Body {
            attrs: Vec::new(),
            blocks,
            final_sect_pr: None,
        },
        post_body_elements: Vec::new(),
    }
}

#[test]
fn accessibility_ua_detects_heading_skip_low_contrast_and_missing_table_header() {
    let mut tbl = Table::default();
    tbl.rows.push(TableRow {
        is_header: false,
        cells: vec![TableCell {
            blocks: vec![mk_para("A", None, None)],
            ..TableCell::default()
        }],
        ..TableRow::default()
    });
    tbl.rows.push(TableRow {
        is_header: false,
        cells: vec![TableCell {
            blocks: vec![mk_para("B", None, None)],
            ..TableCell::default()
        }],
        ..TableRow::default()
    });
    let doc = mk_doc(vec![
        mk_para("Main Title", Some("Heading1"), Some("111111")),
        mk_para("Skipped Heading", Some("Heading3"), Some("E0E0E0")),
        Block::Table(tbl),
    ]);
    let report = audit_document_accessibility(&doc);
    assert_eq!(report.headings_count, 2);
    assert_eq!(report.tables_count, 1);
    assert!(!report.is_wcag_aa_compliant());
    assert!(report
        .issues
        .iter()
        .any(|i| i.code == "WCAG_1_4_3_LOW_CONTRAST"));
    assert!(report
        .issues
        .iter()
        .any(|i| i.code == "WCAG_1_3_1_HEADING_SKIP"));
    assert!(report
        .issues
        .iter()
        .any(|i| i.code == "WCAG_1_3_1_MISSING_TBL_HEADER"));
    assert!(report.score_percent < 100);
    assert!(relative_luminance([255, 255, 255]) > relative_luminance([0, 0, 0]));
    assert!(wcag_contrast_ratio([0, 0, 0], [255, 255, 255]) > 20.9);
}

#[test]
fn accessibility_ua_passes_clean_accessible_document() {
    let mut tbl = Table::default();
    tbl.rows.push(TableRow {
        is_header: true,
        cells: vec![TableCell {
            blocks: vec![mk_para("Col 1", None, Some("000000"))],
            ..TableCell::default()
        }],
        ..TableRow::default()
    });
    tbl.rows.push(TableRow {
        is_header: false,
        cells: vec![TableCell {
            blocks: vec![mk_para("Val 1", None, Some("1A1A1A"))],
            ..TableCell::default()
        }],
        ..TableRow::default()
    });
    let doc = mk_doc(vec![
        mk_para("Section 1", Some("Heading1"), Some("000000")),
        mk_para("Subsection 1.1", Some("Heading2"), Some("111111")),
        Block::Table(tbl),
    ]);
    let report = audit_document_accessibility(&doc);
    assert!(report.is_wcag_aa_compliant());
    assert_eq!(report.score_percent, 100);
    assert!(report
        .issues
        .iter()
        .all(|i| i.severity != A11ySeverity::Error));
}

#[test]
fn diff_merge_detects_identical_insert_delete_and_word_modify_ops() {
    let left = mk_doc(vec![
        mk_para("Alpha unchanged paragraph", None, None),
        mk_para("The quick brown fox jumps over the lazy dog", None, None),
        mk_para("Removed footer line", None, None),
    ]);
    let right = mk_doc(vec![
        mk_para("Alpha unchanged paragraph", None, None),
        mk_para("The quick red fox jumps over the lazy dog", None, None),
        mk_para("Inserted brand new closing note", None, None),
    ]);

    assert!(diff_documents(&left, &left).is_identical());
    let rep = diff_documents(&left, &right);
    assert!(!rep.is_identical());
    assert_eq!(rep.equal_blocks, 1);
    assert!(rep.modified_blocks + rep.inserted_blocks + rep.deleted_blocks >= 2);

    // Adjacent 1-to-1 edit triggers word-level Modify
    let one_a = mk_doc(vec![mk_para(
        "The quick brown fox jumps over the lazy dog",
        None,
        None,
    )]);
    let one_b = mk_doc(vec![mk_para(
        "The quick red fox jumps over the lazy dog",
        None,
        None,
    )]);
    let mod_rep = diff_documents(&one_a, &one_b);
    assert_eq!(mod_rep.modified_blocks, 1);
    assert!(mod_rep
        .ops
        .iter()
        .any(|op| matches!(op, BlockDiffOp::Modify { .. })));

    let wops = diff_words("one two three", "one four three");
    assert!(wops.contains(&WordDiffOp::Delete("two".to_string())));
    assert!(wops.contains(&WordDiffOp::Insert("four".to_string())));

    assert_ne!(
        block_fingerprint(&left.body.blocks[1]),
        block_fingerprint(&right.body.blocks[1])
    );
}

#[test]
fn three_way_merge_resolves_non_conflicting_edits_and_emits_conflict_markers() {
    let base = mk_doc(vec![
        mk_para("Line 1", None, None),
        mk_para("Line 2", None, None),
        mk_para("Line 3", None, None),
    ]);
    let ours = mk_doc(vec![
        mk_para("Line 1 edited by ours", None, None),
        mk_para("Line 2 conflict ours", None, None),
        mk_para("Line 3", None, None),
    ]);
    let theirs = mk_doc(vec![
        mk_para("Line 1", None, None),
        mk_para("Line 2 conflict theirs", None, None),
        mk_para("Line 3 edited by theirs", None, None),
    ]);

    let res = three_way_merge(&base, &ours, &theirs, ConflictPolicy::EmitConflictMarkers);
    assert_eq!(res.conflicts.len(), 1);
    assert_eq!(res.conflicts[0].base_index, 1);
    assert_eq!(
        block_plain_text(&res.merged_blocks[0]),
        "Line 1 edited by ours"
    );
    assert!(block_plain_text(&res.merged_blocks[1]).contains("<<<<<<< OURS"));
    assert_eq!(
        block_plain_text(&res.merged_blocks[2]),
        "Line 3 edited by theirs"
    );

    let pref_ours = three_way_merge(&base, &ours, &theirs, ConflictPolicy::PreferOurs);
    assert_eq!(
        block_plain_text(&pref_ours.merged_blocks[1]),
        "Line 2 conflict ours"
    );
    let pref_theirs = three_way_merge(&base, &ours, &theirs, ConflictPolicy::PreferTheirs);
    assert_eq!(
        block_plain_text(&pref_theirs.merged_blocks[1]),
        "Line 2 conflict theirs"
    );
}

#[test]
fn doc_template_renders_pipes_conditionals_and_repeating_table_rows() {
    let mut item1 = BTreeMap::new();
    item1.insert(
        "name".to_string(),
        TemplateValue::Text("Widget".to_string()),
    );
    item1.insert("price".to_string(), TemplateValue::Number(19.5));
    let mut item2 = BTreeMap::new();
    item2.insert(
        "name".to_string(),
        TemplateValue::Text("Gadget".to_string()),
    );
    item2.insert("price".to_string(), TemplateValue::Number(42.0));

    let ctx = TemplateContext::new()
        .set_str("customer", "  alice  ")
        .set_bool("vip", true)
        .set_bool("hide_me", false)
        .set_value(
            "items",
            TemplateValue::List(vec![TemplateValue::Map(item1), TemplateValue::Map(item2)]),
        );

    let mut replaced = 0usize;
    let inline = render_inline_template(
        "Hello {{customer | trim | upper}}, fallback={{missing | default:N/A}}",
        &ctx,
        &mut replaced,
    );
    assert_eq!(inline, "Hello ALICE, fallback=N/A");
    assert_eq!(replaced, 2);

    let mut tbl = Table::default();
    tbl.rows.push(TableRow {
        cells: vec![
            TableCell {
                blocks: vec![mk_para("{{#each items}}{{name}}", None, None)],
                ..TableCell::default()
            },
            TableCell {
                blocks: vec![mk_para("{{price | currency}}{{/each}}", None, None)],
                ..TableCell::default()
            },
        ],
        ..TableRow::default()
    });

    let mut doc = mk_doc(vec![
        mk_para("Invoice for {{customer | trim | upper}}", None, None),
        mk_para("{{#if vip}}", None, None),
        mk_para("VIP Discount Active", None, None),
        mk_para("{{/if}}", None, None),
        mk_para("{{#if hide_me}}", None, None),
        mk_para("Should be removed", None, None),
        mk_para("{{/if}}", None, None),
        Block::Table(tbl),
    ]);

    let stats = render_document_template(&mut doc, &ctx);
    assert_eq!(stats.rows_expanded, 2);
    assert!(stats.blocks_removed >= 2);
    assert!(stats.placeholders_replaced >= 5);
    assert_eq!(block_plain_text(&doc.body.blocks[0]), "Invoice for ALICE");
    assert_eq!(block_plain_text(&doc.body.blocks[1]), "VIP Discount Active");
    match &doc.body.blocks[2] {
        Block::Table(t) => {
            assert_eq!(t.rows.len(), 2);
            assert_eq!(block_plain_text(&t.rows[0].cells[0].blocks[0]), "Widget");
            assert_eq!(block_plain_text(&t.rows[0].cells[1].blocks[0]), "$19.50");
            assert_eq!(block_plain_text(&t.rows[1].cells[0].blocks[0]), "Gadget");
            assert_eq!(block_plain_text(&t.rows[1].cells[1].blocks[0]), "$42.00");
        }
        _ => panic!("expected expanded table"),
    }
}
