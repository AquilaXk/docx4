// SPDX-License-Identifier: MIT OR Apache-2.0
//! Phase 3 Verification, 1,000-Op Multi-Peer OT Fuzz, 5-Iteration Interleaved Benchmarks,
//! and 150-DPI Interactive Editor Frame Exporter (`docx4_phase3_interactive_editor_150dpi.png`).

use std::env;
use std::fs;
#[inline(never)]
fn black_box<T>(x: T) -> T {
    std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
    x
}
use std::time::Instant;

use docx4::prelude::*;
use docx4::OpcPackageModelExt;
use docx4::{
    caret_visual_rect, hit_test_page_linear_baseline, Block, CaretAffinity, CaretPos,
    HitProbeOverlay, InlineNode, MultiStoryContext, PagePixelRenderer, Paragraph, Run, RunItem,
    RunProps, Selection, SelectionOverlayRect, StyleSheet, TrueTypeFontRegistry, UndoNodeId,
    WordDocument, XmlLimits,
};

fn median_u128(mut vals: Vec<u128>) -> (u128, u128, u128) {
    vals.sort_unstable();
    let lo = vals[0];
    let hi = *vals.last().unwrap();
    let mid = vals[vals.len() / 2];
    (mid, lo, hi)
}

struct XorShift64(u64);

impl XorShift64 {
    fn next_u32(&mut self) -> u32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        (x >> 16) as u32
    }
}

fn build_n_block_doc(n: usize) -> WordDocument {
    let mut blocks = Vec::with_capacity(n);
    for i in 0..n {
        let mut p = Paragraph::default();
        p.inlines.push(InlineNode::Run(Run {
            attrs: Vec::new(),
            props: RunProps::default(),
            items: vec![RunItem::Text(format!(
                "문단 #{} 실시간 협업 및 비파괴 UndoTree 델타 성능 검증 텍스트 라인입니다.",
                i
            ))],
        }));
        p.recompute_summary_mask();
        blocks.push(Block::Paragraph(p));
    }
    let xml = b"<?xml version=\"1.0\" encoding=\"UTF-8\"?><w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:body><w:sectPr><w:pgSz w:w=\"11906\" w:h=\"16838\"/><w:pgMar w:top=\"1080\" w:bottom=\"1080\" w:left=\"1080\" w:right=\"1080\"/><w:cols w:num=\"2\" w:space=\"540\" w:sep=\"1\"/></w:sectPr></w:body></w:document>";
    let mut doc = docx4_model::parse_document_xml(xml, &XmlLimits::default()).unwrap();
    doc.body.blocks = blocks;
    doc
}

fn doc_plain_vec(doc: &WordDocument) -> Vec<String> {
    doc.body
        .blocks
        .iter()
        .filter_map(|b| match b {
            Block::Paragraph(p) => Some(p.plain_text()),
            _ => None,
        })
        .collect()
}

