// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tests for bit-packed `RunPropsBits`/`ParagraphPropsBits`, O(1) structural fingerprints,
//! COW block diffing, and fluent `ParagraphBuilder`/`RunBuilder`/`TableBuilder`/`SectionBuilder`.

use docx4_model::{
    cascade_run_props, diff_block_fingerprints, parse_document_xml, serialize_document_xml, Block,
    BlockDiffOp, BlockFingerprint, CellMarginsSpec, CellVAlign, CowDocumentSnapshot,
    DocumentBuilder, HeaderFooterSlot, Justification, ParagraphBuilder, ParagraphProps,
    ParagraphPropsBits, ParagraphPropsDelta, RunBuilder, RunProps, RunPropsBits, RunPropsDelta,
    SectionBreakKind, SectionBuilder, TabLeaderKind, TabStopKind, TableBuilder, VMergeState,
};
use docx4_units::{BlockSummaryMask, HalfPt, Twip};
use docx4_xml::XmlLimits;

#[test]
fn run_props_bits_encodes_toggles_and_detects_value_flips() {
    let r1 = RunBuilder::with_text("a")
        .bold(true)
        .italic(false)
        .size_pt(12.0)
        .color_hex("112233")
        .build();
    let r2 = RunBuilder::with_text("a")
        .bold(false)
        .italic(false)
        .size_pt(12.0)
        .color_hex("112233")
        .build();
    let m1 = RunPropsBits::from_run_props(&r1.props);
    let m2 = RunPropsBits::from_run_props(&r2.props);
    assert!(
        m1.contains_all(RunPropsBits::BOLD_SET | RunPropsBits::BOLD_VAL | RunPropsBits::SIZE_HPS)
    );
    assert!(m2.intersects(RunPropsBits::BOLD_SET));
    assert!(!m2.intersects(RunPropsBits::BOLD_VAL));
    let diff = RunPropsBits::diff(&r1.props, &r2.props);
    assert!(diff.intersects(RunPropsBits::BOLD_VAL));
    assert!(!diff.intersects(RunPropsBits::COLOR_HEX));
    assert_eq!(diff.changed_count(), 1);
}

#[test]
fn run_props_bits_merge_override_preserves_base_and_applies_overlay() {
    let base =
        RunPropsBits(RunPropsBits::BOLD_SET | RunPropsBits::BOLD_VAL | RunPropsBits::COLOR_HEX);
    let overlay =
        RunPropsBits(RunPropsBits::BOLD_SET | RunPropsBits::ITALIC_SET | RunPropsBits::ITALIC_VAL);
    let merged = base.merge_override(overlay);
    assert!(merged.intersects(RunPropsBits::BOLD_SET));
    assert!(!merged.intersects(RunPropsBits::BOLD_VAL));
    assert!(merged.contains_all(
        RunPropsBits::ITALIC_SET | RunPropsBits::ITALIC_VAL | RunPropsBits::COLOR_HEX
    ));
}

#[test]
fn run_props_delta_roundtrips_and_cascades() {
    let base = RunBuilder::new()
        .bold(true)
        .size_hps(HalfPt(22))
        .color_hex("000000")
        .build()
        .props;
    let target = RunBuilder::new()
        .bold(false)
        .italic(true)
        .size_hps(HalfPt(28))
        .color_hex("AA1122")
        .highlight("yellow")
        .build()
        .props;
    let delta = RunPropsDelta::compute(&base, &target);
    assert!(delta.mask.changed_count() >= 4);
    let mut patched = base.clone();
    delta.apply_to(&mut patched);
    assert_eq!(patched.bold, Some(false));
    assert_eq!(patched.italic, Some(true));
    assert_eq!(patched.size_hps, Some(HalfPt(28)));
    assert_eq!(patched.color_hex.as_deref(), Some("AA1122"));
    assert_eq!(patched.highlight.as_deref(), Some("yellow"));

    let cascaded = cascade_run_props(
        &base,
        &RunProps {
            italic: Some(true),
            ..RunProps::default()
        },
    );
    assert_eq!(cascaded.bold, Some(true));
    assert_eq!(cascaded.italic, Some(true));
    assert_eq!(cascaded.size_hps, Some(HalfPt(22)));
}

