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
  <a href="https://www.npmjs.com/package/@aquilaxk/docx4-wasm"><img alt="npm" src="https://img.shields.io/npm/v/@aquilaxk/docx4-wasm?style=flat-square&logo=npm"></a>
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

`docx4` parses, validates, lays out, edits, rasterizes, and exports `.docx` and legacy `.doc` documents with **zero external Rust crates** and **zero runtime npm dependencies**. The workspace spans **33 pure-Rust crates** (`0` `unsafe` blocks on every target, `0` external crates in `Cargo.lock`) and ships both a 19-subcommand native CLI and the `@aquilaxk/docx4-wasm` browser and Node.js package.

## Highlights

- **Zero-dependency pure Rust.** `0` external crates in `Cargo.lock`, `#![forbid(unsafe_code)]` across all 32 native crates (`cfg_attr(not(target_arch = "wasm32"), forbid(unsafe_code))` on `docx4-wasm` with `0` `unsafe` blocks on every target), `0` production `.unwrap()` / `.expect()` / `todo!()`, `0` `pub fn -> Result<_, String>`, and `39/39` `#[non_exhaustive]` error types.
- **Fail-closed OPC, SWAR XML, and cryptography.** Pure-Rust RFC 1951/1950 DEFLATE/zlib (`docx4-flate`) and OLE2/CFB (`docx4-cfb`), ZIP64 LFH/CD equivalence and overlap detection, streaming decompression-ratio budgets, SSRF/beacon quarantine (`Docx::warnings()`), 8-byte `u64` SWAR UTF-8 and XML 1.0 delimiter scanning, W3C Exc-C14N, Merkle DOM diff/patch, `[MS-OFFCRYPTO]` Agile 4.4 / Standard 4.2 encryption with mandatory `<dataIntegrity>` and cross-platform CSPRNG (Unix `/dev/urandom`, Windows/non-Unix `std::RandomState`-seeded SHA-256 CTR-DRBG, WASM Web Crypto host seeding), and full ECMA-376 validation with SARIF 2.1.0 output and surgical auto-repair.
- **Legacy `[MS-DOC]` binary engine and format converters.** Full `nFib >= 0x00C1` (97–2003) and legacy `nFib < 0x00C1` (6.0/95) FIB, CLX/piece-table (`Prm0`/`Prm1`), FKP `PAPX`/`CHPX`/`SEPX`/`TAPX`, SPRM, `STSH`, `PlfLst`/`PlfLfo`, Escher/OfficeArt, Binary RC4 / CryptoAPI RC4 decryption, and `.doc` lowering. Verified across **453 SHA-256-pinned fixtures** (`280` `.docx` + `173` `.doc`) with `0` panics and 100% explicit classification (`162` valid `.doc` bridged + `3` encrypted + `8` malformed/pre-95 rejected fail-closed).
- **Full typesetting, shaping, proofing, and incremental layout.** All 22 layout subsystems wired live: UAX #14 line breaking, CJK Kinsoku Shori, UAX #9 BiDi, Arabic/Syriac/N'Ko joining and Kashida, Indic/SEA/Hangul shaping, UAX #50 vertical `tbRl`, Ruby, Liang hyphenation trie, Knuth-Plass line breaking, drop caps, balanced multi-columns, footnotes/endnotes, `w:trHeight`/`tblHeader`/`cantSplit`/`vMerge` table splitting, floating wrap polygons, 64-bit bit-packed style cascade masks, and prefix/suffix COW incremental relayout (`2.46 us` median tail relayout on 200 paragraphs). Includes `docx4-proof` (Hunspell morphology, BK-tree + QWERTY ranker, Korean Hangul Jamo/Batchim phonology/Josa/spacing checker, English grammar rules).
- **DrawingML, ChartML/ChartEx, OMML, 4x AA rasterizer, SVG 1.1, and PDF 1.7.** 17-op ECMA-376 guide formula VM, preset geometry evaluators, Hanan-grid A\* connector routing, 9 SmartArt solvers, ChartML/ChartEx statistical trendlines and axes, TeX-style OMML math with OpenType `MATH` table constants, pure-Rust 4x AA tile-pool rasterizer (`0-LSB` determinism across 1T/4T/8T pools, Morton glyph atlas, `COLR`/`CPAL`, EMF/EMF+/WMF/PICT), pure-Rust SVG 1.1 vector export, built-in `render-diff` visual comparator (mismatch %, MAE, RMSE, PSNR, 8x8 SSIM, diff PNG), and byte-reproducible PDF 1.7 exporter with TrueType/CFF subsetting, `/ToUnicode`, ICC v2.1 sRGB `/OutputIntents`, AcroForm widgets, and PDF/UA-1 / PDF/A-2b validation.
- **WebAssembly engine and browser SDK (`@aquilaxk/docx4-wasm`).** Deterministic `wasm32-unknown-unknown` `cdylib` (`32` C-ABI exports including `docx4_create_sample`, `--remap-path-prefix` with `0` host paths), Canvas2D and WebGPU renderers, React/Vue/Custom Element adapters, origin-guarded (`isUsableParentOrigin`) MessagePort host shell embed RPC, `host-fonts-v1`, fail-closed `PROVENANCE.json`, and **100% `0-LSB` pixel parity** against native CLI renders.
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

