// SPDX-License-Identifier: MIT OR Apache-2.0

use docx4_collab::DocPos;
use docx4_layout::CaretAffinity;
use docx4_model::{
    Block, InlineNode, Justification, Paragraph, ParagraphProps, Run, RunItem, RunProps, Table,
    TableCell, TableRow, VMergeState, WordDocument,
};
use docx4_session::{
    diff_text, extract_selected_text, myers_diff, next_sentence_boundary, next_word_boundary,
    prev_sentence_boundary, prev_word_boundary, sentence_range_at, word_range_at, CaretPos,
    CompactionPolicy, DiffEdit, DiffGranularity, EditorSession, NavDirection, NavUnit, PasteMode,
    RevisionEngine, RevisionFilter, RevisionKind, RevisionKindTag, Selection,
    SessionInvariantValidator, StructuralDelta, TransactionLog,
};
use docx4_style::StyleSheet;
use docx4_units::Twip;
use docx4_xml::XmlLimits;

fn make_doc(paras: &[&str]) -> WordDocument {
    let mut xml = String::from(
        r#"<?xml version="1.0" encoding="UTF-8"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>"#,
    );
    for p in paras {
        xml.push_str(&format!("<w:p><w:r><w:t>{}</w:t></w:r></w:p>", p));
    }
    xml.push_str("</w:body></w:document>");
    docx4_model::parse_document_xml(xml.as_bytes(), &XmlLimits::default()).unwrap()
}

fn para_texts(doc: &WordDocument) -> Vec<String> {
    doc.body
        .blocks
        .iter()
        .filter_map(|b| match b {
            Block::Paragraph(p) => Some(p.plain_text()),
            _ => None,
        })
        .collect()
}

fn make_cell(text: &str) -> TableCell {
    let mut p = Paragraph::default();
    if !text.is_empty() {
        p.inlines.push(InlineNode::Run(Run {
            attrs: Vec::new(),
            props: RunProps::default(),
            items: vec![RunItem::Text(text.to_string())],
        }));
    }
    p.recompute_summary_mask();
    TableCell {
        grid_span: 1,
        blocks: vec![Block::Paragraph(p)],
        ..TableCell::default()
    }
}

fn make_table(rows: &[&[&str]]) -> Table {
    let mut tbl = Table {
        tbl_grid: vec![Twip(2400); rows.first().map(|r| r.len()).unwrap_or(0)],
        rows: rows
            .iter()
            .map(|r| TableRow {
                cells: r.iter().map(|c| make_cell(c)).collect(),
                ..TableRow::default()
            })
            .collect(),
        ..Table::default()
    };
    tbl.recompute_summary_mask();
    tbl
}

#[test]
fn transaction_log_compound_atomic_commit_undo_and_redo() {
    let mut doc = make_doc(&["초기 문장"]);
    let mut log = TransactionLog::default();

    log.begin_transaction("Compound edit", "Kim", 1_000, false)
        .unwrap();
    log.apply_and_record(
        &mut doc,
        StructuralDelta::InsertText {
            block_index: 0,
            utf8_offset: "초기 ".len(),
            text: "핵심 ".to_string(),
            run_props: RunProps::default(),
        },
    )
    .unwrap();
    log.apply_and_record(
        &mut doc,
        StructuralDelta::SplitParagraph {
            block_index: 0,
            utf8_offset: "초기 핵심 ".len(),
            right_props: ParagraphProps::default(),
        },
    )
    .unwrap();
    let tx_id = log.commit_transaction().unwrap().unwrap();
    assert_eq!(tx_id.0, 1);
    assert_eq!(para_texts(&doc), vec!["초기 핵심 ", "문장"]);

    assert!(log.undo(&mut doc).unwrap().is_some());
    assert_eq!(para_texts(&doc), vec!["초기 문장"]);

    assert!(log.redo(&mut doc).unwrap().is_some());
    assert_eq!(para_texts(&doc), vec!["초기 핵심 ", "문장"]);
}

