# docx4 Pixel Parity & Determinism Report

This report records verified visual parity and deterministic rendering measurements for `docx4` across native CLI PNG/SVG/PDF outputs, WebAssembly RGBA8 outputs, external 150-DPI headless reference comparisons, and external headless roundtrip reopen checks.

## 1. Summary Gates

| Gate | Target | Verified Result | Command |
| :--- | :--- | :--- | :--- |
| **Native CLI vs WASM RGBA8 (`0-LSB`)** | `0` differing pixels | **100.000% exact (`0-LSB`)** across real `.docx` renders | `DOCX4_FONT_DIR=assets/fonts npm test` (`web/tests/wasm-runtime.test.mjs`) |
| **Native Multi-Thread Tile Pool (`1T`/`4T`/`8T`)** | `0` differing pixels | **100.000% exact (`0-LSB`)** | `DOCX4_FONT_DIR=assets/fonts cargo test --workspace --locked` |
| **Self-Roundtrip Visual Gate (`init-sample`)** | `mismatch_percent <= 2.0%` | **`0.0000%` mismatch**, SSIM **`1.000000`**, PSNR **`100.0 dB`** | `docx4 init-sample` → `convert` → `render` → `render-diff --threshold 2.0` |
| **PDF 1.7 Byte Reproducibility** | `cmp -s out1.pdf out2.pdf` | **Byte-identical** across repeated exports | `docx4 pdf sample.docx out1.pdf && docx4 pdf sample.docx out2.pdf && cmp -s` |
| **External Headless Roundtrip Reopen (27 real docs)** | `0` XML diff errors, `100%` page match | **27/27 PASS** (`21` `.docx` + `6` `.doc`), `0` XML diff errors | `scripts/corpus_roundtrip_reopen.py --cli ./target/release/docx4` |
| **External Headless Reference Ratchet (150 DPI, 52 stratified real docs / 68 pp)** | `pages 100%`, `SSIM >= 0.95`, `W16 >= 98.5%`, `FG-W16 >= 30.0%`, `IoU >= 0.50`, per-doc floors (`doc-SSIM >= 0.60`, `doc-W16 >= 91.0%`, `doc-FG >= 2.0%`, `doc-IoU >= 0.05`) + baseline ratchet (`-0.015` SSIM / `-0.5pp` W16 / `-1.5pp` FG / `-0.02` IoU) | **52/52 exact pages**, avg **`98.78%` exact**, **`99.03%` `<=16`**, **`0.9679` SSIM**, **`34.58%` FG `<=16`**, **`45.80%` FG `+/-1px`**, **`0.5429` Ink IoU**, **`0.5500` FG SSIM** | `scripts/visual_parity_writer.py --strict-pages --baseline docs/visual-baseline.json` |

## 2. Font Baseline & Cross-Platform Determinism

`docx4` bundles three permissively licensed metric-compatible font families in `assets/fonts/` so that native CLI renders, WebAssembly renders, and headless reference renders share identical OpenType glyph metrics across macOS and Linux CI runners:

- `Carlito-{Regular,Bold,Italic,BoldItalic}.ttf` (OFL-1.1, v1.103)
- `Caladea-{Regular,Bold,Italic,BoldItalic}.ttf` (Apache-2.0, v1.002)
- `LiberationSerif-{Regular,Bold,Italic,BoldItalic}.ttf` (OFL-1.1, v2.1.5)

In `.github/workflows/regression.yml`, these bundled `.ttf` binaries are installed into `/usr/local/share/fonts/docx4/` and refreshed via `fc-cache -f`, eliminating OS-package font metric drift between macOS and Ubuntu runners. `docx4` also supports Linux/macOS/Windows system font discovery, ECMA-376 Part 2 embedded `.odttf` font de-obfuscation, `DOCX4_FONT_DIR` in native CLI/tests, and `host-fonts-v1` (`docx4_register_font_bytes`) in WebAssembly.

## 3. External 150-DPI Visual Parity Ratchet (52 Stratified Real Corpus Documents, 68 Pages)

