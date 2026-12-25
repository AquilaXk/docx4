<p align="center">
  <img src="assets/docx4-logo.svg" width="80" alt="docx4">
</p>

<h1 align="center">docx4</h1>

<p align="center">
  Spec-compliant, zero-dependency ECMA-376 WordprocessingML (<code>.docx</code>) and <code>[MS-DOC]</code> CFBF binary (<code>.doc</code>) document engine in pure Rust and WebAssembly.
</p>

<p align="center">
  <a href="https://github.com/AquilaXk/docx4/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/AquilaXk/docx4/actions/workflows/ci.yml/badge.svg?branch=main&style=flat-square"></a>
  <a href="https://github.com/AquilaXk/docx4/actions/workflows/security.yml"><img alt="Security" src="https://github.com/AquilaXk/docx4/actions/workflows/security.yml/badge.svg?branch=main&style=flat-square"></a>
  <a href="https://github.com/AquilaXk/docx4/releases"><img alt="Release" src="https://img.shields.io/github/v/release/AquilaXk/docx4?include_prereleases&style=flat-square"></a>
  <a href="LICENSE"><img alt="License" src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue?style=flat-square"></a>
  <a href="https://github.com/sponsors/AquilaXk"><img alt="GitHub Sponsors" src="https://img.shields.io/github/sponsors/AquilaXk?style=flat-square&logo=githubsponsors&label=Sponsors"></a>
</p>

<p align="center">
  <a href="#quick-start"><b>Quick start</b></a> ·
  <a href="#api--cli"><b>API &amp; CLI</b></a> ·
  <a href="#benchmarks--visual-parity"><b>Benchmarks</b></a> ·
  <a href="#architecture"><b>Architecture</b></a> ·
  <a href="#documentation"><b>Docs</b></a> ·
  <b>English</b> | <a href="README.ko.md">한국어</a>
</p>

`docx4` parses, validates, lays out, edits, rasterizes, and exports `.docx` and legacy `.doc` documents with **zero external Rust crates** and **zero runtime JavaScript dependencies**. The workspace spans **33 pure-Rust crates** (`0` `unsafe` blocks on every target, `0` external crates in `Cargo.lock`) and ships a `crates.io`-ready Rust library workspace, a 19-subcommand native CLI, and a private local WebAssembly browser studio (`web/`).

## Highlights

