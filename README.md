# docx4

`docx4` is a clean-room, zero-external-dependency Microsoft Word (`.docx` / ECMA-376 and `[MS-DOC]` binary) document engine written in Rust (`238,670` production code LOC across `33` workspace crates and `546` `.rs` files — `229,558` algorithmic + `9,112` spec tables; `31,759` test code LOC with `774` passing tests; `32` pure-Rust crates `#![forbid(unsafe_code)]` + `docx4-wasm` `cfg_attr(not(wasm32), forbid(unsafe_code))` with `0` `unsafe` blocks on every target; `0` external crates in `Cargo.lock`; `0` production `.unwrap()` / `.expect()` / `todo!()`; dual-licensed `MIT OR Apache-2.0`).

## Architecture & Core Capabilities

- **Fail-Closed OPC, SWAR XML & Cryptography (`docx4-flate`, `docx4-cfb`, `docx4-opc`, `docx4-xml`, `docx4-crypto`, `docx4-validate`)**:
  - Pure-Rust RFC 1951/1950 DEFLATE & zlib (`docx4-flate`) and OLE2/CFB container (`docx4-cfb`) with zero layer inversions across the crate DAG.
  - ZIP64, LFH/CD equivalence, overlap detection, streaming compression-ratio budgets, and split SSRF/beacon quarantine (`Docx::warnings()`).
  - 8-byte `u64` SWAR UTF-8 validator, borrow-free XML 1.0 character screener, and XML delimiter scanner wired into the streaming parser hot path, plus incremental push parsing, W3C Exc-C14N, XSD datatype checks, and Merkle DOM diff/patch.
  - `[MS-OFFCRYPTO]` Agile 4.4 / Standard 4.2 encryption, OS CSPRNG, whitelisted cipher parameters, mandatory `<dataIntegrity>`, AES-GCM/CFB/KeyWrap, pure-Rust BigUint RSA PKCS#1 v1.5, and XML-DSig verification.
  - Full empirical Word conformance validation (`30/30` calibration vectors, SARIF 2.1.0, surgical auto-repair, and `FullPackageAudit::deep_bundle`).
- **Legacy `[MS-DOC]` Binary Engine & Bidirectional Format Converters (`docx4-docbin`, `docx4-formats`)**:
  - Complete OLE2/CFB, Word 97–2003 & Word 6/95 FIB, CLX/piece-table (`Prm0`/`Prm1`), FKP `PAPX`/`CHPX`/`SEPX`/`TAPX`, SPRM, `STSH`, `PlfLst`/`PlfLfo`, Escher/OfficeArt, Binary RC4 & CryptoAPI RC4 decryption, and `.doc -> WordDocument / .docx` lowering.
  - Live-verified across **453 SHA-256-pinned fixtures** (`280` `.docx` + `173` `.doc` including uppercase `.DOC`): `0` panics, `0` bridge errors on valid unencrypted documents, strict Fail-Closed handling on encrypted and ClusterFuzz/malformed fixtures.
  - Bidirectional clean-room converters for Flat OPC XML, WordML 2003, RTF, HTML5/CSS, GFM Markdown, ODT, JSON AST, and plain text.
- **Full Typesetting, Shaping, Proofing & Layout (`docx4-layout`, `docx4-shaping`, `docx4-proof`, `docx4-style`, `docx4-numbering`, `docx4-fields`)**:
  - All 22 layout subsystems wired into `layout_document` / `layout_document_incremental`: UAX #14 line breaking, CJK Kinsoku Shori, UAX #9 BiDi (X1–X8, W1–W7, N0–N2, I1–I2, L1–L4), Arabic/Syriac/N'Ko joining & Kashida, Indic/SEA/Hangul shaping, UAX #50 vertical `tbRl`, Ruby, Liang hyphenation trie, Knuth-Plass optimal line-breaking, drop caps, balanced multi-columns, footnotes/endnotes, `w:trHeight` / `tblHeader` / `cantSplit` / `vMerge` table splitting, floating exclusion wrap polygons, and prefix/suffix COW incremental relayout (`2.46 us` median tail relayout on 200 paragraphs).
  - 64-bit bit-packed `RunPropsMask(u64)` / `ParagraphPropsMask(u64)` style inheritance with `TableGrid` built-in border cascade and cost-aware `StyleCascadeCache`.
  - Complete `docx4-proof` suite: Hunspell morphological analyzer, unrestricted Damerau-Levenshtein + Soundex/Double-Metaphone + BK-tree + QWERTY ranker, Korean Hangul Jamo/Batchim phonology/Josa/spacing checker, English grammar rules, and CRC32+FNV-1a binary dictionary packs.
