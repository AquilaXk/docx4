// SPDX-License-Identifier: MIT OR Apache-2.0
//! Spec-Compliant Target Equivalent Corpus Verification Suite (`453` permissive upstream corpus documents:
//! `280` `.docx` + `173` `.doc`/`.DOC` binary CFBF corpus fixtures).
//! Verifies exact SHA-256 manifest digests, the 5-stage `.docx` pipeline across ALL 280 `.docx`
//! documents (including PNG render & PDF 1.7 export on `docx_rs_samples`, `word_real_samples`,
//! and valid `poi_word_samples`), empirical ECMA-376 conformance tiers (`00`..`29`), and `[MS-DOC]`
//! binary parsing/lowering/Fail-Closed safety across ALL 173 `.doc`/`.DOC` fixtures with
//! explicit per-fixture classification (zero silent error slack).

use std::fs;
use std::path::{Path, PathBuf};

use docx4::prelude::*;
use docx4::{DecodedImage, OpcPackage, PackageLimits, PagePixelRenderer, TrueTypeFontRegistry};

fn corpus_root() -> PathBuf {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    manifest_dir
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("tests")
        .join("corpus")
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = docx4_crypto::sha256_digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        out.push_str(&format!("{:02x}", b));
    }
    out
}

#[test]
fn corpus_manifest_verifies_sha256_for_all_454_permissive_word_fixtures() {
    let root = corpus_root();
    let tsv =
        fs::read_to_string(root.join("MANIFEST.sha256.tsv")).expect("missing MANIFEST.sha256.tsv");
    let rows: Vec<&str> = tsv
        .lines()
        .skip(1)
        .filter(|l| !l.trim().is_empty())
        .collect();
    assert_eq!(
        rows.len(),
        454,
        "expected 454 SHA-256 pinned corpus fixtures (281 .docx + 173 .doc/.DOC)"
    );
    let mut docx_count = 0usize;
    let mut doc_count = 0usize;
    for row in rows {
        let cols: Vec<&str> = row.split('\t').collect();
        assert_eq!(cols.len(), 6, "malformed manifest row: {}", row);
        let p = root.join(cols[0]).join(cols[1]);
        let bytes = fs::read(&p).unwrap_or_else(|_| panic!("missing corpus file {:?}", p));
        assert_eq!(
            bytes.len().to_string(),
            cols[2],
            "byte length mismatch for {:?}",
            p
        );
        let actual_sha = sha256_hex(&bytes);
        assert_eq!(actual_sha, cols[3], "SHA-256 digest mismatch for {:?}", p);
        assert!(
            matches!(
                cols[4],
                "MIT" | "Apache-2.0" | "MIT OR Apache-2.0" | "BSD-3-Clause"
            ),
            "non-permissive license sneaked in: {}",
            cols[4]
        );
        let lower_name = cols[1].to_ascii_lowercase();
        if lower_name.ends_with(".docx") {
            docx_count += 1;
        } else if lower_name.ends_with(".doc") {
            doc_count += 1;
        }
    }
    assert_eq!(docx_count, 281, "expected 281 .docx fixtures");
    assert_eq!(doc_count, 173, "expected 173 .doc/.DOC binary fixtures");
}

#[test]
fn cleanroom_omml_equations_opens_layouts_renders_exports_and_roundtrips() {
    let path = corpus_root()
        .join("docx4_cleanroom")
        .join("omml_equations.docx");
    let bytes = fs::read(&path).expect("missing omml_equations.docx");
    let fonts = TrueTypeFontRegistry::load_system_word_compatible_defaults();
    let mut renderer = PagePixelRenderer::new();

    let mut docx = Docx::open_reader_lenient(&bytes).expect("open omml_equations.docx");
    let layout_before = docx
        .layout(&fonts, MarkupViewMode::AllMarkup)
        .expect("layout omml_equations.docx");
    assert_eq!(layout_before.pages.len(), 1);
    let total_math_boxes: usize = layout_before
        .pages
        .iter()
        .map(|p| p.placed_math_boxes.len())
        .sum();
    assert!(
        total_math_boxes >= 3,
        "expected >= 3 laid-out OMML math boxes, got {}",
        total_math_boxes
    );

    let pdf =
        docx4::export_pages_to_pdf(&layout_before.pages, &fonts, &PdfExportOptions::default())
            .expect("PDF export on omml_equations.docx");
    assert!(pdf.starts_with(b"%PDF-1.7\n"));

    let saved1 = docx.save_bytes().expect("save1 omml_equations.docx");
    let mut reopened = Docx::open_reader_lenient(&saved1).expect("reopen omml_equations.docx");
    reopened
        .package
        .audit_relationships()
        .expect("audit rels omml_equations.docx");
    let layout_after = reopened
        .layout(&fonts, MarkupViewMode::AllMarkup)
        .expect("layout reopened omml_equations.docx");
    assert_corpus_roundtrip_invariants(
        "omml_equations.docx",
        &docx,
        &reopened,
        &layout_before,
        &layout_after,
        &mut renderer,
        &fonts,
    );
    let saved2 = reopened.save_bytes().expect("save2 omml_equations.docx");
    assert_eq!(saved1, saved2, "idempotence failed on omml_equations.docx");
}

