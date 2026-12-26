// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::BTreeMap;

use docx4_collab::{
    compute_cluster_stability_horizon, transform_structural_pair,
    verify_rga_permutation_convergence, CausalDeliveryBuffer, CausalEnvelope, CollabOp,
    CrdtAnchoredSelection, CrdtPeerNode, DeterministicMeshSim, DocPos, FormatPatch, MarkAttr,
    MarkValue, ParaPropUpdate, ParagraphPropsPatch, PeerAwarenessState, PeerSelection,
    PresenceTracker, RgaOp, RgaTextCrdt, RichCrdtDocument, SiteId, StructuralOp,
    StructuralOtClient, StructuralOtHub, TableCellPatch, TableOp, VectorClock,
};
use docx4_model::{
    Block, CellVAlign, InlineNode, Justification, Paragraph, Run, RunItem, RunProps, Table,
    TableCell, TableRow, WordDocument,
};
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

fn make_table_doc(rows: &[&[&str]]) -> WordDocument {
    let mut doc = make_doc(&["Before"]);
    let tbl_rows = rows
        .iter()
        .map(|r| TableRow {
            attrs: Vec::new(),
            tr_pr: None,
            is_header: false,
            cant_split: false,
            cells: r
                .iter()
                .map(|txt| {
                    let mut p = Paragraph::default();
                    if !txt.is_empty() {
                        p.inlines.push(InlineNode::Run(Run {
                            attrs: Vec::new(),
                            props: RunProps::default(),
                            items: vec![RunItem::Text((*txt).to_string())],
                        }));
                    }
                    p.recompute_summary_mask();
                    TableCell {
                        grid_span: 1,
                        blocks: vec![Block::Paragraph(p)],
                        ..TableCell::default()
                    }
                })
                .collect(),
            ..TableRow::default()
        })
        .collect();
    let mut tbl = Table {
        rows: tbl_rows,
        ..Table::default()
    };
    tbl.recompute_summary_mask();
    doc.body.blocks.push(Block::Table(tbl));
    doc.body.blocks.push(Block::Paragraph(Paragraph::default()));
    doc
}

fn table_matrix(doc: &WordDocument, block_idx: usize) -> Vec<Vec<String>> {
    match &doc.body.blocks[block_idx] {
        Block::Table(t) => t
            .rows
            .iter()
            .map(|r| {
                r.cells
                    .iter()
                    .map(|c| match c.blocks.first() {
                        Some(Block::Paragraph(p)) => p.plain_text(),
                        _ => String::new(),
                    })
                    .collect()
            })
            .collect(),
        _ => panic!("expected table at block {}", block_idx),
    }
}

#[test]
fn vector_clock_dominates_concurrency_and_stability_horizon() {
    let (s1, s2, s3) = (SiteId(1), SiteId(2), SiteId(3));
    let mut c1 = VectorClock::new();
    let mut c2 = VectorClock::new();
    let mut c3 = VectorClock::new();

    c1.observe(s1, 5);
    c1.observe(s2, 2);
    c2.observe(s1, 3);
    c2.observe(s2, 4);
    assert!(c1.is_concurrent_with(&c2));

    c3.merge(&c1);
    c3.merge(&c2);
    c3.increment(s3);
    assert!(c3.dominates(&c1));
    assert!(c3.dominates(&c2));
    assert!(c1.happens_before(&c3));

    let horizon = VectorClock::stability_horizon(&[&c1, &c2, &c3], &[s1, s2, s3]);
    assert_eq!(horizon.get(s1), 3);
    assert_eq!(horizon.get(s2), 2);
    assert_eq!(horizon.get(s3), 0);

    let missing = c3.missing_ranges_for(&c1);
    assert_eq!(missing, vec![(s2, 3, 4), (s3, 1, 1)]);
}