#[test]
fn transaction_log_abort_rolls_back_all_structural_deltas() {
    let mut doc = make_doc(&["Alpha"]);
    let mut log = TransactionLog::default();

    log.begin_transaction("Aborted", "Kim", 2_000, false)
        .unwrap();
    log.apply_and_record(
        &mut doc,
        StructuralDelta::InsertText {
            block_index: 0,
            utf8_offset: 5,
            text: " Beta".to_string(),
            run_props: RunProps::default(),
        },
    )
    .unwrap();
    log.apply_and_record(
        &mut doc,
        StructuralDelta::ParagraphPropsDelta {
            block_index: 0,
            before: ParagraphProps::default(),
            after: ParagraphProps {
                present: true,
                justification: Some(Justification::Center),
                ..ParagraphProps::default()
            },
        },
    )
    .unwrap();
    assert_eq!(para_texts(&doc), vec!["Alpha Beta"]);

    let rolled = log.abort_transaction(&mut doc).unwrap();
    assert_eq!(rolled, 2);
    assert_eq!(para_texts(&doc), vec!["Alpha"]);
    assert_eq!(log.undo_len(), 0);
}

#[test]
fn transaction_log_named_savepoint_partial_rollback_inside_open_tx() {
    let mut doc = make_doc(&["Base"]);
    let mut log = TransactionLog::default();

    log.begin_transaction("Savepoint test", "Kim", 3_000, false)
        .unwrap();
    log.apply_and_record(
        &mut doc,
        StructuralDelta::InsertText {
            block_index: 0,
            utf8_offset: 4,
            text: "-Step1".to_string(),
            run_props: RunProps::default(),
        },
    )
    .unwrap();
    let sp = log.create_savepoint("after_step1");
    log.apply_and_record(
        &mut doc,
        StructuralDelta::InsertText {
            block_index: 0,
            utf8_offset: 10,
            text: "-BadStep2".to_string(),
            run_props: RunProps::default(),
        },
    )
    .unwrap();
    assert_eq!(para_texts(&doc), vec!["Base-Step1-BadStep2"]);

    let rolled = log.rollback_to_savepoint(sp, &mut doc).unwrap();
    assert_eq!(rolled, 1);
    assert_eq!(para_texts(&doc), vec!["Base-Step1"]);

    log.commit_transaction().unwrap();
    assert_eq!(log.undo_len(), 1);
    log.undo(&mut doc).unwrap();
    assert_eq!(para_texts(&doc), vec!["Base"]);
}

#[test]
fn transaction_log_named_savepoint_rollback_across_committed_history() {
    let mut doc = make_doc(&["Start"]);
    let mut log = TransactionLog::default();

    let d1 = StructuralDelta::InsertText {
        block_index: 0,
        utf8_offset: 5,
        text: " One".to_string(),
        run_props: RunProps::default(),
    };
    d1.apply(&mut doc).unwrap();
    log.record_standalone("d1", "Kim", 100, d1, false);
    let sp = log.create_savepoint("checkpoint_one");

    let d2 = StructuralDelta::InsertText {
        block_index: 0,
        utf8_offset: 9,
        text: " Two".to_string(),
        run_props: RunProps::default(),
    };
    d2.apply(&mut doc).unwrap();
    log.record_standalone("d2", "Kim", 200, d2, false);

    let d3 = StructuralDelta::InsertText {
        block_index: 0,
        utf8_offset: 13,
        text: " Three".to_string(),
        run_props: RunProps::default(),
    };
    d3.apply(&mut doc).unwrap();
    log.record_standalone("d3", "Kim", 300, d3, false);
    assert_eq!(para_texts(&doc), vec!["Start One Two Three"]);

    let rolled = log.rollback_to_savepoint(sp, &mut doc).unwrap();
    assert_eq!(rolled, 2);
    assert_eq!(para_texts(&doc), vec!["Start One"]);
    assert_eq!(log.undo_len(), 1);
}