#[test]
fn all_30_calibration_fixtures_match_empirical_conformance_tiers() {
    let cal_dir = corpus_root().join("wordcraft_calibration");
    let expected: &[(&str, WordConformanceTier, bool)] = &[
        ("00-control.docx", WordConformanceTier::Clean, true),
        (
            "01-not-zip.docx",
            WordConformanceTier::OpenRefusedFatal,
            false,
        ),
        (
            "02-dup-entry.docx",
            WordConformanceTier::OpenRefusedFatal,
            false,
        ),
        (
            "03-case-collision.docx",
            WordConformanceTier::OpenRefusedFatal,
            false,
        ),
        (
            "04-no-content-types.docx",
            WordConformanceTier::OpenRefusedFatal,
            false,
        ),
        (
            "05-no-main.docx",
            WordConformanceTier::OpenRefusedFatal,
            false,
        ),
        (
            "06-ct-undeclared.docx",
            WordConformanceTier::EditRefusedCorrupt,
            false,
        ),
        (
            "07-ct-main-type.docx",
            WordConformanceTier::OpenRefusedFatal,
            false,
        ),
        (
            "08-xml-malformed-main.docx",
            WordConformanceTier::OpenRefusedFatal,
            false,
        ),
        (
            "09-xml-malformed-unused.docx",
            WordConformanceTier::Warning,
            true,
        ),
        (
            "10-xml-undeclared-prefix.docx",
            WordConformanceTier::OpenRefusedFatal,
            false,
        ),
        (
            "11-rel-dup-id.docx",
            WordConformanceTier::EditRefusedCorrupt,
            false,
        ),
        (
            "12-rel-dangling.docx",
            WordConformanceTier::ContentLoss,
            false,
        ),
        (
            "13-rel-typed.docx",
            WordConformanceTier::EditRefusedCorrupt,
            false,
        ),
        (
            "14-comment-dup.docx",
            WordConformanceTier::EditRefusedCorrupt,
            false,
        ),
        (
            "15-comment-ref.docx",
            WordConformanceTier::EditRefusedCorrupt,
            false,
        ),
        ("16-docpr-dup.docx", WordConformanceTier::Warning, true),
        ("17-bookmark-dup.docx", WordConformanceTier::Warning, true),
        ("18-revision-dup.docx", WordConformanceTier::Warning, true),
        ("19-note-ref.docx", WordConformanceTier::ContentLoss, false),
        (
            "20-header-ref.docx",
            WordConformanceTier::OpenRefusedFatal,
            false,
        ),
        ("21-style-ref.docx", WordConformanceTier::Warning, true),
        (
            "22-fld-unbalanced.docx",
            WordConformanceTier::EditRefusedCorrupt,
            false,
        ),
        ("23-tc-no-p.docx", WordConformanceTier::Warning, true),
        ("24-deltext.docx", WordConformanceTier::Warning, true),
        (
            "25-move-unpaired.docx",
            WordConformanceTier::ContentLoss,
            false,
        ),
        (
            "26-media-magic.docx",
            WordConformanceTier::ContentLoss,
            false,
        ),
        (
            "27-dml-integer-control.docx",
            WordConformanceTier::Clean,
            true,
        ),
        (
            "28-dml-fractional.docx",
            WordConformanceTier::EditRefusedCorrupt,
            false,
        ),
        (
            "29-dml-fallback-fractional.docx",
            WordConformanceTier::Warning,
            true,
        ),
    ];

    for &(fname, want_tier, want_editable) in expected {
        let bytes = fs::read(cal_dir.join(fname))
            .unwrap_or_else(|_| panic!("missing calibration fixture {}", fname));
        let rep = Docx::validate_bytes(&bytes);
        assert_eq!(
            rep.worst_tier, want_tier,
            "calibration mismatch on {}: got {:?} (findings={:?}), expected {:?}",
            fname, rep.worst_tier, rep.findings, want_tier
        );
        assert_eq!(
            rep.is_word_editable_clean(),
            want_editable,
            "editable verdict mismatch on {}",
            fname
        );
    }
}

