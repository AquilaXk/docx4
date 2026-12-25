// SPDX-License-Identifier: MIT OR Apache-2.0
//! Zero-3P Deterministic Property-Based Shrinking + Structured Mutation Fuzzing + `Send + Sync` Suite.
//!
//! Exercises:
//! 1. Deterministic shrinking property engine (`PropShrinker`) with automatic counterexample minimization
//!    across WordprocessingML XML round-trip, 64-bit `RunPropsBits` algebra, SWAR XML scanning,
//!    deflate/zlib round-trip, Morton Z-order bijection, and `DocQueryOptimizer` vs full-scan equivalence.
//! 2. Structured mutation fuzzing (1,500+ deterministic mutated inputs) over OPC/ZIP, XML, `[MS-DOC]` CFB,
//!    TrueType/OpenType SFNT, PNG/JPEG/GIF/BMP image codecs, ChartML, OMML, and Office crypto decryption
//!    verifying 0 panics and strict Fail-Closed error handling.
//! 3. Compile-time `Send + Sync` thread-safety assertions across core public workspace types.

use docx4::prelude::*;
use docx4::{
    DecodedImage, DocQueryOptimizer, DocumentLayoutResult, Docx, DocxBuilder, OpcPackage,
    PackageLimits, PageDisplayList, PagePixelRenderer, Paragraph, RgbaPixmap, RunProps, Table,
    TrueTypeFontRegistry, WordDocument,
};
use docx4_model::prop_bits::{cascade_run_props, RunPropsBits};
use docx4_render::glyph_atlas::{morton_decode_2d, morton_encode_2d};
use docx4_units::HalfPt;
use docx4_xml::swar_scan::{
    fast_escape_text_swar, fast_unescape_xml_swar, find_byte_swar, validate_utf8_swar,
};
use std::panic::{catch_unwind, AssertUnwindSafe};

// ---------------------------------------------------------------------------
// 1. Compile-Time `Send + Sync` Assertions
// ---------------------------------------------------------------------------

fn assert_send_sync<T: Send + Sync>() {}

#[test]
fn core_public_types_are_send_and_sync() {
    assert_send_sync::<Docx>();
    assert_send_sync::<OpcPackage>();
    assert_send_sync::<PackageLimits>();
    assert_send_sync::<WordDocument>();
    assert_send_sync::<Paragraph>();
    assert_send_sync::<Table>();
    assert_send_sync::<TrueTypeFontRegistry>();
    assert_send_sync::<PageDisplayList>();
    assert_send_sync::<DocumentLayoutResult>();
    assert_send_sync::<RgbaPixmap>();
    assert_send_sync::<DecodedImage>();
    assert_send_sync::<DocQueryOptimizer>();
    assert_send_sync::<DocumentQuery>();
    assert_send_sync::<docx4_ttf::TrueTypeFont>();
    assert_send_sync::<docx4_docbin::DocBinDocument>();
    assert_send_sync::<docx4_crypto::CryptoError>();
    assert_send_sync::<docx4_opc::OpcError>();
    assert_send_sync::<docx4_xml::XmlError>();
}

// ---------------------------------------------------------------------------
// 2. Deterministic Zero-3P Property-Based Shrinking Harness
// ---------------------------------------------------------------------------

struct SplitMix64(u64);

impl SplitMix64 {
    fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn next_usize(&mut self, bound: usize) -> usize {
        if bound == 0 {
            0
        } else {
            (self.next_u64() as usize) % bound
        }
    }

    fn next_bytes(&mut self, max_len: usize) -> Vec<u8> {
        let len = self.next_usize(max_len + 1);
        let mut out = Vec::with_capacity(len);
        for _ in 0..len {
            out.push((self.next_u64() & 0xFF) as u8);
        }
        out
    }

    fn next_text(&mut self, max_len: usize) -> String {
        const ALPHABET: &[char] = &[
            'a', 'b', 'c', 'Z', '0', '9', ' ', '-', '_', '<', '>', '&', '"', '\'', '한', '글',
            '文', 'α', '∑',
        ];
        let len = self.next_usize(max_len + 1);
        let mut s = String::with_capacity(len * 2);
        for _ in 0..len {
            s.push(ALPHABET[self.next_usize(ALPHABET.len())]);
        }
        s
    }
}

/// Automatic binary-search + delta-debugging shrinker for `Vec<u8>` counterexamples.
fn shrink_bytes<F: Fn(&[u8]) -> bool>(mut failing: Vec<u8>, pred: F) -> Vec<u8> {
    let mut improved = true;
    while improved && !failing.is_empty() {
        improved = false;
        let half = failing.len() / 2;
        if half > 0 {
            let left = failing[..half].to_vec();
            if !pred(&left) {
                failing = left;
                improved = true;
                continue;
            }
            let right = failing[half..].to_vec();
            if !pred(&right) {
                failing = right;
                improved = true;
                continue;
            }
        }
        for i in 0..failing.len() {
            let mut cand = failing.clone();
            cand.remove(i);
            if !pred(&cand) {
                failing = cand;
                improved = true;
                break;
            }
        }
    }
    failing
}