#[test]
fn paragraph_props_bits_distinguishes_layout_affecting_vs_paint_only_changes() {
    let p_base = ParagraphBuilder::with_text("hello")
        .align(Justification::Start)
        .build()
        .props;
    let p_shaded = ParagraphBuilder::with_text("hello")
        .align(Justification::Start)
        .shading_hex("FFEEAA")
        .build()
        .props;
    let paint_diff = ParagraphPropsBits::diff(&p_base, &p_shaded);
    assert!(paint_diff.intersects(ParagraphPropsBits::SHADING));
    assert!(!paint_diff.affects_line_layout());

    let p_indented = ParagraphBuilder::with_text("hello")
        .align(Justification::Center)
        .indent(Some(Twip(720)), None, None, None)
        .build()
        .props;
    let layout_diff = ParagraphPropsBits::diff(&p_base, &p_indented);
    assert!(layout_diff.affects_line_layout());
    assert!(layout_diff
        .contains_all(ParagraphPropsBits::JUSTIFICATION | ParagraphPropsBits::INDENT_LEFT));
}

#[test]
fn paragraph_props_delta_applies_minimal_overrides() {
    let base = ParagraphProps::default();
    let target = ParagraphBuilder::new()
        .style("Heading2")
        .spacing(Some(Twip(240)), Some(Twip(120)))
        .numbering(7, 2)
        .pagination(Some(true), Some(true), Some(false))
        .build()
        .props;
    let delta = ParagraphPropsDelta::compute(&base, &target);
    let mut out = base;
    delta.apply_to(&mut out);
    assert_eq!(out.style_id.as_deref(), Some("Heading2"));
    assert_eq!(out.space_before, Some(Twip(240)));
    assert_eq!(out.space_after, Some(Twip(120)));
    assert_eq!(out.num_id, Some(7));
    assert_eq!(out.num_ilvl, Some(2));
    assert_eq!(out.keep_next, Some(true));
}

#[test]
fn block_fingerprint_separates_text_and_style_hashes() {
    let b1 = Block::Paragraph(ParagraphBuilder::with_text("alpha").style("Body").build());
    let b2 = Block::Paragraph(
        ParagraphBuilder::with_text("alpha")
            .style("Heading1")
            .build(),
    );
    let b3 = Block::Paragraph(ParagraphBuilder::with_text("beta").style("Body").build());
    let fp1 = BlockFingerprint::compute(&b1);
    let fp2 = BlockFingerprint::compute(&b2);
    let fp3 = BlockFingerprint::compute(&b3);

    assert_eq!(fp1.text_hash, fp2.text_hash);
    assert_ne!(fp1.style_hash, fp2.style_hash);
    assert_ne!(fp1.content_hash, fp2.content_hash);
    assert_ne!(fp1.text_hash, fp3.text_hash);
    assert_eq!(fp1.style_hash, fp3.style_hash);
}

#[test]
fn cow_document_snapshot_shares_unchanged_blocks_and_isolates_mutations() {
    let mut builder = DocumentBuilder::new();
    for i in 0..50 {
        builder = builder.paragraph(ParagraphBuilder::with_text(format!("Block {i}")).build());
    }
    let doc = builder.build();
    let snap_a = CowDocumentSnapshot::from_document(&doc);
    let mut snap_b = snap_a.clone();
    assert_eq!(snap_a.ref_count(0), Some(2));
    assert_eq!(snap_a.ref_count(25), Some(2));

    assert!(snap_b.update_block(25, |blk| {
        if let Block::Paragraph(p) = blk {
            p.props.style_id = Some("Quote".to_string());
        }
    }));
    assert_eq!(snap_a.ref_count(0), Some(2));
    assert_eq!(snap_a.ref_count(25), Some(1));
    assert_eq!(snap_b.ref_count(25), Some(1));

    let plan = snap_a.diff_to(&snap_b);
    assert_eq!(plan.unchanged_prefix, 25);
    assert_eq!(plan.unchanged_suffix, 24);
    assert_eq!(plan.dirty_old_range, Some((25, 26)));
    assert_eq!(
        plan.ops,
        vec![BlockDiffOp::Modify {
            old_idx: 25,
            new_idx: 25,
            text_changed: false,
            style_changed: true,
        }]
    );
}