#[test]
fn causal_delivery_buffer_reorders_out_of_order_and_deduplicates_packets() {
    let mut buf: CausalDeliveryBuffer<&str> = CausalDeliveryBuffer::new(32);
    let (s1, s2) = (SiteId(1), SiteId(2));

    let mut deps_s2 = VectorClock::new();
    deps_s2.observe(s1, 2);

    let p3 = CausalEnvelope {
        origin_site: s2,
        origin_seq: 1,
        lamport_clock: 3,
        causal_deps: deps_s2,
        payload: "s2-after-s1#2",
    };
    let p2 = CausalEnvelope {
        origin_site: s1,
        origin_seq: 2,
        lamport_clock: 2,
        causal_deps: VectorClock::new(),
        payload: "s1#2",
    };
    let p1 = CausalEnvelope {
        origin_site: s1,
        origin_seq: 1,
        lamport_clock: 1,
        causal_deps: VectorClock::new(),
        payload: "s1#1",
    };

    assert!(buf.push_and_drain(p3.clone()).unwrap().is_empty());
    assert!(buf.push_and_drain(p2.clone()).unwrap().is_empty());
    assert_eq!(buf.pending_count(), 2);
    assert!(buf.blocked_missing_sites().contains(&s1));

    assert!(buf.push_and_drain(p2).unwrap().is_empty());
    assert_eq!(buf.duplicate_count(), 1);

    let drained = buf.push_and_drain(p1).unwrap();
    let payloads: Vec<&str> = drained.into_iter().map(|e| e.payload).collect();
    assert_eq!(payloads, vec!["s1#1", "s1#2", "s2-after-s1#2"]);
    assert_eq!(buf.pending_count(), 0);

    assert!(buf.push_and_drain(p3).unwrap().is_empty());
    assert_eq!(buf.duplicate_count(), 2);
}

#[test]
fn rga_text_crdt_three_peer_utf8_korean_cjk_emoji_convergence() {
    let seed = "문서 🚀 東京";
    let mut p1 = RgaTextCrdt::with_initial_text(SiteId(1), SiteId(0), seed);
    let mut p2 = RgaTextCrdt::with_initial_text(SiteId(2), SiteId(0), seed);
    let mut p3 = RgaTextCrdt::with_initial_text(SiteId(3), SiteId(0), seed);

    let op1 = p1.local_insert_str("문서 ".len(), "한글✨");
    let op2 = p2.local_insert_str("문서 ".len(), "协作");
    let op3 = p3.local_delete_utf8_range("문서 ".len(), "문서 🚀".len());
    let op4 = p3.local_insert_str(0, "🔥 ");

    let all_ops = vec![op1, op2, op3, op4];
    for op in &all_ops {
        p1.apply_remote_op(op);
    }
    for op in all_ops.iter().rev() {
        p2.apply_remote_op(op);
    }
    for &idx in &[2usize, 0, 3, 1] {
        p3.apply_remote_op(&all_ops[idx]);
    }

    assert_eq!(p1.to_plain_string(), p2.to_plain_string());
    assert_eq!(p2.to_plain_string(), p3.to_plain_string());
    assert!(p1.to_plain_string().starts_with("🔥 문서 "));
    assert!(p1.to_plain_string().contains("한글✨"));
    assert!(p1.to_plain_string().contains("协作"));
    assert!(!p1.to_plain_string().contains('🚀'));
    assert!(p1.verify_invariants().is_ok());
    assert!(p2.verify_invariants().is_ok());
    assert!(p3.verify_invariants().is_ok());
}

#[test]
fn rga_text_crdt_five_peer_random_permutations_strong_eventual_consistency() {
    let init = "Alpha 가나다 日本語 🌍";
    let mut ops: Vec<RgaOp> = Vec::new();
    for s in 1..=5u32 {
        let mut peer = RgaTextCrdt::with_initial_text(SiteId(s), SiteId(0), init);
        let ins_pos = if s % 2 == 0 { 0 } else { "Alpha ".len() };
        ops.push(peer.local_insert_str(ins_pos, &format!("[P{}★]", s)));
        if s == 3 {
            ops.push(peer.local_delete_utf8_range(0, "Alpha ".len()));
        }
    }

    let order_a: Vec<usize> = (0..ops.len()).collect();
    let order_b: Vec<usize> = (0..ops.len()).rev().collect();
    let order_c: Vec<usize> = vec![4, 1, 5, 0, 3, 2];

    assert!(verify_rga_permutation_convergence(
        init, &ops, &order_a, &order_b
    ));
    assert!(verify_rga_permutation_convergence(
        init, &ops, &order_a, &order_c
    ));
    assert!(verify_rga_permutation_convergence(
        init, &ops, &order_b, &order_c
    ));
}

