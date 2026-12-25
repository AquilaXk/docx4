<h1 align="center">docx4</h1>

<p align="center">
  Clean-room, zero-dependency ECMA-376 WordprocessingML (<code>.docx</code>) and <code>[MS-DOC]</code> CFBF binary (<code>.doc</code>) document engine in Rust and WebAssembly.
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
  <a href="#npm--webassembly-sdk"><b>npm SDK</b></a> ·
  <a href="#architecture"><b>Architecture</b></a> ·
  <a href="#development"><b>Development</b></a> ·
  English | <a href="README.ko.md">한국어</a>
</p>

`docx4` parses, validates, lays out, edits, rasterizes, and exports `.docx` and legacy `.doc` documents with **zero external Rust crates** and **zero runtime npm dependencies**. The workspace spans **33 crates** (`238,758` production code LOC, `937` passing tests, `0` `unsafe` blocks on every target) and ships both a native CLI and the `@aquilaxk/docx4-wasm` browser and Node.js package.

## Highlights

- **Zero-dependency clean-room Rust.** `0` external crates in `Cargo.lock`, `#![forbid(unsafe_code)]` across all 32 native crates (`cfg_attr(not(target_arch = "wasm32"), forbid(unsafe_code))` on `docx4-wasm` with `0` `unsafe` blocks on every target), `0` production `.unwrap()` / `.expect()` / `todo!()`, `0` `pub fn -> Result<_, String>`, and `39/39` `#[non_exhaustive]` error types.
- **Fail-closed OPC, SWAR XML, and cryptography.** Pure-Rust RFC 1951/1950 DEFLATE/zlib (`docx4-flate`) and OLE2/CFB (`docx4-cfb`), ZIP64 LFH/CD equivalence and overlap detection, streaming decompression-ratio budgets, SSRF/beacon quarantine (`Docx::warnings()`), 8-byte `u64` SWAR UTF-8 and XML 1.0 delimiter scanning, W3C Exc-C14N, Merkle DOM diff/patch, `[MS-OFFCRYPTO]` Agile 4.4 / Standard 4.2 encryption with mandatory `<dataIntegrity>`, and full ECMA-376 validation with SARIF 2.1.0 output and surgical auto-repair.
- **Legacy `[MS-DOC]` binary engine and format converters.** Full `nFib >= 0x00C1` (97–2003) and legacy `nFib < 0x00C1` (6.0/95) FIB, CLX/piece-table (`Prm0`/`Prm1`), FKP `PAPX`/`CHPX`/`SEPX`/`TAPX`, SPRM, `STSH`, `PlfLst`/`PlfLfo`, Escher/OfficeArt, Binary RC4 / CryptoAPI RC4 decryption, and `.doc` lowering. Verified across **453 SHA-256-pinned fixtures** (`280` `.docx` + `173` `.doc`) with `0` panics and 100% explicit classification (`162` valid `.doc` bridged + `3` encrypted + `8` malformed/pre-95 rejected fail-closed). Bidirectional converters cover Flat OPC XML, WordML 2003, RTF, HTML5/CSS, GFM Markdown, ODT, JSON AST, and plain text.
- **Full typesetting, shaping, proofing, and incremental layout.** All 22 layout subsystems wired into `layout_document` / `layout_document_incremental`: UAX #14 line breaking, CJK Kinsoku Shori, UAX #9 BiDi, Arabic/Syriac/N'Ko joining and Kashida, Indic/SEA/Hangul shaping, UAX #50 vertical `tbRl`, Ruby, Liang hyphenation trie, Knuth-Plass line breaking, drop caps, balanced multi-columns, footnotes/endnotes, `w:trHeight`/`tblHeader`/`cantSplit`/`vMerge` table splitting, floating wrap polygons, 64-bit bit-packed style cascade masks, and prefix/suffix COW incremental relayout (`2.46 us` median tail relayout on 200 paragraphs). Includes `docx4-proof` (Hunspell morphology, BK-tree + QWERTY ranker, Korean Hangul Jamo/Batchim phonology/Josa/spacing checker, English grammar rules).
- **DrawingML, ChartML/ChartEx, OMML, 4x AA rasterizer, and PDF 1.7.** 17-op ECMA-376 guide formula VM, preset geometry evaluators, Hanan-grid A\* connector routing, 9 SmartArt solvers, ChartML/ChartEx statistical trendlines and axes, TeX-style OMML math with OpenType `MATH` table constants, pure-Rust 4x AA tile-pool rasterizer (`0-LSB` determinism across 1T/4T/8T pools, Morton glyph atlas, `COLR`/`CPAL`, EMF/EMF+/WMF/PICT), and PDF 1.7 exporter with TrueType/CFF subsetting, `/ToUnicode`, ICC v2.1 sRGB `/OutputIntents`, AcroForm widgets, and PDF/UA-1 / PDF/A-2b validation.
- **WebAssembly engine and browser SDK (`@aquilaxk/docx4-wasm`).** Deterministic `wasm32-unknown-unknown` `cdylib` (`31` C-ABI exports, `--remap-path-prefix` with `0` host paths), Canvas2D and WebGPU renderers, React/Vue/Custom Element adapters, origin-guarded (`isUsableParentOrigin`) MessagePort host shell embed RPC, `host-fonts-v1`, fail-closed `PROVENANCE.json`, and **100% `0-LSB` pixel parity** against native CLI renders.
- **Cost-based query optimizer and command engine.** `DocQueryOptimizer` selects across `LinearScan`, `Bloom256FilterScan`, `InvertedIndexPushdown` (Okapi BM25), `IntervalTreeRangeLookup`, `SpatialGridLookup`, and `CachedStyleLookup` with `explain_plan()`. `docx4-engine` dispatches all `688/688` registered commands (`0` `UnsupportedCommand`), alongside fluent builders, transactional `EditSession`, Myers LCS diff/3-way merge, WCAG 2.1 AA / PDF/UA-1 audit, and `render_template`.