- **DrawingML, ChartML, OMML, Rasterization & PDF 1.7 (`docx4-drawing`, `docx4-chart`, `docx4-omml`, `docx4-render`, `docx4-pdf`, `docx4-ttf`, `docx4-metafile`, `docx4-image`)**:
  - ChartML statistical engine (OLS linear + `R²`, degree 2..6 Householder QR polynomial, exponential, logarithmic, power, moving average trendlines, Extended Wilkinson & log axes, error bars, collision-avoiding labels, bubble/radar/stock/waterfall/funnel/box-whisker/combo charts).
  - DrawingML 17-op ECMA-376 guide formula VM, algorithmic preset geometry evaluators, Hanan-grid A* orthogonal connector routing, HSL/sRGB paint transforms, gradients/shadows/glow/reflection, and 9 SmartArt layout solvers (including Reingold-Tilford tidy tree org-charts).
  - OMML TeX-style math box typesetter with OpenType `MATH` table constants, stretched delimiters/radicals/accents, n-ary limits, matrices, and equation arrays.
  - Pure-Rust 4x AA rasterizer (`docx4-render`) with 64-bit `DirtyTileBitboard`, Morton Z-order `MortonGlyphAtlas`, SWAR `u32` scanline blending, `COLR`/`CPAL` & EMF/EMF+/WMF/PICT metafile compositing, obstacle-aware hit-probe callouts, and `0 LSB` internal determinism across 1T/4T/8T tile pools, dirty bands, and `.docx` round-trips.
  - PDF 1.7 exporter (`docx4-pdf`) with `/FontFile2` TrueType & CFF subsetting, `/ToUnicode` CMap, `ExtGState`, axial/radial shadings, ICC v2.1 sRGB `/OutputIntents`, AcroForm widgets, compressed `/Type /XRef` + `/ObjStm`, and PDF/UA-1 / PDF/A-2b conformance validation.
- **WebAssembly Engine & Browser Package (`docx4-wasm`, `web/` -> `@consorsoffice/docx4-wasm`)**:
  - Zero-dependency `wasm32-unknown-unknown` `cdylib` (`3,471,697` bytes, `31` C-ABI exports, `0` `unsafe` blocks) with Canvas2D/WebGPU renderers, React/Vue/Custom Element adapters, `host-fonts-v1`, MessagePort embed protocol, and Fail-Closed SHA-256 `web/PROVENANCE.json`.
  - Live-verified **100.000% `0-LSB` pixel parity** (`0` differing pixels) between Native CLI PNG RGBA8 and WASM RGBA8 across real `.docx` renders (`8/8` `npm test` checks and `npm pack --dry-run` passing).
- **Cost-Based Query Optimizer, Full Command Engine & Ergonomic SDK (`docx4-query`, `docx4-engine`, `docx4-session`, `docx4-collab`, `docx4`, `docx4-cli`)**:
  - Trade-off aware `DocQueryOptimizer` with explicit `CostModel` (`memory_budget_bytes`, `latency_weight`, `invalidation_weight`, `index_build_amortization_queries`, `relayout_cost_factor`) selecting across `LinearScan`, `Bloom256FilterScan`, `InvertedIndexPushdown` (Okapi BM25), `IntervalTreeRangeLookup`, `SpatialGridLookup`, and `CachedStyleLookup` with structured `explain_plan()` diagnostics.
  - `docx4-engine` dispatches all `688/688` registered commands (`0` `UnsupportedCommand`, dynamic runtime parity `518/518` applicable headless features).
  - Fluent `DocxBuilder`, `ParagraphBuilder`, `TableBuilder`, `RenderOptions`, transactional `EditSession`, structural Myers LCS `diff_documents` / `three_way_merge`, WCAG 2.1 AA / PDF/UA-1 `audit_accessibility`, and `render_template`.