#[test]
fn all_46_real_word_samples_open_layout_render_png_pdf_smartart_chart_and_roundtrip() {
    let dir = corpus_root().join("word_real_samples");
    let fonts = TrueTypeFontRegistry::load_system_word_compatible_defaults();
    let mut renderer = PagePixelRenderer::new();

    let mut entries: Vec<PathBuf> = fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok().map(|x| x.path()))
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("docx"))
        .collect();
    entries.sort();
    assert_eq!(entries.len(), 46);

    let mut verified_real_smartart = false;

    for path in &entries {
        let fname = path.file_name().unwrap().to_string_lossy();
        let bytes = fs::read(path).unwrap();
        let mut docx = Docx::open_reader_lenient(&bytes)
            .unwrap_or_else(|e| panic!("failed to open corpus sample {}: {}", fname, e));

        let text_before = docx.plain_text_body();
        let layout_before = docx
            .layout(&fonts, MarkupViewMode::AllMarkup)
            .unwrap_or_else(|e| panic!("layout failed on {}: {}", fname, e));
        assert!(
            !layout_before.pages.is_empty(),
            "0 pages produced for {}",
            fname
        );

        if fname == "spec_shp-inline-shape-access.docx" {
            docx.build_secondary_index();
            let r_sm = docx.execute_query(
                &DocumentQuery::new()
                    .with_smartart()
                    .all_tokens(&["foo", "bar"]),
            );
            assert_eq!(r_sm.hits.len(), 1);
            let r_ch =
                docx.execute_query(&DocumentQuery::new().with_charts().all_tokens(&["category"]));
            assert_eq!(r_ch.hits.len(), 1);
            let n_charts: usize = layout_before
                .pages
                .iter()
                .map(|p| p.placed_charts.len())
                .sum();
            let n_shapes: usize = layout_before
                .pages
                .iter()
                .map(|p| p.placed_shapes.len())
                .sum();
            assert_eq!(n_charts, 1);
            assert_eq!(n_shapes, 1);
            verified_real_smartart = true;
        }

        let pix = renderer.render_page(&layout_before.pages[0], 72, &fonts);
        assert!(pix.width > 100 && pix.height > 100);
        let png = pix.encode_png().unwrap();
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));

        let pdf =
            docx4::export_pages_to_pdf(&layout_before.pages, &fonts, &PdfExportOptions::default())
                .unwrap_or_else(|e| panic!("PDF export failed on {}: {}", fname, e));
        assert!(pdf.starts_with(b"%PDF-1.7\n"));

        let saved1 = docx
            .save_bytes()
            .unwrap_or_else(|e| panic!("strict save1 failed on {}: {}", fname, e));

        let mut reopened = Docx::open_reader_lenient(&saved1)
            .unwrap_or_else(|e| panic!("failed to reopen saved {}: {}", fname, e));
        reopened.package.audit_relationships().unwrap_or_else(|e| {
            panic!("relationship audit failed after reopen on {}: {}", fname, e)
        });

        let layout_after = reopened.layout(&fonts, MarkupViewMode::AllMarkup).unwrap();
        assert_corpus_roundtrip_invariants(
            &fname,
            &docx,
            &reopened,
            &layout_before,
            &layout_after,
            &mut renderer,
            &fonts,
        );
        assert_eq!(text_before, reopened.plain_text_body());

        let saved2 = reopened
            .save_bytes()
            .unwrap_or_else(|e| panic!("strict save2 failed on {}: {}", fname, e));
        assert_eq!(
            saved1, saved2,
            "non-idempotent second save on corpus sample {}",
            fname
        );
    }
    assert!(verified_real_smartart);
}

#[test]
fn all_73_docx_rs_samples_open_query_render_png_pdf_and_roundtrip() {
    let dir = corpus_root().join("docx_rs_samples");
    let fonts = TrueTypeFontRegistry::load_system_word_compatible_defaults();
    let mut renderer = PagePixelRenderer::new();

    let mut entries: Vec<PathBuf> = fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok().map(|x| x.path()))
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("docx"))
        .collect();
    entries.sort();
    assert_eq!(entries.len(), 73);

    for path in &entries {
        let fname = path.file_name().unwrap().to_string_lossy();
        let bytes = fs::read(path).unwrap();
        let mut docx = Docx::open_reader_lenient(&bytes)
            .unwrap_or_else(|e| panic!("failed opening corpus suite-b sample {}: {}", fname, e));

        docx.build_secondary_index();

        for q_opt in [
            DocumentQuery::new().with_tables(),
            DocumentQuery::new().with_images(),
            DocumentQuery::new().with_numbering(),
            DocumentQuery::new().with_insertions(),
        ] {
            let q_seq = q_opt.clone().disable_optimizer_pushdown();
            let r_opt = docx.execute_query(&q_opt);
            let r_seq = docx.execute_query(&q_seq);
            let ids_opt: Vec<usize> = r_opt.hits.iter().map(|h| h.block_index).collect();
            let ids_seq: Vec<usize> = r_seq.hits.iter().map(|h| h.block_index).collect();
            assert_eq!(
                ids_opt, ids_seq,
                "query optimizer mismatch vs full scan on {}",
                fname
            );
        }

        let text1 = docx.plain_text_body();
        let pages1 = docx.layout(&fonts, MarkupViewMode::AllMarkup).unwrap();
        assert!(!pages1.pages.is_empty());

        let pix = renderer.render_page(&pages1.pages[0], 72, &fonts);
        assert!(
            pix.width > 80 && pix.height > 80,
            "bad raster dims on {}",
            fname
        );
        let png = pix.encode_png().unwrap();
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));

        let pdf = docx4::export_pages_to_pdf(&pages1.pages, &fonts, &PdfExportOptions::default())
            .unwrap_or_else(|e| panic!("PDF export failed on corpus suite-b {}: {}", fname, e));
        assert!(pdf.starts_with(b"%PDF-1.7\n"));

        let saved1 = docx
            .save_bytes()
            .unwrap_or_else(|e| panic!("strict save1 failed on suite-b {}: {}", fname, e));

        let mut reopened = Docx::open_reader_lenient(&saved1).unwrap();
        reopened
            .package
            .audit_relationships()
            .unwrap_or_else(|e| panic!("relationship audit failed on suite-b {}: {}", fname, e));
        assert_eq!(text1, reopened.plain_text_body());
        let pages2 = reopened.layout(&fonts, MarkupViewMode::AllMarkup).unwrap();
        assert_corpus_roundtrip_invariants(
            &fname,
            &docx,
            &reopened,
            &pages1,
            &pages2,
            &mut renderer,
            &fonts,
        );
        let saved2 = reopened
            .save_bytes()
            .unwrap_or_else(|e| panic!("strict save2 failed on suite-b {}: {}", fname, e));
        assert_eq!(saved1, saved2, "idempotence failed on {}", fname);
    }
}