Measured against the headless reference renderer + `pdftoppm -r 150` via [`scripts/visual_parity_writer.py`](../scripts/visual_parity_writer.py) and pinned per document in [`docs/visual-baseline.json`](visual-baseline.json) (self-generated artifacts excluded by default; covering styles, tables, lists, headers/footers, footnotes/comments, images/shapes, charts, OMML math, multi-column sections, tabs, and legacy binary `.doc` fixtures):

| Document (150 DPI) | Pages (`docx4` / Ref) | Whole `<=16` | Whole SSIM | FG `<=16` | FG `+/-1px` | Ink IoU |
| :--- | :---: | ---: | ---: | ---: | ---: | ---: |
| `61745.docx` | **1 vs 1** | 92.02% | 0.7838 | 50.42% | 55.44% | 0.5758 |
| `chartex.docx` | **3 vs 3** | 93.36% | 0.8166 | 19.45% | 22.49% | 0.2835 |
| `DiffFirstPageHeadFoot.docx` | **2 vs 2** | 99.65% | 0.9965 | 48.25% | 63.19% | 0.8237 |
| `spec_shp-inline-shape-access.docx` | **1 vs 1** | 96.21% | 0.9307 | 19.56% | 24.30% | 0.4402 |
| `unit_having-images.docx` | **1 vs 1** | 96.29% | 0.9492 | 33.63% | 43.34% | 0.7641 |
| `spec_tbl-props.docx` | **2 vs 2** | 99.63% | 0.9663 | 26.26% | 42.70% | 0.2736 |
| `fixtures__insert_table__insert_table.docx` | **1 vs 1** | 99.63% | 0.9592 | 3.91% | 4.45% | 0.0931 |
| `FancyFoot.docx` | **2 vs 2** | 98.90% | 0.9675 | 13.65% | 21.32% | 0.2673 |
| `Headers.docx` | **3 vs 3** | 99.99% | 1.0000 | 53.46% | 63.98% | 0.9034 |
| `ComplexNumberedLists.docx` | **1 vs 1** | 99.68% | 0.9988 | 57.10% | 65.52% | 0.9177 |
| `fixtures__table_border__table_border.docx` | **1 vs 1** | 99.92% | 0.9930 | 35.13% | 100.00% | 0.3513 |
| `fixtures__nested_table__nested_table.docx` | **1 vs 1** | 99.68% | 0.9696 | 17.19% | 26.97% | 0.1805 |
| `heading123.docx` | **1 vs 1** | 95.29% | 0.8929 | 26.61% | 35.70% | 0.4399 |
| `footnotes.docx` | **1 vs 1** | 99.87% | 0.9939 | 26.34% | 49.53% | 0.4746 |
| `testComment.docx` | **1 vs 1** | 99.56% | 0.9953 | 25.66% | 31.20% | 0.4026 |
| `FldSimple.docx` | **1 vs 1** | 99.98% | 1.0000 | 55.48% | 62.23% | 0.9276 |
| `TestTableCellAlign.docx` | **1 vs 1** | 99.74% | 0.9825 | 25.77% | 56.80% | 0.3148 |
| `WithTabs.docx` | **1 vs 1** | 99.99% | 1.0000 | 31.09% | 51.81% | 0.8342 |
| `spec_par-hyperlinks.docx` | **1 vs 1** | 99.67% | 0.9973 | 20.85% | 26.38% | 0.7542 |
| `spec_txt-font-props.docx` | **1 vs 1** | 98.84% | 0.9719 | 14.87% | 40.47% | 0.4057 |
| `Lists.doc` | **2 vs 2** | 99.64% | 0.9940 | 60.03% | 69.96% | 0.8534 |
| `47304.doc` | **1 vs 1** | 99.97% | 0.9994 | 27.41% | 46.21% | 0.6546 |
| `52420.doc` | **1 vs 1** | 94.33% | 0.6333 | 5.86% | 14.59% | 0.1135 |
| `56880.doc` | **1 vs 1** | 99.91% | 0.9989 | 34.19% | 53.73% | 0.6490 |
| `Bug44603.doc` | **1 vs 1** | 99.57% | 0.9649 | 2.82% | 31.56% | 0.0946 |
| `omml_equations.docx` | **1 vs 1** | 99.64% | 0.9877 | 33.55% | 40.91% | 0.5129 |
| `spec_par-alignment.docx` | **1 vs 1** | 99.89% | 0.9997 | 61.76% | 68.02% | 0.9156 |
| `spec_fnt-color.docx` | **1 vs 1** | 99.85% | 0.9995 | 46.67% | 57.06% | 0.8736 |
| `spec_txt-font-highlight-color.docx` | **1 vs 1** | 99.40% | 0.9924 | 71.83% | 80.11% | 0.8694 |
| `spec_run-char-style.docx` | **1 vs 1** | 99.84% | 0.9996 | 64.89% | 71.02% | 0.9227 |
| `spec_run-enumerated-props.docx` | **1 vs 1** | 99.80% | 0.9973 | 36.91% | 58.50% | 0.7089 |
| `spec_sty-known-styles.docx` | **2 vs 2** | 99.96% | 0.9999 | 53.56% | 60.13% | 0.9208 |
| `spec_tab-stops.docx` | **1 vs 1** | 99.89% | 0.9977 | 39.22% | 47.87% | 0.7241 |
| `spec_tbl-2x2-table.docx` | **1 vs 1** | 99.81% | 0.9844 | 20.17% | 62.49% | 0.2013 |
| `spec_tbl-cell-props.docx` | **1 vs 1** | 99.99% | 0.9999 | 75.95% | 80.03% | 0.9629 |
| `spec_tbl-col-props.docx` | **1 vs 1** | 99.85% | 0.9794 | 6.56% | 16.11% | 0.0650 |
| `spec_tbl-cell-access.docx` | **1 vs 1** | 99.19% | 0.9285 | 11.34% | 21.66% | 0.1481 |
| `fixtures__table_valign__table_valign.docx` | **1 vs 1** | 99.71% | 0.9704 | 14.89% | 17.76% | 0.1815 |
| `fixtures__grid_after__grid_after.docx` | **1 vs 1** | 99.58% | 0.9470 | 7.24% | 7.69% | 0.0721 |
| `table-alignment.docx` | **1 vs 1** | 94.63% | 0.8104 | 47.16% | 51.12% | 0.5767 |
| `spec_num-having-numbering-part.docx` | **1 vs 1** | 99.81% | 0.9933 | 6.78% | 21.31% | 0.2518 |
| `spec_hdr-header-footer.docx` | **2 vs 2** | 99.88% | 0.9964 | 47.59% | 51.54% | 0.6825 |
| `spec_sct-first-page-hdrftr.docx` | **6 vs 6** | 99.92% | 0.9979 | 50.61% | 53.60% | 0.6262 |
| `spec_doc-odd-even-hdrs.docx` | **2 vs 2** | 99.95% | 0.9999 | 54.52% | 61.50% | 0.8848 |
| `fixtures__dstrike__dstrike.docx` | **1 vs 1** | 99.97% | 0.9993 | 4.71% | 20.54% | 0.2239 |
| `fixtures__highlight_and_underline__highlight_and_underline.docx` | **1 vs 1** | 99.92% | 0.9976 | 41.75% | 44.12% | 0.4778 |
| `fixtures__header_footer__header_footer.docx` | **1 vs 1** | 99.96% | 0.9995 | 57.37% | 83.21% | 0.7929 |
| `fixtures__footer__footer.docx` | **1 vs 1** | 99.97% | 0.9991 | 4.82% | 16.45% | 0.1694 |
| `fixtures__footnotes__footnotes.docx` | **1 vs 1** | 99.90% | 0.9955 | 2.75% | 8.58% | 0.0844 |
| `simple-table.doc` | **1 vs 1** | 99.18% | 0.9709 | 13.26% | 33.05% | 0.3705 |
| `simple-list.doc` | **1 vs 1** | 99.51% | 0.9900 | 16.81% | 42.63% | 0.4812 |
| `57603-seven_columns.doc` | **1 vs 1** | 99.84% | 0.9833 | 21.32% | 22.46% | 0.2125 |
| **Aggregate (52 real docs, 68 pages)** | **52 / 52 (100%)** | **99.03%** | **0.9679** | **34.58%** | **45.80%** | **0.5429** |

