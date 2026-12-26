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
- **Legacy `[MS-DOC]` binary engine and format converters.** Full `nFib >= 0x00C1` (97–2003) and legacy `nFib < 0x00C1` (6.0/95) FIB, CLX/piece-table (`Prm0`/`Prm1`), FKP `PAPX`/`CHPX`/`SEPX`/`TAPX`, SPRM, `STSH`, `PlfLst`/`PlfLfo`, Escher/OfficeArt, Binary RC4 / CryptoAPI RC4 decryption, and `.doc` lowering. Verified across **454 SHA-256-pinned fixtures** (`281` `.docx` + `173` `.doc`) with `0` panics and 100% explicit classification (`162` valid `.doc` bridged + `3` encrypted + `8` malformed/pre-95 rejected fail-closed).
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

### Rust crate (`crates.io`, pre-publish `0.9`)

```toml
[dependencies]
docx4 = "0.9"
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
| **Native CLI vs WASM RGBA8 (`0-LSB`)** | **100.000% bit-exact (`0` differing pixels)** at 150 DPI with bundled permissive metric fonts (`Carlito`, `Caladea`, `LiberationSerif`) |
| **Self-Roundtrip Visual Gate (`init-sample`)** | **`0.0000%` mismatch**, SSIM **`1.000000`**, PSNR **`100.0 dB`** (gate `<= 2.0%`) |
| **PDF 1.7 Byte Reproducibility** | **Byte-identical** (`cmp -s out1.pdf out2.pdf`) |
| **454-Fixture SHA-256 Corpus (`281` `.docx` + `173` `.doc`)** | **`0` panics**, strict multi-part `save_bytes()` + **non-exempt core-part semantic canonical XML diff** + all-page `0-LSB` pixel check + `audit_relationships()` roundtrip, 100% `.doc` classification (`162` bridged + `3` encrypted + `8` malformed fail-closed) |
| **External Headless Roundtrip Reopen (52 stratified real docs)** | **52/52 PASS** (`44` `.docx` + `8` `.doc`), `0` core-part semantic XML diff errors, `100%` page count match, `pdftotext` + `pdftoppm` (`min .docx SSIM 0.9953`, `min .docx IoU 0.9809`), plus `3/3` post-edit `docx4 run` reopens |
| **External Headless Reference Ratchet (150 DPI, 52 stratified real docs / 68 pp)** | **Linux CI (`regression.yml`, Ubuntu `51874961617`)**: `52/52` pages, **`98.98%` W16**, **`0.9670` SSIM**, **`28.08%` FG `<=16`** (`>= 28.0%`), **`48.78%` FG `+/-1px`**, **`0.5068` Ink IoU** (`>= 0.46`), `min FG 2.42%` (`>= 2.2%`), `min IoU 0.0734` (`>= 0.07`) + monotonic baseline ratchet (`docs/visual-baseline.json`)<br>**macOS local (CoreText `hhea` delta on 12 Carlito docs)**: `52/52` pages, `98.96%` W16, `0.9651` SSIM, `23.86%` FG `<=16`, `37.48%` FG `+/-1px`, `0.4044` Ink IoU (`min FG 3.90%`, `min IoU 0.0931`) |
| **Incremental Tail Relayout (200 paragraphs)** | **`2.79 us`** median prefix/suffix COW relayout with `0` page-list divergence (`<= 2.0x` median-of-5 baseline gate in CI) |

<details>
<summary>External visual parity vs headless reference renderer (150 DPI, 52 stratified real corpus docs / 68 pages, 0 self-artifacts)</summary>

Measured against the headless reference renderer + `pdftoppm -r 150` via [`scripts/visual_parity_writer.py`](scripts/visual_parity_writer.py) on 52 stratified real corpus documents (self-generated artifacts excluded by default) with Linux CI-enforced aggregate floors, per-document floors, **and a monotonic per-document regression ratchet** against [`docs/visual-baseline.json`](docs/visual-baseline.json). See [docs/PIXEL_PARITY_REPORT.md](docs/PIXEL_PARITY_REPORT.md) and [docs/QUALITY_QUEUE.md](docs/QUALITY_QUEUE.md) for the complete dual-platform breakdown and prioritized worst-case queue.

- **Pages matched:** `52 / 52` (`100%`, 68 pages compared) on both Linux CI and macOS local
- **Linux CI-enforced measured (`regression.yml` / `profiles.linux`, Ubuntu `51874961617`):** `98.74%` exact, `98.98%` `<=16`, **`0.9670` SSIM**, **`28.08%` FG `<=16`** (`>= 28.0%` gate), **`48.78%` FG `+/-1px`**, **`0.5068` Ink IoU** (`>= 0.46` gate), **`0.5089` FG SSIM** (`min SSIM 0.6209`, `min W16 92.68%`, `min FG 2.42%`, `min IoU 0.0734`)
- **macOS local measured (`profiles.macos`, CoreText `hhea` delta on 12 Carlito docs):** `98.73%` exact, `98.96%` `<=16`, **`0.9651` SSIM**, `23.86%` FG `<=16`, `37.48%` FG `+/-1px`, `0.4044` Ink IoU (`min SSIM 0.6214`, `min W16 92.23%`, `min FG 3.90%`, `min IoU 0.0931`)

</details>

## Architecture

The workspace is structured as a strict, acyclic DAG of 33 pure-Rust crates: container/crypto primitives (`docx4-flate`, `docx4-cfb`, `docx4-opc`, `docx4-xml`, `docx4-crypto`) feed document models and converters (`docx4-model`, `docx4-docbin`, `docx4-formats`, `docx4-validate`), which drive typography, graphics, and rendering (`docx4-units`, `docx4-ttf`, `docx4-shaping`, `docx4-style`, `docx4-numbering`, `docx4-fields`, `docx4-proof`, `docx4-drawing`, `docx4-chart`, `docx4-omml`, `docx4-metafile`, `docx4-image`, `docx4-layout`, `docx4-render`, `docx4-pdf`), exposed through the engine, query optimizer, session/collaboration, CLI, MCP, and WebAssembly layers. See [docs/ARCHITECTURE_SPEC.md](docs/ARCHITECTURE_SPEC.md).

<details>
<summary>Repository layout</summary>

```
docx4/
├── assets/
│   ├── docx4-logo.svg          # Project SVG logo
│   └── fonts/                  # Permissively licensed Carlito, Caladea, LiberationSerif metric fonts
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
├── tests/corpus/               # 454 SHA-256-pinned permissive fixtures (MANIFEST.sha256.tsv)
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