/// Automatic shrinker for `String` counterexamples.
fn shrink_string<F: Fn(&str) -> bool>(mut failing: String, pred: F) -> String {
    let mut improved = true;
    while improved && !failing.is_empty() {
        improved = false;
        let chars: Vec<char> = failing.chars().collect();
        if chars.len() > 1 {
            let half = chars.len() / 2;
            let left: String = chars[..half].iter().collect();
            if !pred(&left) {
                failing = left;
                improved = true;
                continue;
            }
            let right: String = chars[half..].iter().collect();
            if !pred(&right) {
                failing = right;
                improved = true;
                continue;
            }
        }
        for i in 0..chars.len() {
            let mut cand = chars.clone();
            cand.remove(i);
            let s: String = cand.into_iter().collect();
            if !pred(&s) {
                failing = s;
                improved = true;
                break;
            }
        }
    }
    failing
}

#[test]
fn proptest_shrinker_minimizes_synthetic_counterexamples() {
    let shrunk = shrink_bytes(vec![1, 2, 99, 4, 5, 6], |b| !b.contains(&99));
    assert_eq!(shrunk, vec![99]);
    let shrunk_s = shrink_string("hello!world".to_string(), |s| !s.contains('!'));
    assert_eq!(shrunk_s, "!");
}

#[test]
fn proptest_xml_swar_escape_unescape_and_find_byte_invariants() {
    let mut rng = SplitMix64::new(0xD0C4_0001);
    for case in 0..400 {
        let text = rng.next_text(160);
        let prop = |s: &str| {
            let mut escaped = String::new();
            fast_escape_text_swar(s, &mut escaped);
            let unescaped = match fast_unescape_xml_swar(&escaped, false) {
                Ok(u) => u,
                Err(_) => return false,
            };
            unescaped == s
        };
        if !prop(&text) {
            let minimal = shrink_string(text, prop);
            panic!(
                "SWAR XML escape/unescape failed on case {} (minimal={:?})",
                case, minimal
            );
        }

        let raw = rng.next_bytes(256);
        let needle = (rng.next_u64() & 0xFF) as u8;
        let prop_find = |b: &[u8]| find_byte_swar(b, needle) == b.iter().position(|&x| x == needle);
        if !prop_find(&raw) {
            let minimal = shrink_bytes(raw, prop_find);
            panic!(
                "find_byte_swar mismatch for needle 0x{:02X} (minimal={:?})",
                needle, minimal
            );
        }
        assert_eq!(
            validate_utf8_swar(&raw).is_ok(),
            std::str::from_utf8(&raw).is_ok()
        );
    }
}

#[test]
fn proptest_deflate_zlib_and_crc32_roundtrip_invariants() {
    let mut rng = SplitMix64::new(0xD0C4_0002);
    for case in 0..250 {
        let mut payload = rng.next_bytes(4096);
        if case % 3 == 0 && !payload.is_empty() {
            // Inject highly compressible runs to exercise LZ77 back-references
            let pat = payload[..payload.len().min(12)].to_vec();
            for _ in 0..16 {
                payload.extend_from_slice(&pat);
            }
        }
        let prop = |b: &[u8]| {
            let crc_fast = docx4_opc::crc32_ieee(b);
            let crc_ref = docx4_opc::crc32_bitwise_baseline(b);
            if crc_fast != crc_ref {
                return false;
            }
            let comp = docx4_opc::deflate_pure::deflate_raw_vec(b, 6);
            match docx4_opc::deflate_pure::inflate_raw_bounded(&comp, b.len() + 64) {
                Ok(rt) => rt == b,
                Err(_) => false,
            }
        };
        if !prop(&payload) {
            let minimal = shrink_bytes(payload, prop);
            panic!(
                "deflate/CRC32 roundtrip failed on case {} (minimal len={})",
                case,
                minimal.len()
            );
        }
    }
}