#[test]
fn rga_text_crdt_stability_horizon_tombstone_gc_preserves_subsequent_inserts() {
    let mut a = RgaTextCrdt::with_initial_text(SiteId(1), SiteId(0), "가나다라마바");
    let mut b = RgaTextCrdt::with_initial_text(SiteId(2), SiteId(0), "가나다라마바");

    let del = a.local_delete_utf8_range("가".len(), "가나다라".len());
    b.apply_remote_op(&del);
    assert_eq!(a.to_plain_string(), "가마바");
    assert_eq!(a.tombstone_count(), 3);

    let horizon = VectorClock::stability_horizon(
        &[a.vector_clock(), b.vector_clock()],
        &[SiteId(0), SiteId(1), SiteId(2)],
    );
    let st_a = a.gc_tombstones(&horizon);
    let st_b = b.gc_tombstones(&horizon);
    assert_eq!(st_a.collected, 3);
    assert_eq!(st_b.collected, 3);
    assert_eq!(a.tombstone_count(), 0);
    assert!(a.verify_invariants().is_ok());

    let ins = a.local_insert_str("가".len(), "새글");
    b.apply_remote_op(&ins);
    assert_eq!(a.to_plain_string(), "가새글마바");
    assert_eq!(b.to_plain_string(), "가새글마바");
}

#[test]
fn rga_text_crdt_anti_entropy_delta_sync_heals_lagging_peer() {
    let mut fast = RgaTextCrdt::with_initial_text(SiteId(1), SiteId(0), "Hello");
    let mut lagging = RgaTextCrdt::with_initial_text(SiteId(2), SiteId(0), "Hello");

    fast.local_insert_str(5, " 한국어");
    fast.local_insert_str(0, ">>> ");
    fast.local_delete_utf8_range(4, 9);

    let delta = fast.extract_delta_since(lagging.vector_clock());
    assert!(!delta.is_empty());
    for op in &delta {
        lagging.apply_remote_op(op);
    }
    assert_eq!(fast.to_plain_string(), lagging.to_plain_string());
    assert_eq!(fast.to_plain_string(), ">>>  한국어");
}

#[test]
fn peritext_concurrent_bold_italic_color_marks_converge_deterministically() {
    let mut d1 =
        RichCrdtDocument::from_paragraphs(SiteId(1), SiteId(0), &["협업 리치 텍스트 엔진"]);
    let mut d2 =
        RichCrdtDocument::from_paragraphs(SiteId(2), SiteId(0), &["협업 리치 텍스트 엔진"]);
    let pid = d1.visible_paragraph_ids()[0];

    let m1 = d1
        .local_format_range(
            pid,
            0,
            "협업 리치".len(),
            MarkAttr::Bold,
            MarkValue::Flag(true),
        )
        .unwrap();
    let m2 = d1
        .local_format_range(
            pid,
            0,
            "협업 리치".len(),
            MarkAttr::ColorHex,
            MarkValue::Color(Some("DC2626".to_string())),
        )
        .unwrap();

    let m3 = d2
        .local_format_range(
            pid,
            "협업 ".len(),
            "협업 리치 텍스트".len(),
            MarkAttr::Italic,
            MarkValue::Flag(true),
        )
        .unwrap();
    let m4 = d2
        .local_format_range(
            pid,
            "협업 ".len(),
            "협업 리치 텍스트".len(),
            MarkAttr::ColorHex,
            MarkValue::Color(Some("2563EB".to_string())),
        )
        .unwrap();

    d1.apply_remote_op(&m3);
    d1.apply_remote_op(&m4);
    d2.apply_remote_op(&m1);
    d2.apply_remote_op(&m2);

    let s1 = d1.paragraph(pid).unwrap().materialize_styled_spans();
    let s2 = d2.paragraph(pid).unwrap().materialize_styled_spans();
    assert_eq!(s1, s2);
    assert!(s1
        .iter()
        .any(|sp| sp.props.bold == Some(true) && sp.props.italic == Some(true)));
}