- **Zero-dependency pure Rust.** `0` external crates in `Cargo.lock`, `#![forbid(unsafe_code)]` across all 32 native crates (`cfg_attr(not(target_arch = "wasm32"), forbid(unsafe_code))` on `docx4-wasm` with `0` `unsafe` blocks on every target), `0` production `.unwrap()` / `.expect()` / `todo!()`, `0` `pub fn -> Result<_, String>`, and `39/39` `#[non_exhaustive]` error types.
- **Fail-closed OPC, full multi-part save, SWAR XML, and cryptography.** Pure-Rust RFC 1951/1950 DEFLATE/zlib (`docx4-flate`) and OLE2/CFB (`docx4-cfb`), ZIP64 LFH/CD equivalence and overlap detection, streaming decompression-ratio budgets, SSRF/beacon quarantine (`Docx::warnings()`), dirty-part serialization across `document`, `styles`, `settings`, `numbering`, `headers`/`footers`, `footnotes`/`endnotes`, and `comments` with strict `[Content_Types].xml` and `.rels` integrity (`save_bytes()`), typed AST editing for `hyperlink`, `fldSimple`, `sdt`, and `smartTag`, 8-byte `u64` SWAR UTF-8 and XML 1.0 delimiter scanning, W3C Exc-C14N, Merkle DOM diff/patch, `[MS-OFFCRYPTO]` Agile 4.4 / Standard 4.2 encryption with mandatory `<dataIntegrity>` and cross-platform CSPRNG, and full ECMA-376 validation (`Docx::validate_bytes_with_profile`) with SARIF 2.1.0 output and surgical auto-repair.
- **Legacy `[MS-DOC]` binary engine and format converters.** Full `nFib >= 0x00C1` (97–2003) and legacy `nFib < 0x00C1` (6.0/95) FIB, CLX/piece-table (`Prm0`/`Prm1`), FKP `PAPX`/`CHPX`/`SEPX`/`TAPX`, SPRM, `STSH`, `PlfLst`/`PlfLfo`, Escher/OfficeArt, Binary RC4 / CryptoAPI RC4 decryption, and `.doc` lowering. Verified across **453 SHA-256-pinned fixtures** (`280` `.docx` + `173` `.doc`) with `0` panics and 100% explicit classification (`162` valid `.doc` bridged + `3` encrypted + `8` malformed/pre-95 rejected fail-closed).
- **Full typesetting, shaping, font loading, proofing, and incremental layout.** All 22 layout subsystems wired live: UAX #14 line breaking, CJK Kinsoku Shori, UAX #9 BiDi, Arabic/Syriac/N'Ko joining and Kashida, Indic/SEA/Hangul shaping, UAX #50 vertical `tbRl`, Ruby, Liang hyphenation trie, Knuth-Plass line breaking, drop caps, balanced multi-columns, footnotes/endnotes, `w:trHeight`/`tblHeader`/`cantSplit`/`vMerge` table splitting, floating wrap polygons, cross-platform system font discovery (Linux/macOS/Windows) plus ECMA-376 Part 2 embedded `.odttf` font de-obfuscation, 64-bit bit-packed style cascade masks, and prefix/suffix COW incremental relayout (`2.79 us` median tail relayout on 200 paragraphs). Includes `docx4-proof` (Hunspell morphology, BK-tree + QWERTY ranker, Korean Hangul Jamo/Batchim phonology/Josa/spacing checker, English grammar rules).
- **DrawingML, ChartML/ChartEx, OMML, 4x AA rasterizer, SVG 1.1, and PDF 1.7.** 17-op ECMA-376 guide formula VM, preset geometry evaluators, Hanan-grid A\* connector routing, 9 SmartArt solvers, ChartML/ChartEx statistical trendlines and axes, TeX-style OMML math with OpenType `MATH` table constants, pure-Rust 4x AA tile-pool rasterizer (`0-LSB` determinism across 1T/4T/8T pools, Morton glyph atlas, `COLR`/`CPAL`, EMF/EMF+/WMF/PICT), pure-Rust SVG 1.1 vector export, built-in `render-diff` visual comparator (mismatch %, MAE, RMSE, PSNR, 8x8 SSIM, diff PNG), and byte-reproducible PDF 1.7 exporter with TrueType/CFF subsetting, `/ToUnicode`, ICC v2.1 sRGB `/OutputIntents`, AcroForm widgets, and PDF/UA-1 / PDF/A-2b validation.
- **WebAssembly engine and local browser studio (`web/`).** Deterministic `wasm32-unknown-unknown` `cdylib` (`32` C-ABI exports including `docx4_create_sample`, `--remap-path-prefix` with `0` host paths), Canvas2D and WebGPU renderers, React/Vue/Custom Element adapters, origin-guarded (`isUsableParentOrigin`) MessagePort host shell embed RPC, `host-fonts-v1`, fail-closed `PROVENANCE.json`, and **100% `0-LSB` pixel parity** against native CLI renders.
- **Cost-based query optimizer and command engine.** `DocQueryOptimizer` selects across `LinearScan`, `Bloom256FilterScan`, `InvertedIndexPushdown` (Okapi BM25), `IntervalTreeRangeLookup`, `SpatialGridLookup`, and `CachedStyleLookup` with `explain_plan()`. `docx4-engine` dispatches all `688/688` registered commands (`0` `UnsupportedCommand`), alongside fluent builders, transactional `EditSession`, Myers LCS diff/3-way merge, WCAG 2.1 AA / PDF/UA-1 audit, and `render_template`.

## Supported Formats & Outputs