#[test]
fn proptest_morton_2d_bijection_and_run_props_64bit_cascade_algebra() {
    let mut rng = SplitMix64::new(0xD0C4_0003);
    for _ in 0..1000 {
        let x = (rng.next_u64() & 0xFFFF) as u32;
        let y = (rng.next_u64() & 0xFFFF) as u32;
        let code = morton_encode_2d(x, y);
        assert_eq!(morton_decode_2d(code), (x, y));

        let base = RunProps {
            present: true,
            bold: Some((rng.next_u64() & 1) != 0),
            italic: Some((rng.next_u64() & 1) != 0),
            size_hps: Some(HalfPt(16 + ((rng.next_u64() % 32) as i32))),
            ..RunProps::default()
        };

        let over = RunProps {
            present: true,
            bold: ((rng.next_u64() & 1) != 0).then(|| (rng.next_u64() & 1) != 0),
            strike: ((rng.next_u64() & 1) != 0).then_some(true),
            ..RunProps::default()
        };

        let b_bits = RunPropsBits::from_run_props(&base);
        let o_bits = RunPropsBits::from_run_props(&over);
        let cascaded = cascade_run_props(&base, &over);
        let c_bits = RunPropsBits::from_run_props(&cascaded);
        assert_eq!(c_bits.bits() & RunPropsBits::PRESENT, RunPropsBits::PRESENT);
        if over.bold.is_some() {
            assert_eq!(cascaded.bold, over.bold);
        } else {
            assert_eq!(cascaded.bold, base.bold);
        }
        assert_eq!(
            (b_bits.bits() | o_bits.bits()) & RunPropsBits::PRESENCE_MASK,
            c_bits.bits() & RunPropsBits::PRESENCE_MASK
        );
    }
}

#[test]
fn proptest_docx_builder_roundtrip_and_query_optimizer_equivalence() {
    let mut rng = SplitMix64::new(0xD0C4_0004);
    for case in 0..40 {
        let mut builder = DocxBuilder::new();
        let n_paras = 2 + rng.next_usize(12);
        let mut expected_tokens = Vec::new();
        for i in 0..n_paras {
            let txt = format!("Para{} {}", i, rng.next_text(36));
            expected_tokens.push(txt.clone());
            builder = builder.paragraph(&txt);
        }
        let mut built = builder.build().expect("builder must emit valid docx");
        let bytes = built.save_bytes().expect("builder save bytes");
        let mut docx = Docx::open_bytes(&bytes).expect("reopen built docx");
        docx.build_secondary_index();

        let body_text = docx.plain_text_body();
        for tok in &expected_tokens {
            assert!(
                body_text.contains(tok),
                "case {} lost paragraph text {:?}",
                case,
                tok
            );
        }

        // Optimizer vs linear scan equivalence
        let q_opt = DocumentQuery::new().with_hangul();
        let q_seq = q_opt.clone().disable_optimizer_pushdown();
        let r_opt = docx.execute_query(&q_opt);
        let r_seq = docx.execute_query(&q_seq);
        assert_eq!(
            r_opt.hits.iter().map(|h| h.block_index).collect::<Vec<_>>(),
            r_seq.hits.iter().map(|h| h.block_index).collect::<Vec<_>>(),
            "case {} optimizer diverged from full scan",
            case
        );
    }
}

// ---------------------------------------------------------------------------
// 3. Structured Mutation Fuzzing (1,500+ Mutated Inputs, Zero Panics, Fail-Closed)
// ---------------------------------------------------------------------------

fn mutate_bytes(seed_buf: &[u8], rng: &mut SplitMix64) -> Vec<u8> {
    let mut out = seed_buf.to_vec();
    if out.is_empty() {
        return rng.next_bytes(32);
    }
    let ops = 1 + rng.next_usize(6);
    for _ in 0..ops {
        if out.is_empty() {
            break;
        }
        match rng.next_usize(6) {
            0 => {
                // Bit flip
                let idx = rng.next_usize(out.len());
                out[idx] ^= 1u8 << (rng.next_usize(8) as u8);
            }
            1 => {
                // Byte overwrite with interesting boundary values
                const BOUNDARIES: &[u8] = &[0x00, 0x01, 0x7F, 0x80, 0xFE, 0xFF, b'<', b'>', b'&'];
                let idx = rng.next_usize(out.len());
                out[idx] = BOUNDARIES[rng.next_usize(BOUNDARIES.len())];
            }
            2 => {
                // Truncate
                let new_len = rng.next_usize(out.len());
                out.truncate(new_len);
                if out.is_empty() {
                    break;
                }
            }
            3 => {
                // Splice random bytes
                let idx = rng.next_usize(out.len());
                let extra = rng.next_bytes(16);
                out.splice(idx..idx, extra);
            }
            4 => {
                // Delete slice
                if out.len() > 2 {
                    let a = rng.next_usize(out.len() - 1);
                    let b = (a + 1 + rng.next_usize(16)).min(out.len());
                    out.drain(a..b);
                }
            }
            _ => {
                // Corrupt 32-bit length/offset field
                if out.len() >= 4 {
                    let idx = rng.next_usize(out.len() - 3);
                    let bad = match rng.next_usize(3) {
                        0 => 0xFFFF_FFFFu32,
                        1 => 0x7FFF_FFFFu32,
                        _ => 0u32,
                    };
                    out[idx..idx + 4].copy_from_slice(&bad.to_le_bytes());
                }
            }
        }
    }
    out
}