## Quick start

Requirements: Rust 1.88 or newer (MSRV) for the native workspace and CLI, and Node.js 24 or newer for `@aquilaxk/docx4-wasm` and the browser studio.

### Rust CLI

```bash
git clone https://github.com/AquilaXk/docx4.git
cd docx4
cargo build --release --locked -p docx4-cli --bin docx4
```

All CLI flags (`--dpi`, `--password`, `--json`, `--threads`, `--selector`) work in any argument position:

```bash
./target/release/docx4 validate      document.docx --strict --sarif
./target/release/docx4 inspect       document.docx --json
./target/release/docx4 render        document.docx out/pages --dpi 150 --threads 4
./target/release/docx4 pdf           document.docx out/document.pdf
./target/release/docx4 diff          before.docx after.docx --json
./target/release/docx4 convert-doc   legacy.doc converted.docx
./target/release/docx4 explain-query document.docx --selector 'p:contains("Clause")' --json
./target/release/docx4 bench         document.docx --iterations 5 --dpi 150
```

### npm package & browser studio

```bash
npm install @aquilaxk/docx4-wasm
```

To run the local COOP/COEP + CSP-safe browser studio from this repository:

```bash
npm run dev   # starts web/dev-server.mjs with strict CSP and cross-origin isolation
```

## npm & WebAssembly SDK

`@aquilaxk/docx4-wasm` ships zero-dependency ESM modules, TypeScript declarations, and the compiled `docx4_wasm.wasm` engine with subpath exports for `./bridge`, `./canvas2d`, `./webgpu`, `./embed/protocol`, `./embed/host-fonts`, `./adapters/react`, `./adapters/vue`, `./adapters/custom-element`, `./wasm`, and `./provenance`. See [web/README.md](web/README.md) for the full SDK guide.

```ts
import { Canvas2dPageRenderer, Docx4WasmBridge } from "@aquilaxk/docx4-wasm";

const bridge = await Docx4WasmBridge.load();
const session = bridge.createBlank();

session.appendParagraph("Quarterly Engineering Report", "Heading1");
session.appendParagraph("Deterministic layout and rendering in WebAssembly.");

const frame = session.renderPageRgba(0, 150);
const renderer = new Canvas2dPageRenderer(canvas);
renderer.present(frame, session.getState().caret);

const pdfBytes = session.exportPdf();
const docxBytes = session.exportDocx();

renderer.dispose();
session.close();
```

## Architecture

The workspace is structured as a strict, acyclic DAG of 33 pure-Rust crates: container/crypto primitives (`docx4-flate`, `docx4-cfb`, `docx4-opc`, `docx4-xml`, `docx4-crypto`) feed document models and converters (`docx4-model`, `docx4-docbin`, `docx4-formats`, `docx4-validate`), which drive typography, graphics, and rendering (`docx4-units`, `docx4-ttf`, `docx4-shaping`, `docx4-style`, `docx4-numbering`, `docx4-fields`, `docx4-proof`, `docx4-drawing`, `docx4-chart`, `docx4-omml`, `docx4-metafile`, `docx4-image`, `docx4-layout`, `docx4-render`, `docx4-pdf`), exposed through the engine, query optimizer, session/collaboration, CLI, MCP, and WebAssembly layers.

<details>
<summary>Repository layout</summary>