| Format / Output | Read | Write | Render | Notes / Standards |
| :--- | :---: | :---: | :---: | :--- |
| **OOXML `.docx`** (Transitional & Strict) | Yes | Yes | Yes | ECMA-376 Parts 1, 2 & 4; ZIP64 LFH/CD preflight, `[MS-OFFCRYPTO]` Agile 4.4 / Standard 4.2, surgical repair |
| **Legacy Binary `.doc`** (6.0 / 95 / 97–2003) | Yes | — | Yes | `[MS-CFB]` + `[MS-DOC]` FIB/CLX/FKP/SPRM/STSH/OfficeArt, Binary & CryptoAPI RC4, `.doc -> .docx` lowering |
| **Flat OPC XML & WordML 2003** | Yes | Yes | Yes | Bidirectional single-XML `pkg:package` and legacy XML conversion |
| **ODT / RTF / HTML5 / GFM Markdown** | Yes | Yes | Yes | Bidirectional document conversion with tables, styles, lists, and UTF-8 / CJK preservation |
| **JSON AST / Plain Text** | Yes | Yes | — | Deterministic `BTreeMap`-ordered RFC 8259 JSON AST and full multi-story text extraction |
| **PNG (4x AA RGBA8) & SVG 1.1** | PNG | Yes | Yes | `0-LSB` deterministic native & WASM PNG/RGBA8 rasterizer, SVG 1.1 vector export, `render-diff` SSIM/PSNR/MAE comparator |
| **PDF 1.7** (`.pdf`) | — | Yes | — | Byte-reproducible ISO 32000-1 export with TrueType/CFF subsetting, `/ToUnicode`, ICC sRGB `/OutputIntents`, PDF/UA-1 & PDF/A-2b |
| **DrawingML / ChartML / ChartEx / OMML / Metafiles** | Yes | Yes | Yes | Preset/custom shapes, SmartArt, statistical charts, TeX-style OMML math, WMF/EMF/EMF+/PICT, PNG/JPEG/TIFF/GIF/BMP |

## Quick start

Requirements: Rust 1.88 or newer (MSRV) for the native workspace and CLI, and Node.js 24 or newer for the local WebAssembly studio under `web/`.

### Rust CLI

```bash
git clone https://github.com/AquilaXk/docx4.git
cd docx4
cargo build --release --locked -p docx4-cli --bin docx4

./target/release/docx4 init-sample -o sample.docx
./target/release/docx4 validate    sample.docx --strict --sarif
./target/release/docx4 render      sample.docx out/pages --dpi 150 --threads 4
./target/release/docx4 export-svg  sample.docx out/svg
./target/release/docx4 pdf         sample.docx out/sample.pdf
./target/release/docx4 bench       sample.docx --iterations 5 --dpi 150 --json
```

### Rust crate (`crates.io`)

```toml
[dependencies]
docx4 = "0.7"
```

### Local WebAssembly Studio (`web/`)

Run the COOP/COEP + CSP-safe local browser studio from this repository:

```bash
npm run dev   # starts web/dev-server.mjs with strict CSP and cross-origin isolation
```

See [web/README.md](web/README.md) for the local ESM modules (`./dist/bridge.js`, `./dist/canvas2d.js`, `./dist/webgpu.js`, `./dist/embed/protocol.js`, `./dist/embed/host-fonts.js`, and React/Vue/Custom Element adapters).

## API & CLI

Build, query, validate, and export documents programmatically in Rust:

```rust
use docx4::{DocumentQuery, Docx};

let mut sample = Docx::create_sample()?;
sample.build_secondary_index();
let hits = sample.execute_query(&DocumentQuery::new().with_tables());
let saved = sample.save_bytes()?;
assert!(!hits.hits.is_empty());
assert!(Docx::validate_bytes(&saved).is_word_editable_clean());
# Ok::<(), docx4::DocxDiagnostic>(())
```

Runnable examples under `crates/docx4/examples/` (verified in CI):

```bash
DOCX4_FONT_DIR=assets/fonts cargo run --locked -p docx4 --example parse_and_inspect
DOCX4_FONT_DIR=assets/fonts cargo run --locked -p docx4 --example multipart_edit_and_strict_save
DOCX4_FONT_DIR=assets/fonts cargo run --locked -p docx4 --example render_and_export
```

Key CLI subcommands (**19 total**; all flags such as `--dpi`, `--password`, `--json`, `--threads`, `--selector` work in any argument position):