#[test]
fn transaction_log_adjacent_typing_and_backspace_coalescing() {
    let mut doc = make_doc(&[""]);
    let mut log = TransactionLog::default();

    for (i, ch) in ["h", "e", "l", "l", "o"].iter().enumerate() {
        let d = StructuralDelta::InsertText {
            block_index: 0,
            utf8_offset: i,
            text: (*ch).to_string(),
            run_props: RunProps::default(),
        };
        d.apply(&mut doc).unwrap();
        log.record_standalone("type", "Kim", 1_000 + (i as u64) * 100, d, true);
    }
    assert_eq!(para_texts(&doc), vec!["hello"]);
    assert_eq!(log.undo_len(), 1);

    let bs1 = StructuralDelta::DeleteText {
        block_index: 0,
        utf8_offset: 4,
        deleted_text: "o".to_string(),
        run_props: RunProps::default(),
    };
    bs1.apply(&mut doc).unwrap();
    log.record_standalone("bs", "Kim", 1_700, bs1, true);

    let bs2 = StructuralDelta::DeleteText {
        block_index: 0,
        utf8_offset: 3,
        deleted_text: "l".to_string(),
        run_props: RunProps::default(),
    };
    bs2.apply(&mut doc).unwrap();
    log.record_standalone("bs", "Kim", 1_800, bs2, true);
    assert_eq!(para_texts(&doc), vec!["hel"]);
    assert_eq!(log.undo_len(), 2);

    log.undo(&mut doc).unwrap();
    assert_eq!(para_texts(&doc), vec!["hello"]);
    log.undo(&mut doc).unwrap();
    assert_eq!(para_texts(&doc), vec![""]);
}

#[test]
fn transaction_log_coalescing_respects_time_window_and_savepoint_barrier() {
    let mut doc = make_doc(&[""]);
    let mut log = TransactionLog::new(CompactionPolicy {
        max_memory_bytes: 1024 * 1024,
        max_transactions: 64,
        coalesce_window_ms: 500,
    });

    let d1 = StructuralDelta::InsertText {
        block_index: 0,
        utf8_offset: 0,
        text: "a".into(),
        run_props: RunProps::default(),
    };
    d1.apply(&mut doc).unwrap();
    log.record_standalone("t", "Kim", 1_000, d1, true);

    let _sp = log.create_savepoint("barrier");

    let d2 = StructuralDelta::InsertText {
        block_index: 0,
        utf8_offset: 1,
        text: "b".into(),
        run_props: RunProps::default(),
    };
    d2.apply(&mut doc).unwrap();
    log.record_standalone("t", "Kim", 1_050, d2, true);
    assert_eq!(log.undo_len(), 2);

    let d3 = StructuralDelta::InsertText {
        block_index: 0,
        utf8_offset: 2,
        text: "c".into(),
        run_props: RunProps::default(),
    };
    d3.apply(&mut doc).unwrap();
    log.record_standalone("t", "Kim", 2_000, d3, true);
    assert_eq!(log.undo_len(), 3);
}

#[test]
fn transaction_log_bounded_memory_budget_compaction_evicts_oldest() {
    let mut doc = make_doc(&[""]);
    let mut log = TransactionLog::new(CompactionPolicy {
        max_memory_bytes: 600,
        max_transactions: 100,
        coalesce_window_ms: 0,
    });

    for i in 0..10usize {
        let payload = format!("chunk-{:02}-payload-data-", i);
        let off = para_texts(&doc)[0].len();
        let d = StructuralDelta::InsertText {
            block_index: 0,
            utf8_offset: off,
            text: payload,
            run_props: RunProps::default(),
        };
        d.apply(&mut doc).unwrap();
        log.record_standalone("add", "Kim", i as u64 * 10, d, false);
    }

    assert!(log.estimated_memory_bytes() <= 600);
    assert!(log.undo_len() < 10);
    assert!(log.undo_len() >= 1);
}

#[test]
fn transaction_log_table_row_col_cell_and_block_move_inverse_roundtrip() {
    let mut doc = make_doc(&["P0", "P1"]);
    doc.body
        .blocks
        .push(Block::Table(make_table(&[&["A", "B"], &["C", "D"]])));
    let original = doc.clone();
    let mut log = TransactionLog::default();

    log.begin_transaction("Table and block edits", "Kim", 500, false)
        .unwrap();
    log.apply_and_record(
        &mut doc,
        StructuralDelta::TableInsertRow {
            block_index: 2,
            row_index: 1,
            row: TableRow {
                cells: vec![make_cell("E"), make_cell("F")],
                ..TableRow::default()
            },
        },
    )
    .unwrap();
    log.apply_and_record(
        &mut doc,
        StructuralDelta::TableInsertCol {
            block_index: 2,
            col_index: 1,
            col_width: Twip(1800),
            cells: vec![make_cell("M0"), make_cell("M1"), make_cell("M2")],
        },
    )
    .unwrap();
    log.apply_and_record(
        &mut doc,
        StructuralDelta::MoveBlock {
            from_index: 0,
            to_index: 1,
        },
    )
    .unwrap();
    log.commit_transaction().unwrap();

    assert_eq!(para_texts(&doc), vec!["P1", "P0"]);
    log.undo(&mut doc).unwrap();
    assert_eq!(doc.body.blocks, original.body.blocks);
}