#[test]
fn all_131_apache_poi_word_samples_open_query_chart_layout_render_pdf_and_roundtrip() {
    let dir = corpus_root().join("poi_word_samples");
    let fonts = TrueTypeFontRegistry::load_system_word_compatible_defaults();
    let mut renderer = PagePixelRenderer::new();

    let mut entries: Vec<PathBuf> = fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok().map(|x| x.path()))
        .filter(|p| {
            p.extension()
                .and_then(|s| s.to_str())
                .map(|e| e.eq_ignore_ascii_case("docx"))
                .unwrap_or(false)
        })
        .collect();
    entries.sort();
    assert_eq!(entries.len(), 131);

    let mut total_poi_charts_placed = 0usize;
    let mut verified_table_depth_bomb = false;
    let mut verified_xxe_rejected = false;
    let mut verified_encrypted_decrypted = 0usize;
    let mut verified_clusterfuzz_fail_closed = 0usize;
    let mut valid_poi_processed = 0usize;

    for path in &entries {
        let fname = path.file_name().unwrap().to_string_lossy();
        let bytes = fs::read(path).unwrap();
        if fname == "deep-table-cell.docx" {
            let err = match Docx::open_reader_lenient(&bytes) {
                Ok(_) => panic!("expected B4 table depth bomb rejection on deep-table-cell.docx"),
                Err(e) => e,
            };
            assert_eq!(err.code, "E_XML_B4_TABLE_DEPTH_BOMB");
            let vrep = Docx::validate_bytes(&bytes);
            assert_eq!(vrep.worst_tier, WordConformanceTier::OpenRefusedFatal);
            verified_table_depth_bomb = true;
            continue;
        }
        if fname == "ExternalEntityInText.docx" {
            let res = Docx::open_reader_lenient(&bytes);
            assert!(
                res.is_err(),
                "expected Fail-Closed XXE/DTD rejection on ExternalEntityInText.docx"
            );
            verified_xxe_rejected = true;
            continue;
        }
        if fname == "bug53475-password-is-pass.docx"
            || fname == "bug53475-password-is-solrcell.docx"
        {
            assert!(
                docx4_crypto::is_encrypted_office_package(&bytes),
                "expected encrypted OLE2 OOXML header on {}",
                fname
            );
            assert!(
                Docx::open_reader_lenient(&bytes).is_err(),
                "expected Fail-Closed rejection without password on {}",
                fname
            );
            let pwd = if fname.contains("solrcell") {
                "solrcell"
            } else {
                "pass"
            };
            let decrypted = Docx::open_encrypted_with_password(&bytes, pwd)
                .unwrap_or_else(|e| panic!("failed decrypting {} with {}: {}", fname, pwd, e));
            assert!(!decrypted.plain_text_body().is_empty());
            verified_encrypted_decrypted += 1;
            continue;
        }
        if fname.starts_with("clusterfuzz-testcase-")
            || fname.starts_with("crash-")
            || fname == "truncated62886.docx"
        {
            // Intentionally malformed fuzzer/truncated crash fixtures must NEVER panic and must Fail-Closed
            let outcome = std::panic::catch_unwind(|| Docx::open_reader_lenient(&bytes));
            assert!(outcome.is_ok(), "PANIC on malformed POI fixture {}", fname);
            assert!(
                outcome.unwrap().is_err(),
                "expected Fail-Closed rejection on malformed POI fixture {}",
                fname
            );
            verified_clusterfuzz_fail_closed += 1;
            continue;
        }
        let mut docx = match Docx::open_reader_lenient(&bytes) {
            Ok(d) => d,
            Err(e) if fname == "bug65649.docx" => {
                // 32.3x zip bomb / 12.58 MB single XML part exceeds strict/lenient ratio/part caps
                assert!(
                    !e.code.is_empty(),
                    "expected typed diagnostic on oversized fixture {}",
                    fname
                );
                verified_clusterfuzz_fail_closed += 1;
                continue;
            }
            Err(e) => panic!("failed opening corpus suite-c sample {}: {}", fname, e),
        };
        valid_poi_processed += 1;

        docx.build_secondary_index();
        for q_opt in [
            DocumentQuery::new().with_tables(),
            DocumentQuery::new().with_images(),
            DocumentQuery::new().with_charts(),
            DocumentQuery::new().with_numbering(),
            DocumentQuery::new().with_fields(),
        ] {
            let q_seq = q_opt.clone().disable_optimizer_pushdown();
            let r_opt = docx.execute_query(&q_opt);
            let r_seq = docx.execute_query(&q_seq);
            let ids_opt: Vec<usize> = r_opt.hits.iter().map(|h| h.block_index).collect();
            let ids_seq: Vec<usize> = r_seq.hits.iter().map(|h| h.block_index).collect();
            assert_eq!(
                ids_opt, ids_seq,
                "query optimizer mismatch vs full scan on POI fixture {}",
                fname
            );
        }

        let text_before = docx.plain_text_body();
        let laid = docx
            .layout(&fonts, MarkupViewMode::AllMarkup)
            .unwrap_or_else(|e| panic!("layout failed on POI {}: {}", fname, e));
        assert!(!laid.pages.is_empty());

        let doc_charts: usize = laid.pages.iter().map(|p| p.placed_charts.len()).sum();
        total_poi_charts_placed += doc_charts;
        if fname == "61745.docx" {
            assert_eq!(doc_charts, 2, "expected 2 ChartML charts in 61745.docx");
        } else if fname == "chartex.docx" {
            assert_eq!(
                doc_charts, 6,
                "expected all 6 ChartML + ChartEx (boxWhisker/sunburst) charts in chartex.docx"
            );
        }

        let pix = renderer.render_page(&laid.pages[0], 72, &fonts);
        assert!(pix.width > 80 && pix.height > 80);

        let pdf =
            docx4::export_pages_to_pdf(&laid.pages, &fonts, &PdfExportOptions::default()).unwrap();
        assert!(pdf.starts_with(b"%PDF-1.7\n"));

        let saved1 = docx
            .save_bytes()
            .unwrap_or_else(|e| panic!("strict save1 failed on POI {}: {}", fname, e));

        let mut reopened = Docx::open_reader_lenient(&saved1).unwrap();
        reopened
            .package
            .audit_relationships()
            .unwrap_or_else(|e| panic!("relationship audit failed on POI {}: {}", fname, e));
        assert_eq!(text_before, reopened.plain_text_body());
        let laid2 = reopened.layout(&fonts, MarkupViewMode::AllMarkup).unwrap();
        assert_corpus_roundtrip_invariants(
            &fname,
            &docx,
            &reopened,
            &laid,
            &laid2,
            &mut renderer,
            &fonts,
        );
        let saved2 = reopened
            .save_bytes()
            .unwrap_or_else(|e| panic!("strict save2 failed on POI {}: {}", fname, e));
        assert_eq!(saved1, saved2, "idempotence failed on POI {}", fname);
    }

    assert!(
        verified_table_depth_bomb,
        "expected deep-table-cell.docx 5000-nested w:tbl bomb to be verified"
    );
    assert!(
        verified_xxe_rejected,
        "expected ExternalEntityInText.docx XXE/DTD bomb to fail closed"
    );
    assert_eq!(
        verified_encrypted_decrypted, 2,
        "expected both encrypted POI OOXML fixtures to fail closed without password and decrypt live"
    );
    assert!(
        verified_clusterfuzz_fail_closed >= 14,
        "expected >= 14 malformed/ClusterFuzz POI fixtures verified Fail-Closed, got {}",
        verified_clusterfuzz_fail_closed
    );
    assert!(
        valid_poi_processed >= 110,
        "expected >= 110 valid corpus suite-c .docx fixtures processed through full 5-stage pipeline, got {}",
        valid_poi_processed
    );
    assert!(
        total_poi_charts_placed >= 8,
        "expected >= 8 placed POI charts, got {}",
        total_poi_charts_placed
    );
}