Per-document minimum floors observed (and enforced with tight ratchet floors `>= 72%` of measured worst):
- **Min doc Whole SSIM**: `0.6333` (`52420.doc`, CI floor `>= 0.60`)
- **Min doc Whole `<=16`**: `92.02%` (`61745.docx`, CI floor `>= 91.0%`)
- **Min doc FG `<=16`**: `2.75%` (`fixtures__footnotes__footnotes.docx`, CI floor `>= 2.0%`)
- **Min doc Ink IoU**: `0.0650` (`spec_tbl-col-props.docx`, CI floor `>= 0.05`)

Notable per-document parity gains from the Round 2 layout/docbin/renderer fixes (same 150-DPI reference harness):
- `Lists.doc`: FG `<=16` `20.83%` (P1) → **`60.03%`** doc avg, Ink IoU `0.5390` (P1) → **`0.8534`** doc avg
- `DiffFirstPageHeadFoot.docx`: FG `<=16` `19.11%–24.34%` → **`48.25%`**, Ink IoU `0.3493–0.5277` → **`0.8237`**
- `heading123.docx`: Whole SSIM `0.7795` → **`0.8929`**, FG `<=16` `5.63%` → **`26.61%`**, Ink IoU `0.1463` → **`0.4399`**
- `spec_par-hyperlinks.docx`: FG `<=16` `3.59%` → **`20.85%`**, Ink IoU `0.1820` → **`0.7542`**
- `47304.doc`: FG `<=16` `5.47%` → **`27.41%`**, Ink IoU `0.2217` → **`0.6546`**
- `TestTableCellAlign.docx`: FG `<=16` `13.30%` → **`25.77%`**, FG `+/-1px` `39.20%` → **`56.80%`**, Ink IoU `0.1628` → **`0.3148`**
- `fixtures__table_border__table_border.docx`: FG `+/-1px` `31.67%` → **`100.00%`**, FG `<=16` `31.39%` → **`35.13%`**