#[test]
fn peritext_rich_crdt_document_word_roundtrip_and_paragraph_props_lww() {
    let mut wdoc = make_doc(&["제목 문단", "본문 문단"]);
    if let Block::Paragraph(p) = &mut wdoc.body.blocks[0] {
        p.props.justification = Some(Justification::Center);
        if let InlineNode::Run(r) = &mut p.inlines[0] {
            r.props.present = true;
            r.props.bold = Some(true);
            r.props.color_hex = Some("1D4ED8".to_string());
        }
    }

    let mut r1 = RichCrdtDocument::from_word_document(SiteId(1), SiteId(0), &wdoc);
    let mut r2 = RichCrdtDocument::from_word_document(SiteId(2), SiteId(0), &wdoc);
    let pid = r1.visible_paragraph_ids()[0];

    let op1 = r1
        .local_set_para_prop(pid, ParaPropUpdate::Justification(Some(Justification::End)))
        .unwrap();
    let op2 = r2
        .local_set_para_prop(
            pid,
            ParaPropUpdate::Justification(Some(Justification::Both)),
        )
        .unwrap();
    r1.apply_remote_op(&op2);
    r2.apply_remote_op(&op1);

    let out1 = r1.to_word_document();
    let out2 = r2.to_word_document();
    assert_eq!(out1.body.blocks, out2.body.blocks);
}

#[test]
fn mesh_network_partition_concurrent_edits_and_heal_converges_five_peers() {
    let sites = [SiteId(1), SiteId(2), SiteId(3), SiteId(4), SiteId(5)];
    let mut peers: BTreeMap<SiteId, CrdtPeerNode> = sites
        .iter()
        .map(|&s| {
            let doc = RichCrdtDocument::from_paragraphs(s, SiteId(0), &["분산 문서 협업 🌐"]);
            (s, CrdtPeerNode::new(doc))
        })
        .collect();
    let pid = peers[&SiteId(1)].doc.visible_paragraph_ids()[0];
    let mut sim = DeterministicMeshSim::new();

    sim.partition(&[SiteId(1), SiteId(2)], &[SiteId(3), SiteId(4), SiteId(5)]);

    for &s in &sites {
        let op = peers
            .get_mut(&s)
            .unwrap()
            .doc
            .local_insert_text(pid, 0, &format!("S{}:", s.0))
            .unwrap();
        let env = peers.get_mut(&s).unwrap().enqueue_local_op(op);
        sim.broadcast(s, &sites, &env);
    }

    sim.shuffle_in_flight(0xABCD_1234);
    sim.deliver_available(&mut peers).unwrap();
    assert!(sim.in_flight_count() > 0);
    assert_ne!(
        peers[&SiteId(1)].doc.plain_paragraphs(),
        peers[&SiteId(3)].doc.plain_paragraphs()
    );

    sim.heal_all_partitions();
    sim.inject_duplicates(2);
    sim.shuffle_in_flight(0xDEAD_BEEF);
    sim.deliver_available(&mut peers).unwrap();
    assert_eq!(sim.in_flight_count(), 0);

    let expected = peers[&SiteId(1)].doc.plain_paragraphs();
    for &s in &sites[1..] {
        assert_eq!(peers[&s].doc.plain_paragraphs(), expected);
    }
    let horizon = compute_cluster_stability_horizon(&peers);
    assert!(horizon.site_count() >= 5);
}

#[test]
fn mesh_duplicate_and_shuffled_packets_preserve_idempotency_and_sec() {
    let sites = [SiteId(1), SiteId(2), SiteId(3)];
    let mut peers: BTreeMap<SiteId, CrdtPeerNode> = sites
        .iter()
        .map(|&s| {
            let doc = RichCrdtDocument::from_paragraphs(s, SiteId(0), &["초기"]);
            (s, CrdtPeerNode::new(doc))
        })
        .collect();
    let pid = peers[&SiteId(1)].doc.visible_paragraph_ids()[0];
    let mut sim = DeterministicMeshSim::new();

    for round in 0..3 {
        for &s in &sites {
            let op = peers
                .get_mut(&s)
                .unwrap()
                .doc
                .local_insert_text(pid, 0, &format!("{}-", round))
                .unwrap();
            let env = peers.get_mut(&s).unwrap().enqueue_local_op(op);
            sim.broadcast(s, &sites, &env);
        }
    }
    sim.inject_duplicates(1);
    sim.shuffle_in_flight(987654321);
    sim.deliver_available(&mut peers).unwrap();

    let p1 = peers[&SiteId(1)].doc.plain_paragraphs();
    assert_eq!(peers[&SiteId(2)].doc.plain_paragraphs(), p1);
    assert_eq!(peers[&SiteId(3)].doc.plain_paragraphs(), p1);
    assert!(peers[&SiteId(2)].buffer.duplicate_count() > 0);
}