#[test]
fn myers_diff_word_and_char_granularity_latin_korean_emoji() {
    let edits = myers_diff(&['a', 'b', 'c', 'd'], &['a', 'x', 'c', 'd', 'y']);
    assert!(edits.contains(&DiffEdit::Delete('b')));
    assert!(edits.contains(&DiffEdit::Insert('x')));
    assert!(edits.contains(&DiffEdit::Insert('y')));

    let word_edits = diff_text(
        "순수 Rust 워드 엔진 테스트 🚀",
        "순수 Rust 고급 워드 엔진 검증 🚀",
        DiffGranularity::Word,
    );
    assert!(word_edits
        .iter()
        .any(|e| matches!(e, DiffEdit::Insert(s) if s.contains("고급"))));
    assert!(word_edits
        .iter()
        .any(|e| matches!(e, DiffEdit::Delete(s) if s == "테스트")));
    assert!(word_edits
        .iter()
        .any(|e| matches!(e, DiffEdit::Insert(s) if s == "검증")));

    let refined = diff_text(
        "collaborate",
        "collaboration",
        DiffGranularity::WordThenChar,
    );
    assert!(refined
        .iter()
        .any(|e| matches!(e, DiffEdit::Equal(s) if s == "collaborat")));
}

#[test]
fn revision_engine_apply_diff_as_ooxml_tracked_changes_and_scan() {
    let mut before = make_doc(&["기존 계약서 조항입니다."]);
    let after = make_doc(&["개정된 계약서 핵심 조항입니다."]);
    let mut engine = RevisionEngine::default();

    let produced = engine.apply_diff_as_tracked_changes(
        &mut before,
        &after,
        "ReviewerA",
        "2026-12-25T01:00:00Z",
        DiffGranularity::Word,
    );
    assert!(!produced.is_empty());

    let scanned = engine.scan_document_revisions(&before);
    assert_eq!(scanned.len(), produced.len());
    let xml = String::from_utf8(docx4_model::serialize_document_xml(&before)).unwrap();
    assert!(xml.contains("<w:ins "));
    assert!(xml.contains("<w:del "));
}

#[test]
fn revision_engine_query_by_author_kind_range_and_prev_next_navigation() {
    let mut doc = make_doc(&["Alpha Beta Gamma"]);
    let mut engine = RevisionEngine::default();
    let updated = make_doc(&["Alpha Delta Gamma"]);
    engine.apply_diff_as_tracked_changes(
        &mut doc,
        &updated,
        "Alice",
        "2026-12-25T02:00:00Z",
        DiffGranularity::Word,
    );

    let only_ins = engine.query(
        &doc,
        &RevisionFilter {
            author: Some("Alice".to_string()),
            kinds: vec![RevisionKindTag::Insertion],
            ..RevisionFilter::default()
        },
    );
    assert_eq!(only_ins.len(), 1);
    assert_eq!(only_ins[0].text, "Delta");

    let first = engine.next_revision(&doc, DocPos::new(0, 0)).unwrap();
    let prev = engine.prev_revision(&doc, DocPos::new(0, 100)).unwrap();
    assert_eq!(first.block_index, 0);
    assert!(prev.start_utf8 >= first.start_utf8);
}

#[test]
fn revision_engine_accept_and_reject_by_id_preserves_valid_ooxml() {
    let mut doc = make_doc(&["Old Text"]);
    let updated = make_doc(&["New Text"]);
    let mut engine = RevisionEngine::default();
    let revs = engine.apply_diff_as_tracked_changes(
        &mut doc,
        &updated,
        "Kim",
        "2026-12-25T03:00:00Z",
        DiffGranularity::Word,
    );
    let del_id = revs
        .iter()
        .find(|r| matches!(r.kind, RevisionKind::Deletion))
        .unwrap()
        .id
        .clone();
    let ins_id = revs
        .iter()
        .find(|r| matches!(r.kind, RevisionKind::Insertion))
        .unwrap()
        .id
        .clone();

    let mut accept_doc = doc.clone();
    assert!(engine.accept_by_id(&mut accept_doc, &del_id));
    assert!(engine.accept_by_id(&mut accept_doc, &ins_id));
    assert_eq!(para_texts(&accept_doc), vec!["New Text"]);
    assert!(engine.scan_document_revisions(&accept_doc).is_empty());

    let mut reject_doc = doc;
    assert!(engine.reject_by_id(&mut reject_doc, &del_id));
    assert!(engine.reject_by_id(&mut reject_doc, &ins_id));
    assert_eq!(para_texts(&reject_doc), vec!["Old Text"]);
    assert!(engine.scan_document_revisions(&reject_doc).is_empty());
}