Requirements: Rust 1.88 or newer (MSRV) for the native workspace and CLI, and Node.js 24 or newer for `@aquilaxk/docx4-wasm` and the browser studio.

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

### Rust crate

```toml
[dependencies]
docx4 = { git = "https://github.com/AquilaXk/docx4" }
```

### npm package & WebAssembly SDK (`@aquilaxk/docx4-wasm`)

```bash
npm install @aquilaxk/docx4-wasm
```

```ts
import { Canvas2dPageRenderer, Docx4WasmBridge } from "@aquilaxk/docx4-wasm";

const bridge = await Docx4WasmBridge.load();
const session = bridge.createSample();

session.appendParagraph("Deterministic layout and rendering in WebAssembly.");

const frame = session.renderPageRgba(0, 150);
const renderer = new Canvas2dPageRenderer(canvas);
renderer.present(frame, session.getState().caret);

const pdfBytes = session.exportPdf();
const docxBytes = session.exportDocx();

renderer.dispose();
session.close();
```

To run the local COOP/COEP + CSP-safe browser studio from this repository:

```bash
npm run dev   # starts web/dev-server.mjs with strict CSP and cross-origin isolation
```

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
<summary>All 19 CLI subcommands, 32 WASM C-ABI exports &amp; 11 npm subpath exports</summary>

- **CLI (19):** `init-sample`, `validate`, `inspect`, `render`, `export-svg`, `render-diff`, `pdf`, `diff`, `convert-doc`, `explain-query`, `bench`, `convert`, `info`, `text`, `run`, `commands`, `parity`, `mcp`, plus the `docx4-zotero` citation bridge subcommand.
- **WASM C-ABI exports (32):** `memory`, `docx4_abi_version`, `docx4_alloc`, `docx4_dealloc`, `docx4_set_clock_unix_secs`, `docx4_seed_rng`, `docx4_register_font_bytes`, `docx4_font_count`, `docx4_clear_fonts`, `docx4_create_blank`, `docx4_create_sample`, `docx4_open_bytes`, `docx4_close_session`, `docx4_verify_bytes`, `docx4_page_count`, `docx4_render_page_rgba`, `docx4_render_rgba_ptr`, `docx4_render_rgba_width`, `docx4_render_rgba_height`, `docx4_exec_command_json`, `docx4_undo`, `docx4_redo`, `docx4_export_docx`, `docx4_export_pdf`, `docx4_export_html`, `docx4_export_markdown`, `docx4_output_ptr`, `docx4_output_len`, `docx4_get_state_json`, `docx4_read_paragraphs_json`, `docx4_last_error_ptr`, `docx4_last_error_len`.
- **`@aquilaxk/docx4-wasm` package exports (11):** `.`, `./bridge`, `./canvas2d`, `./webgpu`, `./embed/protocol`, `./embed/host-fonts`, `./adapters/react`, `./adapters/vue`, `./adapters/custom-element`, `./wasm`, `./provenance`. See [web/README.md](web/README.md).

</details>

## Benchmarks & Visual Parity

Full parity methodology and per-document metrics are documented in [docs/PIXEL_PARITY_REPORT.md](docs/PIXEL_PARITY_REPORT.md).

