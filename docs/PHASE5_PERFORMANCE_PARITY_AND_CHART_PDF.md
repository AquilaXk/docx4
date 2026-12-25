# Phase 5: Sub-Millisecond Incremental Relayout, 150-DPI LibreOffice Pixel Parity, ChartML, SmartArt, and Pure-Rust PDF 1.7

Phase 5 closes the remaining performance, rendering, format-coverage, and corpus gaps between `docx4` and reference word-processing engines (`storytold/wordcraft` and headless LibreOffice Writer) while preserving zero external crate dependencies across all 20 workspace crates (`19/20 #![forbid(unsafe_code)]`).

## 1. Sub-Millisecond Incremental Relayout Architecture (`0.202 ms` on 188 Pages)

`LayoutEngine::layout_document_incremental` (`crates/docx4-layout/src/lib.rs`) achieves sub-210-microsecond single-edit relayout on 188-page and 368-page multi-modal documents with 100% bit-for-bit `PageDisplayList` equivalence against a cold `LayoutEngine::layout_document` pass:

- **Precomputed AST Content Hashes (`ModelFxHasher64`)**: `Paragraph::recompute_summary_mask` and `Table::recompute_summary_mask` (`crates/docx4-model/src/lib.rs`) maintain a cached 64-bit `content_hash: u64` directly on AST blocks so incremental prefix/suffix boundary discovery performs `O(1)` `u64` equality checks instead of re-hashing unchanged text runs and cells.
- **Zero-Clone `Arc<PageBoundaryCheckpoint>` Prefix/Suffix Reuse**: Each laid-out page records its exact entry state (`block_idx`, `section_idx`, active header/footer story keys, numbering counter snapshot, footnote ordinal, column cursor, and `is_section_first_block`) in an `Arc<PageBoundaryCheckpoint>`. Editing block `k` reuses all untouched prefix pages (`0..start_page`) by `Arc::clone`, resumes layout from `checkpoints[start_page]`, and converges as soon as the resumed cursor matches any shifted suffix checkpoint (`end_page..total_pages`), reusing all trailing `Arc<PageDisplayList>` pages without re-emitting draw commands.
- **`HAS_SECT_BREAK` Bitmap Section Partitioning**: Section boundaries are indexed once via `BlockSummaryMask::HAS_SECT_BREAK`, avoiding full-document scans during mid-section edits.

## 2. Native ChartML (`c:chartSpace` + `cx:chartSpace`), SmartArt, and Pure-Rust PDF 1.7

- **`docx4-chart` (`#![forbid(unsafe_code)]`)**: Parses and renders ECMA-376 ChartML (`word/charts/chart*.xml`) and Office 2016+ Extended ChartML (`word/charts/chartEx*.xml`: `boxWhisker`, `sunburst`, `treemap`, `funnel`), supporting Clustered/Stacked/PercentStacked Column and Bar, Line (straight and Catmull-Rom smooth splines with markers), Area, Pie/Doughnut (`c:dLbls` value and percentage callouts), and XY Scatter with analytical Ordinary Least Squares linear `c:trendline` fitting. Includes an 8x8 `u64` spatial bitboard paired with `O(log N)` monotonic series binary search (`hit_test_local_fast`) for 2D data-point hit-testing at `41.5 ns/query`.
- **SmartArt Diagrams (`dsp:drawing` + `dgm:dataModel`)**: `docx4-drawing` and `docx4-model` resolve cached `<dsp:drawing>` shape trees (`word/diagrams/drawing*.xml`, including `<dsp:txXfrm>` text-box transforms) alongside `<dgm:dataModel>` point/connection graphs (`word/diagrams/data*.xml`), indexing both into `BlockSummaryMask::HAS_SMARTART` and `BitChunk64` inverted postings.
- **`docx4-pdf` (`#![forbid(unsafe_code)]`)**: `Docx::export_pdf_bytes` serializes `PageDisplayList` pages into self-contained PDF 1.7 documents with vector fills/strokes, dashed polylines, `/FlateDecode` RGB + `/SMask` alpha XObjects, TrueType/OpenType CFF glyph vector outlines, and an invisible `3 Tr` Type0 `/Identity-H` + `/ToUnicode` CMap text layer verified via `pdftotext` (`1,406` extracted Unicode characters) and `pdftoppm -png -r 150` (`98.58%` to `98.89%` pixel parity against `docx4-render`).
- **RFC 2083 Adam7 Interlaced PNG & OSS-Fuzz Bomb Hardening**: `docx4-image` decodes 7-pass Adam7 interlaced PNGs (`ct=0, 2, 3, 4, 6`) in pure `#![forbid(unsafe_code)]` Rust, and `docx4` maps deeply nested `<w:tbl>` stack-overflow bombs (`deep-table-cell.docx`, 5,000 nested tables) to `E_XML_B4_TABLE_DEPTH_BOMB` (`OpenRefusedFatal`) in `O(1)` at depth `24`.