#[test]
fn structural_ot_tp1_diamond_format_span_vs_insert_delete_split() {
    let base = make_doc(&["가나다라마바"]);
    let fmt = StructuralOp::FormatSpan {
        block: 0,
        start: "가".len() as u32,
        end: "가나다라".len() as u32,
        patch: FormatPatch {
            bold: Some(Some(true)),
            ..FormatPatch::default()
        },
    };
    let text_ops = vec![
        StructuralOp::Text(CollabOp::InsertText {
            pos: DocPos::new(0, 0),
            text: "앞".to_string(),
        }),
        StructuralOp::Text(CollabOp::DeleteText {
            block: 0,
            start: "가나".len() as u32,
            deleted_text: "다".to_string(),
        }),
        StructuralOp::Text(CollabOp::SplitParagraph {
            pos: DocPos::new(0, "가나".len() as u32),
        }),
    ];

    for op_b in &text_ops {
        let (a_p, b_p) = transform_structural_pair(&fmt, op_b, true);
        let mut d_ab = base.clone();
        fmt.apply_to_document(&mut d_ab).unwrap();
        b_p.apply_to_document(&mut d_ab).unwrap();

        let mut d_ba = base.clone();
        op_b.apply_to_document(&mut d_ba).unwrap();
        a_p.apply_to_document(&mut d_ba).unwrap();

        let t_ab: Vec<String> = d_ab
            .body
            .blocks
            .iter()
            .filter_map(|b| match b {
                Block::Paragraph(p) => Some(p.plain_text()),
                _ => None,
            })
            .collect();
        let t_ba: Vec<String> = d_ba
            .body
            .blocks
            .iter()
            .filter_map(|b| match b {
                Block::Paragraph(p) => Some(p.plain_text()),
                _ => None,
            })
            .collect();
        assert_eq!(t_ab, t_ba);
    }
}

#[test]
fn structural_ot_tp1_diamond_overlapping_concurrent_format_spans() {
    let base = make_doc(&["ABCDEFGH"]);
    let op_a = StructuralOp::FormatSpan {
        block: 0,
        start: 0,
        end: 6,
        patch: FormatPatch {
            bold: Some(Some(true)),
            color_hex: Some(Some("FF0000".to_string())),
            ..FormatPatch::default()
        },
    };
    let op_b = StructuralOp::FormatSpan {
        block: 0,
        start: 3,
        end: 8,
        patch: FormatPatch {
            italic: Some(Some(true)),
            color_hex: Some(Some("0000FF".to_string())),
            ..FormatPatch::default()
        },
    };

    let (a_p, b_p) = transform_structural_pair(&op_a, &op_b, true);
    let mut d_ab = base.clone();
    op_a.apply_to_document(&mut d_ab).unwrap();
    b_p.apply_to_document(&mut d_ab).unwrap();

    let mut d_ba = base.clone();
    op_b.apply_to_document(&mut d_ba).unwrap();
    a_p.apply_to_document(&mut d_ba).unwrap();

    assert_eq!(d_ab.body.blocks, d_ba.body.blocks);
}

#[test]
fn structural_ot_tp1_diamond_paragraph_props_concurrent_patches() {
    let base = make_doc(&["문단 속성 동시 편집"]);
    let op_a = StructuralOp::SetParagraphProps {
        block: 0,
        patch: ParagraphPropsPatch {
            justification: Some(Some(Justification::Center)),
            indent_left_twip: Some(Some(720)),
            ..ParagraphPropsPatch::default()
        },
    };
    let op_b = StructuralOp::SetParagraphProps {
        block: 0,
        patch: ParagraphPropsPatch {
            justification: Some(Some(Justification::End)),
            keep_next: Some(Some(true)),
            ..ParagraphPropsPatch::default()
        },
    };
    let (a_p, b_p) = transform_structural_pair(&op_a, &op_b, true);
    let mut d_ab = base.clone();
    op_a.apply_to_document(&mut d_ab).unwrap();
    b_p.apply_to_document(&mut d_ab).unwrap();

    let mut d_ba = base.clone();
    op_b.apply_to_document(&mut d_ba).unwrap();
    a_p.apply_to_document(&mut d_ba).unwrap();

    assert_eq!(d_ab.body.blocks, d_ba.body.blocks);
}