| Command | Purpose |
| :--- | :--- |
| `docx4 init-sample -o <out.docx>` | Generate a rich multi-element showcase `.docx` (headings, table, DrawingML, ChartML, OMML, header/footer) |
| `docx4 validate <in> [--strict] [--json\|--sarif] [--repair <out>]` | ECMA-376 validation with SARIF 2.1.0 output and surgical auto-repair |
| `docx4 render <in> <out_dir> [--dpi <n>] [--threads <n>]` | Multi-threaded `0-LSB` deterministic PNG rasterization |
| `docx4 export-svg <in> <out_dir>` | Pure-Rust SVG 1.1 vector export in exact point coordinates |
| `docx4 render-diff <a.png> <b.png> [--threshold <pct>] [--diff-out <png>]` | Pixel mismatch %, MAE, RMSE, PSNR, 8x8 SSIM JSON report and diff PNG (exits `2` over threshold) |
| `docx4 pdf <in> <out.pdf>` / `convert` / `convert-doc` | Byte-reproducible PDF 1.7 export and multi-format / legacy `.doc` conversion |
| `docx4 diff <a.docx> <b.docx> [--json]` | Structural & canonical XML delta comparison |
| `docx4 inspect` / `info` / `text` / `explain-query` | Layout/story inspection, plain text extraction, and cost-based `BitChunk64` query plan diagnostics |
| `docx4 bench <in> [--iterations <n>] [--dpi <n>] [--json]` | Open, layout, indexed query, and page-1 render micro-benchmarks |
| `docx4 run <script.json>` / `commands` / `parity` / `mcp` | Batch 688-command runner, MCP JSON-RPC stdio/TCP server, and `docx4-zotero` citation bridge |

<details>
<summary>All 19 CLI subcommands, 32 WASM C-ABI exports &amp; 11 local web ESM exports</summary>

- **CLI (19):** `init-sample`, `validate`, `inspect`, `render`, `export-svg`, `render-diff`, `pdf`, `diff`, `convert-doc`, `explain-query`, `bench`, `convert`, `info`, `text`, `run`, `commands`, `parity`, `mcp`, plus the `docx4-zotero` citation bridge subcommand.
- **WASM C-ABI exports (32):** `memory`, `docx4_abi_version`, `docx4_alloc`, `docx4_dealloc`, `docx4_set_clock_unix_secs`, `docx4_seed_rng`, `docx4_register_font_bytes`, `docx4_font_count`, `docx4_clear_fonts`, `docx4_create_blank`, `docx4_create_sample`, `docx4_open_bytes`, `docx4_close_session`, `docx4_verify_bytes`, `docx4_page_count`, `docx4_render_page_rgba`, `docx4_render_rgba_ptr`, `docx4_render_rgba_width`, `docx4_render_rgba_height`, `docx4_exec_command_json`, `docx4_undo`, `docx4_redo`, `docx4_export_docx`, `docx4_export_pdf`, `docx4_export_html`, `docx4_export_markdown`, `docx4_output_ptr`, `docx4_output_len`, `docx4_get_state_json`, `docx4_read_paragraphs_json`, `docx4_last_error_ptr`, `docx4_last_error_len`.
- **Local `web/` ESM subpath exports (11):** `.`, `./bridge`, `./canvas2d`, `./webgpu`, `./embed/protocol`, `./embed/host-fonts`, `./adapters/react`, `./adapters/vue`, `./adapters/custom-element`, `./wasm`, `./provenance`. See [web/README.md](web/README.md).

</details>

## Benchmarks & Visual Parity

Full parity methodology and per-document metrics are documented in [docs/PIXEL_PARITY_REPORT.md](docs/PIXEL_PARITY_REPORT.md).

| Verification Gate | Verified Result |
| :--- | :--- |
| **Native CLI vs WASM RGBA8 (`0-LSB`)** | **100.000% bit-exact (`0` differing pixels)** at 150 DPI with bundled OFL Carlito fonts |
| **Self-Roundtrip Visual Gate (`init-sample`)** | **`0.0000%` mismatch**, SSIM **`1.000000`**, PSNR **`100.0 dB`** (gate `<= 2.0%`) |
| **PDF 1.7 Byte Reproducibility** | **Byte-identical** (`cmp -s out1.pdf out2.pdf`) |
| **453-Fixture SHA-256 Corpus (`280` `.docx` + `173` `.doc`)** | **`0` panics**, strict multi-part `save_bytes()` + `audit_relationships()` roundtrip, 100% `.doc` classification (`162` bridged + `3` encrypted + `8` malformed fail-closed) |
| **External Headless Reference (150 DPI, 25 real corpus docs / 33 pp)** | **25/25 exact pages**, avg **`97.79%` exact**, **`98.21%` `<=16`**, **`0.9430` SSIM**, **`25.18%` FG `<=16`**, **`0.4349` Ink IoU**; per-doc floor gates enforced (min SSIM `0.6801`, min W16 `92.02%`, min FG `<=16` `2.00%`, min IoU `0.0747`) |
| **Incremental Tail Relayout (200 paragraphs)** | **`2.79 us`** median prefix/suffix COW relayout with `0` page-list divergence (baseline gated in CI) |

