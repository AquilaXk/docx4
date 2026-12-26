# docx4 Worst-Case Visual Quality Queue

This document tracks the worst-performing documents in the 52-document stratified visual parity suite (`scripts/visual_parity_writer.py`, 150 DPI vs headless reference renderer + `pdftoppm`), the diagnosed root causes, completed Round 3 fixes, and the prioritized remediation queue for subsequent rounds.

## 1. Root Cause of the Round 2 Linux CI (`21.22%`) vs macOS (`34.58%`) Gap

Even with identical bundled `.ttf` binaries in `assets/fonts/` (`Carlito` v1.103, `Caladea` v1.002, `LiberationSerif` v2.1.5), Round 2 Linux CI FG `<=16` (`21.22%`, Ink IoU `0.3618`) trailed macOS (`34.58%`, Ink IoU `0.5429`) by `13.36pp`.

Direct inspection of the OpenType `hhea` and `OS/2` tables across all 12 bundled `.ttf` binaries isolated the exact mathematical cause:

| Font Family (`assets/fonts/`) | `OS/2.USE_TYPO_METRICS` | `hhea` Ascender / Descender / LineGap | `OS/2` `usWinAscent` / `usWinDescent` | Vertical Delta |
| :--- | :---: | :---: | :---: | :--- |
| `Caladea-*.ttf` | `false` | `950 / -222 / 0` | `950 / 222` | `0` units (`0.0px`) |
| `LiberationSerif-*.ttf` | `false` | `1825 / -443 / 87` | `1825 / 443` | `0` units (`0.0px`) |
| `Carlito-*.ttf` | `false` | `1536 / -512 / 452` | `1950 / 550` | **`414` units (`20.2%` of em = `4.63px` at 11pt 150 DPI)** |

- When `OS/2.fsSelection` bit 7 (`USE_TYPO_METRICS`) is clear (`false`), the OpenType specification, Windows WordprocessingML engines, and Linux FreeType/headless reference rendering place the baseline using `usWinAscent` (`1950`), whereas macOS CoreText (`CTFontGetAscent`) uses `hhea.ascender` (`1536`).
- In Round 2, `OpenTypeVerticalMetrics::scaled_vertical_twips` and `TrueTypeFontRegistry::vertical_metrics` forced `hhea.ascender` (`1536`), matching macOS CoreText while shifting all 12 `Carlito` documents upward by `~4.6px` on Linux CI (`Headers.docx` `54.55% -> 8.59%`, `Lists.doc` `60.03% -> 13.11%`, `FldSimple.docx` `55.48% -> 10.46%`, `spec_doc-odd-even-hdrs.docx` `54.52% -> 9.53%`, `spec_tab-stops.docx` `39.22% -> 8.85%`, `omml_equations.docx` `33.55% -> 8.84%`).
- **Round 3 fix**: `OpenTypeVerticalMetrics::scaled_vertical_twips` (`crates/docx4-layout/src/lib.rs`) and `TrueTypeFontRegistry::vertical_metrics` (`crates/docx4-layout/src/font_registry.rs`) now strictly follow the OpenType spec (`usWinAscent` when `!use_typo_metrics`, `sTypoAscender` when `use_typo_metrics`), preserving 100% OS-independent determinism (`0-LSB` identical across Linux, macOS, and WASM) while aligning `docx4` with Linux CI and desktop OpenType engines. Because macOS CoreText still uses `hhea` for `Carlito`, macOS local measurements on those 12 `Carlito` documents exhibit the inverse ~4.6px CoreText delta while Linux CI regains full parity.

## 2. Completed Round 3 Worst-Case Lifts

All fixes below are general ECMA-376 / `[MS-DOC]` / OpenType engine improvements with unit and roundtrip tests (zero per-document or per-OS special cases):

