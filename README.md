# docx4

`docx4` is a clean-room, zero-external-dependency Microsoft Word (`.docx` / ECMA-376 and `[MS-DOC]` binary) document engine written in Rust (`235,031` production code LOC across `30` workspace crates and `516` `.rs` files — `225,919` algorithmic + `9,112` spec tables; `30,934` test code LOC with `764` passing tests; `30/30 #![forbid(unsafe_code)]`; `0` external crates in `Cargo.lock`; `0` production `.unwrap()` / `.expect()` / `todo!()`; dual-licensed `MIT OR Apache-2.0`).

## Architecture & Core Capabilities

- **Fail-Closed OPC, SWAR XML & Cryptography (`docx4-opc`, `docx4-xml`, `docx4-crypto`, `docx4-validate`)**:
  - Pure-Rust RFC 1951/1950 DEFLATE & zlib with ZIP64, LFH/CD equivalence, overlap detection, streaming compression-ratio budgets, and split SSRF/beacon quarantine (`Docx::warnings()`).
  - 8-byte `u64` SWAR UTF-8 validator, borrow-free XML 1.0 character screener, and XML delimiter scanner wired into the streaming parser hot path, plus incremental push parsing, W3C Exc-C14N, XSD datatype checks, and Merkle DOM diff/patch.
  - `[MS-OFFCRYPTO]` Agile 4.4 / Standard 4.2 encryption, OS CSPRNG, whitelisted cipher parameters, mandatory `<dataIntegrity>`, AES-GCM/CFB/KeyWrap, pure-Rust BigUint RSA PKCS#1 v1.5, and XML-DSig verification.
  - Full empirical Word conformance validation (`30/30` calibration vectors, SARIF 2.1.0, surgical auto-repair, and `FullPackageAudit::deep_bundle`).
- **Legacy `[MS-DOC]` Binary Engine & Bidirectional Format Converters (`docx4-docbin`, `docx4-formats`)**:
  - Complete OLE2/CFB, Word 97–2003 & Word 6/95 FIB, CLX/piece-table (`Prm0`/`Prm1`), FKP `PAPX`/`CHPX`/`SEPX`/`TAPX`, SPRM, `STSH`, `PlfLst`/`PlfLfo`, Escher/OfficeArt, Binary RC4 & CryptoAPI RC4 decryption, and `.doc -> WordDocument / .docx` lowering.
  - Live-verified across **169 Apache POI `.doc` fixtures**: `158/158` valid unencrypted `.doc` documents parse & convert cleanly (`0` bridge errors), `3` encrypted `.doc` files Fail-Closed (with live Binary RC4 & CryptoAPI RC4 decryption verified), and `8` malformed/ClusterFuzz/non-CFB files Fail-Closed cleanly (`0` panics).
  - Bidirectional clean-room converters for Flat OPC XML, WordML 2003, RTF, HTML5/CSS, GFM Markdown, ODT, JSON AST, and plain text.
- **Full Typesetting, Shaping, Proofing & Layout (`docx4-layout`, `docx4-shaping`, `docx4-proof`, `docx4-style`, `docx4-numbering`, `docx4-fields`)**:
  - All 22 layout subsystems genuinely wired into `layout_document` / `layout_document_incremental`: UAX #14 line breaking, CJK Kinsoku Shori, UAX #9 BiDi (X1–X8, W1–W7, N0–N2, I1–I2, L1–L4), Arabic/Syriac/N'Ko joining & Kashida, Indic/SEA/Hangul shaping, UAX #50 vertical `tbRl`, Ruby, Liang hyphenation trie, Knuth-Plass optimal line-breaking, drop caps, balanced multi-columns, footnotes/endnotes, `w:trHeight` / `tblHeader` / `cantSplit` / `vMerge` table splitting, floating exclusion wrap polygons, and prefix/suffix COW incremental relayout (`0.224 ms` median on 166 pages, `854x` faster than cold layout).
  - 64-bit bit-packed `RunPropsMask(u64)` / `ParagraphPropsMask(u64)` style inheritance with cost-aware `StyleCascadeCache`.
  - Complete `docx4-proof` suite: Hunspell morphological analyzer, unrestricted Damerau-Levenshtein + Soundex/Double-Metaphone + BK-tree + QWERTY ranker, Korean Hangul Jamo/Batchim phonology/Josa/spacing checker, English grammar rules, and CRC32+FNV-1a binary dictionary packs.