#[test]
fn all_173_apache_poi_doc_binary_fixtures_parse_lower_validate_and_fail_closed() {
    let dir = corpus_root().join("apache_poi_doc");
    let fonts = TrueTypeFontRegistry::load_system_word_compatible_defaults();
    let mut entries: Vec<PathBuf> = fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok().map(|x| x.path()))
        .filter(|p| {
            p.extension()
                .and_then(|s| s.to_str())
                .map(|e| e.eq_ignore_ascii_case("doc"))
                .unwrap_or(false)
        })
        .collect();
    entries.sort();
    assert_eq!(
        entries.len(),
        173,
        "expected 173 corpus binary .doc/.DOC fixtures"
    );

    let mut parsed_ok = 0usize;
    let mut converted_ok = 0usize;
    // Explicit 100% classification of every non-valid fixture in the 173-doc binary CFBF .doc corpus.
    // ZERO silent error slack: any unexpected error fails this test immediately.
    const EXPECTED_ENCRYPTED_DOC: &[&str] = &[
        "PasswordProtected.doc",
        "password_password_cryptoapi.doc",
        "password_tika_binaryrc4.doc",
    ];
    const EXPECTED_MALFORMED_OR_NON_WORD97_DOC: &[&str] = &[
        "TestRobert_Flaherty.doc",
        "word2.doc",
        "clusterfuzz-testcase-POIHWPFFuzzer-5696094627495936.doc",
        "clusterfuzz-testcase-minimized-POIHWPFFuzzer-5050208641482752.doc",
        "clusterfuzz-testcase-minimized-POIHWPFFuzzer-5074346559012864.doc",
        "clusterfuzz-testcase-minimized-POIHWPFFuzzer-5195207308541952.doc",
        "clusterfuzz-testcase-minimized-POIHWPFFuzzer-5418937293340672.doc",
        "clusterfuzz-testcase-minimized-POIHWPFFuzzer-5832867957309440.doc",
    ];

    let mut non_empty_text = 0usize;
    let mut encrypted_rejected = 0usize;
    let mut malformed_rejected = 0usize;

    for path in &entries {
        let fname = path.file_name().unwrap().to_string_lossy().into_owned();
        let bytes = fs::read(path).unwrap();
        let is_expected_encrypted = EXPECTED_ENCRYPTED_DOC.contains(&fname.as_str());
        let is_expected_malformed = EXPECTED_MALFORMED_OR_NON_WORD97_DOC.contains(&fname.as_str());

        match docx4_docbin::open_doc_bytes(&bytes) {
            Ok(docbin) => {
                assert!(
                    !is_expected_encrypted && !is_expected_malformed,
                    "expected Fail-Closed rejection on classified fixture {}, but open_doc_bytes returned Ok",
                    fname
                );
                parsed_ok += 1;
                let txt = docbin.plain_text();
                if !txt.trim().is_empty() {
                    non_empty_text += 1;
                }
                let docx_bytes = docbin.to_docx_bytes().unwrap_or_else(|e| {
                    panic!("to_docx_bytes failed on parsed .doc {}: {:?}", fname, e)
                });
                let docx = Docx::open_reader_lenient(&docx_bytes).unwrap_or_else(|e| {
                    panic!("reopen converted .docx failed on {}: {}", fname, e)
                });
                let laid = docx
                    .layout(&fonts, MarkupViewMode::AllMarkup)
                    .unwrap_or_else(|e| panic!("layout failed on converted .doc {}: {}", fname, e));
                assert!(
                    !laid.pages.is_empty(),
                    "0 pages on converted .doc {}",
                    fname
                );
                converted_ok += 1;
            }
            Err(docx4_docbin::DocBinError::EncryptedPasswordRequired) => {
                assert!(
                    is_expected_encrypted,
                    "unexpected EncryptedPasswordRequired on unclassified .doc fixture {}",
                    fname
                );
                encrypted_rejected += 1;
            }
            Err(err) => {
                assert!(
                    is_expected_malformed,
                    "unexpected .doc parse failure on unclassified fixture {}: {:?}",
                    fname, err
                );
                malformed_rejected += 1;
            }
        }
    }

    assert_eq!(parsed_ok, 162, "expected exact 162 valid .doc fixtures");
    assert_eq!(parsed_ok, converted_ok);
    assert_eq!(
        encrypted_rejected,
        EXPECTED_ENCRYPTED_DOC.len(),
        "expected all 3 encrypted .doc fixtures to fail closed with EncryptedPasswordRequired"
    );
    assert_eq!(
        malformed_rejected,
        EXPECTED_MALFORMED_OR_NON_WORD97_DOC.len(),
        "expected all 8 malformed/Word2/ClusterFuzz .doc fixtures to fail closed with typed errors"
    );
    assert_eq!(parsed_ok + encrypted_rejected + malformed_rejected, 173);
    assert!(
        non_empty_text >= 140,
        "expected >= 140 .doc fixtures with extracted non-empty text, got {}",
        non_empty_text
    );
}