#[test]
fn cow_diff_detects_identical_insert_delete_and_move_operations() {
    let doc = DocumentBuilder::new()
        .paragraph(ParagraphBuilder::with_text("P0").build())
        .paragraph(ParagraphBuilder::with_text("P1").build())
        .paragraph(ParagraphBuilder::with_text("P2").build())
        .paragraph(ParagraphBuilder::with_text("P3").build())
        .build();
    let snap0 = CowDocumentSnapshot::from_document(&doc);
    assert!(snap0.diff_to(&snap0).is_identical());

    let mut snap_ins = snap0.clone();
    snap_ins.insert_block(
        2,
        Block::Paragraph(ParagraphBuilder::with_text("Inserted").build()),
    );
    let plan_ins = snap0.diff_to(&snap_ins);
    assert_eq!(plan_ins.unchanged_prefix, 2);
    assert_eq!(plan_ins.unchanged_suffix, 2);
    assert_eq!(plan_ins.ops, vec![BlockDiffOp::Insert { new_idx: 2 }]);

    let mut snap_del = snap0.clone();
    assert!(snap_del.remove_block(1).is_some());
    let plan_del = snap0.diff_to(&snap_del);
    assert_eq!(plan_del.unchanged_prefix, 1);
    assert_eq!(plan_del.unchanged_suffix, 2);
    assert_eq!(plan_del.ops, vec![BlockDiffOp::Delete { old_idx: 1 }]);

    let mut snap_move = snap0.clone();
    let moved = snap_move.remove_block(1).unwrap();
    snap_move.insert_block(2, (*moved).clone());
    let plan_move = snap0.diff_to(&snap_move);
    assert!(plan_move.ops.iter().any(|op| matches!(
        op,
        BlockDiffOp::Move {
            old_idx: 1,
            new_idx: 2
        }
    )));
    assert!(plan_move.ops.iter().any(|op| matches!(
        op,
        BlockDiffOp::Move {
            old_idx: 2,
            new_idx: 1
        }
    )));
}

#[test]
fn diff_block_fingerprints_handles_kind_replacement_paragraph_to_table() {
    let p_fp =
        BlockFingerprint::compute(&Block::Paragraph(ParagraphBuilder::with_text("x").build()));
    let t_fp = BlockFingerprint::compute(&Block::Table(
        TableBuilder::new()
            .row(|r| r.text_cell("cell", None))
            .build(),
    ));
    let plan = diff_block_fingerprints(&[p_fp], &[t_fp]);
    assert_eq!(plan.mutation_count(), 2);
    assert!(matches!(plan.ops[0], BlockDiffOp::Delete { old_idx: 0 }));
    assert!(matches!(plan.ops[1], BlockDiffOp::Insert { new_idx: 0 }));
}