<details>
<summary>External visual parity vs headless reference renderer (150 DPI, 25 real corpus docs / 33 pages, 0 self-artifacts)</summary>

Measured against the headless reference renderer + `pdftoppm -r 150` via [`scripts/visual_parity_writer.py`](scripts/visual_parity_writer.py) on 25 real upstream corpus documents (self-generated artifacts excluded by default) with CI-enforced aggregate **and per-document minimum floor** gates (`--strict-pages --min-ssim 0.92 --min-w16 97.5 --min-fg-w16 22.0 --min-ink-iou 0.38 --min-doc-ssim 0.65 --min-doc-w16 90.0 --min-doc-fg-w16 1.5 --min-doc-ink-iou 0.06`):

| Document (150 DPI) | Page | Pages (`docx4` / Ref) | Whole Exact | Whole `<=16` | Whole MAE | Whole SSIM | FG Exact | FG `<=16` | FG `+/-1px` | Ink IoU |
| :--- | :---: | :---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `61745.docx` | P1 | **1 vs 1** | 91.70% | 92.02% | 7.30 | 0.7838 | 49.41% | 50.41% | 55.44% | 0.5758 |
| `chartex.docx` | P1–P3 | **3 vs 3** | 89.07%–94.70% | 89.72%–95.80% | 3.32–9.14 | 0.7538–0.8497 | 1.96%–9.66% | 4.33%–40.22% | 5.40%–44.42% | 0.1629–0.5116 |
| `DiffFirstPageHeadFoot.docx` | P1–P2 | **2 vs 2** | 99.04%–99.33% | 99.23%–99.44% | 0.81–0.92 | 0.9798–0.9840 | 6.39%–9.74% | 19.11%–24.34% | 27.40%–45.50% | 0.3493–0.5277 |
| `spec_shp-inline-shape-access.docx` | P1 | **1 vs 1** | 94.60% | 96.29% | 2.87 | 0.9325 | 2.89% | 20.51% | 25.76% | 0.4517 |
| `unit_having-images.docx` | P1 | **1 vs 1** | 93.79% | 96.29% | 2.38 | 0.9492 | 1.86% | 33.63% | 43.34% | 0.7641 |
| `spec_tbl-props.docx` | P1–P2 | **2 vs 2** | 99.49%–99.72% | 99.50%–99.72% | 0.72–1.13 | 0.9541–0.9689 | 24.68%–24.80% | 24.87%–25.32% | 32.39%–41.59% | 0.2482–0.2645 |
| `fixtures__insert_table__insert_table.docx` | P1 | **1 vs 1** | 99.64% | 99.65% | 0.79 | 0.9614 | 3.96% | 4.80% | 5.83% | 0.1282 |
| `FancyFoot.docx` | P1–P2 | **2 vs 2** | 98.67%–99.02% | 98.80%–99.11% | 1.48–1.87 | 0.9610–0.9679 | 2.74%–4.30% | 8.41%–10.79% | 13.41%–22.07% | 0.1598–0.2297 |
| `Headers.docx` | P1–P3 | **3 vs 3** | 99.98% | 99.99% | 0.01 | 1.0000 | 19.25%–21.57% | 52.13%–54.55% | 63.56%–64.39% | 0.8995–0.9109 |
| `ComplexNumberedLists.docx` | P1 | **1 vs 1** | 99.39% | 99.68% | 0.18 | 0.9988 | 22.54% | 57.10% | 65.52% | 0.9177 |
| `fixtures__table_border__table_border.docx` | P1 | **1 vs 1** | 99.91% | 99.91% | 0.22 | 0.9860 | 31.39% | 31.39% | 31.67% | 0.3138 |
| `fixtures__nested_table__nested_table.docx` | P1 | **1 vs 1** | 99.65% | 99.66% | 0.85 | 0.9580 | 12.08% | 12.33% | 18.44% | 0.1295 |
| `heading123.docx` | P1 | **1 vs 1** | 91.16% | 92.13% | 11.91 | 0.7795 | 0.88% | 5.63% | 13.88% | 0.1463 |
| `footnotes.docx` | P1 | **1 vs 1** | 99.83% | 99.87% | 0.20 | 0.9939 | 8.43% | 26.34% | 49.53% | 0.4746 |
| `testComment.docx` | P1 | **1 vs 1** | 99.52% | 99.56% | 0.17 | 0.9953 | 9.03% | 25.66% | 31.20% | 0.4026 |
| `FldSimple.docx` | P1 | **1 vs 1** | 99.96% | 99.98% | 0.01 | 1.0000 | 21.53% | 55.48% | 62.23% | 0.9276 |
| `TestTableCellAlign.docx` | P1 | **1 vs 1** | 99.65% | 99.66% | 0.80 | 0.9723 | 12.19% | 13.30% | 39.20% | 0.1628 |
| `WithTabs.docx` | P1 | **1 vs 1** | 99.99% | 99.99% | 0.01 | 0.9997 | 8.46% | 21.39% | 79.10% | 0.7413 |
| `spec_par-hyperlinks.docx` | P1 | **1 vs 1** | 99.32% | 99.36% | 0.87 | 0.9832 | 1.07% | 3.59% | 9.94% | 0.1820 |
| `spec_txt-font-props.docx` | P1 | **1 vs 1** | 98.38% | 98.51% | 2.53 | 0.9561 | 4.54% | 8.50% | 23.64% | 0.2204 |
| `Lists.doc` | P1–P2 | **2 vs 2** | 98.44%–99.72% | 98.69%–99.87% | 0.09–1.65 | 0.9638–0.9992 | 10.00%–21.27% | 20.83%–62.06% | 59.96%–72.31% | 0.5390–0.8931 |
| `47304.doc` | P1 | **1 vs 1** | 99.94% | 99.94% | 0.09 | 0.9980 | 1.46% | 5.47% | 17.71% | 0.2217 |
| `52420.doc` | P1 | **1 vs 1** | 94.07% | 94.60% | 9.97 | 0.6801 | 2.20% | 4.82% | 9.97% | 0.0965 |
| `56880.doc` | P1 | **1 vs 1** | 99.90% | 99.91% | 0.12 | 0.9989 | 27.36% | 34.19% | 53.73% | 0.6490 |
| `Bug44603.doc` | P1 | **1 vs 1** | 99.48% | 99.56% | 0.95 | 0.9642 | 0.18% | 2.00% | 26.92% | 0.0747 |
| **Aggregate (25 real docs, 33 pages)** | **33 pp** | **25 / 25 (100%)** | **97.79%** | **98.21%** | — | **0.9430** | **12.29%** | **25.18%** | **37.49%** | **0.4349** |