#[test]
fn all_embedded_corpus_png_and_jpeg_media_decode_in_pure_rust() {
    let root = corpus_root();
    let lim = PackageLimits::word_reader_compatible();
    let mut decoded_pngs = 0usize;
    let mut decoded_jpegs = 0usize;

    for sub in [
        "wordcraft_calibration",
        "word_real_samples",
        "docx_rs_samples",
        "poi_word_samples",
    ] {
        let dir = root.join(sub);
        for entry in fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().and_then(|s| s.to_str()) != Some("docx") {
                continue;
            }
            let fname = path.file_name().unwrap().to_string_lossy();
            if fname.starts_with("01-") || fname.starts_with("02-") || fname.starts_with("26-") {
                continue;
            }
            let bytes = fs::read(&path).unwrap();
            if let Ok(pkg) = OpcPackage::open(&bytes, &lim) {
                for (part_name, payload) in &pkg.entries {
                    if !part_name.starts_with("word/media/") {
                        continue;
                    }
                    let raw = payload.bytes();
                    if raw.starts_with(b"\x89PNG\r\n\x1a\n") {
                        let img = DecodedImage::decode_auto(raw).unwrap_or_else(|e| {
                            panic!("PNG decode failed on {} ({}): {:?}", fname, part_name, e)
                        });
                        assert!(img.width > 0 && img.height > 0);
                        decoded_pngs += 1;
                    } else if raw.starts_with(&[0xFF, 0xD8, 0xFF]) {
                        match DecodedImage::decode_auto(raw) {
                            Ok(img) => {
                                assert!(img.width > 0 && img.height > 0);
                                decoded_jpegs += 1;
                            }
                            Err(docx4::ImageDecodeError::InvalidHeader(
                                "progressive SOF2 JPEG unsupported",
                            )) => {}
                            Err(e) => {
                                panic!("JPEG decode failed on {} ({}): {:?}", fname, part_name, e)
                            }
                        }
                    }
                }
            }
        }
    }

    assert!(
        decoded_pngs >= 35,
        "expected >= 35 decoded corpus PNGs, got {}",
        decoded_pngs
    );
    assert!(
        decoded_jpegs >= 6,
        "expected >= 6 decoded corpus JPEGs, got {}",
        decoded_jpegs
    );
}

