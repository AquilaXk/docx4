// SPDX-License-Identifier: MIT OR Apache-2.0
//! Phase 2 Live 5-Iteration Interleaved Release Benchmark & 150-DPI Pixel-Parity Showcase Exporter.

use std::env;
use std::fs;
use std::time::Instant;

use docx4::prelude::*;
use docx4::{DecodedImage, LayoutEngine, RgbaPixmap, TrueTypeFontRegistry};
use docx4_opc::{crc32_bitwise_baseline, crc32_ieee};

fn synthesize_chart_badge_png(w: u32, h: u32) -> Vec<u8> {
    let mut pix = RgbaPixmap::new_solid(w, h, [244, 247, 252, 255]);
    pix.stroke_rect(0, 0, w as i32, h as i32, 3, [31, 78, 121, 255]);
    let bars = [
        (22, 62, [31, 78, 121, 255]),
        (68, 92, [47, 85, 151, 255]),
        (114, 118, [21, 101, 192, 255]),
        (160, 104, [13, 148, 136, 255]),
    ];
    for &(bx, bh, col) in &bars {
        let by = (h as i32) - 18 - bh;
        pix.fill_rect(bx, by, 30, bh, col);
    }
    pix.draw_line(
        14,
        (h as i32) - 18,
        (w as i32) - 14,
        (h as i32) - 18,
        2,
        [51, 65, 85, 255],
    );
    pix.encode_png().expect("badge encode failed")
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let out_docx_path = args
        .get(1)
        .cloned()
        .unwrap_or_else(|| "/tmp/docx4_phase2_showcase.docx".to_string());
    let out_png_p1 = args
        .get(2)
        .cloned()
        .unwrap_or_else(|| "/tmp/docx4_phase2_page1_150dpi.png".to_string());
    let out_png_p2 = args
        .get(3)
        .cloned()
        .unwrap_or_else(|| "/tmp/docx4_phase2_page2_150dpi.png".to_string());

    let payload: Vec<u8> = (0..(4 * 1024 * 1024))
        .map(|i| ((i * 31 + 17) & 0xFF) as u8)
        .collect();
    let mut bit_crc_us = Vec::with_capacity(5);
    let mut sl4_crc_us = Vec::with_capacity(5);
    let mut crc_xor = 0u32;
    for _ in 0..5 {
        let t0 = Instant::now();
        let a = crc32_bitwise_baseline(&payload);
        bit_crc_us.push(t0.elapsed().as_micros() as u64);

        let t1 = Instant::now();
        let b = crc32_ieee(&payload);
        sl4_crc_us.push(t1.elapsed().as_micros() as u64);
        assert_eq!(a, b);
        crc_xor ^= b;
    }
    bit_crc_us.sort_unstable();
    sl4_crc_us.sort_unstable();
    println!(
        "BENCH_CRC32_4MIB: baseline_median={}us ({}..{}us), slice4_median={}us ({}..{}us), speedup={:.2}x, checksum={:#x}",
        bit_crc_us[2],
        bit_crc_us[0],
        bit_crc_us[4],
        sl4_crc_us[2],
        sl4_crc_us[0],
        sl4_crc_us[4],
        (bit_crc_us[2] as f64) / (sl4_crc_us[2].max(1) as f64),
        crc_xor
    );

    let parties = [
        "Alpha Semiconductor",
        "Beta Cloud Systems",
        "Gamma BioHoldings",
        "Delta Precision",
        "Epsilon Logistics",
        "Zeta Telecom",
    ];
    let mut big_builder = Docx::builder()
        .header("Phase 2 8000-Block Optimizer Benchmark")
        .page_x_of_y_footer("CONFIDENTIAL")
        .add_comment("c1", "AuditorPark", "Cold comment story");
    for idx in 0..8_000usize {
        if idx == 1337 || idx == 5421 || idx == 7777 {
            big_builder = big_builder.paragraph_with_redline(
                "제19조 기술 라이선스 손해배상 한도는 ",
                "직전 6개월분",
                "직전 12개월 누적 정산 대금",
                "을 초과할 수 없다.",
                "CounselKim",
            );
        } else {
            let h = (idx as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
            big_builder = big_builder.paragraph(&format!(
                "제{}조 [일반 조항 {:#010x}] 당사자 {} 기준 {}-{:02}-{:02} 체결 기본 공급 약정 금액 {}원 및 가용성 99.{}%를 적용한다.",
                idx + 1,
                (h & 0xFFFF_FFFF) as u32,
                parties[idx % parties.len()],
                2020 + (idx % 7),
                1 + (idx % 12),
                1 + ((idx * 5) % 28),
                10_000_000u64 + ((h % 90_000) * 1_000),
                10 + (idx % 89)
            ));
        }
    }
    let mut big_docx = big_builder.build().expect("8000-block build failed");

    let q_join = DocumentQuery::new()
        .with_insertions()
        .by_author("CounselKim")
        .all_tokens(&["12개월", "손해배상"]);
    let q_full = q_join.clone().disable_optimizer_pushdown();

    let mut full_us = Vec::with_capacity(5);
    let mut zonemap_us = Vec::with_capacity(5);
    for _ in 0..5 {
        let t0 = Instant::now();
        let r0 = big_docx.execute_query(&q_full);
        full_us.push(t0.elapsed().as_micros() as u64);

        let t1 = Instant::now();
        let r1 = big_docx.execute_query(&q_join);
        zonemap_us.push(t1.elapsed().as_micros() as u64);

        assert_eq!(r0.hits.len(), 3);
        assert_eq!(r1.hits.len(), 3);
    }

    big_docx.build_secondary_index();
    let mut full2_us = Vec::with_capacity(5);
    let mut bitmap_us = Vec::with_capacity(5);
    let mut last_exp = None;
    for _ in 0..5 {
        let t0 = Instant::now();
        let r0 = big_docx.execute_query(&q_full);
        full2_us.push(t0.elapsed().as_micros() as u64);

        let t1 = Instant::now();
        let r2 = big_docx.execute_query(&q_join);
        bitmap_us.push(t1.elapsed().as_micros() as u64);

        assert_eq!(r0.hits.len(), 3);
        assert_eq!(r2.hits.len(), 3);
        last_exp = Some(r2.explain);
    }
    full_us.sort_unstable();
    zonemap_us.sort_unstable();
    full2_us.sort_unstable();
    bitmap_us.sort_unstable();
    let exp = last_exp.unwrap();
    println!(
        "BENCH_QUERY_8000_BLOCKS: full_scan_median={}us ({}..{}us), zonemap_bloom_median={}us ({}..{}us, {:.2}x), bitchunk64_join_median={}us ({}..{}us, {:.2}x), rarest_card={:?}, candidates_checked={}/8000",
        full2_us[2],
        full2_us[0],
        full2_us[4],
        zonemap_us[2],
        zonemap_us[0],
        zonemap_us[4],
        (full_us[2] as f64) / (zonemap_us[2].max(1) as f64),
        bitmap_us[2],
        bitmap_us[0],
        bitmap_us[4],
        (full2_us[2] as f64) / (bitmap_us[2].max(1) as f64),
        exp.rarest_posting_cardinality,
        exp.blocks_considered
    );

    let chart_png = synthesize_chart_badge_png(220, 150);
    let mut png_dec_us = Vec::with_capacity(5);
    for _ in 0..5 {
        let t0 = Instant::now();
        let dec = DecodedImage::decode_auto(&chart_png).unwrap();
        png_dec_us.push(t0.elapsed().as_micros() as u64);
        assert_eq!((dec.width, dec.height), (220, 150));
    }
    png_dec_us.sort_unstable();
    println!(
        "BENCH_PURE_RUST_PNG_DECODE_220x150: median={}us ({}..{}us)",
        png_dec_us[2], png_dec_us[0], png_dec_us[4]
    );

    let fonts = TrueTypeFontRegistry::load_system_word_compatible_defaults();
    let mut sub_doc = big_docx.document.clone();
    sub_doc.body.blocks.truncate(4_000);
    let mut cold_ms = Vec::with_capacity(5);
    let mut inc_ms = Vec::with_capacity(5);
    let mut pages_cnt = 0usize;
    let mut hits = 0usize;
    let mut misses = 0usize;
    for iter in 0..5usize {
        let mut eng = LayoutEngine::default();
        let tc = Instant::now();
        let p_cold = eng.layout_document(&sub_doc, &big_docx.styles, &fonts);
        cold_ms.push(tc.elapsed().as_secs_f64() * 1000.0);
        pages_cnt = p_cold.len();

        let mut edited = sub_doc.clone();
        if let Some(docx4::Block::Paragraph(p)) = edited.body.blocks.get_mut(100 + iter) {
            p.inlines.push(docx4::InlineNode::Run(docx4::Run {
                attrs: Vec::new(),
                props: Default::default(),
                items: vec![docx4::RunItem::Text(format!(" 증분편집{}", iter))],
            }));
            p.recompute_summary_mask();
        }
        let ti = Instant::now();
        let p_inc = eng.layout_document(&edited, &big_docx.styles, &fonts);
        inc_ms.push(ti.elapsed().as_secs_f64() * 1000.0);
        assert_eq!(p_cold.len(), p_inc.len());
        hits = eng.cache_hits;
        misses = eng.cache_misses;
    }
    cold_ms.sort_by(|a, b| a.partial_cmp(b).unwrap());
    inc_ms.sort_by(|a, b| a.partial_cmp(b).unwrap());
    println!(
        "BENCH_INCREMENTAL_LAYOUT_4000: pages={}, cold_median={:.2}ms ({:.2}..{:.2}ms), incremental_median={:.2}ms ({:.2}..{:.2}ms), speedup={:.2}x, hits={}, misses={}",
        pages_cnt,
        cold_ms[2],
        cold_ms[0],
        cold_ms[4],
        inc_ms[2],
        inc_ms[0],
        inc_ms[4],
        cold_ms[2] / inc_ms[2].max(0.001),
        hits,
        misses
    );

    let mut showcase = Docx::builder()
        .header("docx4 Phase 2 Pure-Rust Document Engine | Multi-Column, Fields, Images & Corpus")
        .page_x_of_y_footer("ECMA-376 A4 (1240 x 1754 px @ 150 DPI)")
        .heading1("1. docx4 Phase 2 순수 Rust 워드 엔진 통합 검증")
        .toc_field("자동 생성 목차 (2-Pass TOC Field)")
        .floating_right_image_png(
            chart_png.clone(),
            2200,
            1500,
            "본 문단은 우측 플로팅 차트 이미지(wp:anchor wrapSquare)와 겹치는 수직 스캔라인 구간에서 ScanlineIntervalSet 인터벌 차집합 연산으로 가용 줄 폭을 자동 축소해 줄바꿈하며 이미지 하단을 지나면 다시 전체 본문 폭으로 복원됩니다.",
        )
        .numbered_item(1, 0, "다단계 번호매기기(numbering.xml): 9레벨 스택 카운터 레지스터와 한글 가나다 포매터")
        .numbered_item(1, 1, "하위 가나다 항목: 토글 비트셋(ToggleBitset16) 및 BitChunk64 기수 정렬 조인")
        .numbered_item(1, 1, "하위 가나다 항목: 149개 실제 순수 Rust 샘플 문서(보정 30종 + 실문서 119종) 전수 통과")
        .paragraph_with_redline(
            "보안 및 적합성 게이트: 외부 코퍼스 검증 시 ",
            "단순 텍스트 추출만 확인",
            "ECMA-376 실측 적합성 5단계 등급(00~29) + PNG 픽셀 렌더링 + 2회 저장 멱등성",
            "을 전수 강제한다.",
            "ArchitectKim",
        )
        .paragraph_with_footnote(
            "모든 내장 PNG 및 Baseline JPEG 이미지는 외부 크레이트 없이 순수 Rust(forbid unsafe) 디코더로 복원됩니다.",
            1,
            "docx4-image: Paeth 스캔라인 필터 PNG 및 고정소수점 2D 역이산코사인변환(IDCT) JPEG 디코더 내장.",
        )
        .table_with_vmerge(
            &[2100, 4100, 2826],
            &["계층 구분", "Phase 2 핵심 최적화 및 기능", "실측 상태"],
            &[
                vec![
                    ("쿼리 / 비트", Some(true)),
                    ("BitChunk64 POPCNT 기수 조인 + 64-bit ZoneMap", None),
                    ("8,000블록 즉시 프루닝", None),
                ],
                vec![
                    ("", Some(false)),
                    ("ScanlineIntervalSet 플로팅 도형 스캔라인 차집합", None),
                    ("wp:anchor 1:1 배치", None),
                ],
                vec![
                    ("조판 / 코퍼스", Some(true)),
                    ("2-Pass PAGE/NUMPAGES/PAGEREF/TOC + 다단(w:cols)", None),
                    ("2-Pass 수렴 완료", None),
                ],
                vec![
                    ("", Some(false)),
                    ("순수 Rust 코퍼스 149종 라운드트립 및 픽셀 렌더링", None),
                    ("149 / 149 PASS", None),
                ],
            ],
        )
        .end_single_column_band_before_columns(2, 720, true)
        .heading2_with_bookmark("2. 다단(2-Column) 섹션 및 인라인 이미지 조판", "SecTwoCol", 77)
        .paragraph_with_pageref(
            "이 2단 섹션은 연속 페이지 전환 후 구분선(w:sep)과 함께 배치되며 현재 섹션 시작 쪽 번호는 ",
            "SecTwoCol",
            "쪽(PAGEREF 자동 해석)입니다.",
        )
        .inline_image_png(
            chart_png,
            2400,
            1620,
            Some("그림 1. 순수 Rust 인라인 PNG 리샘플링 및 블리팅 검증"),
        )
        .paragraph(
            "첫 번째 단의 텍스트가 하단 여백에 도달하거나 단 나눔을 만나면 같은 페이지의 두 번째 단으로 흐르고 두 단이 모두 차면 다음 페이지로 넘어갑니다. 바닥글의 Page X of Y 필드는 2-Pass 조판 수렴을 통해 전체 페이지 수를 정확히 표시합니다.",
        )
        .column_break()
        .heading2_with_bookmark("2.1 두 번째 단(Column 2) 및 로컬 macOS 검증", "SecCol2", 78)
        .paragraph(
            "단 나눔(w:br type=column) 이후 텍스트는 같은 2페이지의 우측 두 번째 단 상단으로 즉시 이동하며 가운데 수직 구분선(w:sep)이 두 단 사이에 렌더링됩니다.",
        )
        .paragraph(
            "로컬 macOS(Apple Silicon arm64) 환경과 Linux 환경 모두 외부 C++ 의존성 없이 시스템 기본 libz 링크만으로 즉시 빌드되며 오프라인 상태에서도 149개 전체 순수 Rust 샘플 테스트를 재현할 수 있습니다.",
        )
        .build()
        .expect("Phase 2 showcase build failed");

    let saved_bytes = showcase.save_bytes().expect("save failed");
    let val = Docx::validate_bytes(&saved_bytes);
    assert!(
        val.is_word_editable_clean(),
        "showcase validation findings: {:?}",
        val.findings
    );
    fs::write(&out_docx_path, &saved_bytes).expect("write docx failed");

    let tr = Instant::now();
    let pngs = showcase
        .render_all_pages_png(
            RenderConfig {
                dpi: 150,
                markup_mode: MarkupViewMode::AllMarkup,
            },
            &fonts,
        )
        .expect("render failed");
    let render_ms = tr.elapsed().as_secs_f64() * 1000.0;
    assert!(
        pngs.len() >= 2,
        "expected 2-page Phase 2 showcase, got {}",
        pngs.len()
    );
    fs::write(&out_png_p1, &pngs[0]).expect("write p1 failed");
    fs::write(&out_png_p2, &pngs[1]).expect("write p2 failed");
    println!(
        "PHASE2_SHOWCASE_EXPORTED: docx={} ({} bytes), pages={}, p1={} ({} B), p2={} ({} B), total_render={:.2}ms",
        out_docx_path,
        saved_bytes.len(),
        pngs.len(),
        out_png_p1,
        pngs[0].len(),
        out_png_p2,
        pngs[1].len(),
        render_ms
    );
}