#[test]
fn fluent_builders_produce_valid_ooxml_that_roundtrips_losslessly() {
    let doc = DocumentBuilder::new()
        .heading(1, "Quarterly Financial Summary")
        .with_paragraph(|p| {
            p.style("BodyText")
                .align(Justification::Both)
                .spacing(Some(Twip(120)), Some(Twip(180)))
                .line_spacing_multiple(1.25)
                .indent(Some(Twip(360)), None, Some(Twip(240)), None)
                .tab_stop(Twip(4320), TabStopKind::Right, TabLeaderKind::Dot)
                .border_bottom("single", 8, Some("2E75B6"))
                .bookmark("1", "ExecSummary")
                .with_run(|r| {
                    r.text("Revenue rose ")
                        .fonts_latin_east_asia("Calibri", "Malgun Gothic")
                        .size_pt(11.0)
                })
                .with_run(|r| {
                    r.text("24%")
                        .bold(true)
                        .color_hex("#1F4E79")
                        .underline("single", Some("1F4E79"))
                })
                .inserted(
                    "10",
                    "CFO",
                    Some("2026-12-01T00:00:00Z".to_string()),
                    vec![RunBuilder::with_text(" (audited)").italic(true).build()],
                )
        })
        .with_table(|t| {
            t.style("TableGrid")
                .grid_cols(&[Twip(3200), Twip(3200)])
                .fixed_layout(true)
                .borders_all("single", 4, "CCCCCC")
                .cell_margins(CellMarginsSpec {
                    top: Some(Twip(80)),
                    bottom: Some(Twip(80)),
                    left: Some(Twip(120)),
                    right: Some(Twip(120)),
                })
                .header_row(|r| {
                    r.cant_split(true)
                        .cell(|c| {
                            c.width(Twip(3200))
                                .shading_hex("D9E1F2")
                                .v_align(CellVAlign::Center)
                                .text("Metric")
                        })
                        .cell(|c| c.width(Twip(3200)).shading_hex("D9E1F2").text("Value"))
                })
                .row(|r| {
                    r.cell(|c| {
                        c.width(Twip(3200))
                            .v_merge(VMergeState::Restart)
                            .text("EBITDA")
                    })
                    .cell(|c| c.width(Twip(3200)).text("$4.2M"))
                })
        })
        .section(
            SectionBuilder::new()
                .letter()
                .landscape()
                .margins(Twip(1080), Twip(1080), Twip(1080), Twip(1080))
                .columns(2, Twip(720), true)
                .break_kind(SectionBreakKind::Continuous)
                .different_first_page(true)
                .header_footer_ref(false, HeaderFooterSlot::Default, "rId7")
                .build(),
        )
        .build();

    let xml_bytes = serialize_document_xml(&doc);
    let reparsed = parse_document_xml(&xml_bytes, &XmlLimits::default()).unwrap();
    assert_eq!(reparsed.body.blocks.len(), 3);

    match &reparsed.body.blocks[0] {
        Block::Paragraph(h) => {
            assert_eq!(h.plain_text(), "Quarterly Financial Summary");
            assert!(h
                .summary_mask
                .may_match(BlockSummaryMask::HAS_OUTLINE_HEADING, 0));
        }
        _ => panic!("expected heading paragraph"),
    }
    match &reparsed.body.blocks[1] {
        Block::Paragraph(p) => {
            assert_eq!(p.plain_text(), "Revenue rose 24% (audited)");
            assert!(p.summary_mask.may_match(
                BlockSummaryMask::HAS_BOOKMARK
                    | BlockSummaryMask::HAS_INS
                    | BlockSummaryMask::HAS_CUSTOM_STYLE,
                0
            ));
            assert_eq!(p.props.tabs.len(), 1);
        }
        _ => panic!("expected body paragraph"),
    }
    match &reparsed.body.blocks[2] {
        Block::Table(tbl) => {
            assert_eq!(tbl.rows.len(), 2);
            assert!(tbl.rows[0].is_header);
            assert!(tbl.rows[0].cant_split);
            assert!(tbl.summary_mask.may_match(
                BlockSummaryMask::HAS_TABLE | BlockSummaryMask::HAS_VMERGE,
                0
            ));
            let tp = tbl.extract_props();
            assert!(tp.layout_fixed);
            assert_eq!(tp.style_id.as_deref(), Some("TableGrid"));
        }
        _ => panic!("expected table"),
    }

    let sect = reparsed.body.final_sect_pr.as_ref().unwrap();
    assert_eq!(sect.page_width, Twip(15840));
    assert_eq!(sect.page_height, Twip(12240));
    assert_eq!(sect.cols.num_cols, 2);
    assert!(sect.title_pg);
}

#[test]
fn run_builder_special_inlines_and_summary_flags() {
    let p = ParagraphBuilder::new()
        .with_run(|r| {
            r.text("Footnote")
                .superscript()
                .footnote_ref(3)
                .tab()
                .page_break()
        })
        .deleted(
            "2",
            "Editor",
            None,
            vec![RunBuilder::new().deleted_text("old").build()],
        )
        .build();
    assert!(p.summary_mask.may_match(
        BlockSummaryMask::HAS_FOOTNOTE_REF
            | BlockSummaryMask::HAS_PAGE_BREAK
            | BlockSummaryMask::HAS_DEL,
        0
    ));
}

#[test]
fn run_props_bits_handles_all_toggle_flags_and_empty_diff() {
    let r = RunBuilder::new()
        .bold(true)
        .italic(true)
        .caps(true)
        .small_caps(false)
        .strike(true)
        .dstrike(false)
        .char_spacing(Twip(20))
        .font_all("Aptos")
        .subscript()
        .build();
    let bits = RunPropsBits::from_run_props(&r.props);
    assert!(bits.contains_all(
        RunPropsBits::BOLD_VAL
            | RunPropsBits::ITALIC_VAL
            | RunPropsBits::CAPS_VAL
            | RunPropsBits::STRIKE_VAL
            | RunPropsBits::FONTS
            | RunPropsBits::CHAR_SPACING
            | RunPropsBits::VERT_ALIGN
    ));
    assert!(!bits.intersects(RunPropsBits::SMALL_CAPS_VAL));
    assert!(RunPropsBits::diff(&r.props, &r.props).is_empty());
}

#[test]
fn paragraph_props_bits_captures_bidi_kinsoku_and_tabs() {
    let mut p1 = ParagraphBuilder::new()
        .tab_stop(Twip(1440), TabStopKind::Center, TabLeaderKind::Underscore)
        .build()
        .props;
    p1.bidi = Some(true);
    p1.kinsoku = Some(true);
    p1.overflow_punct = Some(false);
    let m1 = ParagraphPropsBits::from_para_props(&p1);
    assert!(m1.contains_all(
        ParagraphPropsBits::BIDI_SET
            | ParagraphPropsBits::BIDI_VAL
            | ParagraphPropsBits::KINSOKU_VAL
            | ParagraphPropsBits::OVERFLOW_PUNCT_SET
            | ParagraphPropsBits::TABS
    ));
    assert!(!m1.intersects(ParagraphPropsBits::OVERFLOW_PUNCT_VAL));
}