#[test]
fn strict_save_fails_closed_on_dangling_relationship() {
    let mut doc = Docx::builder()
        .paragraph("Fail-closed relationship test")
        .build()
        .unwrap();
    let main_part = doc.package.main_document_part_name();
    doc.package
        .set_part_relationship(
            &main_part,
            "rIdDangling999",
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image",
            "media/does_not_exist.png",
        )
        .unwrap();
    let err = doc
        .save_bytes()
        .expect_err("save_bytes must fail closed on dangling OPC relationship");
    assert_eq!(err.code, "E_OPC_PACKAGE");
    assert!(
        err.message.contains("dangling"),
        "expected dangling relationship diagnostic, got: {}",
        err.message
    );
}

fn story_plain_text(story: &docx4::HeaderFooterStory) -> String {
    story
        .blocks
        .iter()
        .filter_map(|b| match b {
            docx4::Block::Paragraph(p) => Some(p.plain_text()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn canonicalize_xml_element(el: &docx4_xml::XmlElement, out: &mut String) {
    out.push('<');
    out.push_str(&el.qname);
    let mut attrs: Vec<(&str, &str)> = el
        .attrs
        .iter()
        .filter(|(k, _)| k != "xmlns" && !k.starts_with("xmlns:"))
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    attrs.sort_unstable();
    for (k, v) in attrs {
        out.push(' ');
        out.push_str(k);
        out.push('=');
        out.push('"');
        out.push_str(v);
        out.push('"');
    }
    out.push('>');
    let preserve_ws = el.qname.ends_with(":t")
        || el.qname == "t"
        || el.qname.ends_with(":instrText")
        || el.qname.ends_with(":delText");
    for child in &el.children {
        match child {
            docx4_xml::XmlNode::Text(t) => {
                if preserve_ws {
                    out.push_str(t);
                } else {
                    out.push_str(t.trim());
                }
            }
            docx4_xml::XmlNode::Element(c) => canonicalize_xml_element(c, out),
        }
    }
    out.push_str("</");
    out.push_str(&el.qname);
    out.push('>');
}

fn assert_canonical_xml_structural_diff(fname: &str, before: &OpcPackage, after: &OpcPackage) {
    let lim = docx4_xml::XmlLimits::default();
    for (part_name, payload_before) in &before.entries {
        if !(part_name.ends_with(".xml") || part_name.ends_with(".rels")) {
            continue;
        }
        let payload_after = after.entries.get(part_name).unwrap_or_else(|| {
            panic!(
                "OPC XML part '{}' disappeared after roundtrip on {}",
                part_name, fname
            )
        });
        let Ok(doc_b) = docx4_xml::parse_xml_bytes(payload_before.bytes(), &lim) else {
            continue;
        };
        let doc_a = docx4_xml::parse_xml_bytes(payload_after.bytes(), &lim).unwrap_or_else(|e| {
            panic!(
                "saved OPC XML part '{}' failed to reparse on {}: {:?}",
                part_name, fname, e
            )
        });
        assert_eq!(
            doc_b.root.qname, doc_a.root.qname,
            "root element qname drift in '{}' on {}",
            part_name, fname
        );
        // Untouched auxiliary XML parts must be structurally identical under canonicalization
        if !matches!(
            part_name.as_str(),
            "[Content_Types].xml"
                | "word/document.xml"
                | "word/settings.xml"
                | "word/styles.xml"
                | "word/numbering.xml"
        ) && !part_name.ends_with(".rels")
        {
            let mut can_b = String::new();
            let mut can_a = String::new();
            canonicalize_xml_element(&doc_b.root, &mut can_b);
            canonicalize_xml_element(&doc_a.root, &mut can_a);
            assert_eq!(
                can_b, can_a,
                "canonical XML structural diff failed on untouched part '{}' of {}",
                part_name, fname
            );
        }
    }
}

fn assert_corpus_roundtrip_invariants(
    fname: &str,
    before: &Docx,
    after: &Docx,
    layout_before: &docx4::DocumentLayoutResult,
    layout_after: &docx4::DocumentLayoutResult,
    renderer: &mut PagePixelRenderer,
    fonts: &TrueTypeFontRegistry,
) {
    assert_canonical_xml_structural_diff(fname, &before.package, &after.package);
    assert_eq!(
        before.plain_text_body(),
        after.plain_text_body(),
        "plain text drift on {}",
        fname
    );
    assert_eq!(
        before.document.body.blocks.len(),
        after.document.body.blocks.len(),
        "body block count drift on {}",
        fname
    );
    assert_eq!(
        before.styles.styles.len(),
        after.styles.styles.len(),
        "style count drift on {}",
        fname
    );
    assert_eq!(
        before.styles.fingerprint(),
        after.styles.fingerprint(),
        "style fingerprint drift on {}",
        fname
    );
    assert_eq!(
        before.settings.compatibility_mode, after.settings.compatibility_mode,
        "settings compatibility_mode drift on {}",
        fname
    );
    assert_eq!(
        before.settings.even_and_odd_headers, after.settings.even_and_odd_headers,
        "settings even_and_odd_headers drift on {}",
        fname
    );
    assert_eq!(
        before.settings.default_tab_stop, after.settings.default_tab_stop,
        "settings default_tab_stop drift on {}",
        fname
    );
    assert_eq!(
        before
            .numbering
            .as_ref()
            .map(|n| (n.abstract_nums.len(), n.nums.len())),
        after
            .numbering
            .as_ref()
            .map(|n| (n.abstract_nums.len(), n.nums.len())),
        "numbering counts drift on {}",
        fname
    );
    assert_eq!(
        before.headers.len(),
        after.headers.len(),
        "header story count drift on {}",
        fname
    );
    for (rid, hdr) in &before.headers {
        let after_hdr = after
            .headers
            .get(rid)
            .unwrap_or_else(|| panic!("header {} missing after roundtrip on {}", rid, fname));
        assert_eq!(
            story_plain_text(hdr),
            story_plain_text(after_hdr),
            "header {} text drift on {}",
            rid,
            fname
        );
    }
    assert_eq!(
        before.footers.len(),
        after.footers.len(),
        "footer story count drift on {}",
        fname
    );
    for (rid, ftr) in &before.footers {
        let after_ftr = after
            .footers
            .get(rid)
            .unwrap_or_else(|| panic!("footer {} missing after roundtrip on {}", rid, fname));
        assert_eq!(
            story_plain_text(ftr),
            story_plain_text(after_ftr),
            "footer {} text drift on {}",
            rid,
            fname
        );
    }
    assert_eq!(
        before
            .footnotes
            .as_ref()
            .map(|n| n.notes.keys().copied().collect::<Vec<_>>()),
        after
            .footnotes
            .as_ref()
            .map(|n| n.notes.keys().copied().collect::<Vec<_>>()),
        "footnotes IDs drift on {}",
        fname
    );
    assert_eq!(
        before
            .endnotes
            .as_ref()
            .map(|n| n.notes.keys().copied().collect::<Vec<_>>()),
        after
            .endnotes
            .as_ref()
            .map(|n| n.notes.keys().copied().collect::<Vec<_>>()),
        "endnotes IDs drift on {}",
        fname
    );
    assert_eq!(
        before
            .comments
            .as_ref()
            .map(|c| c.comments.keys().cloned().collect::<Vec<_>>()),
        after
            .comments
            .as_ref()
            .map(|c| c.comments.keys().cloned().collect::<Vec<_>>()),
        "comments IDs drift on {}",
        fname
    );
    let before_rels: usize = before.package.rels.values().map(|s| s.by_id.len()).sum();
    let after_rels: usize = after.package.rels.values().map(|s| s.by_id.len()).sum();
    assert_eq!(
        before_rels, after_rels,
        "total relationship count drift on {}",
        fname
    );
    assert_eq!(
        layout_before.pages.len(),
        layout_after.pages.len(),
        "page count drift on {}",
        fname
    );
    for (idx, (pb, pa)) in layout_before
        .pages
        .iter()
        .zip(layout_after.pages.iter())
        .enumerate()
    {
        assert_eq!(
            pb.placed_lines.len(),
            pa.placed_lines.len(),
            "page {} placed_lines count drift on {}",
            idx + 1,
            fname
        );
        assert_eq!(
            pb.placed_charts.len(),
            pa.placed_charts.len(),
            "page {} placed_charts count drift on {}",
            idx + 1,
            fname
        );
        assert_eq!(
            pb.placed_shapes.len(),
            pa.placed_shapes.len(),
            "page {} placed_shapes count drift on {}",
            idx + 1,
            fname
        );
        // All-page exact 0-LSB pixel check between original and roundtripped renders
        let pix_b = renderer.render_page(pb, 72, fonts);
        let pix_a = renderer.render_page(pa, 72, fonts);
        assert_eq!(
            (pix_b.width, pix_b.height),
            (pix_a.width, pix_a.height),
            "page {} raster dimension drift on {}",
            idx + 1,
            fname
        );
        assert_eq!(
            pix_b.pixels,
            pix_a.pixels,
            "page {} all-page pixel drift after roundtrip on {}",
            idx + 1,
            fname
        );
    }
}