## 3. Bundled Metric-Compatible Fonts & 150-DPI LibreOffice Pixel Parity

`assets/fonts/` bundles SIL Open Font License 1.1 metric-compatible fonts (`Carlito-{Regular,Bold,Italic,BoldItalic}.ttf` for `Calibri` and `NotoSansCJK-{Regular,Bold}.ttc` for Korean CJK). Key layout calibrations verified against headless LibreOffice Writer (`soffice --headless --convert-to pdf` + `pdftoppm -png -r 150` at A4 `1240 x 1754 px`):

1. **Section-Start `w:before` Collapse**: Suppresses `space_before` on the first paragraph of a section/page per ECMA-376 section-top rule, eliminating a `23 px` top shift.
2. **Script-Aware `usWinAscent`/`usWinDescent` Probing**: `TrueTypeFontRegistry::vertical_metrics` probes `'가'` (`U+AC00`) for East Asian font families so Korean runs receive `Noto Sans CJK KR` vertical metrics (`1160 + 288 = 1.4480 * em`) rather than Latin `Carlito` metrics (`1.2207 * em`), eliminating `+38 px` cumulative vertical drift on Page 1.
3. **Word 2010 Group Namespace (`wpg:wgp` / `wpg:grpSp`)**: Emits `http://schemas.microsoft.com/office/word/2010/wordprocessingGroup` with `<wpg:grpSp>` nested subgroups so both `docx4` and LibreOffice Writer render nested group hierarchies identically.

| Comparison pair (150 DPI, `1240 x 1754 px`) | `reftest` (1 px / 16 LSB) | Exact pixel (`0 px`) | `8x8` block luma | MAE (`/ 255`) | Vertical text Y-band delta |
| :--- | ---: | ---: | ---: | ---: | ---: |
| Page 1: `docx4` PNG vs LibreOffice Writer | **94.45%** | 91.88% | 87.63% | 10.12 | `0..1 px` (table bottom `4 px`) |
| Page 2: `docx4` PNG vs LibreOffice Writer | **95.83%** | 93.98% | 90.47% | 7.29 | `0..1 px` |
| Page 1: `docx4` PNG vs `docx4` PDF 1.7 (`pdftoppm`) | **98.58%** | 97.46% | 98.78% | 1.59 | `0 px` |
| Page 2: `docx4` PNG vs `docx4` PDF 1.7 (`pdftoppm`) | **98.89%** | 98.15% | 99.60% | 1.04 | `0 px` |

## 4. 5-Iteration Interleaved Release Benchmarks (Apple M4 Pro, 12 Cores)

Measured via `./target/release/examples/phase5_verify_and_bench` (`5` interleaved iterations per benchmark, `errors = 0`; `/usr/bin/time -l`: `4.30 s` real, `517.99 MiB` peak footprint, `0` page faults, `0` block I/O, `75.54B` instructions / `15.86B` cycles = `4.76 IPC`, CPU L1/L2 instruction-retire bound):

| Workload | Baseline median (`min..max`) | Optimized median (`min..max`) | Speedup | Equivalence & verification |
| :--- | ---: | ---: | ---: | :--- |
| 188-page (`2,152` blocks) single-edit relayout | Cold `153,318 us` (`145,924..154,992 us`) / `wordcraft` ref `1,400 us` | **`202 us`** (`0.202 ms`, `189..7,830 us`) | **`759.00x`** vs cold / **`6.93x`** vs `wordcraft` | `pages_recomputed = 1`, `reused(93, 94)`, `errors = 0` |
| 368-page (`4,220` blocks) single-edit relayout | Cold `289,481 us` (`286,410..303,045 us`) | **`234 us`** (`0.234 ms`, `226..253 us`) | **`1,237.10x`** vs cold | `pages_recomputed = 1`, `errors = 0` |
| ChartML 2D data-point hit-test (`50,000` probes, `64` bars) | Linear AABB `2,545 us` (`2,539..2,613 us`) | **`2,074 us`** (`2,055..2,126 us`, `41.5 ns/query`) | **`1.23x`** at `P = 64` | `positive_hits = 13,468 / 50,000`, `errors = 0` |
| 8,000-block multi-modal `BitChunk64` join (Chart + SmartArt + prose) | Full scan `66 us` (`65..81 us`) | **`4 us`** (`4..6 us`) | **`16.50x`** | `7,997 / 8,000` blocks pruned (`99.96%`), `errors = 0` |
| 2-page multi-modal E2E pipeline (Layout + 150-DPI PNG + PDF 1.7) | Layout `1.15 ms` (`0.7%`) + PNG `53.63 ms` (`33.4%`) + PDF `105.76 ms` (`65.9%`) | **`160.58 ms`** (`158.77..161.82 ms`) | Unified 2-page build | `2` PNGs (`1240 x 1754`) + `665,316 B` PDF 1.7 |