#[test]
fn structural_ot_tp1_diamond_table_row_col_insert_delete_and_cell_edits() {
    let base = make_table_doc(&[&["A1", "B1"], &["A2", "B2"]]);
    let ops = [
        StructuralOp::TableMutation {
            block: 1,
            table_op: TableOp::InsertRow {
                row_index: 1,
                cell_texts: vec!["X1".into(), "X2".into()],
            },
        },
        StructuralOp::TableMutation {
            block: 1,
            table_op: TableOp::InsertCol {
                col_index: 1,
                width_twip: 2400,
            },
        },
        StructuralOp::TableMutation {
            block: 1,
            table_op: TableOp::EditCell {
                row_index: 1,
                col_index: 1,
                op: CollabOp::InsertText {
                    pos: DocPos::new(0, 2),
                    text: "!".into(),
                },
            },
        },
        StructuralOp::TableMutation {
            block: 1,
            table_op: TableOp::FormatCell {
                row_index: 0,
                col_index: 0,
                patch: TableCellPatch {
                    v_align: Some(CellVAlign::Center),
                    ..TableCellPatch::default()
                },
            },
        },
    ];

    for (i, a) in ops.iter().enumerate() {
        for (j, b) in ops.iter().enumerate() {
            let (a_p, b_p) = transform_structural_pair(a, b, i < j);
            let mut d_ab = base.clone();
            a.apply_to_document(&mut d_ab).unwrap();
            b_p.apply_to_document(&mut d_ab).unwrap();

            let mut d_ba = base.clone();
            b.apply_to_document(&mut d_ba).unwrap();
            a_p.apply_to_document(&mut d_ba).unwrap();

            assert_eq!(
                table_matrix(&d_ab, 1),
                table_matrix(&d_ba, 1),
                "mismatch ({}, {})",
                i,
                j
            );
        }
    }
}

#[test]
fn structural_ot_tp1_diamond_block_insert_delete_shifts_table_and_text_refs() {
    let base = make_table_doc(&[&["R0C0", "R0C1"]]);
    let ins_blk = StructuralOp::InsertBlock {
        index: 0,
        block: Block::Paragraph(Paragraph::default()),
    };
    let tbl_op = StructuralOp::TableMutation {
        block: 1,
        table_op: TableOp::EditCell {
            row_index: 0,
            col_index: 0,
            op: CollabOp::InsertText {
                pos: DocPos::new(0, 4),
                text: "_ok".into(),
            },
        },
    };
    let (a_p, b_p) = transform_structural_pair(&ins_blk, &tbl_op, true);

    let mut d_ab = base.clone();
    ins_blk.apply_to_document(&mut d_ab).unwrap();
    b_p.apply_to_document(&mut d_ab).unwrap();

    let mut d_ba = base.clone();
    tbl_op.apply_to_document(&mut d_ba).unwrap();
    a_p.apply_to_document(&mut d_ba).unwrap();

    assert_eq!(table_matrix(&d_ab, 2), table_matrix(&d_ba, 2));
    assert_eq!(table_matrix(&d_ab, 2)[0][0], "R0C0_ok");
}