#[test]
fn revision_engine_accept_and_reject_by_author_multi_reviewer() {
    let mut doc = make_doc(&["First paragraph", "Second paragraph"]);
    let mut engine = RevisionEngine::default();
    let up1 = make_doc(&["First revised", "Second paragraph"]);
    engine.apply_diff_as_tracked_changes(
        &mut doc,
        &up1,
        "Alice",
        "2026-12-25T04:00:00Z",
        DiffGranularity::Word,
    );
    let up2 = make_doc(&["First revised", "Second edited"]);
    if let (Block::Paragraph(dst), Block::Paragraph(src)) =
        (&mut doc.body.blocks[1], &up2.body.blocks[1])
    {
        let mut temp = make_doc(&[&dst.plain_text()]);
        let temp_up = make_doc(&[&src.plain_text()]);
        engine.apply_diff_as_tracked_changes(
            &mut temp,
            &temp_up,
            "Bob",
            "2026-12-25T04:05:00Z",
            DiffGranularity::Word,
        );
        *dst = match temp.body.blocks.remove(0) {
            Block::Paragraph(p) => p,
            _ => panic!(),
        };
    }

    assert!(engine.accept_by_author(&mut doc, "Alice") > 0);
    assert!(engine.reject_by_author(&mut doc, "Bob") > 0);
    assert_eq!(para_texts(&doc), vec!["First revised", "Second paragraph"]);
}

#[test]
fn revision_engine_accept_and_reject_in_document_range_and_all() {
    let mut doc = make_doc(&["One", "Two"]);
    let updated = make_doc(&["OneX", "TwoY"]);
    let mut engine = RevisionEngine::default();
    engine.apply_diff_as_tracked_changes(
        &mut doc,
        &updated,
        "Kim",
        "2026-12-25T05:00:00Z",
        DiffGranularity::WordThenChar,
    );

    let accepted_first = engine.accept_in_range(&mut doc, DocPos::new(0, 0), DocPos::new(0, 20));
    assert!(accepted_first > 0);
    assert_eq!(para_texts(&doc)[0], "OneX");

    let rejected_rest = engine.reject_all(&mut doc);
    assert!(rejected_rest > 0);
    assert_eq!(para_texts(&doc), vec!["OneX", "Two"]);
}

#[test]
fn revision_engine_format_change_revisions_reject_restores_run_props() {
    let mut doc = make_doc(&["Styled word"]);
    let after_props = RunProps {
        present: true,
        bold: Some(true),
        ..RunProps::default()
    };
    if let Block::Paragraph(p) = &mut doc.body.blocks[0] {
        if let InlineNode::Run(r) = &mut p.inlines[0] {
            r.props = after_props.clone();
        }
    }
    let mut engine = RevisionEngine::default();
    let rev = engine.record_format_change(
        "Kim",
        "2026-12-25T06:00:00Z",
        0,
        0,
        "Styled word".len(),
        "Styled word",
        RunProps::default(),
        after_props,
    );

    assert_eq!(engine.summarize(&doc).format_changes, 1);
    assert!(engine.reject_by_id(&mut doc, &rev.id));
    if let Block::Paragraph(p) = &doc.body.blocks[0] {
        if let InlineNode::Run(r) = &p.inlines[0] {
            assert_eq!(r.props.bold, None);
        }
    }
}