## Live External Visual Parity vs Headless LibreOffice Writer (150 DPI)

External visual parity is measured directly against headless LibreOffice Writer + `pdftoppm -r 150` via pure-Python stdlib [`scripts/visual_parity_writer.py`](scripts/visual_parity_writer.py) with CI-enforced gates (`--strict-pages --min-ssim 0.88 --min-w16 95.0 --min-fg-w16 14.0`):

| Document (150 DPI) | Page | Pages (`docx4` / LO) | Whole Exact | Whole `<=16` | Whole MAE | Whole SSIM | FG Exact | FG `<=16` | FG `+/-1px` | Ink IoU |
| :--- | :---: | :---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `artifacts/docx4_phase5_reference.docx` | P1–P2 | **2 vs 2** | 90.43%–92.09% | 92.20%–92.82% | 7.55–9.78 | 0.7614–0.7679 | 20.86%–46.27% | 35.74%–50.12% | 37.17%–54.66% | 0.2867–0.5553 |
| `artifacts/docx4_phase2_showcase.docx` | P1–P2 | **2 vs 2** | 88.19%–94.78% | 90.23%–95.80% | 6.11–11.07 | 0.7279–0.8511 | 6.78%–11.30% | 9.07%–21.64% | 12.15%–24.29% | 0.1391–0.2140 |
| `tests/corpus/poi_word_samples/61745.docx` | P1 | **1 vs 1** | 91.89% | 92.26% | 7.16 | 0.7969 | 50.08% | 51.62% | 57.21% | 0.5863 |
| `tests/corpus/poi_word_samples/chartex.docx` | P1–P3 | **3 vs 3** | 89.07%–94.88% | 89.73%–95.89% | 3.28–9.14 | 0.7538–0.8561 | 1.96%–4.76% | 4.33%–12.60% | 5.40%–14.72% | 0.1190–0.4655 |
| `tests/corpus/poi_word_samples/DiffFirstPageHeadFoot.docx` | P1–P2 | **2 vs 2** | 98.84%–99.18% | 98.97%–99.24% | 1.22–1.56 | 0.9673–0.9717 | 2.12%–6.83% | 5.84%–13.31% | 13.71%–28.14% | 0.1514–0.2906 |
| `tests/corpus/word_real_samples/spec_shp-inline-shape-access.docx` | P1 | **1 vs 1** | 94.55% | 96.21% | 2.94 | 0.9307 | 2.69% | 19.56% | 24.30% | 0.4402 |
| `tests/corpus/word_real_samples/unit_having-images.docx` | P1 | **1 vs 1** | 93.79% | 96.29% | 2.38 | 0.9492 | 1.86% | 33.63% | 43.34% | 0.7641 |
| `tests/corpus/word_real_samples/spec_tbl-props.docx` | P1–P2 | **2 vs 2** | 99.52%–99.72% | 99.53%–99.72% | 0.71–1.07 | 0.9595–0.9731 | 25.12%–26.11% | 25.20%–27.32% | 42.61%–42.78% | 0.2515–0.2957 |
| `tests/corpus/docx_rs_samples/fixtures__insert_table__insert_table.docx` | P1 | **1 vs 1** | 99.64% | 99.66% | 0.78 | 0.9615 | 4.52% | 6.79% | 7.24% | 0.1356 |
| `tests/corpus/poi_word_samples/FancyFoot.docx` | P1–P2 | **2 vs 2** | 98.67%–98.95% | 98.79%–99.00% | 1.71–2.04 | 0.9560–0.9631 | 1.04%–5.73% | 3.00%–11.37% | 7.51%–17.02% | 0.0775–0.1810 |
| `tests/corpus/poi_word_samples/Headers.docx` | P1–P3 | **3 vs 3** | 99.96% | 99.96% | 0.06 | 0.9987–0.9989 | 3.56%–4.28% | 10.20%–10.64% | 21.41%–22.80% | 0.2332–0.2403 |
| `tests/corpus/poi_word_samples/ComplexNumberedLists.docx` | P1 | **1 vs 1** | 98.93% | 99.05% | 1.44 | 0.9640 | 5.94% | 12.80% | 27.18% | 0.3020 |
| `tests/corpus/docx_rs_samples/fixtures__table_border__table_border.docx` | P1 | **1 vs 1** | 99.91% | 99.91% | 0.22 | 0.9860 | 31.39% | 31.39% | 31.67% | 0.3138 |
| `tests/corpus/docx_rs_samples/fixtures__nested_table__nested_table.docx` | P1 | **1 vs 1** | 99.65% | 99.66% | 0.85 | 0.9581 | 11.54% | 12.01% | 18.20% | 0.1256 |
| `tests/corpus/apache_poi_doc/Lists.doc` | P1–P2 | **2 vs 2** | 97.90%–99.19% | 98.07%–99.24% | 1.30–3.16 | 0.9145–0.9614 | 0.08%–1.30% | 2.42%–4.83% | 3.10%–9.82% | 0.0116–0.0887 |
| `tests/corpus/apache_poi_doc/47304.doc` | P1 | **1 vs 1** | 99.95% | 99.96% | 0.06 | 0.9984 | 3.46% | 9.83% | 29.31% | 0.4017 |
| `tests/corpus/apache_poi_doc/52420.doc` | P1 | **1 vs 1** | 93.73% | 94.24% | 11.13 | 0.6527 | 0.38% | 1.98% | 5.75% | 0.0390 |
| `tests/corpus/apache_poi_doc/56880.doc` | P1 | **1 vs 1** | 99.87% | 99.88% | 0.20 | 0.9978 | 9.04% | 14.15% | 30.25% | 0.3769 |
| `tests/corpus/apache_poi_doc/Bug44603.doc` | P1 | **1 vs 1** | 93.54% | 96.40% | 3.39 | 0.9235 | 0.00% | 2.41% | 2.49% | 0.0135 |
| **Aggregate (19 docs, 29 pages)** | **29 pp** | **19 / 19 (100%)** | **96.43%** | **97.06%** | — | **0.9086** | **10.24%** | **15.99%** | **23.10%** | **0.2587** |

