// SPDX-License-Identifier: MIT OR Apache-2.0
//! Zero-3P pure-Rust microbenchmark & end-to-end performance suite (`harness = false`).
//!
//! Benchmarks:
//! 1. `.docx` OPC + WordprocessingML parse (`Docx::open_bytes`)
//! 2. Sub-ms page-checkpointed incremental relayout (`LayoutEngine::relayout_incremental`)
//! 3. 64-bit `RunPropsBits` style override bitmask & cascade algebra
//! 4. SWAR 8-byte XML scanning & unescaping (`swar_scan`)
//! 5. `MortonGlyphAtlas` Z-order cache + `DirtyTileBitboard` 64-bit tile tracking
//! 6. `DocQueryOptimizer` cost-based bitmap/inverted-index query execution

use std::hint::black_box;
use std::time::{Duration, Instant};

use docx4::{
    Block, CostModel, Docx, DocxBuilder, InlineNode, LayoutEngine, MultiStoryContext, Run, RunItem,
    RunProps, TrueTypeFontRegistry,
};
use docx4_model::prop_bits::{cascade_run_props, RunPropsBits};
use docx4_render::dirty_bitboard::DirtyTileBitboard;
use docx4_render::glyph_atlas::{AtlasGlyphKey, AtlasLayoutMode, MortonGlyphAtlas};
use docx4_render::CachedGlyphMask;
use docx4_units::HalfPt;
use docx4_xml::swar_scan::{fast_unescape_xml_swar, find_any_xml_delim_swar, validate_utf8_swar};

fn run_bench<F: FnMut()>(name: &str, warmup: usize, iters: usize, mut f: F) {
    for _ in 0..warmup {
        f();
    }
    let mut samples = Vec::with_capacity(iters);
    for _ in 0..iters {
        let t0 = Instant::now();
        f();
        samples.push(t0.elapsed());
    }
    samples.sort_unstable();
    let median = samples[samples.len() / 2];
    let p95 = samples[(samples.len() * 95) / 100];
    let mean_ns: f64 = samples.iter().map(Duration::as_nanos).sum::<u128>() as f64 / (iters as f64);
    println!(
        "bench {:<36} | iters={:>4} | median={:>8.2} us | p95={:>8.2} us | mean={:>8.2} us",
        name,
        iters,
        median.as_nanos() as f64 / 1000.0,
        p95.as_nanos() as f64 / 1000.0,
        mean_ns / 1000.0,
    );
}

fn build_benchmark_docx(paragraphs: usize) -> Vec<u8> {
    let mut b = DocxBuilder::new();
    for i in 0..paragraphs {
        let text = format!(
            "Paragraph {} benchmark line covering WordprocessingML layout, shaping, style bitmasks, and query indexing for docx4.",
            i
        );
        b = b.paragraph(&text);
    }
    let mut d = b.build().expect("benchmark docx build failed");
    d.save_bytes().expect("benchmark docx save failed")
}