## 4. Reproducing Locally

```bash
# Fast self-contained visual & determinism gate
DOCX4_FONT_DIR=assets/fonts ./target/release/docx4 init-sample -o /tmp/sample.docx
DOCX4_FONT_DIR=assets/fonts ./target/release/docx4 convert /tmp/sample.docx /tmp/sample_rt.docx
DOCX4_FONT_DIR=assets/fonts ./target/release/docx4 render /tmp/sample.docx /tmp/png_a --dpi 120
DOCX4_FONT_DIR=assets/fonts ./target/release/docx4 render /tmp/sample_rt.docx /tmp/png_b --dpi 120
./target/release/docx4 render-diff /tmp/png_a/page_001.png /tmp/png_b/page_001.png --threshold 2.0 --diff-out /tmp/diff.png

# Full 150-DPI external headless reference suite (52 stratified real corpus docs + per-doc ratchet)
DOCX4_FONT_DIR=assets/fonts python3 scripts/visual_parity_writer.py \
  --cli ./target/release/docx4 --dpi 150 --workers 4 --strict-pages \
  --baseline docs/visual-baseline.json \
  --max-ssim-drop 0.015 --max-w16-drop 0.5 --max-fg-drop 1.5 --max-iou-drop 0.02 \
  --min-ssim 0.95 --min-w16 98.5 --min-fg-w16 30.0 --min-ink-iou 0.50 \
  --min-doc-ssim 0.60 --min-doc-w16 91.0 --min-doc-fg-w16 2.0 --min-doc-ink-iou 0.05

# External headless roundtrip reopen & canonical XML diff gate (27 real docs)
DOCX4_FONT_DIR=assets/fonts python3 scripts/corpus_roundtrip_reopen.py \
  --cli ./target/release/docx4 --workers 4
```