## Quick Start

Run the full 33-crate workspace test suite (**774 tests**, including SHA-256 verification, PNG/PDF export, deterministic property shrinking, structured mutation fuzzing, `Send + Sync` checks, and `.doc` lowering across all **453** real Word fixtures: `280` `.docx` + `173` `.doc`):

```bash
DOCX4_FONT_DIR=assets/fonts RUSTFLAGS="-D warnings" cargo test --locked --workspace --no-fail-fast
```

Run formatting, strict Clippy, rustdoc, benchmarks, genuine LOC/hygiene audit, WASM + npm 0-LSB parity, and external LibreOffice Writer visual parity:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
cargo bench --workspace --locked
python3 scripts/audit_genuine_loc.py --strict
cargo build --release --locked -p docx4-cli --bin docx4
cargo build --release --locked -p docx4-wasm --target wasm32-unknown-unknown
cp target/wasm32-unknown-unknown/release/docx4_wasm.wasm web/docx4_wasm.wasm
npm run build && npm run verify:provenance && npm test && npm run pack:check
DOCX4_FONT_DIR=assets/fonts python3 scripts/visual_parity_writer.py --cli ./target/release/docx4 --dpi 150 --strict-pages --min-ssim 0.88 --min-w16 95.0 --min-fg-w16 14.0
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

## Workspace Layout (33 Crates, 540 Crate Files + 6 Examples = 546 `.rs` Files, 238,670 Prod Code LOC, 774 Tests)