fn main() {
    let out_png = env::args()
        .nth(1)
        .unwrap_or_else(|| "artifacts/docx4_phase3_interactive_editor_150dpi.png".to_string());

    let fonts = TrueTypeFontRegistry::load_system_word_compatible_defaults();
    let styles = StyleSheet::default();

    let dense_doc = build_n_block_doc(90);
    let mut layout_eng = docx4::LayoutEngine::default();
    let dense_pages = layout_eng.layout_document_with_stories(
        &dense_doc,
        &styles,
        &fonts,
        &MultiStoryContext::default(),
    );
    let page0 = &dense_pages.pages[0];
    let hit_index0 = PageHitIndex::build(page0);

    let mut rng = XorShift64(0xD0C4_2026_0003_BEEF);
    let mut queries = Vec::with_capacity(20_000);
    for _ in 0..20_000 {
        let xt = Twip((rng.next_u32() % (page0.width_twip.0 as u32)) as i32);
        let yt = Twip((rng.next_u32() % (page0.height_twip.0 as u32)) as i32);
        queries.push((xt, yt));
    }

    for &(xt, yt) in &queries {
        let h_lin = hit_test_page_linear_baseline(page0, xt, yt).unwrap();
        let h_bit = hit_index0.hit_test_twip(page0, xt, yt).unwrap();
        assert_eq!(
            (h_lin.block_index, h_lin.utf8_offset, h_lin.container),
            (h_bit.block_index, h_bit.utf8_offset, h_bit.container),
            "hit-test mismatch at ({:?}, {:?})",
            xt,
            yt
        );
    }

    let mut lin_times = Vec::with_capacity(5);
    let mut bit_times = Vec::with_capacity(5);
    let mut checksum_acc = 0usize;
    for _ in 0..5 {
        let t0 = Instant::now();
        let mut s_lin = 0usize;
        for &(xt, yt) in black_box(&queries) {
            let h = hit_test_page_linear_baseline(page0, xt, yt).unwrap();
            s_lin = s_lin.wrapping_add(h.block_index ^ h.utf8_offset);
        }
        lin_times.push(t0.elapsed().as_micros());

        let t1 = Instant::now();
        let mut s_bit = 0usize;
        for &(xt, yt) in black_box(&queries) {
            let h = hit_index0.hit_test_twip(page0, xt, yt).unwrap();
            s_bit = s_bit.wrapping_add(h.block_index ^ h.utf8_offset);
        }
        bit_times.push(t1.elapsed().as_micros());
        assert_eq!(s_lin, s_bit);
        checksum_acc ^= s_bit;
    }
    let (lin_med, lin_lo, lin_hi) = median_u128(lin_times);
    let (bit_med, bit_lo, bit_hi) = median_u128(bit_times);
    let hit_speedup = (lin_med as f64) / (bit_med.max(1) as f64);
    println!(
        "BENCH_HITTEST_20K: lines_on_page={}, occupied_bands_popcnt={}, linear_median={}us ({}..{}us), bitboard_bsearch_median={}us ({}..{}us), speedup={:.2}x, checksum={:#x}",
        page0.placed_lines.len(),
        hit_index0.occupied_bands_mask.count_ones(),
        lin_med,
        lin_lo,
        lin_hi,
        bit_med,
        bit_lo,
        bit_hi,
        hit_speedup,
        checksum_acc
    );

    let base_4000 = build_n_block_doc(4_000);
    let mut snap_times = Vec::with_capacity(5);
    let mut tree_times = Vec::with_capacity(5);

    for _ in 0..5 {
        let mut doc_snap = base_4000.clone();
        let mut stack_undo: Vec<Vec<Block>> = Vec::with_capacity(260);
        let mut stack_redo: Vec<Vec<Block>> = Vec::with_capacity(120);
        let ta = Instant::now();
        for step in 0..200usize {
            let b = (step * 19) % 4_000;
            stack_redo.clear();
            stack_undo.push(doc_snap.body.blocks.clone());
            CollabOp::InsertText {
                pos: DocPos::new(b as u32, 0),
                text: "[편집]".to_string(),
            }
            .apply_to_document(&mut doc_snap, None)
            .unwrap();
        }
        for _ in 0..100 {
            if let Some(prev) = stack_undo.pop() {
                let cur = std::mem::replace(&mut doc_snap.body.blocks, prev);
                stack_redo.push(cur);
            }
        }
        for step in 0..50usize {
            let b = (step * 37) % 4_000;
            stack_redo.clear();
            stack_undo.push(doc_snap.body.blocks.clone());
            CollabOp::InsertText {
                pos: DocPos::new(b as u32, 0),
                text: "[분기]".to_string(),
            }
            .apply_to_document(&mut doc_snap, None)
            .unwrap();
        }
        snap_times.push(ta.elapsed().as_micros());

        let mut sess_tree = EditorSession::new(base_4000.clone(), styles.clone(), "Kim");
        let tb = Instant::now();
        let mut saved_tip = UndoNodeId(0);
        for step in 0..200usize {
            let b = (step * 19) % 4_000;
            sess_tree.selection = Selection::Collapsed(CaretPos {
                block_index: b,
                utf8_offset: 0,
                affinity: CaretAffinity::Downstream,
            });
            sess_tree.insert_text("[편집]", "2026-12-22T15:00:00Z");
            saved_tip = sess_tree.undo_tree.current_id();
        }
        for _ in 0..100 {
            assert!(sess_tree.undo());
        }
        for step in 0..50usize {
            let b = (step * 37) % 4_000;
            sess_tree.selection = Selection::Collapsed(CaretPos {
                block_index: b,
                utf8_offset: 0,
                affinity: CaretAffinity::Downstream,
            });
            sess_tree.insert_text("[분기]", "2026-12-22T15:00:01Z");
        }
        tree_times.push(tb.elapsed().as_micros());

        assert_eq!(doc_plain_vec(&doc_snap), doc_plain_vec(&sess_tree.doc));
        let fork_tip = sess_tree.undo_tree.current_id();
        sess_tree.checkout_undo_node(saved_tip).unwrap();
        sess_tree.checkout_undo_node(fork_tip).unwrap();
        assert_eq!(doc_plain_vec(&doc_snap), doc_plain_vec(&sess_tree.doc));
    }
    let (snap_med, snap_lo, snap_hi) = median_u128(snap_times);
    let (tree_med, tree_lo, tree_hi) = median_u128(tree_times);
    let undo_speedup = (snap_med as f64) / (tree_med.max(1) as f64);
    println!(
        "BENCH_UNDOTREE_4000B_350OPS: snapshot_clone_median={}us ({}..{}us), delta_undotree_median={}us ({}..{}us), speedup={:.2}x, branches_preserved=2",
        snap_med, snap_lo, snap_hi, tree_med, tree_lo, tree_hi, undo_speedup
    );

    let sample_phrase = "gksrmf collaborative 편집기 ekfrk rhk rkskekfk ";
    let mut jamo_times = Vec::with_capacity(5);
    let mut committed_count = 0usize;
    for _ in 0..5 {
        let mut auto = Hangul2BeolsikAutomaton::new();
        let mut count = 0usize;
        let t0 = Instant::now();
        let mut total_keys = 0usize;
        while total_keys < 200_000 {
            for ch in black_box(sample_phrase).chars() {
                let out = auto.feed_2beolsik_key(ch);
                if out.committed.is_some() {
                    count += 1;
                }
                if out.passthrough.is_some() {
                    count += 1;
                }
                total_keys += 1;
                if total_keys >= 200_000 {
                    break;
                }
            }
        }
        if auto.flush().is_some() {
            count += 1;
        }
        jamo_times.push(t0.elapsed().as_micros());
        committed_count = count;
    }
    let (jm_med, jm_lo, jm_hi) = median_u128(jamo_times);
    let mkeys_per_sec = 200.0 / ((jm_med.max(1) as f64) / 1000.0);
    println!(
        "BENCH_HANGUL_2BEOLSIK_200K: median={}us ({}..{}us), throughput={:.2}M_keys/s, emitted_units={}",
        jm_med, jm_lo, jm_hi, mkeys_per_sec, committed_count
    );

    let mut ot_times = Vec::with_capacity(5);
    for run_i in 0..5u64 {
        let seed_doc = build_n_block_doc(12);
        let mut s1 = EditorSession::new(seed_doc.clone(), styles.clone(), "Kim");
        let mut s2 = EditorSession::new(seed_doc.clone(), styles.clone(), "Park");
        let mut s3 = EditorSession::new(seed_doc, styles.clone(), "Lee");
        s1.enable_collaboration(1, "2563EB");
        s2.enable_collaboration(2, "16A34A");
        s3.enable_collaboration(3, "DC2626");
        let mut hub = CollabServerHub::new();

        s1.type_2beolsik_str("ekfr", "2026-12-22T15:30:00Z");

        let mut prng = XorShift64(0xCAFE_BABE_0000 + run_i);
        let t0 = Instant::now();
        for round in 0..1_000usize {
            for (p_idx, peer) in [&mut s1, &mut s2, &mut s3].into_iter().enumerate() {
                let n_blocks = peer.doc.body.blocks.len().max(1);
                let b = (prng.next_u32() as usize) % n_blocks;
                let p_len = match &peer.doc.body.blocks[b] {
                    Block::Paragraph(p) => p.plain_text().len(),
                    _ => 0,
                };
                let raw_off = if p_len == 0 {
                    0
                } else {
                    (prng.next_u32() as usize) % (p_len + 1)
                };
                peer.selection = Selection::Collapsed(CaretPos {
                    block_index: b,
                    utf8_offset: raw_off,
                    affinity: CaretAffinity::Downstream,
                });
                let tok = match (round + p_idx) % 4 {
                    0 => "한글",
                    1 => "OT",
                    2 => "협업",
                    _ => "검증",
                };
                peer.insert_text(tok, "2026-12-22T15:30:01Z");
            }

            let mut wave_msgs = Vec::with_capacity(3);
            wave_msgs.extend(s2.drain_outbound_ops());
            wave_msgs.extend(s3.drain_outbound_ops());
            wave_msgs.extend(s1.drain_outbound_ops());

            for m in wave_msgs {
                let bcast = hub.receive_client_op(m);
                s1.apply_server_broadcast(&bcast).unwrap();
                s2.apply_server_broadcast(&bcast).unwrap();
                s3.apply_server_broadcast(&bcast).unwrap();
            }
        }
        s1.commit_active_ime("2026-12-22T15:30:59Z");
        for m in s1.drain_outbound_ops() {
            let bcast = hub.receive_client_op(m);
            s1.apply_server_broadcast(&bcast).unwrap();
            s2.apply_server_broadcast(&bcast).unwrap();
            s3.apply_server_broadcast(&bcast).unwrap();
        }
        ot_times.push(t0.elapsed().as_micros());

        assert_eq!(doc_plain_vec(&s1.doc), doc_plain_vec(&s2.doc));
        assert_eq!(doc_plain_vec(&s2.doc), doc_plain_vec(&s3.doc));
    }
    let (ot_med, ot_lo, ot_hi) = median_u128(ot_times);
    println!(
        "BENCH_COLLAB_OT_3000_CONCURRENT_OPS: median={}us ({}..{}us), ops_per_sec={:.0}, three_way_convergence=100%",
        ot_med,
        ot_lo,
        ot_hi,
        3000.0 / ((ot_med.max(1) as f64) / 1_000_000.0)
    );

    let showcase = Docx::builder()
        .header("docx4 Phase 3 Interactive Editor | Pixel Hit-Testing, Korean 2-Beolsik IME & Real-Time OT")
        .page_x_of_y_footer("ECMA-376 Interactive Canvas (1240 x 1754 px @ 150 DPI)")
        .heading1("1. docx4 Phase 3 대화형 편집·협업 세션 실시간 스냅샷")
        .paragraph("본 화면은 64밴드 u64 비트보드 픽셀 히트 테스팅(LZCNT/TZCNT 점프 + 클러스터 이진 탐색), 32비트 두벌식 한글 오토마타(HangulSyllableBits), 비파괴 UndoTree(LCA 분기 전환), 3자 실시간 연산 변환(Jupiter OT)이 동시에 작동하는 150 DPI 실제 렌더링 프레임입니다.")
        .paragraph("실시간 공동 편집 문단: Kim 사용자가 두벌식 자모 조합 커서로 입력하는 동안 Park과 Lee의 원격 OT 커서가 UTF-8 경계를 깨지 않고 동기화됩니다.")
        .numbered_item(1, 0, "픽셀 히트 테스팅: 20,000회 2D 좌표 역매핑 100% 일치 (본문 다단 및 표 셀 내부 태그 식별)")
        .numbered_item(1, 1, "두벌식 한글 조합 커서: 겹받침(닭)·복모음(과)·연음 분해(달가) 및 자소 단위 백스페이스 지원")
        .numbered_item(1, 1, "비파괴 UndoTree: Undo 후 새 텍스트 입력 시 기존 Redo 분기를 삭제하지 않고 LCA 경로로 즉시 복원")
        .table(
            &[2300, 4126, 2600],
            &["Phase 3 서브시스템", "저수준 비트 및 알고리즘 구조", "검증 상태"],
            &[
                vec!["PageHitIndex", "64-band u64 비트보드 (LZCNT/TZCNT) + partition_point", "20,000 쿼리 일치"],
                vec!["HangulSyllableBits", " 단일 u32 레지스터 5비트 자모 패킹 (힙 할당 0)", "연음·역분해 PASS"],
                vec!["UndoTree + CollabOp", "O(1) 델타 역연산 + LCA 분기 체크아웃 + 선택적 OT Undo", "3,000 동시 연산 수렴"],
            ],
        )
        .build()
        .unwrap();

    let mut kim = EditorSession::new(showcase.document.clone(), showcase.styles.clone(), "Kim");
    let mut park = EditorSession::new(showcase.document.clone(), showcase.styles.clone(), "Park");
    let mut lee = EditorSession::new(showcase.document.clone(), showcase.styles.clone(), "Lee");
    kim.enable_collaboration(1, "1D4ED8");
    park.enable_collaboration(2, "16A34A");
    lee.enable_collaboration(3, "DC2626");
    let mut hub = CollabServerHub::new();

    let p2_text = match &park.doc.body.blocks[2] {
        Block::Paragraph(p) => p.plain_text(),
        _ => String::new(),
    };
    park.selection = Selection::Collapsed(CaretPos {
        block_index: 2,
        utf8_offset: "실시간 공동 편집 문단: ".len(),
        affinity: CaretAffinity::Downstream,
    });
    park.insert_text("[Park 동시입력] ", "2026-12-22T15:40:00Z");

    lee.selection = Selection::Collapsed(CaretPos {
        block_index: 2,
        utf8_offset: p2_text.len(),
        affinity: CaretAffinity::Upstream,
    });
    lee.insert_text(" [Lee 검토중]", "2026-12-22T15:40:01Z");

    for m in park
        .drain_outbound_ops()
        .into_iter()
        .chain(lee.drain_outbound_ops())
    {
        let bcast = hub.receive_client_op(m);
        kim.apply_server_broadcast(&bcast).unwrap();
        park.apply_server_broadcast(&bcast).unwrap();
        lee.apply_server_broadcast(&bcast).unwrap();
    }

    let kim_ins_off = "실시간 공동 편집 문단: [Park 동시입력] Kim 사용자가 ".len();
    kim.selection = Selection::Collapsed(CaretPos {
        block_index: 2,
        utf8_offset: kim_ins_off,
        affinity: CaretAffinity::Downstream,
    });
    kim.type_2beolsik_str("ekfr", "2026-12-22T15:40:02Z");

    let lim = XmlLimits::default();
    let mut ctx = MultiStoryContext {
        numbering: showcase.numbering.clone(),
        ..MultiStoryContext::default()
    };
    if let Some(sect) = &showcase.document.body.final_sect_pr {
        for hf in &sect.header_footer_refs {
            if let Ok(Some((_, st))) = showcase
                .package
                .load_header_or_footer_by_rel(&hf.rel_id, &lim)
            {
                if hf.is_footer {
                    ctx.footers_by_rel.insert(hf.rel_id.clone(), st);
                } else {
                    ctx.headers_by_rel.insert(hf.rel_id.clone(), st);
                }
            }
        }
    }

    let laid_out = kim.layout_with_preedit(&fonts, &ctx);
    let page_dl = &laid_out.pages[0];
    let hit_idx = PageHitIndex::build(page_dl);
    let mut overlay = kim.build_page_overlay(&laid_out.pages, 0);

    let p1_str = match &kim.doc.body.blocks[1] {
        Block::Paragraph(p) => p.plain_text(),
        _ => String::new(),
    };
    let sel_s = p1_str.find("64밴드").unwrap_or(0);
    let sel_e = p1_str
        .find("(LZCNT")
        .unwrap_or((sel_s + 24).min(p1_str.len()));
    for r in docx4::selection_visual_rects(&laid_out.pages, 1, sel_s, 1, sel_e) {
        if r.page_index == 0 {
            overlay.selection_rects.push(SelectionOverlayRect {
                x_twip: r.x_twip,
                y_top_twip: r.y_top_twip,
                width_twip: r.width_twip,
                height_twip: r.height_twip,
                rgba: [59, 130, 246, 58],
            });
        }
    }

    if let Some(cr_body) = caret_visual_rect(
        &laid_out.pages,
        3,
        "픽셀 히트 테스팅: ".len(),
        CaretAffinity::Downstream,
    ) {
        let px_x = (cr_body.x_twip.0 as f64) * 150.0 / 1440.0;
        let px_y = ((cr_body.y_top_twip.0 + cr_body.height_twip.0 / 2) as f64) * 150.0 / 1440.0;
        let h = hit_idx.hit_test_pixel(page_dl, px_x, px_y, 150).unwrap();
        overlay.hit_probes.push(HitProbeOverlay {
            x_twip: cr_body.x_twip,
            y_twip: cr_body.y_top_twip + Twip(cr_body.height_twip.0 / 2),
            label: format!(
                "Hit({:.0},{:.0}px)->B{}:{}",
                px_x, px_y, h.block_index, h.utf8_offset
            ),
            color_hex: "7C3AED".to_string(),
        });
    }
    if let Some(tbl_line) = page_dl
        .placed_lines
        .iter()
        .find(|pl| pl.container.table_coords() == Some((1, 1, 0)))
    {
        let probe_x = tbl_line.origin_x + tbl_line.line.x_twip + Twip(360);
        let probe_y = tbl_line.y_top + Twip(tbl_line.line.height_twip.0 / 2);
        let px_x = (probe_x.0 as f64) * 150.0 / 1440.0;
        let px_y = (probe_y.0 as f64) * 150.0 / 1440.0;
        let h = hit_idx.hit_test_pixel(page_dl, px_x, px_y, 150).unwrap();
        let (r, c, _) = h.container.table_coords().unwrap();
        overlay.hit_probes.push(HitProbeOverlay {
            x_twip: probe_x,
            y_twip: probe_y,
            label: format!("Cell(r{},c{})->off={}", r, c, h.utf8_offset),
            color_hex: "D97706".to_string(),
        });
    }

    let mut renderer = PagePixelRenderer::new();
    let pixmap = renderer.render_page_with_overlay(page_dl, 150, &fonts, &overlay);
    let png_bytes = pixmap.encode_png().unwrap();
    if let Some(parent) = std::path::Path::new(&out_png).parent() {
        let _ = fs::create_dir_all(parent);
    }
    fs::write(&out_png, &png_bytes).unwrap();
    println!(
        "PHASE3_FRAME_EXPORTED: path={}, size={}x{}px, bytes={}",
        out_png,
        pixmap.width,
        pixmap.height,
        png_bytes.len()
    );
}