Per-document floors observed: min SSIM `0.6801` (`52420.doc`), min Whole `<=16` `92.02%` (`61745.docx`), min FG `<=16` `2.00%` (`Bug44603.doc`), min Ink IoU `0.0747` (`Bug44603.doc`).

</details>

## Architecture

The workspace is structured as a strict, acyclic DAG of 33 pure-Rust crates: container/crypto primitives (`docx4-flate`, `docx4-cfb`, `docx4-opc`, `docx4-xml`, `docx4-crypto`) feed document models and converters (`docx4-model`, `docx4-docbin`, `docx4-formats`, `docx4-validate`), which drive typography, graphics, and rendering (`docx4-units`, `docx4-ttf`, `docx4-shaping`, `docx4-style`, `docx4-numbering`, `docx4-fields`, `docx4-proof`, `docx4-drawing`, `docx4-chart`, `docx4-omml`, `docx4-metafile`, `docx4-image`, `docx4-layout`, `docx4-render`, `docx4-pdf`), exposed through the engine, query optimizer, session/collaboration, CLI, MCP, and WebAssembly layers. See [docs/ARCHITECTURE_SPEC.md](docs/ARCHITECTURE_SPEC.md).

<details>
<summary>Repository layout</summary>

```
docx4/
├── assets/
│   ├── docx4-logo.svg          # Project SVG logo
│   └── fonts/                  # Permissively licensed Carlito metric-compatible fonts
├── crates/
│   ├── docx4/                  # High-level Rust SDK, builders, doctests, diff/merge, corpus runner
│   ├── docx4-cli/              # 19-subcommand CLI (init-sample, validate, render, export-svg, render-diff, pdf, bench)
│   ├── docx4-wasm/             # wasm32-unknown-unknown cdylib (32 C-ABI exports, 0 unsafe)
│   ├── docx4-flate/, docx4-cfb/, docx4-opc/, docx4-xml/, docx4-crypto/, docx4-validate/
│   ├── docx4-model/, docx4-docbin/, docx4-formats/, docx4-units/, docx4-style/, docx4-numbering/
│   ├── docx4-ttf/, docx4-shaping/, docx4-fields/, docx4-proof/, docx4-layout/
│   ├── docx4-drawing/, docx4-chart/, docx4-omml/, docx4-metafile/, docx4-image/
│   ├── docx4-render/, docx4-pdf/
│   └── docx4-query/, docx4-engine/, docx4-session/, docx4-collab/, docx4-mcp/, docx4-zotero/
├── web/                        # Local WebAssembly studio & browser SDK (src/, embed/, dist/, tests/, PROVENANCE.json)
├── tests/corpus/               # 453 SHA-256-pinned permissive fixtures (MANIFEST.sha256.tsv)
├── scripts/                    # build_all.sh, structural hygiene audit, external visual parity harness
├── docs/                       # Architecture spec, pixel parity report, policy decisions, phase benchmarks
└── .github/workflows/          # SHA-pinned CI, Security (Trivy/Semgrep), Regression, and Release
```