| Crate | Rust Files | Prod Code LOC | Test Code LOC | `#[test]` | Unsafe Policy |
| :--- | ---: | ---: | ---: | ---: | :--- |
| `docx4` | 14 | 3,594 | 2,494 | 31 | `#![forbid(unsafe_code)]` |
| `docx4-cfb` | 1 | 920 | 0 | 0 | `#![forbid(unsafe_code)]` |
| `docx4-chart` | 7 | 6,994 | 525 | 21 | `#![forbid(unsafe_code)]` |
| `docx4-cli` | 2 | 763 | 296 | 2 | `#![forbid(unsafe_code)]` |
| `docx4-collab` | 7 | 5,453 | 935 | 21 | `#![forbid(unsafe_code)]` |
| `docx4-crypto` | 12 | 4,016 | 710 | 20 | `#![forbid(unsafe_code)]` |
| `docx4-docbin` | 20 | 10,131 | 803 | 21 | `#![forbid(unsafe_code)]` |
| `docx4-drawing` | 9 | 7,086 | 590 | 19 | `#![forbid(unsafe_code)]` |
| `docx4-engine` | 35 | 14,942 | 2,055 | 37 | `#![forbid(unsafe_code)]` |
| `docx4-fields` | 8 | 3,734 | 505 | 16 | `#![forbid(unsafe_code)]` |
| `docx4-flate` | 2 | 730 | 0 | 0 | `#![forbid(unsafe_code)]` |
| `docx4-formats` | 21 | 12,350 | 904 | 28 | `#![forbid(unsafe_code)]` |
| `docx4-image` | 17 | 8,021 | 734 | 22 | `#![forbid(unsafe_code)]` |
| `docx4-layout` | 47 | 16,169 | 1,771 | 39 | `#![forbid(unsafe_code)]` |
| `docx4-mcp` | 6 | 1,372 | 194 | 5 | `#![forbid(unsafe_code)]` |
| `docx4-metafile` | 20 | 9,865 | 1,781 | 40 | `#![forbid(unsafe_code)]` |
| `docx4-model` | 11 | 7,299 | 618 | 21 | `#![forbid(unsafe_code)]` |
| `docx4-numbering` | 6 | 2,080 | 476 | 16 | `#![forbid(unsafe_code)]` |
| `docx4-omml` | 15 | 8,816 | 922 | 17 | `#![forbid(unsafe_code)]` |
| `docx4-opc` | 23 | 6,323 | 2,588 | 47 | `#![forbid(unsafe_code)]` |
| `docx4-pdf` | 27 | 10,928 | 1,989 | 35 | `#![forbid(unsafe_code)]` |
| `docx4-proof` | 20 | 7,540 | 1,017 | 44 | `#![forbid(unsafe_code)]` |
| `docx4-query` | 8 | 4,702 | 705 | 23 | `#![forbid(unsafe_code)]` |
| `docx4-render` | 11 | 4,970 | 1,171 | 24 | `#![forbid(unsafe_code)]` |
| `docx4-session` | 5 | 4,388 | 824 | 22 | `#![forbid(unsafe_code)]` |
| `docx4-shaping` | 19 | 9,173 | 781 | 48 | `#![forbid(unsafe_code)]` |
| `docx4-style` | 7 | 4,618 | 909 | 19 | `#![forbid(unsafe_code)]` |
| `docx4-ttf` | 20 | 12,606 | 1,216 | 19 | `#![forbid(unsafe_code)]` |
| `docx4-units` | 17 | 5,661 | 1,824 | 46 | `#![forbid(unsafe_code)]` |
| `docx4-validate` | 99 | 36,243 | 661 | 20 | `#![forbid(unsafe_code)]` |
| `docx4-wasm` | 1 | 958 | 35 | 1 | `cfg_attr(not(wasm32), forbid(unsafe_code))` (0 `unsafe`) |
| `docx4-xml` | 19 | 5,564 | 1,558 | 46 | `#![forbid(unsafe_code)]` |
| `docx4-zotero` | 4 | 661 | 168 | 4 | `#![forbid(unsafe_code)]` |
| **Total (33 crates)** | **540** | **238,670** | **31,759** | **774** | **32 forbid + 1 cfg_attr wasm32 (0 unsafe)** |

*(Plus `2,600` code LOC in 6 files under `crates/docx4/examples/` -> `273,029` total non-blank/non-comment Rust code LOC; max `src/` file `1,994 <= 2,000` LOC.)*

## License & Third-Party Notices

Dual-licensed under `MIT OR Apache-2.0` (see [`LICENSE`](LICENSE)). Third-party fonts and permissively licensed black-box test corpus fixtures are documented in [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md) and pinned by SHA-256 in [`tests/corpus/MANIFEST.sha256.tsv`](tests/corpus/MANIFEST.sha256.tsv).