#[test]
fn structural_ot_hub_three_peer_concurrent_rich_table_and_format_convergence() {
    let init = make_table_doc(&[&["셀1", "셀2"], &["셀3", "셀4"]]);
    let mut d1 = init.clone();
    let mut d2 = init.clone();
    let mut d3 = init;
    let mut c1 = StructuralOtClient::new(1);
    let mut c2 = StructuralOtClient::new(2);
    let mut c3 = StructuralOtClient::new(3);
    let mut hub = StructuralOtHub::new();

    let op1 = StructuralOp::FormatSpan {
        block: 0,
        start: 0,
        end: 6,
        patch: FormatPatch {
            bold: Some(Some(true)),
            ..FormatPatch::default()
        },
    };
    let op2 = StructuralOp::TableMutation {
        block: 1,
        table_op: TableOp::InsertRow {
            row_index: 1,
            cell_texts: vec!["신규A".into(), "신규B".into()],
        },
    };
    let op3 = StructuralOp::TableMutation {
        block: 1,
        table_op: TableOp::EditCell {
            row_index: 1,
            col_index: 0,
            op: CollabOp::InsertText {
                pos: DocPos::new(0, 0),
                text: "*".into(),
            },
        },
    };

    op1.apply_to_document(&mut d1).unwrap();
    let m1 = c1.stage_local(op1);
    op2.apply_to_document(&mut d2).unwrap();
    let m2 = c2.stage_local(op2);
    op3.apply_to_document(&mut d3).unwrap();
    let m3 = c3.stage_local(op3);

    for (oid, rev, op) in [m2, m3, m1] {
        let (srev, orig, sop) = hub.receive_op(oid, rev, op);
        for (client, doc) in [(&mut c1, &mut d1), (&mut c2, &mut d2), (&mut c3, &mut d3)] {
            if let Some(rem) = client.receive_broadcast(srev, orig, &sop) {
                rem.apply_to_document(doc).unwrap();
            }
        }
    }

    assert_eq!(d1.body.blocks, d2.body.blocks);
    assert_eq!(d2.body.blocks, d3.body.blocks);
    assert_eq!(table_matrix(&d1, 1)[2][0], "*셀3");
}

#[test]
fn presence_tracker_projects_ot_selections_and_prunes_stale_peers() {
    let mut tracker = PresenceTracker::new();
    tracker.upsert_peer(PeerAwarenessState {
        site: SiteId(10),
        author: "Kim".to_string(),
        color_hex: "2563EB".to_string(),
        selection: PeerSelection::range(DocPos::new(0, 6), DocPos::new(0, 12)),
        crdt_selection: None,
        active_table_cell: None,
        last_heartbeat_ms: 1_000,
        state_version: 1,
    });
    tracker.upsert_peer(PeerAwarenessState {
        site: SiteId(20),
        author: "Lee".to_string(),
        color_hex: "16A34A".to_string(),
        selection: PeerSelection::collapsed(DocPos::new(0, 3)),
        crdt_selection: None,
        active_table_cell: None,
        last_heartbeat_ms: 9_500,
        state_version: 1,
    });

    let ins = CollabOp::InsertText {
        pos: DocPos::new(0, 0),
        text: "한글".to_string(),
    };
    tracker.project_all_against_collab_op(&ins, None);
    let kim = tracker.peer(SiteId(10)).unwrap();
    assert_eq!(kim.selection.anchor, DocPos::new(0, 12));
    assert_eq!(kim.selection.focus, DocPos::new(0, 18));

    let pruned = tracker.prune_stale_peers(10_000, 5_000);
    assert_eq!(pruned, vec![SiteId(10)]);
    assert_eq!(tracker.peer_count(), 1);
}

#[test]
fn presence_tracker_crdt_anchored_selection_survives_remote_korean_inserts() {
    let mut doc = RichCrdtDocument::from_paragraphs(SiteId(1), SiteId(0), &["가나다라마"]);
    let pid = doc.visible_paragraph_ids()[0];
    let anchored = CrdtAnchoredSelection::anchor_from_utf8(
        pid,
        &doc.paragraph(pid).unwrap().text,
        "가나".len(),
        "가나다라".len(),
    );

    let mut tracker = PresenceTracker::new();
    tracker.upsert_peer(PeerAwarenessState {
        site: SiteId(2),
        author: "Park".to_string(),
        color_hex: "DC2626".to_string(),
        selection: PeerSelection::default(),
        crdt_selection: Some(anchored),
        active_table_cell: None,
        last_heartbeat_ms: 100,
        state_version: 1,
    });

    doc.local_insert_text(pid, 0, "머릿말 ").unwrap();
    tracker.refresh_crdt_selections(&doc);

    let sel = tracker.peer(SiteId(2)).unwrap().selection;
    assert_eq!(sel.anchor.utf8_offset as usize, "머릿말 가나".len());
    assert_eq!(sel.focus.utf8_offset as usize, "머릿말 가나다라".len());
}
