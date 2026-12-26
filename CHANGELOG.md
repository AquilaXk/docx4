# Changelog

All notable changes to `docx4` are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.9.0] - 2026-12-26

### Breaking Changes

- **Lossless document-order slot preservation across SDTs, tables, revisions & binary pictures (`0.8.0 -> 0.9.0`)**:
  - Extended `docx4_model::{InlineSdt, BlockSdt, Table, TableRow}` with `child_slots` (`SdtChildSlot`, `TableChildSlot`, `TableRowChildSlot`), extended `docx4_model::SdtControl` with `sdt_pr_slots` (`SdtPrChildSlot`), `sdt_slots`, `sdt_end_pr`, `sdt_attrs`, `sdt_pr_attrs`, `sdt_content_attrs`, and `extra_sdt_children`, and extended `docx4_model::RevisionMeta` with `child_order: Vec<bool>` so unknown/unmodeled child elements inside `<w:sdt>`, `<w:sdtPr>`, `<w:sdtContent>`, `<w:tbl>`, `<w:tr>`, and interleaved `<w:ins>`/`<w:del>` containers round-trip losslessly in exact document order.
  - Extended `docx4_docbin::ExtractedBlipMedia` with `picf_extents_emu: Option<(u64, u64)>` to carry `[MS-DOC]` `PICF` scaled EMU extents (`dxaGoal`/`dyaGoal`/`mx`/`my`) into OOXML `<wp:extent>` lowering.
- **Opt-in network, encryption, collaboration, and converter subsystems in the `docx4` facade**: `docx4-mcp` (TCP server) and `docx4-zotero` (TCP client) are now optional dependencies behind the `mcp` and `zotero` features, which are never enabled by default, so `docx4::mcp` and `docx4::zotero` disappear from default builds. `docx4-crypto`, `docx4-collab`, `docx4-session`, `docx4-formats`, and `docx4-engine` sit behind the `crypto`, `collab`, `session`, `formats`, and `engine` features (all in `default`; `full` enables everything). `default-features = false` builds the open -> layout -> PNG/SVG/PDF -> validate path with no `std::net` code linked; encrypted packages then fail closed with `E_CRYPTO_UNAVAILABLE`.
- **`docx4_opc::lenient_recover::RecoveryIssueKind::DuplicateEntrySkipped`**: new variant reported when local-header salvage meets a part name that repeats an earlier entry ASCII case-insensitively; the first entry is kept.
- **Removed `docx4_crypto::fill_std_drbg_csprng`**: non-Unix targets no longer fall back to a `RandomState`/time DRBG; hosts must seed `docx4_crypto::seed_host_csprng` or pass explicit caller entropy via `AgileEncryptParams::from_entropy[_with_policy]` / `encrypt_standard_package_with_entropy`, otherwise CSPRNG calls fail closed with `CryptoError::CsprngUnavailable`.

### Added

- **Core parts semantic canonical XML diff (zero blanket exemption)**: removed the core-part exemption (`word/document.xml`, `word/styles.xml`, `word/settings.xml`, `word/numbering.xml`, `.rels`, `[Content_Types].xml`) in both `crates/docx4/tests/corpus_suite.rs` and `scripts/corpus_roundtrip_reopen.py`, verifying true semantic canonical XML equivalence across all 281 real `.docx` corpus fixtures with only a tight documented normalization allowlist.
- **52-document 3-layer external LibreOffice reopen oracle**: expanded `scripts/corpus_roundtrip_reopen.py` and `.github/workflows/regression.yml` from 27 docs page-count-only to all 52 stratified documents checking (a) clean reopen & exact page count, (b) `pdftotext` text fidelity, (c) `pdftoppm` visual SSIM + Ink IoU parity between original and saved PDFs, plus post-edit `docx4 run` reopen verification.
- **Monotonic visual baseline guard & Worst-Case Quality Queue (`docs/QUALITY_QUEUE.md`)**: added `--write-baseline` monotonic guard to `scripts/visual_parity_writer.py` (refusing per-doc regressions or dropped entries without `--allow-regression --reason "..."`), committed `docs/QUALITY_QUEUE.md`, and updated `README.md`, `README.ko.md`, and `docs/PIXEL_PARITY_REPORT.md` to lead with Linux CI-enforced visual parity metrics side-by-side with macOS local metrics.
- **True non-bypass SemVer guard**: upgraded `scripts/run_semver_checks.sh` to always execute `cargo-semver-checks` against the pinned baseline commit, forbid same-version in-place baseline advances and `HEAD` baselines, and require concrete `### Breaking Changes` documentation on pre-1.0/major bumps.
- **CWD-independent bundled font resolution**: upgraded `TrueTypeFontRegistry::external_font_search_dirs()` to resolve `assets/fonts` via `DOCX4_FONT_DIR`, executable ancestors, CWD ancestors, and system directories without baking build-host `CARGO_MANIFEST_DIR` paths into release binaries, verified by `crates/docx4/tests/font_resolution_from_temp_cwd.rs`.
- **Host font injection (`SharedFontDb`) and isolated font registry mode**: added `docx4_layout::SharedFontDb: Send + Sync`, `TrueTypeFontRegistry::isolated()`, `from_shared_font_db` / `register_shared_font_db` (capped at `MAX_SHARED_FONT_FAMILIES = 512`), `Docx::font_families()`, `Docx::fonts_from_shared_db()`, and `DocxBuilder::field_fonts()` so layout, raster rendering, and PDF export run without touching the filesystem.
- **Configurable `[MS-OFFCRYPTO]` policy (`CryptoPolicy`)**: added `docx4_crypto::CryptoPolicy` (`max_agile_spin_count`, `max_doc_protection_spin_count`, `cfb_limits`) and policy-aware parse/decrypt/encrypt/verify entry points so hosts can tighten Agile `spinCount` ceilings (for example `1_000_000`).
- **Pure-Rust `[MS-DOC]` legacy `.doc` binary writer**: added `docx4_docbin::{write_doc_bytes, convert_docx_to_doc_bytes, convert_docx_to_doc_bytes_with_limits, DocWriteLimits}` emitting spec-compliant Word 97–2003 CFB v3 containers (`Fib`, `Stshf`, `SttbfFfn`, `Dop97`, `PlcfSed`/`SEPX`, UTF-16LE text, `Clx`, deduplicated 512-byte `CHPX`/`PAPX` FKPs, and native tables), wired into `docx4-formats` `DocumentFormat::LegacyDoc` export.
- **Direct full-parity ODF 1.2 (`.odt`) read/write codec**: added `docx4_formats::odf_rich` preserving multiple master pages, sections/columns, headers/footers, footnotes/endnotes, `office:annotation` comments, table merges/headers/borders/shading, multi-level lists, embedded images with `draw:transform` rotation/flip, `draw:text-box` <-> `w:txbxContent`, page borders/backgrounds, bookmarks, and representable fields under Fail-Closed `OdfLimits`.
- **Unified rich RTF 1.9, GFM Markdown, and strict Plain-Text codecs**: routed top-level `docx4-formats` RTF and Markdown APIs through the bounded enhanced parsers/writers with annotations (`word/comments.xml` <-> `\atnid`/`\atnauthor`/`\annotation`), custom `\fonttbl` + `\fcharset129` + `\ansicpg949`, `\listoverridetable`, inline `<w:drawing>` bindings for `\pict` images, Setext headings, `<u>` underline round-trip, multi-encoding Markdown/TXT decoding, and `decode_plain_text_strict` Fail-Closed UTF-8/UTF-16(BOM)/CP949 validation.
- **Core `b:Sources` `BIBLIOGRAPHY`/`CITATION` updates and tabular mail-merge**: added `docx4_fields::bibliography` (bounded ECMA-376 `b:Sources` parser/serializer and APA/MLA/Chicago/IEEE formatting), `FieldKind::Bibliography`, and core `docx4` `Docx::{bibliography, set_bibliography, update_citations_and_bibliography, execute_tabular_mail_merge}` (`MERGEFIELD`, nested `IF`, `NEXT`, `NEXTIF`, `SKIPIF`) usable even with `default-features = false`.
- **Public PDF structural inspector & TTC face offset accessor**: exposed `docx4_ttf::TrueTypeFont::sfnt_offset()` and `docx4_pdf::pdf_inspector::inspect_pdf_bytes()`.