# External 150-DPI visual parity ratchet (52 stratified real corpus docs + per-doc baseline, Linux CI floors)
DOCX4_FONT_DIR=assets/fonts python3 scripts/visual_parity_writer.py --cli ./target/release/docx4 --dpi 150 --workers 4 --strict-pages --baseline docs/visual-baseline.json --baseline-profile linux --max-ssim-drop 0.015 --max-w16-drop 0.5 --max-fg-drop 1.5 --max-iou-drop 0.02 --min-ssim 0.95 --min-w16 98.5 --min-fg-w16 28.0 --min-ink-iou 0.46 --min-doc-ssim 0.60 --min-doc-w16 91.0 --min-doc-fg-w16 2.2 --min-doc-ink-iou 0.07

# External headless roundtrip reopen, feature matrix & benchmark regression gates (<= 2.0x)
DOCX4_FONT_DIR=assets/fonts python3 scripts/corpus_roundtrip_reopen.py --cli ./target/release/docx4 --workers 4
python3 scripts/corpus_feature_matrix.py --check
python3 scripts/check_bench_regression.py --cli ./target/release/docx4 --baseline docs/bench-baseline.json --iterations 5 --samples 5 --warmup 1 --max-ratio 2.0
```

- **Structural hygiene & API surface gates.** `python3 scripts/audit_genuine_loc.py --strict` enforces zero external `Cargo.lock` dependencies, `#![forbid(unsafe_code)]`, zero production `.unwrap()`/`.expect()`/`todo!()`, genuine module wiring, SHA-256 verification of all 454 corpus fixtures, and README brand sanitization. `scripts/public_api_snapshot.py --check` pins the public API snapshot (`4,708` items across 31 publishable crates), and `scripts/run_semver_checks.sh` enforces a non-bypass `CHANGELOG.md` + `Cargo.toml` SemVer guard on `docs/api/semver-baseline.txt`.
- **Static analysis, coverage floor, fuzzing, and security scanning.** CI runs an unconditional `cargo-llvm-cov` coverage floor (`--fail-under-lines 55 --fail-under-regions 50`, independent of optional SonarCloud upload), `cargo-deny` (`deny.toml`), isolated `cargo-fuzz` libFuzzer smoke targets under `fuzz/`, Trivy vulnerability/secret/misconfiguration scans (`trivy.yaml`), and pinned Semgrep SAST over Rust, JavaScript, secrets, and GitHub Actions (`.github/workflows/security.yml`) with every workflow action pinned to a 40-character commit SHA.
- **Releases.** Tagged releases (`v*`) build 4 native targets, deterministic `docx4_wasm.wasm` + `PROVENANCE.json`, CycloneDX SBOM, and `SHA256SUMS.txt` attached to GitHub Releases (`.github/workflows/release.yml`).

## Documentation

- [docs/ARCHITECTURE_SPEC.md](docs/ARCHITECTURE_SPEC.md) — 33-crate DAG, supported specifications, and phase index
- [docs/CRATE_GRAPH.md](docs/CRATE_GRAPH.md) — Publishable crate boundaries and `docx4-validate` surface audit
- [docs/PIXEL_PARITY_REPORT.md](docs/PIXEL_PARITY_REPORT.md) — `0-LSB` Native/WASM parity, 52-doc 3-layer reopen gate, and dual-platform 150-DPI visual ratchet report
- [docs/QUALITY_QUEUE.md](docs/QUALITY_QUEUE.md) — Linux vs macOS OpenType vertical metrics root cause, Round 3 lifts, and prioritized worst-case quality queue
- [docs/visual-baseline.json](docs/visual-baseline.json) — Per-document 150-DPI SSIM, W16, FG `<=16`, and Ink IoU ratchet baseline
- [docs/CORPUS_FEATURE_MATRIX.md](docs/CORPUS_FEATURE_MATRIX.md) — Automated DOM Feature × Sample coverage matrix across all 454 manifest fixtures (`>= 1` on all 25 features)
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
