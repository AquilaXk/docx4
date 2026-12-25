# Changelog

All notable changes to `docx4` are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.7.0] - 2026-12-25

### Added

- **33-crate zero-dependency Rust workspace** (`238,758` prod code LOC, `39,828` test code LOC, `937` passing tests, `0` external crates in `Cargo.lock`, `#![forbid(unsafe_code)]` across all native crates, `0` `unsafe` blocks on every target).
- **Full ECMA-376 WordprocessingML & `[MS-DOC]` CFBF binary coverage**: pure-Rust DEFLATE/zlib (`docx4-flate`), OLE2/CFB (`docx4-cfb`), ZIP64/OPC (`docx4-opc`), SWAR XML (`docx4-xml`), `[MS-OFFCRYPTO]` Agile 4.4 / Standard 4.2 encryption (`docx4-crypto`), legacy `.doc` 97–2003 & 6.0/95 lowering (`docx4-docbin`), and bidirectional converters (`docx4-formats`).
- **Complete layout, shaping, graphics, rasterization & PDF 1.7 pipeline**: 22 wired typesetting subsystems (`docx4-layout`), UAX #9/14/29/50 shaping (`docx4-shaping`), 17-op DrawingML VM & SmartArt (`docx4-drawing`), ChartML & ChartEx statistical engine (`docx4-chart`), TeX-style OMML math (`docx4-omml`), deterministic 4x AA tile-pool rasterizer (`docx4-render`), and PDF 1.7 / PDF/UA-1 / PDF/A-2b exporter (`docx4-pdf`).
- **WebAssembly engine & browser package (`@aquilaxk/docx4-wasm`)**: deterministic `wasm32-unknown-unknown` `cdylib` (`31` C-ABI exports, `--remap-path-prefix`, `0` host paths), real layout-derived `getCaretRect`, origin-guarded `MessagePort` embed handshake, Canvas2D & WebGPU renderers, React/Vue/Custom Element adapters, `host-fonts-v1`, Fail-Closed `PROVENANCE.json`, and 100% `0-LSB` pixel parity against native CLI renders.
- **Command engine, collaboration & query optimizer**: 688 live commands (`docx4-engine`), cost-based `DocQueryOptimizer` (`docx4-query`), Jupiter OT & selective undo (`docx4-collab`), Korean 2-Beolsik IME & delta `UndoTree` (`docx4-session`), MCP server (`docx4-mcp`), citation bridge (`docx4-zotero`), and flag-order-independent CLI (`docx4-cli`).
- **453-document SHA-256-pinned black-box corpus & external visual parity harness**: 100% explicit classification across `280` `.docx` + `173` `.doc` fixtures and CI-enforced 150-DPI visual parity gates via `scripts/visual_parity_writer.py`.
- **DevSecOps CI/CD & release automation**: Trivy vulnerability/secret/misconfig scanning, Semgrep SAST, SonarCloud coverage & quality gate, 4-target native release binaries, CycloneDX SBOM, `SHA256SUMS.txt`, and OIDC-provenance npm publishing.

### Changed

- Hardened all `39/39` public crate error types with `#[non_exhaustive]` and eliminated all `pub fn -> Result<_, String>` signatures.
- Upgraded `docx4-wasm` embed handshake with strict `isUsableParentOrigin` origin validation and real layout-derived caret coordinates.
- Enforced strict Fail-Closed provenance verification in CI and release workflows without circular regeneration.