### Fixed

- **OPC case-insensitive duplicate part names**: `OpcPackage::open()` now rejects two ZIP entries whose normalized names differ only in ASCII case (ECMA-376 Part 2 §6.2.2.3) with `OpcError::DuplicatePartName`, closing the gap where only the ZIP64 preflight checked it.
- **CFB sectors shared across streams**: `CfbContainer::open()` walks every stream chain once against one container-wide FAT ownership bitset (seeded with FAT/DIFAT/directory/MiniFAT/mini-stream sectors) and one MiniFAT bitset, failing with the new `CfbError::SectorClaimedTwice` when two streams alias a sector; `CfbLimits` gained `with_max_*` builders so hosts can cap directory entries (for example at `4_096`), and `docx4_docbin::convert_doc_to_docx_bytes_with_limits` threads those limits through `.doc` conversion.
- **OpenType vertical metrics cross-OS parity**: restored OpenType-spec `usWinAscent` baseline selection in `OpenTypeVerticalMetrics::scaled_vertical_twips` and `TrueTypeFontRegistry::vertical_metrics` when `OS/2.fsSelection` `USE_TYPO_METRICS` is clear, eliminating the Linux CI Carlito baseline collapse (`21.22%` -> Linux CI parity with Windows Word & FreeType).
- **Layout, style & `[MS-DOC]` binary lowering fidelity**: fixed style-inherited `numPr` resolution (`StyleSheet::resolve_paragraph_num_pr`), `<w:tblpPr>` floating table positioning, empty `<w:gridCol/>` column width parsing, `<w:pPr><w:rPr>` empty-paragraph line height, footnote separator thickness/color/offset, `<w:br w:clear="..."/>` lossless preservation & line breaking, XML 1.0 §3.3.3 attribute `\t`/`\n`/`\r` escaping (`fast_escape_attr_swar`), StarOffice/LibreOffice font aliases (`Thorndale AMT`, `Albany AMT`, `Cumberland`), `[MS-DOC]` `PICF` display extents, style-indent reset & `para_mark_chp` lowering, `docx4 convert` true parse->save roundtrip, and `text.insert` caret placement on documents starting with tables.
- **Deduplicated internal helpers in `docx4-validate`**: consolidated duplicated `collect_el_text`, `is_story_xml_part`, and `tier_label` helpers without altering the 61-item public facade.
- **Distinct TTC face keying during PDF subsetting**: `TrueTypeFont` now retains its parsed SFNT offset for exact O(1) `raw_table_bytes` lookup, and `docx4-pdf` keys subset collectors by `(buffer_ptr, sfnt_offset, num_glyphs)` so Regular and Bold faces from a shared `.ttc` collection embed distinct subset streams and `/ToUnicode` CMaps.
- **IR table `gridSpan`/underline & RTF `\listtable` hex escaping**: `ir_to_docx_bytes` now emits `<w:tcPr>` (`<w:tcW>`/`<w:gridSpan>`), `docx_bytes_to_ir` reads typed `RunProps::underline`, and `rtf_enhanced` skips `\'XX` hex escapes inside `\listtable`/`\info` destinations while stripping forbidden XML 1.0 control characters.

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