| Document | Root Cause Fixed | Before R2 Linux FG `<=16` / IoU | After R3 Live Linux CI (`51874961617`) | After R3 macOS Local |
| :--- | :--- | :---: | :---: | :---: |
| `FldSimple.docx` | Restored OpenType `usWinAscent` baseline when `USE_TYPO_METRICS` is clear (`Carlito`). | `10.46%` / `0.2564` | **`55.48%`** (`+45.02pp`) / **`0.9276`** | `10.38%` / `0.2540` (CoreText `hhea` delta) |
| `spec_num-having-numbering-part.docx` | `StyleSheet::resolve_paragraph_num_pr` resolves style-inherited `<w:numPr>` down the `basedOn` chain (`ListNumber` style). | `6.78%` / `0.2518` | **`47.74%`** (`+40.96pp`) / **`0.8741`** | **`49.88%`** (`+43.10pp`) / **`0.8782`** |
| `WithTabs.docx` | Restored OpenType `usWinAscent` baseline (`Carlito`). | `7.22%` / `0.2780` | **`31.09%`** (`+23.87pp`) / **`0.8342`** | `6.71%` / `0.2509` (CoreText `hhea` delta) |
| `ComplexNumberedLists.docx` | Restored OpenType `usWinAscent` baseline (`Carlito`). | `10.48%` / `0.2545` | **`33.59%`** (`+23.11pp`, `64.96%` `+/-1px`) / **`0.7270`** | `11.76%` / `0.2782` (CoreText `hhea` delta) |
| `spec_tbl-col-props.docx` | `parse_table_depth` preserves empty `<w:gridCol/>` without `w:w` as `Twip(0)` instead of falling back to full-width autofit. | `6.56%` / `0.0650` | **`29.31%`** (`+22.75pp`, `62.50%` `+/-1px`) / **`0.2909`** | **`29.31%`** / **`0.2909`** |
| `Lists.doc` | Restored OpenType `usWinAscent` baseline (`Carlito`). | `13.11%` / `0.2669` | **`34.74%`** (`+21.64pp`, `69.17%` `+/-1px`) / **`0.6780`** | `13.68%` / `0.2899` (CoreText `hhea` delta) |
| `fixtures__footnotes__footnotes.docx` | Matched footnote separator stroke (`14` twips, `#000000`) and vertical offset (`+95` / `+180` twips matching reserved footnote height). | `2.54%` / `0.0719` | **`21.77%`** (`+19.23pp`, `49.94%` `+/-1px`) / **`0.3682`** | **`21.49%`** (`+18.74pp`) / **`0.3618`** |
| `omml_equations.docx` | Restored OpenType `usWinAscent` baseline (`Carlito`). | `8.84%` / `0.1605` | **`25.20%`** (`+16.36pp`) / **`0.4360`** | `11.46%` / `0.2072` (CoreText `hhea` delta) |
| `DiffFirstPageHeadFoot.docx` | Restored OpenType `usWinAscent` baseline (`Carlito`). | `12.32%` / `0.2771` | **`28.41%`** (`+16.08pp`, `62.47%` `+/-1px`) / **`0.6555`** | `13.88%` / `0.3128` (CoreText `hhea` delta) |
| `fixtures__grid_after__grid_after.docx` | `pagination_core.rs` honors `<w:tblpPr>` floating table positioning (`w:tblpY`, `w:tblpX`, `w:vertAnchor`, `w:horzAnchor`). | `7.24%` / `0.0721` | **`23.27%`** (`+16.03pp`, `82.67%` `+/-1px`) / **`0.2319`** | **`23.27%`** / **`0.2319`** |
| `Headers.docx` | Restored OpenType `usWinAscent` baseline (`Carlito`). | `8.59%` / `0.2070` | **`22.71%`** (`+14.12pp`, `59.50%` `+/-1px`) / **`0.6217`** | `10.43%` / `0.2376` (CoreText `hhea` delta) |
| `Bug44603.doc` | Mapped metric-equivalent serif/sans/mono aliases (`Thorndale AMT`, `Albany AMT`, `Cumberland`) and wired `[MS-DOC]` `PICF` scaled EMU extents (`dxaGoal`/`dyaGoal`/`mx`/`my`) into `emit_picture_drawing_xml`. | `2.79%` / `0.0893` | **`9.50%`** (`+6.71pp`, `41.35%` `+/-1px`) / **`0.1977`** | **`8.52%`** (`+5.70pp`) / **`0.1898`** (LO reopen IoU `0.0420 -> 0.5914`) |
| `fixtures__footer__footer.docx` | OpenType `usWinAscent` baseline alignment in footer story layout. | `3.92%` / `0.1706` | **`6.38%`** (`+2.46pp`, `24.32%` `+/-1px`) / **`0.2720`** | **`14.63%`** (`+9.81pp`) / **`0.5371`** |
| `52420.doc` | Honored `<w:pPr><w:rPr>` on empty paragraphs in `paragraph_layout.rs`; preserved `para_mark_chp`, explicit style-indent resets (`w:firstLine="0"` / `w:left="0"`), and tab-only paragraph mark size inheritance in `docx4-docbin`. | `5.44%`, LO reopen `1 vs 2` pp | **`5.12%`**, **LO reopen `1 vs 1` exact page match** | **`6.04%`**, **LO reopen `1 vs 1` exact page match** |