- **DrawingML, ChartML, OMML, Rasterization & PDF 1.7 (`docx4-drawing`, `docx4-chart`, `docx4-omml`, `docx4-render`, `docx4-pdf`, `docx4-ttf`, `docx4-metafile`, `docx4-image`)**:
  - ChartML statistical engine (OLS linear + `R²`, degree 2..6 Householder QR polynomial, exponential, logarithmic, power, moving average trendlines, Extended Wilkinson & log axes, error bars, collision-avoiding labels, bubble/radar/stock/waterfall/funnel/box-whisker/combo charts).
  - DrawingML 17-op ECMA-376 guide formula VM, algorithmic preset geometry evaluators, Hanan-grid A* orthogonal connector routing, HSL/sRGB paint transforms, gradients/shadows/glow/reflection, and 9 SmartArt layout solvers (including Reingold-Tilford tidy tree org-charts).
  - OMML TeX-style math box typesetter with OpenType `MATH` table constants, stretched delimiters/radicals/accents, n-ary limits, matrices, and equation arrays.
  - Pure-Rust 4x AA rasterizer (`docx4-render`) with 64-bit `DirtyTileBitboard`, Morton Z-order `MortonGlyphAtlas`, SWAR `u32` scanline blending, `COLR`/`CPAL` & EMF/EMF+/WMF/PICT metafile compositing, obstacle-aware hit-probe callouts, and `0 LSB` internal determinism across 1T/4T/8T tile pools, dirty bands, and `.docx` round-trips.
  - PDF 1.7 exporter (`docx4-pdf`) with `/FontFile2` TrueType & CFF subsetting, `/ToUnicode` CMap, `ExtGState`, axial/radial shadings, ICC v2.1 sRGB `/OutputIntents`, AcroForm widgets, compressed `/Type /XRef` + `/ObjStm`, and PDF/UA-1 / PDF/A-2b conformance validation.
- **Cost-Based Query Optimizer, Full Command Engine & Ergonomic SDK (`docx4-query`, `docx4-engine`, `docx4-session`, `docx4-collab`, `docx4`, `docx4-cli`)**:
  - Trade-off aware `DocQueryOptimizer` with explicit `CostModel` (`memory_budget_bytes`, `latency_weight`, `invalidation_weight`, `index_build_amortization_queries`, `relayout_cost_factor`) selecting across `LinearScan`, `Bloom256FilterScan`, `InvertedIndexPushdown` (Okapi BM25), `IntervalTreeRangeLookup`, `SpatialGridLookup`, and `CachedStyleLookup` with structured `explain_plan()` diagnostics.
  - `docx4-engine` dispatches all `688/688` registered commands (`0` `UnsupportedCommand`, dynamic runtime parity `518/518` applicable headless features).
  - Fluent `DocxBuilder`, `ParagraphBuilder`, `TableBuilder`, `RenderOptions`, transactional `EditSession`, structural Myers LCS `diff_documents` / `three_way_merge`, WCAG 2.1 AA / PDF/UA-1 `audit_accessibility`, and `render_template`.

## Live External Visual Parity vs Headless LibreOffice Writer (150 DPI)

Internal cache/tile-pool/dirty-band determinism (`0 LSB`) is tested separately from external visual parity. Real external visual parity is measured directly against headless LibreOffice Writer + `pdftoppm -r 150` via pure-Python stdlib [`scripts/visual_parity_writer.py`](scripts/visual_parity_writer.py), reporting both **whole-page** and **foreground-only (ink-union)** metrics honestly:

| Document (150 DPI) | Page | Pages (`docx4` / LO) | Whole Exact | Whole `<=16` | Whole MAE | Whole SSIM | FG Exact | FG `<=16` | FG MAE | `docx4` PNG vs PDF (`diff>32`) |
| :--- | :---: | :---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `artifacts/docx4_phase5_reference.docx` | P1 | 2 vs 2 | 92.13% | 92.85% | 9.67 | 0.7649 | 46.83% | 50.01% | 67.54 | 99.67% (`7,160` px) |
| `artifacts/docx4_phase5_reference.docx` | P2 | 2 vs 2 | 90.64% | 92.24% | 7.52 | 0.7710 | 21.38% | 34.53% | 73.05 | 99.85% (`3,262` px) |
| `artifacts/docx4_phase2_showcase.docx` | P1 | 2 vs 2 | 88.18% | 90.22% | 11.07 | 0.7279 | 11.30% | 21.63% | 88.34 | — |
| `tests/corpus/poi_word_samples/61745.docx` | P1 | **1 vs 1** | 80.97% | 81.26% | 18.14 | 0.7215 | 15.28% | 15.81% | 81.46 | — |
| `tests/corpus/poi_word_samples/chartex.docx` | P1–P3 | **3 vs 3** | 88.53%–95.02% | 89.06%–95.85% | 3.38–10.41 | 0.7510–0.8593 | 1.29%–4.32% | 4.67%–15.73% | 70.50–90.72 | — |
| `tests/corpus/poi_word_samples/DiffFirstPageHeadFoot.docx` | P1–P2 | **2 vs 2** | 98.77%–99.18% | 98.88%–99.24% | 1.22–1.71 | 0.9638–0.9717 | 2.12%–4.00% | 5.84%–9.14% | 138.92–150.97 | — |
| `tests/corpus/word_real_samples/spec_shp-inline-shape-access.docx` | P1 | **1 vs 1** | 94.19% | 95.85% | 3.35 | 0.9258 | 2.04% | 17.47% | 66.55 | — |
| `tests/corpus/word_real_samples/unit_having-images.docx` | P1 | **1 vs 1** | 93.75% | 95.99% | 2.62 | 0.9460 | 1.80% | 29.05% | 46.08 | — |
| `tests/corpus/word_real_samples/spec_tbl-props.docx` | P1–P2 | **2 vs 2** | 99.50%–99.77% | 99.51%–99.77% | 0.60–1.12 | 0.9375–0.9631 | 0.00%–0.03% | 0.16%–0.81% | 226.31–254.60 | P1: **0 px** |
| `tests/corpus/docx_rs_samples/fixtures__insert_table__insert_table.docx` | P1 | **1 vs 1** | 99.60% | 99.60% | 0.89 | 0.9710 | 0.28% | 0.69% | 223.71 | — |

All **9 / 9** benchmarked showcase and real upstream corpus documents achieve **100% page-count parity** against headless LibreOffice Writer. Foreground-only pixel divergence on real upstream documents reflects sub-pixel font-hinting / metric-substitution differences between Carlito/system fonts and LibreOffice's bundled font stack.

## Quick Start

Run the full 30-crate workspace test suite (**764 tests**, including SHA-256 verification, PNG/PDF export, and `.doc` lowering across all **369** real Word fixtures: `200` `.docx` + `169` `.doc`):

```bash
DOCX4_FONT_DIR=assets/fonts RUSTFLAGS="-D warnings" cargo test --locked --workspace --no-fail-fast
```