</details>

<details>
<summary>Workspace crates &amp; unsafe policy (33 crates, 0 external deps, 0 unsafe blocks)</summary>

| Layer | Crates | Unsafe Policy |
| :--- | :--- | :--- |
| **Containers & Crypto** | `docx4-units`, `docx4-flate`, `docx4-cfb`, `docx4-xml`, `docx4-opc`, `docx4-crypto` | `#![forbid(unsafe_code)]` |
| **Validation & Model** | `docx4-validate`, `docx4-model`, `docx4-style`, `docx4-numbering`, `docx4-fields`, `docx4-docbin`, `docx4-formats` | `#![forbid(unsafe_code)]` |
| **Typography & Graphics** | `docx4-ttf`, `docx4-shaping`, `docx4-proof`, `docx4-image`, `docx4-metafile`, `docx4-drawing`, `docx4-chart`, `docx4-omml` | `#![forbid(unsafe_code)]` |
| **Layout, Render & PDF** | `docx4-layout`, `docx4-render`, `docx4-pdf` | `#![forbid(unsafe_code)]` |
| **Engine, Query & Tools** | `docx4-query`, `docx4-collab`, `docx4-session`, `docx4-engine`, `docx4-mcp`, `docx4-zotero`, `docx4`, `docx4-cli` | `#![forbid(unsafe_code)]` |
| **WebAssembly ABI** | `docx4-wasm` (`32` C-ABI exports) | `cfg_attr(not(wasm32), forbid(unsafe_code))` (`0` `unsafe`) |

</details>

## Development

```bash
# Run the complete local build, audit, test, visual gate, and WASM pipeline
./scripts/build_all.sh

# Or run individual gates directly:
python3 scripts/audit_genuine_loc.py --strict
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
DOCX4_FONT_DIR=assets/fonts cargo test --workspace --all-targets --locked
DOCX4_FONT_DIR=assets/fonts cargo test --workspace --doc --locked

# External 150-DPI visual parity gate (25 real corpus docs + per-document floors)
DOCX4_FONT_DIR=assets/fonts python3 scripts/visual_parity_writer.py --cli ./target/release/docx4 --dpi 150 --strict-pages --min-ssim 0.92 --min-w16 97.5 --min-fg-w16 22.0 --min-ink-iou 0.38 --min-doc-ssim 0.65 --min-doc-w16 90.0 --min-doc-fg-w16 1.5 --min-doc-ink-iou 0.06

# Corpus feature matrix & benchmark regression gates
python3 scripts/corpus_feature_matrix.py --check
python3 scripts/check_bench_regression.py --cli ./target/release/docx4 --baseline docs/bench-baseline.json --iterations 3
```