```
docx4/
├── crates/
│   ├── docx4/                  # High-level Rust SDK, builders, diff/merge, corpus runner, examples
│   ├── docx4-cli/              # Flag-order-independent CLI (validate, inspect, render, pdf, diff, convert-doc)
│   ├── docx4-wasm/             # wasm32-unknown-unknown cdylib (31 C-ABI exports, 0 unsafe)
│   ├── docx4-flate/, docx4-cfb/, docx4-opc/, docx4-xml/, docx4-crypto/, docx4-validate/
│   ├── docx4-model/, docx4-docbin/, docx4-formats/, docx4-units/, docx4-style/, docx4-numbering/
│   ├── docx4-ttf/, docx4-shaping/, docx4-fields/, docx4-proof/, docx4-layout/
│   ├── docx4-drawing/, docx4-chart/, docx4-omml/, docx4-metafile/, docx4-image/
│   ├── docx4-render/, docx4-pdf/
│   └── docx4-query/, docx4-engine/, docx4-session/, docx4-collab/, docx4-mcp/, docx4-zotero/
├── web/                        # @aquilaxk/docx4-wasm package (src/, embed/, dist/, tests/, PROVENANCE.json)
├── assets/fonts/               # Permissively licensed metric-compatible fonts for deterministic tests
├── tests/corpus/               # 453 SHA-256-pinned permissive fixtures (MANIFEST.sha256.tsv)
├── scripts/                    # Clean-room LOC audit and external visual parity harness
├── docs/                       # Architecture notes and phase benchmark reports
└── .github/workflows/          # CI, Security (Trivy/Semgrep), Regression, and Release (OIDC npm)
```

</details>

<details>
<summary>Workspace crates & verified metrics (33 crates, 568 <code>.rs</code> files, 238,758 prod LOC, 937 tests)</summary>

| Crate | Rust Files | Prod Code LOC | Test Code LOC | `#[test]` | Unsafe Policy |
| :--- | ---: | ---: | ---: | ---: | :--- |
| `docx4` | 11 | 2,622 | 2,634 | 31 | `#![forbid(unsafe_code)]` |
| `docx4-cfb` | 2 | 920 | 236 | 11 | `#![forbid(unsafe_code)]` |
| `docx4-chart` | 8 | 7,295 | 950 | 25 | `#![forbid(unsafe_code)]` |
| `docx4-cli` | 2 | 763 | 296 | 2 | `#![forbid(unsafe_code)]` |
| `docx4-collab` | 7 | 5,453 | 935 | 21 | `#![forbid(unsafe_code)]` |
| `docx4-crypto` | 12 | 4,017 | 710 | 20 | `#![forbid(unsafe_code)]` |
| `docx4-docbin` | 22 | 10,402 | 1,148 | 34 | `#![forbid(unsafe_code)]` |
| `docx4-drawing` | 9 | 7,086 | 748 | 19 | `#![forbid(unsafe_code)]` |
| `docx4-engine` | 39 | 15,897 | 2,336 | 42 | `#![forbid(unsafe_code)]` |
| `docx4-fields` | 8 | 3,734 | 505 | 16 | `#![forbid(unsafe_code)]` |
| `docx4-flate` | 3 | 730 | 243 | 19 | `#![forbid(unsafe_code)]` |
| `docx4-formats` | 23 | 12,350 | 1,200 | 39 | `#![forbid(unsafe_code)]` |
| `docx4-image` | 18 | 8,021 | 957 | 27 | `#![forbid(unsafe_code)]` |
| `docx4-layout` | 49 | 15,981 | 2,425 | 48 | `#![forbid(unsafe_code)]` |
| `docx4-mcp` | 6 | 1,372 | 194 | 5 | `#![forbid(unsafe_code)]` |
| `docx4-metafile` | 20 | 9,865 | 1,781 | 40 | `#![forbid(unsafe_code)]` |
| `docx4-model` | 11 | 6,050 | 1,923 | 21 | `#![forbid(unsafe_code)]` |
| `docx4-numbering` | 6 | 2,080 | 490 | 16 | `#![forbid(unsafe_code)]` |
| `docx4-omml` | 16 | 8,816 | 1,238 | 21 | `#![forbid(unsafe_code)]` |
| `docx4-opc` | 23 | 6,247 | 2,798 | 47 | `#![forbid(unsafe_code)]` |
| `docx4-pdf` | 28 | 10,938 | 2,112 | 40 | `#![forbid(unsafe_code)]` |
| `docx4-proof` | 20 | 8,482 | 1,017 | 44 | `#![forbid(unsafe_code)]` |
| `docx4-query` | 8 | 4,703 | 705 | 23 | `#![forbid(unsafe_code)]` |
| `docx4-render` | 11 | 4,970 | 1,174 | 24 | `#![forbid(unsafe_code)]` |
| `docx4-session` | 5 | 4,389 | 827 | 22 | `#![forbid(unsafe_code)]` |
| `docx4-shaping` | 20 | 9,173 | 974 | 55 | `#![forbid(unsafe_code)]` |
| `docx4-style` | 7 | 4,618 | 963 | 19 | `#![forbid(unsafe_code)]` |
| `docx4-ttf` | 21 | 12,607 | 1,432 | 22 | `#![forbid(unsafe_code)]` |
| `docx4-units` | 17 | 5,661 | 1,824 | 46 | `#![forbid(unsafe_code)]` |
| `docx4-validate` | 106 | 36,251 | 3,030 | 84 | `#![forbid(unsafe_code)]` |
| `docx4-wasm` | 1 | 1,038 | 187 | 4 | `cfg_attr(not(wasm32), forbid(unsafe_code))` (`0` `unsafe`) |
| `docx4-xml` | 19 | 5,566 | 1,668 | 46 | `#![forbid(unsafe_code)]` |
| `docx4-zotero` | 4 | 661 | 168 | 4 | `#![forbid(unsafe_code)]` |
| **Total (33 crates)** | **562** | **238,758** | **39,828** | **937** | **32 forbid + 1 cfg_attr wasm32 (0 unsafe)** |

