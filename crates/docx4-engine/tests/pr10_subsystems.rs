// SPDX-License-Identifier: MIT OR Apache-2.0

use docx4_engine::{
    build_envelope_document, build_mailing_labels_document, combine_documents, compare_documents,
    evaluate_table_formula, execute_mail_merge, execute_protected_transaction,
    find_all_in_document, generate_index_blocks, generate_toc_blocks,
    insert_citation_mid_paragraph, paragraph_plain_text, parse_sources_xml,
    render_bibliography_list, replace_all_in_document, serialize_sources_xml, AutoCorrectEngine,
    BibSource, CitationStyle, CompareOptions, EditActionKind, EditableRegion, EnvelopePreset,
    LabelSheetPreset, ProtectionError, ProtectionMode, ProtectionPolicy, RecoveryJournal,
    TocSwitches, WildcardPattern,
};
use docx4_formats::{import_to_docx_bytes, DocumentFormat, TabularSheet};
use docx4_model::OpcPackageModelExt;
use docx4_model::{Block, InlineNode, Paragraph, Run, RunItem, RunProps};
use docx4_opc::{OpcPackage, PackageLimits};

fn doc_from_md(md: &str) -> docx4_model::WordDocument {
    let bytes = import_to_docx_bytes(md.as_bytes(), Some(DocumentFormat::Markdown), None).unwrap();
    let lim = PackageLimits::word_reader_compatible();
    let pkg = OpcPackage::open(&bytes, &lim).unwrap();
    pkg.load_main_document(&lim.xml_limits).unwrap()
}

#[test]
fn mail_merge_rules_envelopes_and_labels() {
    let tpl = doc_from_md(
        "{{ SKIPIF Quota < \"100\" }}Hello {{ MERGEFIELD Name \\\\* TitleCap }} ({{ IF City = \"Seoul\" \"KR-HQ\" \"Branch\" }}) #{{ MERGESEQ }}",
    );
    let sheet = TabularSheet {
        name: "Data".to_string(),
        headers: vec!["Name".to_string(), "City".to_string(), "Quota".to_string()],
        rows: vec![
            vec![
                "kim minsu".to_string(),
                "Seoul".to_string(),
                "250".to_string(),
            ],
            vec![
                "skip user".to_string(),
                "Busan".to_string(),
                "40".to_string(),
            ],
            vec![
                "lee ara".to_string(),
                "Incheon".to_string(),
                "180".to_string(),
            ],
        ],
    };
    let res = execute_mail_merge(&tpl, &sheet);
    assert_eq!(res.records_emitted, 2);
    assert_eq!(res.records_skipped, 1);
    let p0 = match &res.per_record_documents[0].body.blocks[0] {
        Block::Paragraph(p) => paragraph_plain_text(p),
        _ => panic!("expected para"),
    };
    assert!(p0.contains("Hello Kim Minsu (KR-HQ) #1"), "got {}", p0);

    for env in EnvelopePreset::ALL {
        let edoc = build_envelope_document(&tpl, env, "Sender\nSeoul", "Recipient\nBusan");
        assert!(edoc.body.final_sect_pr.unwrap().page_width.0 > 5000);
    }
    let ldoc = build_mailing_labels_document(
        &tpl,
        LabelSheetPreset::Avery5160,
        "\u{00AB}Name\u{00BB}\n\u{00AB}City\u{00BB}",
        &sheet,
    );
    assert!(matches!(ldoc.body.blocks[0], Block::Table(_)));
}