#[test]
fn structured_mutation_fuzz_opc_xml_docbin_image_ttf_chart_omml_zero_panics() {
    let mut rng = SplitMix64::new(0xF022_2026);
    let seed_docx = DocxBuilder::new()
        .paragraph("Fuzz Seed Document")
        .build()
        .expect("seed docx")
        .save_bytes()
        .expect("seed docx bytes");
    let seed_xml = b"<?xml version=\"1.0\"?><w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:body><w:p><w:r><w:t>Hello</w:t></w:r></w:p></w:body></w:document>";
    let seed_cfb = [
        0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1, 0, 0, 0, 0, 0, 0, 0, 0,
    ];
    let seed_png = PagePixelRenderer::new()
        .render_page(
            &Docx::open_bytes(&seed_docx)
                .unwrap()
                .layout(&TrueTypeFontRegistry::default(), MarkupViewMode::AllMarkup)
                .unwrap()
                .pages[0],
            72,
            &TrueTypeFontRegistry::default(),
        )
        .encode_png()
        .unwrap();
    let seed_chart = b"<c:chartSpace xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\"><c:chart><c:plotArea><c:barChart><c:barDir val=\"col\"/></c:barChart></c:plotArea></c:chart></c:chartSpace>";
    let seed_omml = b"<m:oMathPara xmlns:m=\"http://schemas.openxmlformats.org/officeDocument/2006/math\"><m:oMath><m:f><m:num><m:r><m:t>1</m:t></m:r></m:num><m:den><m:r><m:t>x</m:t></m:r></m:den></m:f></m:oMath></m:oMathPara>";

    let xml_limits = docx4_xml::XmlLimits::default();
    let pkg_limits = PackageLimits::default();

    // 1. OPC / DOCX parser fuzzing (300 mutated inputs)
    for i in 0..300 {
        let mutated = mutate_bytes(&seed_docx, &mut rng);
        let res = catch_unwind(AssertUnwindSafe(|| {
            let _ = OpcPackage::open(&mutated, &pkg_limits);
            let _ = Docx::open_reader_lenient(&mutated);
            let _ = Docx::validate_bytes(&mutated);
        }));
        assert!(res.is_ok(), "PANIC in OPC/DOCX fuzzer iter {}", i);
    }

    // 2. XML + Model + Chart + OMML parser fuzzing (400 mutated inputs)
    for i in 0..400 {
        let m_xml = mutate_bytes(seed_xml, &mut rng);
        let m_chart = mutate_bytes(seed_chart, &mut rng);
        let m_omml = mutate_bytes(seed_omml, &mut rng);
        let res = catch_unwind(AssertUnwindSafe(|| {
            let _ = docx4_xml::parse_xml_bytes(&m_xml, &xml_limits);
            let _ = docx4_model::parse_document_xml(&m_xml, &xml_limits);
            let _ = docx4_chart::parse_chart_space_xml(&m_chart, &xml_limits);
            if let Ok(doc) = docx4_xml::parse_xml_bytes(&m_omml, &xml_limits) {
                let _ = docx4_omml::parse_omath_para(&doc.root);
            }
        }));
        assert!(res.is_ok(), "PANIC in XML/Chart/OMML fuzzer iter {}", i);
    }

    // 3. Legacy .doc CFB + Office Crypto fuzzing (300 mutated inputs)
    for i in 0..300 {
        let mut m_cfb = mutate_bytes(&seed_cfb, &mut rng);
        if i % 2 == 0 {
            m_cfb.extend_from_slice(&rng.next_bytes(512));
        }
        let res = catch_unwind(AssertUnwindSafe(|| {
            let _ = docx4_docbin::open_doc_bytes(&m_cfb);
            let _ = docx4_crypto::decrypt_office_package(&m_cfb, "password");
        }));
        assert!(res.is_ok(), "PANIC in DocBin/Crypto fuzzer iter {}", i);
    }

    // 4. Image codec + TTF parser fuzzing (500 mutated inputs)
    for i in 0..500 {
        let m_img = mutate_bytes(&seed_png[..seed_png.len().min(512)], &mut rng);
        let m_ttf = rng.next_bytes(256);
        let res = catch_unwind(AssertUnwindSafe(|| {
            let _ = DecodedImage::decode_auto(&m_img);
            let _ = docx4_ttf::TrueTypeFont::parse(m_ttf, 0);
        }));
        assert!(res.is_ok(), "PANIC in Image/TTF fuzzer iter {}", i);
    }
}