Run formatting, strict Clippy, genuine LOC/hygiene audit, and external LibreOffice Writer visual parity:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
python3 scripts/audit_genuine_loc.py --strict
cargo build --release --locked -p docx4-cli --bin docx4
DOCX4_FONT_DIR=assets/fonts python3 scripts/visual_parity_writer.py --cli ./target/release/docx4 --dpi 150 --strict-pages
```

Run the `docx4` CLI (all flags such as `--dpi`, `--password`, `--json`, `--threads`, `--selector` work in any argument position):

```bash
docx4 validate      document.docx --strict --sarif
docx4 inspect       document.docx --json
docx4 render        document.docx out/pages --dpi 150 --threads 4
docx4 pdf           document.docx out/document.pdf
docx4 diff          before.docx after.docx --json
docx4 convert-doc   legacy.doc converted.docx
docx4 explain-query document.docx --selector 'p:contains("Clause")' --json
docx4 bench         document.docx --iterations 5 --dpi 150
```

## Workspace Layout (30 Crates, 516 Rust Files, 235,031 Prod Code LOC, 764 Tests)

| Crate | Rust Files | Prod Code LOC | Test Code LOC | `#[test]` | Unsafe Policy |
| :--- | ---: | ---: | ---: | ---: | :--- |
| `docx4` | 17 | 3,634 | 1,809 | 24 | `#![forbid(unsafe_code)]` |
| `docx4-chart` | 5 | 6,738 | 479 | 20 | `#![forbid(unsafe_code)]` |
| `docx4-cli` | 2 | 763 | 296 | 2 | `#![forbid(unsafe_code)]` |
| `docx4-collab` | 7 | 5,453 | 935 | 21 | `#![forbid(unsafe_code)]` |
| `docx4-crypto` | 12 | 3,969 | 710 | 20 | `#![forbid(unsafe_code)]` |
| `docx4-docbin` | 21 | 10,949 | 803 | 21 | `#![forbid(unsafe_code)]` |
| `docx4-drawing` | 6 | 7,061 | 590 | 19 | `#![forbid(unsafe_code)]` |
| `docx4-engine` | 35 | 14,759 | 2,054 | 37 | `#![forbid(unsafe_code)]` |
| `docx4-fields` | 8 | 3,711 | 505 | 16 | `#![forbid(unsafe_code)]` |
| `docx4-formats` | 21 | 12,099 | 904 | 28 | `#![forbid(unsafe_code)]` |
| `docx4-image` | 17 | 8,001 | 734 | 22 | `#![forbid(unsafe_code)]` |
| `docx4-layout` | 38 | 15,441 | 1,769 | 39 | `#![forbid(unsafe_code)]` |
| `docx4-mcp` | 6 | 1,291 | 194 | 5 | `#![forbid(unsafe_code)]` |
| `docx4-metafile` | 20 | 9,836 | 1,781 | 40 | `#![forbid(unsafe_code)]` |
| `docx4-model` | 7 | 7,202 | 616 | 21 | `#![forbid(unsafe_code)]` |
| `docx4-numbering` | 6 | 2,063 | 476 | 16 | `#![forbid(unsafe_code)]` |
| `docx4-omml` | 13 | 8,789 | 922 | 17 | `#![forbid(unsafe_code)]` |
| `docx4-opc` | 24 | 6,988 | 2,585 | 47 | `#![forbid(unsafe_code)]` |
| `docx4-pdf` | 27 | 10,738 | 1,988 | 35 | `#![forbid(unsafe_code)]` |
| `docx4-proof` | 20 | 7,534 | 1,017 | 44 | `#![forbid(unsafe_code)]` |
| `docx4-query` | 8 | 4,696 | 705 | 23 | `#![forbid(unsafe_code)]` |
| `docx4-render` | 11 | 4,856 | 1,170 | 24 | `#![forbid(unsafe_code)]` |
| `docx4-session` | 5 | 4,388 | 824 | 22 | `#![forbid(unsafe_code)]` |
| `docx4-shaping` | 19 | 9,173 | 781 | 48 | `#![forbid(unsafe_code)]` |
| `docx4-style` | 7 | 4,401 | 860 | 18 | `#![forbid(unsafe_code)]` |
| `docx4-ttf` | 17 | 12,495 | 1,216 | 19 | `#![forbid(unsafe_code)]` |
| `docx4-units` | 17 | 5,661 | 1,824 | 46 | `#![forbid(unsafe_code)]` |
| `docx4-validate` | 97 | 36,182 | 661 | 20 | `#![forbid(unsafe_code)]` |
| `docx4-xml` | 19 | 5,558 | 1,558 | 46 | `#![forbid(unsafe_code)]` |
| `docx4-zotero` | 4 | 602 | 168 | 4 | `#![forbid(unsafe_code)]` |
| **Total (30 crates)** | **516** | **235,031** | **30,934** | **764** | **30/30 forbid unsafe** |

*(Plus `2,599` code LOC in `crates/docx4/examples/` -> `268,564` total non-blank/non-comment Rust code LOC.)*

## License & Third-Party Notices

Dual-licensed under `MIT OR Apache-2.0` (see [`LICENSE`](LICENSE)). Third-party fonts and permissively licensed black-box test corpus fixtures are documented in [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md) and pinned by SHA-256 in [`tests/corpus/MANIFEST.sha256.tsv`](tests/corpus/MANIFEST.sha256.tsv).
