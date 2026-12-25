# Changelog

All notable changes to `docx4` are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.8.0] - 2026-12-26

### Breaking Changes

- **Typed AST & API boundary tightening across pre-1.0 crates (`0.7.0 -> 0.8.0`)**:
  - Extended `docx4_layout::MultiStoryContext` with `default_tab_stop_twip: i32` to honor `word/settings.xml` `<w:defaultTabStop>` across layout and line breaking.
  - Extended `docx4_docbin` binary lowering structs (`DocChpProps::char_spacing_twip`, `DocParagraph::para_mark_chp`, `DocTableRow::left_indent_twip`) to preserve `[MS-DOC]` `sprmCDxaSpace`, empty paragraph-mark formatting, and `sprmTDefTable` `rgdxaCenter[0]` table indents.
  - Tightened `DocumentSettings::serialize_settings_xml` to emit `w:adjustLineHeightInTable` inside `<w:compat>` and insert all upserted children in strict ECMA-376 Part 1 §17.15.1.78 `CT_Settings` sequence order.

### Added

- **52-document stratified visual parity ratchet (`docs/visual-baseline.json`)**: expanded the external 150-DPI headless reference suite from 25 to 52 real corpus documents (`.docx` + `.doc`, styles, tables, lists, headers/footers, notes, comments, drawings, charts, SmartArt, OMML math, multi-column, CJK/Cyrillic) with parallel worker execution and strict per-document baseline ratchet tolerances.
- **Bundled permissive metric-compatible reference fonts**: added `Caladea` (`Apache-2.0`) and `Liberation Serif` (`OFL-1.1`) alongside `Carlito` (`OFL-1.1`) in `assets/fonts/` and aligned Linux visual regression CI to eliminate cross-OS font version drift.
- **Clean-room OMML math corpus vector (`tests/corpus/docx4_cleanroom/omml_equations.docx`)**: 454-fixture SHA-256 manifest (`281` `.docx` + `173` `.doc`) with strict XML DOM feature detection in `scripts/corpus_feature_matrix.py` (removing substring over-counting and eliminating vacuous `>= 0` gates).
- **Canonical XML structural diff, all-page pixel roundtrip check & external headless reopen verifier**: upgraded `crates/docx4/tests/corpus_suite.rs` and added `scripts/corpus_roundtrip_reopen.py` wired into `.github/workflows/regression.yml`.
- **Seeded `libFuzzer` corpus & SemVer baseline policy guard**: populated `fuzz/corpus/<target>/` with real permissive seeds (with scheduled 60s extended fuzzing in `.github/workflows/security.yml`), tightened `scripts/check_bench_regression.py` to warm-up + median-of-5 with `<= 2.0x` ceiling, added `CHANGELOG.md` version-boundary verification to `scripts/run_semver_checks.sh`, and documented the 33-crate publishable graph and `docx4-validate` boundary in `docs/CRATE_GRAPH.md`.

### Fixed

- Fixed `[MS-DOCX]` `compatibilityMode <= 14` vs `15` table indent handling (`table_layout.rs`), right-margin tab wrapping, ECMA-376 `<w:ptab>` positional tabs, header/footer paragraph borders and spacing, centered/wide list marker placement, and deterministic vector fallback glyphs for Wingdings/Symbol list bullets across single-threaded, multi-threaded tile-pool, and WebAssembly renderers.

## [0.7.0] - 2026-12-25

### Added

- **33-crate zero-dependency Rust workspace** (`238,758` prod code LOC, `39,828` test code LOC, `937` passing tests, `0` external crates in `Cargo.lock`, `#![forbid(unsafe_code)]` across all native crates, `0` `unsafe` blocks on every target).
- **Full ECMA-376 WordprocessingML & `[MS-DOC]` CFBF binary coverage**: pure-Rust DEFLATE/zlib (`docx4-flate`), OLE2/CFB (`docx4-cfb`), ZIP64/OPC (`docx4-opc`), SWAR XML (`docx4-xml`), `[MS-OFFCRYPTO]` Agile 4.4 / Standard 4.2 encryption (`docx4-crypto`), legacy `.doc` 97–2003 & 6.0/95 lowering (`docx4-docbin`), and bidirectional converters (`docx4-formats`).
- **Complete layout, shaping, graphics, rasterization & PDF 1.7 pipeline**: 22 wired typesetting subsystems (`docx4-layout`), UAX #9/14/29/50 shaping (`docx4-shaping`), 17-op DrawingML VM & SmartArt (`docx4-drawing`), ChartML & ChartEx statistical engine (`docx4-chart`), TeX-style OMML math (`docx4-omml`), deterministic 4x AA tile-pool rasterizer (`docx4-render`), and PDF 1.7 / PDF/UA-1 / PDF/A-2b exporter (`docx4-pdf`).
- **WebAssembly engine & local browser studio (`web/`)**: deterministic `wasm32-unknown-unknown` `cdylib` (`32` C-ABI exports, `--remap-path-prefix`, `0` host paths), real layout-derived `getCaretRect`, origin-guarded `MessagePort` embed handshake, Canvas2D & WebGPU renderers, React/Vue/Custom Element adapters, `host-fonts-v1`, Fail-Closed `PROVENANCE.json`, and 100% `0-LSB` pixel parity against native CLI renders.
- **Command engine, collaboration & query optimizer**: 688 live commands (`docx4-engine`), cost-based `DocQueryOptimizer` (`docx4-query`), Jupiter OT & selective undo (`docx4-collab`), Korean 2-Beolsik IME & delta `UndoTree` (`docx4-session`), MCP server (`docx4-mcp`), citation bridge (`docx4-zotero`), and flag-order-independent CLI (`docx4-cli`).
- **453-document SHA-256-pinned black-box corpus & external visual parity harness**: 100% explicit classification across `280` `.docx` + `173` `.doc` fixtures and CI-enforced 150-DPI visual parity gates via `scripts/visual_parity_writer.py`.
- **DevSecOps CI/CD & release automation**: Trivy vulnerability/secret/misconfig scanning, Semgrep SAST, SonarCloud coverage & quality gate, 4-target native release binaries, CycloneDX SBOM, and `SHA256SUMS.txt`.

### Changed

- Hardened all `39/39` public crate error types with `#[non_exhaustive]` and eliminated all `pub fn -> Result<_, String>` signatures.
- Upgraded `docx4-wasm` embed handshake with strict `isUsableParentOrigin` origin validation and real layout-derived caret coordinates.
- Enforced strict Fail-Closed provenance verification in CI and release workflows without circular regeneration.