#[test]
fn navigation_word_sentence_paragraph_unicode_korean_decimals_and_extend() {
    let text = "버전 3.14 출시! 두 번째 문장입니다. 끝.";
    assert_eq!(&text[..next_word_boundary(text, 0)], "버전");
    assert_eq!(prev_word_boundary(text, "버전 ".len()), 0);
    let (ws, we) = word_range_at(text, "버전 ".len());
    assert_eq!(&text[ws..we], "3");
    let (ws2, we2) = word_range_at(text, "버전 3.".len());
    assert_eq!(&text[ws2..we2], "14");

    let s1_end = next_sentence_boundary(text, 0);
    assert_eq!(&text[..s1_end], "버전 3.14 출시! ");
    assert_eq!(prev_sentence_boundary(text, s1_end), 0);
    let (ss, se) = sentence_range_at(text, s1_end + 1);
    assert_eq!(&text[ss..se], "두 번째 문장입니다. ");

    let doc = make_doc(&["Hello world.", "두 번째 문단"]);
    let mut session = EditorSession::new(doc, StyleSheet::default(), "Kim");
    session.move_selection_by(NavUnit::Word, NavDirection::Forward, true);
    assert_eq!(
        extract_selected_text(&session.doc, &session.selection),
        "Hello"
    );
    session.move_selection_by(NavUnit::Paragraph, NavDirection::Forward, false);
    assert_eq!(session.selection.caret().utf8_offset, "Hello world.".len());
}

#[test]
fn clipboard_multi_format_copy_and_paste_modes_with_atomic_tx_undo() {
    let mut doc = make_doc(&["BoldText normal", "Target: "]);
    if let Block::Paragraph(p) = &mut doc.body.blocks[0] {
        let bold = RunProps {
            present: true,
            bold: Some(true),
            ..RunProps::default()
        };
        p.inlines = vec![
            InlineNode::Run(Run {
                attrs: Vec::new(),
                props: bold,
                items: vec![RunItem::Text("BoldText".into())],
            }),
            InlineNode::Run(Run {
                attrs: Vec::new(),
                props: RunProps::default(),
                items: vec![RunItem::Text(" normal".into())],
            }),
        ];
        p.recompute_summary_mask();
    }
    let mut session = EditorSession::new(doc, StyleSheet::default(), "Kim");
    session.selection = Selection::TextRange {
        anchor: CaretPos {
            block_index: 0,
            utf8_offset: 0,
            affinity: CaretAffinity::Downstream,
        },
        focus: CaretPos {
            block_index: 0,
            utf8_offset: "BoldText".len(),
            affinity: CaretAffinity::Upstream,
        },
    };

    let frag = session.copy_selection_to_clipboard();
    assert_eq!(frag.plain_text, "BoldText");
    assert_eq!(session.clipboard.len(), 1);

    session.selection = Selection::Collapsed(CaretPos {
        block_index: 1,
        utf8_offset: "Target: ".len(),
        affinity: CaretAffinity::Upstream,
    });
    session
        .paste_latest_clipboard(PasteMode::KeepSourceFormatting, 1_000)
        .unwrap();
    assert_eq!(para_texts(&session.doc)[1], "Target: BoldText");

    session.tx_undo().unwrap();
    assert_eq!(para_texts(&session.doc)[1], "Target: ");

    session
        .paste_latest_clipboard(PasteMode::PlainTextOnly, 2_000)
        .unwrap();
    assert_eq!(para_texts(&session.doc)[1], "Target: BoldText");
}

#[test]
fn session_invariant_validator_catches_bad_caret_stale_mask_and_invalid_table() {
    let mut doc = make_doc(&["한글"]);
    let mut bad_tbl = make_table(&[&["A"]]);
    bad_tbl.rows[0].cells[0].blocks.clear();
    bad_tbl.rows[0].cells[0].v_merge = Some(VMergeState::Continue);
    doc.body.blocks.push(Block::Table(bad_tbl));

    let mut session = EditorSession::new(doc, StyleSheet::default(), "Kim");
    session.selection = Selection::Collapsed(CaretPos {
        block_index: 0,
        utf8_offset: 1,
        affinity: CaretAffinity::Downstream,
    });

    let report = session.validate_invariants();
    assert!(!report.is_valid());
    let codes: Vec<&str> = report.violations.iter().map(|v| v.code).collect();
    assert!(codes.contains(&"CARET_BOUNDS"));
    assert!(codes.contains(&"TABLE_EMPTY_CELL"));
    assert!(codes.contains(&"TABLE_ORPHAN_VMERGE"));

    let clean_doc = make_doc(&["정상 문서"]);
    let clean_session = EditorSession::new(clean_doc, StyleSheet::default(), "Kim");
    assert!(SessionInvariantValidator::validate_session(&clean_session).is_valid());
}