fn main() {
    println!("=== docx4 Pure-Rust Benchmark Suite (harness = false) ===");

    // 1. OPC + WordprocessingML Parse
    let doc_bytes = build_benchmark_docx(200);
    run_bench("parse_200p_docx", 3, 25, || {
        let d = Docx::open_bytes(black_box(&doc_bytes)).expect("parse");
        black_box(d.document.body.blocks.len());
    });

    // 2. Full Layout + Incremental Relayout
    let fonts = TrueTypeFontRegistry::load_system_word_compatible_defaults();
    let docx = Docx::open_bytes(&doc_bytes).expect("open");
    let stylesheet = docx.styles.clone();
    let stories = MultiStoryContext::default();
    let mut engine = LayoutEngine::default();
    let _base_layout =
        engine.layout_document_incremental(&docx.document, &stylesheet, &fonts, &stories);
    let mut mutated_doc = docx.document.clone();
    if let Some(Block::Paragraph(p)) = mutated_doc.body.blocks.last_mut() {
        p.inlines.push(InlineNode::Run(Run {
            attrs: Vec::new(),
            props: RunProps::default(),
            items: vec![RunItem::Text(" [incremental edit]".to_string())],
        }));
    }
    run_bench("incremental_relayout_tail_200p", 3, 30, || {
        let res = engine.layout_document_incremental(
            black_box(&mutated_doc),
            &stylesheet,
            &fonts,
            &stories,
        );
        black_box(res.pages.len());
    });

    // 3. 64-bit Style Bitmasks (`RunPropsBits`)
    let base_rp = RunProps {
        present: true,
        bold: Some(true),
        size_hps: Some(HalfPt(22)),
        ..RunProps::default()
    };
    let over_rp = RunProps {
        present: true,
        italic: Some(true),
        strike: Some(false),
        ..RunProps::default()
    };
    run_bench("style_bitmask_64bit_10k", 3, 40, || {
        let mut acc = 0u64;
        for _ in 0..10_000 {
            let b = RunPropsBits::from_run_props(black_box(&base_rp));
            let o = RunPropsBits::from_run_props(black_box(&over_rp));
            let merged = cascade_run_props(black_box(&base_rp), black_box(&over_rp));
            acc ^= b.bits() ^ o.bits() ^ RunPropsBits::from_run_props(&merged).bits();
        }
        black_box(acc);
    });

    // 4. SWAR XML Scanning & Unescaping
    let xml_payload =
        "<w:p><w:r><w:t>Alpha &amp; Beta &lt;Gamma&gt; 1234567890</w:t></w:r></w:p>".repeat(512);
    let xml_bytes = xml_payload.as_bytes();
    run_bench("swar_xml_scan_utf8_unescape_32kb", 3, 40, || {
        let _ = black_box(validate_utf8_swar(black_box(xml_bytes)));
        let mut pos = 0usize;
        let mut delims = 0usize;
        while pos < xml_bytes.len() {
            if let Some((off, _)) = find_any_xml_delim_swar(&xml_bytes[pos..]) {
                delims += 1;
                pos += off + 1;
            } else {
                break;
            }
        }
        let unesc = fast_unescape_xml_swar(black_box(&xml_payload[..4096]), false).expect("unesc");
        black_box((delims, unesc.len()));
    });

    // 5. Morton Glyph Atlas + DirtyTileBitboard
    let sample_mask = CachedGlyphMask {
        offset_x: 0,
        offset_y: 0,
        width: 14,
        height: 18,
        alpha: vec![192u8; 14 * 18],
    };
    run_bench("morton_atlas_512_and_dirty_bitboard", 3, 30, || {
        let mut atlas = MortonGlyphAtlas::new(512, 512, AtlasLayoutMode::MortonZOrder, 1024);
        for g in 0..512u16 {
            let key = AtlasGlyphKey {
                font_addr: 1,
                font_upem: 2048,
                font_num_glyphs: 1000,
                gid: g,
                size_hps: 22,
                dpi: 150,
                bold: false,
                italic: false,
                subpx_x_quarter: 0,
            };
            let _ = atlas.insert(key, &sample_mask);
        }
        let mut hits = 0usize;
        for g in 0..512u16 {
            let key = AtlasGlyphKey {
                font_addr: 1,
                font_upem: 2048,
                font_num_glyphs: 1000,
                gid: g,
                size_hps: 22,
                dpi: 150,
                bold: false,
                italic: false,
                subpx_x_quarter: 0,
            };
            if atlas.get(&key).is_some() {
                hits += 1;
            }
        }
        let mut board = DirtyTileBitboard::new(1240, 1754, 64);
        for y in (0..1600).step_by(96) {
            board.mark_dirty_rect(48, y, 320, 48);
        }
        let dirty_tiles = board.iter_dirty_tiles().count();
        black_box((hits, dirty_tiles, atlas.len()));
    });

    // 6. DocQueryOptimizer Cost-Based Query Execution
    let mut opt = docx.build_cost_optimizer(CostModel::default());
    let query = docx4::parse_selector("p:contains(\"indexing\")").expect("selector");
    run_bench("doc_query_optimizer_200p_selector", 3, 50, || {
        let res = opt.execute(black_box(&docx.document), black_box(&query));
        black_box(res.hits.len());
    });
}