#[test]
fn compare_and_combine_cjk_tables_and_comments() {
    let mut v1 = doc_from_md(
        "# 개요\n\n순수 Rust 엔진 성능 100% 검증\n\n| 항목 | 값 |\n| --- | --- |\n| 지연 | 0.35ms |\n",
    );
    if let Block::Paragraph(p) = &mut v1.body.blocks[1] {
        p.inlines.insert(
            0,
            InlineNode::CommentRangeStart {
                id: "7".to_string(),
                extra_attrs: Vec::new(),
            },
        );
        p.inlines.push(InlineNode::CommentRangeEnd {
            id: "7".to_string(),
            extra_attrs: Vec::new(),
        });
    }
    let v2 = doc_from_md("# 개요\n\n순수 Rust 코어 엔진 성능 100% 완료\n\n| 항목 | 값 |\n| --- | --- |\n| 지연 | 0.20ms |\n");
    let v3 = doc_from_md("# 개요\n\n순수 Rust 코어 엔진 성능 및 정합성 100% 완료\n\n| 항목 | 값 |\n| --- | --- |\n| 지연 | 0.20ms |\n");

    let cmp = compare_documents(&v1, &v2, &CompareOptions::default());
    assert!(cmp.insertions >= 2);
    assert!(cmp.deletions >= 2);
    if let Block::Paragraph(p) = &cmp.document.body.blocks[1] {
        assert!(p
            .inlines
            .iter()
            .any(|n| matches!(n, InlineNode::CommentRangeStart { id, .. } if id == "7")));
    } else {
        panic!("expected compared paragraph");
    }

    let comb = combine_documents(&v1, &v2, &v3, &CompareOptions::default());
    assert!(comb.insertions >= cmp.insertions);
}

#[test]
fn restrict_editing_password_and_atomic_rollback() {
    let mut doc = doc_from_md("Locked header\n\nEditable body paragraph");
    let mut policy = ProtectionPolicy::default();
    policy.lock_with_password(ProtectionMode::ReadOnly, "protect-pw-2026");
    policy.editable_regions.push(EditableRegion {
        id: "perm1".to_string(),
        editor: Some("alice".to_string()),
        group: None,
        start_block: 1,
        end_block_inclusive: 1,
    });

    let blocked = execute_protected_transaction(
        &mut doc,
        &policy,
        EditActionKind::DirectContentEdit,
        "alice",
        None,
        |d| {
            if let Block::Paragraph(p) = &mut d.body.blocks[0] {
                p.inlines.clear();
            }
        },
    );
    assert_eq!(
        blocked,
        Err(ProtectionError::ReadOnlyBlocked { block_index: 0 })
    );
    if let Block::Paragraph(p) = &doc.body.blocks[0] {
        assert_eq!(paragraph_plain_text(p), "Locked header");
    }

    let allowed = execute_protected_transaction(
        &mut doc,
        &policy,
        EditActionKind::DirectContentEdit,
        "alice",
        None,
        |d| {
            if let Block::Paragraph(p) = &mut d.body.blocks[1] {
                p.inlines = vec![InlineNode::Run(Run {
                    attrs: Vec::new(),
                    props: RunProps::default(),
                    items: vec![RunItem::Text("Updated by Alice".to_string())],
                })];
                p.recompute_summary_mask();
            }
        },
    );
    assert!(allowed.is_ok());
    assert_eq!(
        policy.unlock_with_password("wrong"),
        Err(ProtectionError::InvalidUnlockPassword)
    );
    assert!(policy.unlock_with_password("protect-pw-2026").is_ok());
}