- **Structural hygiene & API surface gates.** `python3 scripts/audit_genuine_loc.py --strict` enforces zero external `Cargo.lock` dependencies, `#![forbid(unsafe_code)]`, zero production `.unwrap()`/`.expect()`/`todo!()`, genuine module wiring, SHA-256 verification of all 453 corpus fixtures, and README brand sanitization. `scripts/public_api_snapshot.py --check` pins the public API snapshot (`4,703` items / `2,053 pub fn` across 31 publishable crates).
- **Static analysis, coverage floor, fuzzing, and security scanning.** CI runs an unconditional `cargo-llvm-cov` coverage floor (`--fail-under-lines 55 --fail-under-regions 50`, independent of optional SonarCloud upload), `cargo-deny` (`deny.toml`), isolated `cargo-fuzz` libFuzzer smoke targets under `fuzz/`, Trivy vulnerability/secret/misconfiguration scans (`trivy.yaml`), and pinned Semgrep SAST over Rust, JavaScript, secrets, and GitHub Actions (`.github/workflows/security.yml`) with every workflow action pinned to a 40-character commit SHA.
- **Releases.** Tagged releases (`v*`) build 4 native targets, deterministic `docx4_wasm.wasm` + `PROVENANCE.json`, CycloneDX SBOM, and `SHA256SUMS.txt` attached to GitHub Releases (`.github/workflows/release.yml`).

## Documentation

- [docs/ARCHITECTURE_SPEC.md](docs/ARCHITECTURE_SPEC.md) — 33-crate DAG, supported specifications, and phase index
- [docs/PIXEL_PARITY_REPORT.md](docs/PIXEL_PARITY_REPORT.md) — `0-LSB` Native/WASM parity, self-roundtrip gate, and 150-DPI 25-document real-corpus parity report
- [docs/CORPUS_FEATURE_MATRIX.md](docs/CORPUS_FEATURE_MATRIX.md) — Automated Feature × Sample coverage matrix across all 453 manifest fixtures
- [docs/bench-baseline.json](docs/bench-baseline.json) — Benchmark baseline enforced by `scripts/check_bench_regression.py`
- [fuzz/README.md](fuzz/README.md) — Isolated `cargo-fuzz` / libFuzzer targets (`fuzz_docx_open_save`, `fuzz_xml_parse`, `fuzz_docbin_open`, `fuzz_layout_render`)
- [docs/policy-decisions.md](docs/policy-decisions.md) — Durable engineering, security, CSPRNG, and CI/CD policy decisions
- [PROVENANCE.md](PROVENANCE.md) — Specification provenance and engineering attestation
- [web/README.md](web/README.md) — Local WebAssembly studio & browser SDK guide
- [CHANGELOG.md](CHANGELOG.md), [CONTRIBUTING.md](CONTRIBUTING.md), [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md), [SECURITY.md](SECURITY.md), [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)

## Feedback

Found a bug or a document edge case? [Open an issue](https://github.com/AquilaXk/docx4/issues/new/choose). Questions, ideas, and integration notes belong in [Discussions](https://github.com/AquilaXk/docx4/discussions).

## Sponsor

`docx4` is free and open source. Sponsorship supports ongoing specification coverage, layout fidelity work, and CI maintenance: [github.com/sponsors/AquilaXk](https://github.com/sponsors/AquilaXk).

### Supporters

Your name here — [become a sponsor](https://github.com/sponsors/AquilaXk).

## Security

Report vulnerabilities privately as described in [SECURITY.md](SECURITY.md). Do not open a public issue.

## License

`docx4` is dual-licensed under `MIT OR Apache-2.0` (see [LICENSE](LICENSE)).

- [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md): attribution and license notices for bundled fonts and permissively licensed black-box corpus fixtures pinned in [tests/corpus/MANIFEST.sha256.tsv](tests/corpus/MANIFEST.sha256.tsv).