| Verification Gate | Verified Result |
| :--- | :--- |
| **Native CLI vs WASM RGBA8 (`0-LSB`)** | **100.000% bit-exact (`0` differing pixels)** at 150 DPI with bundled OFL Carlito fonts |
| **Self-Roundtrip Visual Gate (`init-sample`)** | **`0.0000%` mismatch**, SSIM **`1.000000`**, PSNR **`100.0 dB`** (gate `<= 2.0%`) |
| **PDF 1.7 Byte Reproducibility** | **Byte-identical** (`cmp -s out1.pdf out2.pdf`) |
| **453-Fixture SHA-256 Corpus (`280` `.docx` + `173` `.doc`)** | **`0` panics**, 100% explicit classification (`162` valid `.doc` bridged + `3` encrypted + `8` malformed fail-closed) |
| **External Headless Reference (150 DPI, 19 docs / 29 pp)** | **19/19 exact page counts**, **`96.65%` exact**, **`97.26%` `<=16`**, **`0.9107` SSIM**, **`18.64%` FG `<=16`** |
| **Incremental Tail Relayout (200 paragraphs)** | **`2.46 us`** median prefix/suffix COW relayout with `0` page-list divergence |

<details>
<summary>External visual parity vs headless reference renderer (150 DPI, 19 docs / 29 pages)</summary>

Measured against the headless reference renderer + `pdftoppm -r 150` via [`scripts/visual_parity_writer.py`](scripts/visual_parity_writer.py) with CI-enforced gates (`--strict-pages --min-ssim 0.90 --min-w16 96.0 --min-fg-w16 17.0`):

| Document (150 DPI) | Page | Pages (`docx4` / Ref) | Whole Exact | Whole `<=16` | Whole MAE | Whole SSIM | FG Exact | FG `<=16` | FG `+/-1px` | Ink IoU |
| :--- | :---: | :---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `docx4_phase5_reference.docx` | P1–P2 | **2 vs 2** | 90.43%–92.09% | 92.20%–92.82% | 7.55–9.78 | 0.7614–0.7679 | 20.86%–46.27% | 35.74%–50.12% | 37.17%–54.66% | 0.2867–0.5553 |
| `docx4_phase2_showcase.docx` | P1–P2 | **2 vs 2** | 88.19%–94.78% | 90.23%–95.80% | 6.11–11.07 | 0.7279–0.8511 | 6.78%–11.30% | 9.07%–21.64% | 12.15%–24.29% | 0.1391–0.2140 |
| `61745.docx` | P1 | **1 vs 1** | 91.89% | 92.26% | 7.16 | 0.7969 | 50.08% | 51.62% | 57.21% | 0.5863 |
| `chartex.docx` | P1–P3 | **3 vs 3** | 89.07%–94.70% | 89.73%–95.80% | 3.32–9.14 | 0.7538–0.8497 | 1.96%–9.66% | 4.33%–40.22% | 5.40%–44.42% | 0.1629–0.5116 |
| `DiffFirstPageHeadFoot.docx` | P1–P2 | **2 vs 2** | 98.84%–99.18% | 98.97%–99.24% | 1.22–1.56 | 0.9673–0.9717 | 2.12%–6.83% | 5.84%–13.31% | 13.71%–28.14% | 0.1514–0.2906 |
| `spec_shp-inline-shape-access.docx` | P1 | **1 vs 1** | 94.55% | 96.21% | 2.94 | 0.9307 | 2.69% | 19.56% | 24.30% | 0.4402 |
| `unit_having-images.docx` | P1 | **1 vs 1** | 93.79% | 96.29% | 2.38 | 0.9492 | 1.86% | 33.63% | 43.34% | 0.7641 |
| `spec_tbl-props.docx` | P1–P2 | **2 vs 2** | 99.52%–99.72% | 99.53%–99.72% | 0.71–1.07 | 0.9595–0.9731 | 25.12%–26.11% | 25.20%–27.32% | 42.61%–42.78% | 0.2515–0.2957 |
| `fixtures__insert_table__insert_table.docx` | P1 | **1 vs 1** | 99.64% | 99.66% | 0.78 | 0.9615 | 4.52% | 6.79% | 7.24% | 0.1356 |
| `FancyFoot.docx` | P1–P2 | **2 vs 2** | 98.67%–98.95% | 98.79%–99.00% | 1.71–2.04 | 0.9560–0.9631 | 1.04%–5.73% | 3.00%–11.37% | 7.51%–17.02% | 0.0775–0.1810 |
| `Headers.docx` | P1–P3 | **3 vs 3** | 99.96% | 99.96% | 0.06 | 0.9987–0.9989 | 3.56%–4.28% | 10.20%–10.64% | 21.41%–22.80% | 0.2332–0.2403 |
| `ComplexNumberedLists.docx` | P1 | **1 vs 1** | 98.93% | 99.05% | 1.44 | 0.9640 | 5.94% | 12.80% | 27.18% | 0.3020 |
| `fixtures__table_border__table_border.docx` | P1 | **1 vs 1** | 99.91% | 99.91% | 0.22 | 0.9860 | 31.39% | 31.39% | 31.67% | 0.3138 |
| `fixtures__nested_table__nested_table.docx` | P1 | **1 vs 1** | 99.65% | 99.66% | 0.85 | 0.9581 | 11.54% | 12.01% | 18.20% | 0.1256 |
| `Lists.doc` | P1–P2 | **2 vs 2** | 97.61%–99.35% | 97.82%–99.40% | 1.02–3.70 | 0.9015–0.9753 | 0.24%–2.62% | 2.94%–6.88% | 5.79%–8.58% | 0.0476–0.0734 |
| `47304.doc` | P1 | **1 vs 1** | 99.96% | 99.97% | 0.03 | 0.9994 | 9.51% | 27.41% | 46.21% | 0.6546 |
| `52420.doc` | P1 | **1 vs 1** | 94.09% | 94.65% | 10.00 | 0.6810 | 2.58% | 5.59% | 12.12% | 0.0995 |
| `56880.doc` | P1 | **1 vs 1** | 99.90% | 99.92% | 0.11 | 0.9989 | 27.42% | 35.57% | 54.33% | 0.6483 |
| `Bug44603.doc` | P1 | **1 vs 1** | 99.48% | 99.55% | 0.95 | 0.9635 | 0.18% | 1.96% | 4.42% | 0.0654 |
| **Aggregate (19 docs, 29 pages)** | **29 pp** | **19 / 19 (100%)** | **96.65%** | **97.26%** | — | **0.9107** | **11.52%** | **18.64%** | **26.01%** | **0.2849** |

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
├── web/                        # @aquilaxk/docx4-wasm package (src/, embed/, dist/, tests/, PROVENANCE.json)
├── tests/corpus/               # 453 SHA-256-pinned permissive fixtures (MANIFEST.sha256.tsv)
├── scripts/                    # build_all.sh, structural hygiene audit, external visual parity harness
├── docs/                       # Architecture spec, pixel parity report, policy decisions, phase benchmarks
└── .github/workflows/          # SHA-pinned CI, Security (Trivy/Semgrep), Regression, and Release (OIDC npm)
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