Plus `2,600` code LOC across 6 files in `crates/docx4/examples/` (`281,186` total non-blank/non-comment Rust code LOC; `230,028` algorithmic + `9,112` spec tables per `audit_genuine_loc.py`; `16.68%` test/prod code ratio; max `src/` file `1,994 <= 2,000` LOC).

</details>

<details>
<summary>External visual parity vs headless reference renderer (150 DPI, 19 docs / 29 pages)</summary>

Measured directly against the headless reference renderer + `pdftoppm -r 150` via [`scripts/visual_parity_writer.py`](scripts/visual_parity_writer.py) with CI-enforced gates (`--strict-pages --min-ssim 0.90 --min-w16 96.0 --min-fg-w16 17.0`):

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

## Development

```bash
# Rust workspace test suite (937 tests across 33 crates, including 453-doc corpus)
DOCX4_FONT_DIR=assets/fonts RUSTFLAGS="-D warnings" cargo test --locked --workspace --no-fail-fast

# Formatting, strict Clippy, rustdoc, and benchmarks
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
cargo bench --workspace --locked

# Clean-room LOC, zero-dependency, unsafe-free, and corpus SHA-256 audit
python3 scripts/audit_genuine_loc.py --strict

# WebAssembly build + npm SDK verification (0-LSB parity, provenance, tarball, CSP dev server)
RUSTFLAGS="--remap-path-prefix=$PWD=/workspace" cargo build --release --locked -p docx4-wasm --target wasm32-unknown-unknown
cp target/wasm32-unknown-unknown/release/docx4_wasm.wasm web/docx4_wasm.wasm
npm run build && npm run verify:provenance && npm test && npm run pack:check && node web/dev-server.mjs --check

# External 150-DPI visual parity gate
DOCX4_FONT_DIR=assets/fonts python3 scripts/visual_parity_writer.py --cli ./target/release/docx4 --dpi 150 --strict-pages --min-ssim 0.90 --min-w16 96.0 --min-fg-w16 17.0
```

- **Clean-room audit.** `python3 scripts/audit_genuine_loc.py --strict` enforces zero external `Cargo.lock` dependencies, `#![forbid(unsafe_code)]`, zero production `.unwrap()`/`.expect()`/`todo!()`, genuine module wiring, SHA-256 verification of all 453 corpus fixtures, and README brand sanitization. See [CLEANROOM_PROVENANCE.md](CLEANROOM_PROVENANCE.md).
- **Static analysis and security scanning.** CI runs SonarCloud coverage and quality gates (`sonar-project.properties`), Trivy vulnerability/secret/misconfiguration scans (`trivy.yaml`), and pinned Semgrep SAST over Rust, JavaScript, secrets, and GitHub Actions (`.github/workflows/security.yml`).
- **Release and npm publishing.** Tagged releases (`v*`) build 4 native targets, CycloneDX SBOM, and `SHA256SUMS.txt`, and publish `@aquilaxk/docx4-wasm` via npm OIDC Trusted Publishing with Sigstore provenance (`.github/workflows/release.yml`).
- **Contributing and changelog.** See [CONTRIBUTING.md](CONTRIBUTING.md), [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md), and [CHANGELOG.md](CHANGELOG.md).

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
