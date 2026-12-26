# docx4 Workspace Crate Graph & Publish Boundaries

`docx4` is organized as a **33-crate pure-Rust workspace** (`0` external crates in root `Cargo.lock`, MSRV `1.88`, `#![forbid(unsafe_code)]` on all 32 native crates and `0` `unsafe` blocks on `wasm32`).

## 1. Publish Scope Summary

- **31 publishable library crates** (all workspace crates except `docx4-cli` and `docx4-wasm`), published in Kahn topological order via `scripts/publish_crates.sh` and guarded by `scripts/public_api_snapshot.py --check` + `scripts/run_semver_checks.sh`.
- **2 `publish = false` host/distribution crates**:
  - `docx4-cli`: native CLI binary distributed via GitHub Releases (4 platform targets).
  - `docx4-wasm`: `wasm32-unknown-unknown` `cdylib` (`32` C-ABI exports) consumed by the private local WebAssembly studio (`web/`, `"private": true`).

## 2. Layered Dependency Architecture

| Tier | Crates | Direct Internal Deps | Role |
| :--- | :--- | :---: | :--- |
| **Tier 0 (Foundation)** | `docx4-units`, `docx4-flate`, `docx4-cfb`, `docx4-xml`, `docx4-proof` | `0` | Fixed-point geometry (`Twip`/`Emu`/`HalfPt`), pure-Rust DEFLATE/zlib, OLE2 CFB container, SWAR XML parser/serializer, hyphenation & proofing. |
| **Tier 1 (Core Codecs & Graphics)** | `docx4-opc`, `docx4-crypto`, `docx4-image`, `docx4-metafile`, `docx4-ttf`, `docx4-numbering`, `docx4-fields`, `docx4-drawing`, `docx4-omml`, `docx4-chart` | `1–2` | ZIP64/OPC, `[MS-OFFCRYPTO]` Agile/Standard encryption, PNG/JPEG/BMP/GIF/TIFF/WebP, EMF/WMF, OpenType/SFNT/CFF/WOFF/`.odttf`, numbering, fields, DrawingML, OMML math, ChartML/ChartEx. |
| **Tier 2 (Document Model & Validation)** | `docx4-model`, `docx4-style`, `docx4-shaping`, `docx4-validate`, `docx4-collab` | `1–5` | Typed WordprocessingML AST & lossless round-trip serialization, 7-level style cascade, UAX #9/14/29/50 text shaping, empirical ECMA-376 package validation, Jupiter OT collaboration. |
| **Tier 3 (Binary Lowering, Layout & Export)** | `docx4-docbin`, `docx4-formats`, `docx4-query`, `docx4-layout`, `docx4-render`, `docx4-pdf`, `docx4-session` | `4–13` | `[MS-DOC]` 97–2003 & 6.0/95 lowering, bidirectional HTML/Markdown/RTF/ODT/EPUB/TXT converters, cost-based secondary index query engine, 22-subsystem pagination/layout, 4x AA tile-pool rasterizer, PDF 1.7/UA-1/A-2b exporter, IME/UndoTree editor session. |
| **Tier 4 (Engine & Integrations)** | `docx4-engine`, `docx4-zotero`, `docx4-mcp` | `3–13` | 688-command execution engine & ribbon catalog, citation bridge, JSON-RPC MCP server. |
| **Tier 5 (Facade & Hosts)** | `docx4` (publishable facade, `28` direct deps), `docx4-cli` (`publish = false`), `docx4-wasm` (`publish = false`) | `7–28` | Ergonomic public SDK (`Docx`, `DocxBuilder`, `prelude`), CLI binary, and WebAssembly C-ABI bridge. |

## 3. `docx4-validate` Audit & Surface Boundary

`docx4-validate` is the largest leaf-adjacent crate (`35,421` lines across `89` source files under `src/`, plus `3,320` lines across `13` integration test files under `tests/`, depending only on `docx4-opc` and `docx4-xml`). Its API boundary is intentionally narrow:

- **Documented public API (`61` items in `docs/api/public-api.snapshot.txt`)**: `validate_docx_bytes`, `validate_docx_with_profile`, `full_audit_docx_bytes`, `auto_repair_docx_bytes`, `compare_roundtrip_docx`, `recognize_document_bytes`, `ValidationReport`, `ValidationFinding`, `WordConformanceTier`, `ValidationProfile`, and rich/SARIF/JSON report formatters.
- **Modular internal layout (`78` `#[doc(hidden)]` rule modules + `10` private orchestration/contract modules, `0` unwired files, `0` `#[allow(dead_code)]`)**:
  - **Container & OPC integrity**: ZIP64/CFB admission, `[Content_Types].xml`, `.rels` graph, URI resolution (`uri_resolution`, reused by `docx4-opc` / `docx4`), part size/depth budgets, canonical package fingerprinting, and roundtrip fidelity diffing.
  - **WordprocessingML / DrawingML / OMML / ChartML grammars**: streaming FSM story validation, element contracts, enum domains, `mc:AlternateContent`, ID-space uniqueness, styles/numbering/header-footer/footnote/bookmark/hyperlink cross-references, field switch syntax, and math font/Unicode checks.
  - **Media, fonts, security & accessibility**: image/EXIF/ICC/DPI probes, `.odttf` font obfuscation & PANOSE/Unicode range checks, macro/VBA/signature checks, WCAG heading/alt-text/link audits, and deterministic auto-repair planning.
- **Deduplication & dead-code audit**: verified all 88 non-root source modules are wired into `lib.rs` and invoked by `validate_docx_bytes` / `deep_suite_orchestrator` or dedicated `tests/` suites; consolidated duplicated internal helpers (`collect_el_text`, `is_story_xml_part`, `tier_label`) in `lib.rs` / `differential_corpus_grader.rs` without altering the 61-item public facade.