## 3. Prioritized Remaining Quality Queue

Ranked by current Linux CI / OS-independent parity gap (excluding macOS-only CoreText `hhea` deltas on `Carlito` documents):

| Priority | Document | Current Floor (Linux Baseline / macOS Local) | Diagnosed Root Cause | Planned Remediation |
| :---: | :--- | :--- | :--- | :--- |
| **P0** | `fixtures__insert_table__insert_table.docx` | `2.42%` FG / `0.0734` IoU (Linux), `3.90%` FG / `0.0931` IoU (macOS) | 92% of page ink consists of 1px table borders (`3,264 / 3,545` px). `docx4` follows ECMA-376 / `[MS-DOCX]` `compatibilityMode 15` (`w:tblInd="0"` anchored at margin `x=118px`) and blue `#1565C0` `<w:ins>` color, whereas the headless reference renderer shifts explicit `w:tblInd="0"` left by `-cellMarginLeft` (`-6px`, `x=112px`), adds `2px` row height (`41px` vs `39px`), and colors `<w:ins>` gold `#C08000`. | Verify exact cell vertical border-collapse height (`+2px/row` from `w:tblCellMar` + border half-stroke) and investigate `compatibilityMode` default when `<w:compat>` is absent. |
| **P0** | `52420.doc` | `0.6209` SSIM, `5.12%` FG / `0.0957` IoU (Linux CI `51874961617`), `0.6214` SSIM / `6.04%` FG (macOS) | Cyrillic form with 40 underlined tab-fill bands; cumulative ~4–10px vertical drift across empty spacer lines (`P02`/`P03`/`P08`/`P09`) and `Heading1` style `numPr` (`1.`) + bold Cyrillic width variance. | Lower `[MS-DOC]` style-level `numPr` (`Heading1` `ilfo`) in `docx4-docbin` and tighten underlined tab-leader baseline rendering in `docx4-layout`. |
| **P1** | `fixtures__footer__footer.docx` | `6.38%` FG (`24.32%` `+/-1px`) / `0.2720` IoU (Linux CI `51874961617`), `14.63%` FG / `0.5371` IoU (macOS) | Single footer text line; ~2px vertical footer baseline offset under Linux FreeType vs macOS CoreText. | Refine footer bottom-margin anchor positioning against `pgMar/@footer` in `floating_stories.rs`. |
| **P1** | `Bug44603.doc` | `9.50%` FG (`41.35%` `+/-1px`) / `0.1977` IoU (Linux CI `51874961617`), `8.52%` FG / `0.1898` IoU (macOS) | Inline `PICF` extents now match (`254000` EMU), but the table's row 1 vertical cell alignment and inline image baseline placement inside row 2 still differ by ~5–8px, and `docx4` renders the red fallback color for embedded BMP palette entries vs grayscale. | Fix `[MS-DOC]` BMP/DIB color-table decoding (`decode_dib_blip`) and inline image baseline inside table cells (`table_layout.rs`). |
| **P1** | `fixtures__dstrike__dstrike.docx` | `6.77%` FG (`32.56%` `+/-1px`) / `0.2565` IoU (Linux CI `51874961617`), `7.14%` FG (`49.45%` `+/-1px`) / `0.3388` IoU (macOS) | High `+/-1px` parity shows glyphs align within 1px; remaining gap is the exact y-separation and stroke thickness of the twin `<w:dstrike/>` lines. | Calibrate double-strikethrough bar offset/thickness against OpenType `OS/2.yStrikeoutPosition` / `yStrikeoutSize`. |
| **P1** | `spec_tbl-cell-access.docx` | `11.34%` FG / `0.1481` IoU (Linux & macOS) | Multi-row table with default style borders and variable paragraph spacing inside cells; 1px border y-offsets accumulate across rows. | Refine default `TableGrid` cell top/bottom padding and border collapse stroke centering. |
| **P2** | `fixtures__table_valign__table_valign.docx` | `14.89%` FG / `0.1815` IoU (Linux & macOS) | Tall cells with `top`/`center`/`bottom` `<w:vAlign>` + thin 1px borders; small vertical centering offset shifts text by ~2–4px inside fixed-height rows. | Align `vAlign=center`/`bottom` baseline anchor against effective glyph ascent/descent inside `table_layout.rs`. |
| **P2** | `fixtures__nested_table__nested_table.docx` | `17.19%` FG / `0.1805` IoU (Linux), `17.21%` FG / `0.1835` IoU (macOS) | Outer cell padding + inner nested table border overlap produces ~3px horizontal/vertical offset on inner 1px grid lines. | Account for inner table border width when computing nested cell content origin (`table_layout.rs`). |
| **P2** | `chartex.docx` | `0.8166` SSIM, `19.45%` FG / `0.2835` IoU (Linux & macOS) | 3-page ChartEx document (waterfall/box-whisker/funnel); axis tick labels, legend geometry, and series bar widths differ from reference chart layout. | Tighten ChartEx plot-area margins, legend box metrics, and data-label placement in `docx4-chart`. |
| **P2** | `61745.docx` | `0.7968` SSIM, `92.23%` W16, `51.42%` FG / `0.5868` IoU (macOS), `0.7838` SSIM / `52.79%` FG (Linux) | Dense vector/image layout; page-wide raster scaling and embedded shape stroke weights drive whole-page MAE (`7.16`). | Improve DrawingML shape shadow/effect and EMF vector stroke width fidelity in `docx4-drawing` / `docx4-metafile`. |

## 4. Baseline Governance Rules

- `scripts/visual_parity_writer.py --write-baseline` enforces a **monotonic baseline guard**: it refuses to lower any existing per-document `ssim`, `within16_pct`, `fg_within16_pct`, or `ink_iou` metric or drop any document entry unless `--allow-regression --reason "<justification>"` is explicitly passed.
- `.github/workflows/regression.yml` enforces the `linux` profile (`--baseline docs/visual-baseline.json --baseline-profile linux`) with raised Round 3 aggregate floors (`--min-ssim 0.95`, `--min-w16 98.5`, `--min-fg-w16 28.0`, `--min-ink-iou 0.46`) and per-document floors (`--min-doc-ssim 0.60`, `--min-doc-w16 91.0`, `--min-doc-fg-w16 2.2`, `--min-doc-ink-iou 0.07`).
