# docx4 Core Engine Architecture & Algorithmic Parity Roadmap

This document records the layered architecture, subsystem budgets, and spec-compliant engineering milestones for the self-contained `docx4` headless document engine (`33` workspace crates, `0` external Cargo dependencies, `#![forbid(unsafe_code)]`, `0` unwired modules, and `0` synthetic unrolled test shards).

## 1. Self-Contained Layered Architecture

Because `docx4` enforces zero external Cargo dependencies (`Cargo.lock` contains workspace crates only), every container, codec, typesetting, proofing, rendering, PDF, and protocol layer is implemented in-tree under `crates/`:

| Layer | `docx4` Crates | Responsibilities |
| :--- | :--- | :--- |
| **L0: Containers & XML** | `docx4-units`, `docx4-flate`, `docx4-cfb`, `docx4-xml`, `docx4-opc` | Fixed-point Twip/EMU/HalfPt units, RFC 1951/1950 DEFLATE/zlib, OLE2/CFB red-black container, SWAR UTF-8 + streaming XML pull parser, ZIP64 preflight & lenient OPC recovery |
| **L0: Validation** | `docx4-validate` (+ `docx4-recognizer`) | Streaming Transitional/Strict ECMA-376 grammar checks, BigTIFF/media boundary admission, 30 empirical calibration vectors, SARIF 2.1.0, surgical repair |
| **L1: Document Model & Graphics** | `docx4-model`, `docx4-style`, `docx4-numbering`, `docx4-fields`, `docx4-drawing`, `docx4-chart`, `docx4-omml` | COW AST, bit-packed style cascade, 9-level numbering, field/formula evaluator, 17-op DrawingML preset VM + SmartArt, ChartML/ChartEx statistical plots, TeX-style OMML math |
| **L1: Fonts & Shaping** | `docx4-ttf`, `docx4-shaping` | TrueType/OpenType/CFF/WOFF/ODTTF parser & subsetter, `OS/2`/`hhea` metrics, `METRIC_TWINS`, UAX #9 BiDi, UAX #14/29/50, Arabic/Indic/SEA/Hangul shaping |
| **L1: Proofing** | `docx4-proof` | Hunspell affix analyzer, Damerau-Levenshtein + BK-tree + QWERTY ranker, Korean Hangul jamo/josa/spacing checks, English grammar rules, binary dictionary packs |
| **L1: Raster & Vector Codecs** | `docx4-metafile`, `docx4-image` | EMF/EMF+/WMF/PICT vector interpreters, pure-Rust PNG (incl. Adam7), JPEG, TIFF/BigTIFF, GIF, BMP codecs under strict pixel/memory budgets |
| **L2: OOXML & Crypto** | `docx4`, `docx4-crypto` | Transitional & Strict OOXML R/W, `[MS-OFFCRYPTO]` Agile 4.4 / Standard 4.2 encryption, AES-GCM/CFB/KeyWrap, BigUint RSA, XML-DSig |
| **L2: Legacy Binary** | `docx4-docbin` | `[MS-DOC]` CFBF binary reader (`nFib >= 0x00C1` 97–2003 and legacy `nFib < 0x00C1` 6.0/95), CLX piece tables, FKP/SPRM, STSH, OfficeArt, Binary/CryptoAPI RC4 decryption, `.doc -> .docx` lowering |
| **L2: Multi-Format Converters** | `docx4-formats` | Bidirectional Flat OPC, WordML 2003, RTF, HTML5/CSS, GFM Markdown, ODT, JSON AST, and plain text converters |
| **L2: Typesetting & Pagination** | `docx4-layout` | All 22 layout subsystems wired live: UAX #14, Kinsoku, Liang hyphenation, Knuth-Plass, balanced columns, vertical `tbRl`, Ruby, BiDi/Kashida, drop caps, floating wrap polygons, table splitting, footnotes/endnotes, COW incremental relayout |
| **L3: Output Engines** | `docx4-pdf`, `docx4-render` | Pure-Rust PDF 1.7 exporter (TrueType/CFF subsetting, `/ToUnicode`, shadings, ICC, AcroForm, PDF/UA-1, PDF/A-2b) and 4x AA tile-pool rasterizer with `0-LSB` multi-thread determinism |
| **L4: Engine & Collaboration** | `docx4-engine`, `docx4-query`, `docx4-collab`, `docx4-session` | 688-command dispatcher, cost-based `DocQueryOptimizer` (`BitChunk64` + BM25 + spatial grid), Jupiter OT + selective undo, Korean 2-Beolsik IME, delta `UndoTree` |
| **L5: Protocols, CLI & WASM** | `docx4-mcp`, `docx4-zotero`, `docx4-cli`, `docx4-wasm` | MCP JSON-RPC server & path sandbox, citation bridge (`docx4-zotero`), flag-order-independent CLI, deterministic `wasm32-unknown-unknown` `cdylib` + `@aquilaxk/docx4-wasm` browser package |

## 2. Structural Quality Gates (`scripts/audit_genuine_loc.py`)

Every commit is audited against strict anti-padding and spec-compliance invariants:

1. **Zero external dependencies**: `Cargo.lock` contains workspace path crates only (`0` external crates).
2. **Memory safety**: `#![forbid(unsafe_code)]` on all 32 pure-Rust crates and `cfg_attr(not(target_arch = "wasm32"), forbid(unsafe_code))` on `docx4-wasm` with `0` `unsafe` blocks across all targets.
3. **Zero production panics / stubs**: `0` production `.unwrap()`, `.expect()`, `todo!()`, or `unimplemented!()`.
4. **Live module wiring**: `0` unwired submodules and `0` discarded `let _ =` fake-wiring probes.
5. **No synthetic bloat**: `0` unrolled numbered-function test shards and `0` low-density static array files outside allowlisted Unicode/codepage/dictionary tables.
6. **SHA-256 corpus integrity**: All 453 permissive upstream corpus fixtures in `tests/corpus/MANIFEST.sha256.tsv` verified on every strict audit run.
7. **Brand sanitization**: `README.md` audited for zero commercial product or external repository mentions outside `THIRD_PARTY_NOTICES.md`.

## 3. Verification & Performance Targets

- **Workspace tests**: `DOCX4_FONT_DIR=assets/fonts cargo test --workspace --locked` (`937` tests, `0` failures, `100%` explicit classification across `453` `.docx`/`.doc` fixtures).
- **Determinism**: `0-LSB` pixel equivalence across `1T`/`4T`/`8T` native tile pools and between native CLI RGBA8 and WASM RGBA8 renders.
- **External visual parity**: Verified via `scripts/visual_parity_writer.py` against the headless reference renderer (`soffice --headless` + `pdftoppm -r 150`) with enforced gates (`--strict-pages --min-ssim 0.90 --min-w16 96.0 --min-fg-w16 17.0`).
- **Incremental relayout**: Sub-millisecond prefix/suffix COW relayout (`< 0.35 ms` on 188-page documents with `0` page-list divergence vs cold layout).