# External 150-DPI visual parity gate
DOCX4_FONT_DIR=assets/fonts python3 scripts/visual_parity_writer.py --cli ./target/release/docx4 --dpi 150 --strict-pages --min-ssim 0.90 --min-w16 96.0 --min-fg-w16 17.0
```

- **Structural hygiene audit.** `python3 scripts/audit_genuine_loc.py --strict` enforces zero external `Cargo.lock` dependencies, `#![forbid(unsafe_code)]`, zero production `.unwrap()`/`.expect()`/`todo!()`, genuine module wiring, SHA-256 verification of all 453 corpus fixtures, and README brand sanitization.
- **Static analysis and security scanning.** CI runs SonarCloud coverage and quality gates (`sonar-project.properties`), Trivy vulnerability/secret/misconfiguration scans (`trivy.yaml`), and pinned Semgrep SAST over Rust, JavaScript, secrets, and GitHub Actions (`.github/workflows/security.yml`) with every workflow action pinned to a 40-character commit SHA.
- **Release and npm publishing.** Tagged releases (`v*`) build 4 native targets, CycloneDX SBOM, and `SHA256SUMS.txt`, and publish `@aquilaxk/docx4-wasm` via npm OIDC Trusted Publishing with Sigstore provenance (`.github/workflows/release.yml`).

## Documentation

- [docs/ARCHITECTURE_SPEC.md](docs/ARCHITECTURE_SPEC.md) — 33-crate DAG, supported specifications, and phase index
- [docs/PIXEL_PARITY_REPORT.md](docs/PIXEL_PARITY_REPORT.md) — `0-LSB` Native/WASM parity, self-roundtrip gate, and 150-DPI external parity report
- [docs/policy-decisions.md](docs/policy-decisions.md) — Durable engineering, security, CSPRNG, and CI/CD policy decisions
- [PROVENANCE.md](PROVENANCE.md) — Specification provenance and engineering attestation
- [web/README.md](web/README.md) — `@aquilaxk/docx4-wasm` browser & Node.js SDK guide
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