#[test]
fn bibliography_all_12_styles_mid_paragraph_insert_and_table_formulas() {
    let src = BibSource {
        tag: "Kim2026".to_string(),
        source_type: "JournalArticle".to_string(),
        author_last: "Kim".to_string(),
        author_first: "Minsu".to_string(),
        title: "Bit-Packed Layout Engines".to_string(),
        year: "2026".to_string(),
        journal_or_publisher: "Journal of Systems".to_string(),
        city: "Seoul".to_string(),
        volume: "14".to_string(),
        pages: "10-28".to_string(),
    };
    let xml = serialize_sources_xml(std::slice::from_ref(&src));
    let parsed = parse_sources_xml(&xml).expect("parse Sources.xml");
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].title, "Bit-Packed Layout Engines");

    for st in CitationStyle::ALL_12 {
        let name = st.display_name();
        assert_eq!(CitationStyle::from_name(name), Some(st));
        let bib = render_bibliography_list(&parsed, st);
        assert_eq!(bib.len(), 1);
        assert!(
            bib[0].contains("2026"),
            "style {} missing year: {}",
            name,
            bib[0]
        );
    }

    let mut p = Paragraph::default();
    p.inlines.push(InlineNode::Run(Run {
        attrs: Vec::new(),
        props: RunProps::default(),
        items: vec![RunItem::Text("Alpha Beta Gamma".to_string())],
    }));
    insert_citation_mid_paragraph(&mut p, 6, &src, CitationStyle::Apa, 1);
    let mut flat = String::new();
    for n in &p.inlines {
        match n {
            InlineNode::Run(r) => {
                for it in &r.items {
                    if let RunItem::Text(t) = it {
                        flat.push_str(t);
                    }
                }
            }
            InlineNode::Opaque(el) => {
                for ch in el.child_elements() {
                    for g in ch.child_elements() {
                        flat.push_str(&g.text_concat());
                    }
                }
            }
            _ => {}
        }
    }
    assert_eq!(flat, "Alpha (Kim, 2026)Beta Gamma");

    let tdoc = doc_from_md("# Heading One\n\n## Heading Two\n\n| Item | Cost |\n| --- | --- |\n| A | 10 |\n| B | 20 |\n| C | 30 |\n| Total | 0 |\n");
    let toc = generate_toc_blocks(&tdoc, &TocSwitches::default());
    assert_eq!(toc.len(), 2);
    let idx_blocks = generate_index_blocks(&[
        ("한글 조판".to_string(), 3),
        ("알고리즘".to_string(), 1),
        ("BitChunk".to_string(), 2),
    ]);
    assert!(idx_blocks.len() >= 6);

    let tbl = tdoc
        .body
        .blocks
        .iter()
        .find_map(|b| match b {
            Block::Table(t) => Some(t),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        evaluate_table_formula(tbl, 4, 1, "=SUM(ABOVE)").unwrap(),
        60.0
    );
    assert_eq!(
        evaluate_table_formula(tbl, 4, 1, "=AVERAGE(B2:B4)").unwrap(),
        20.0
    );
    assert_eq!(
        evaluate_table_formula(tbl, 4, 1, "=IF(SUM(B2:B4)>50, 100, 0)").unwrap(),
        100.0
    );
}

#[test]
fn linear_nfa_wildcards_autocorrect_and_recovery_journal() {
    let mut doc = doc_from_md("Order ID: ORD-2026-0042 and ORD-2026-0199 in queue.");
    let hits = find_all_in_document(&doc, "(ORD-[0-9]{4})-([0-9]{4})", true, true).unwrap();
    assert_eq!(hits.len(), 2);
    assert_eq!(
        hits[0].groups,
        vec!["ORD-2026".to_string(), "0042".to_string()]
    );

    let replaced = replace_all_in_document(
        &mut doc,
        "(ORD-[0-9]{4})-([0-9]{4})",
        "[\\2/\\1]",
        true,
        true,
    )
    .unwrap();
    assert_eq!(replaced, 2);
    if let Block::Paragraph(p) = &doc.body.blocks[0] {
        let txt = paragraph_plain_text(p);
        assert!(
            txt.contains("[0042/ORD-2026]") && txt.contains("[0199/ORD-2026]"),
            "got {}",
            txt
        );
    }

    let adv_pat = WildcardPattern::compile("*a*a*a*a*a*b", true, true).unwrap();
    let adv_input = "a".repeat(200);
    assert!(adv_pat.find_in_str(&adv_input, 0).is_empty());

    let ac = AutoCorrectEngine::default();
    let fixed = ac.apply_to_line("teh (c) 2026 -- \"hello\" -> 1/2 cup");
    assert!(
        fixed.contains("the \u{00A9} 2026 \u{2013} \u{201C}hello\u{201D} \u{2192} \u{00BD} cup")
    );

    let tmp_dir = std::env::temp_dir().join("docx4_recovery_test_pr10");
    let _ = std::fs::remove_dir_all(&tmp_dir);
    let mut journal = RecoveryJournal::open(&tmp_dir).unwrap();
    let s1 = journal
        .append_checkpoint("doc-alpha", b"PK-checkpoint-1")
        .unwrap();
    let s2 = journal
        .append_checkpoint("doc-beta", b"PK-checkpoint-2")
        .unwrap();
    assert_eq!((s1, s2), (1, 2));
    let recovered = journal.recover_all().unwrap();
    assert_eq!(recovered.len(), 2);
    assert_eq!(recovered[1].doc_id, "doc-beta");
    assert_eq!(recovered[1].payload, b"PK-checkpoint-2");
    journal.clear().unwrap();
}