#[test]
fn cow_snapshot_insert_remove_out_of_bounds_and_generation_monotonicity() {
    let doc = DocumentBuilder::new()
        .paragraph(ParagraphBuilder::with_text("Only").build())
        .build();
    let mut snap = CowDocumentSnapshot::from_document(&doc);
    assert_eq!(snap.generation(), 1);
    assert!(!snap.update_block(99, |_| {}));
    assert!(snap.remove_block(99).is_none());
    snap.insert_block(
        99,
        Block::Paragraph(ParagraphBuilder::with_text("Appended").build()),
    );
    assert_eq!(snap.len(), 2);
    assert_eq!(snap.generation(), 2);
    assert!(snap.remove_block(0).is_some());
    assert_eq!(snap.len(), 1);
    assert_eq!(snap.generation(), 3);
}

#[test]
fn table_fingerprint_detects_cell_text_and_grid_span_changes() {
    let t1 = TableBuilder::new()
        .grid_cols(&[Twip(2400), Twip(2400)])
        .row(|r| r.cell(|c| c.grid_span(1).text("A")).cell(|c| c.text("B")))
        .build();
    let t2 = TableBuilder::new()
        .grid_cols(&[Twip(2400), Twip(2400)])
        .row(|r| r.cell(|c| c.grid_span(2).text("A")))
        .build();
    let fp1 = BlockFingerprint::for_table(&t1);
    let fp2 = BlockFingerprint::for_table(&t2);
    assert_eq!(fp1.kind_tag, 2);
    assert_ne!(fp1.style_hash, fp2.style_hash);
    assert_ne!(fp1.text_hash, fp2.text_hash);
}

#[test]
fn section_builder_a4_and_mid_document_section_break_roundtrip() {
    let mid_sect = SectionBuilder::new()
        .a4()
        .columns(3, Twip(480), false)
        .break_kind(SectionBreakKind::OddPage)
        .header_footer_ref(true, HeaderFooterSlot::First, "rId9")
        .build();
    let doc = DocumentBuilder::new()
        .paragraph(
            ParagraphBuilder::with_text("Intro")
                .section_break(mid_sect)
                .build(),
        )
        .paragraph(ParagraphBuilder::with_text("After break").build())
        .build();
    let xml = serialize_document_xml(&doc);
    let parsed = parse_document_xml(&xml, &XmlLimits::default()).unwrap();
    match &parsed.body.blocks[0] {
        Block::Paragraph(p) => {
            assert!(p.summary_mask.may_match(
                BlockSummaryMask::HAS_SECT_BREAK | BlockSummaryMask::HAS_MULTI_COLUMN,
                0
            ));
            let sp = p.props.sect_pr.as_ref().unwrap();
            assert_eq!(sp.cols.num_cols, 3);
            assert_eq!(sp.break_kind, SectionBreakKind::OddPage);
        }
        _ => panic!("expected paragraph with section break"),
    }
}

#[test]
fn paragraph_builder_exact_line_spacing_and_hangul_flag() {
    let p = ParagraphBuilder::new()
        .line_spacing_exact(Twip(320))
        .bold_text("계약서 ")
        .italic_text("조항")
        .build();
    assert_eq!(p.plain_text(), "계약서 조항");
    assert_eq!(p.props.line_spacing_twip, Some(Twip(320)));
    assert!(p.summary_mask.may_match(BlockSummaryMask::HAS_HANGUL, 0));
}

#[test]
fn cow_diff_text_only_change_leaves_style_hash_equal() {
    let d1 = DocumentBuilder::new()
        .paragraph(ParagraphBuilder::with_text("alpha").style("Body").build())
        .build();
    let d2 = DocumentBuilder::new()
        .paragraph(ParagraphBuilder::with_text("omega").style("Body").build())
        .build();
    let s1 = CowDocumentSnapshot::from_document(&d1);
    let s2 = CowDocumentSnapshot::from_document(&d2);
    let plan = s1.diff_to(&s2);
    assert_eq!(
        plan.ops,
        vec![BlockDiffOp::Modify {
            old_idx: 0,
            new_idx: 0,
            text_changed: true,
            style_changed: false,
        }]
    );
}
