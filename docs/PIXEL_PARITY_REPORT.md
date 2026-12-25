# docx4 Pixel Parity & Determinism Report

This report records verified visual parity and deterministic rendering measurements for `docx4` across native CLI PNG/SVG/PDF outputs, WebAssembly RGBA8 outputs, and external 150-DPI headless reference comparisons.

## 1. Summary Gates

| Gate | Target | Verified Result | Command |
| :--- | :--- | :--- | :--- |
| **Native CLI vs WASM RGBA8 (`0-LSB`)** | `0` differing pixels | **100.000% exact (`0-LSB`)** across real `.docx` renders | `npm test` (`web/tests/wasm-runtime.test.mjs`) |
| **Native Multi-Thread Tile Pool (`1T`/`4T`/`8T`)** | `0` differing pixels | **100.000% exact (`0-LSB`)** | `cargo test --workspace --locked` |
| **Self-Roundtrip Visual Gate (`init-sample`)** | `mismatch_percent <= 2.0%` | **`0.0000%` mismatch**, SSIM **`1.000000`**, PSNR **`100.0 dB`** | `docx4 init-sample` → `convert` → `render` → `render-diff --threshold 2.0` |
| **PDF 1.7 Byte Reproducibility** | `cmp -s out1.pdf out2.pdf` | **Byte-identical** across repeated exports | `docx4 pdf sample.docx out1.pdf && docx4 pdf sample.docx out2.pdf && cmp -s` |
| **External Headless Reference (150 DPI, 25 real corpus docs / 33 pp)** | `pages 100%`, `SSIM >= 0.92`, `W16 >= 97.5%`, `FG-W16 >= 22.0%`, `IoU >= 0.38`, per-doc floors (`doc-SSIM >= 0.65`, `doc-W16 >= 90.0%`, `doc-FG >= 1.5%`, `doc-IoU >= 0.06`) | **25/25 exact pages**, avg **`97.79%` exact**, **`98.21%` `<=16`**, **`0.9430` SSIM**, **`25.18%` FG `<=16`**, **`0.4349` Ink IoU**, **`0.4173` FG SSIM** | `scripts/visual_parity_writer.py --strict-pages` |

## 2. Font Baseline & Cross-Platform Determinism

`docx4` bundles permissively licensed OFL metric-compatible fonts (`assets/fonts/Carlito-{Regular,Bold,Italic,BoldItalic}.ttf`), supports Linux/macOS/Windows system font discovery plus ECMA-376 Part 2 embedded `.odttf` font de-obfuscation, and honors `DOCX4_FONT_DIR` in native CLI/tests as well as `host-fonts-v1` (`docx4_register_font_bytes`) in WebAssembly. OpenType baseline ascent uses `hhea` metrics when `OS/2.fsSelection USE_TYPO_METRICS` is unset while preserving line height, keeping metrics and pagination aligned across platforms.

## 3. External 150-DPI Visual Parity Matrix (25 Real Corpus Documents, 33 Pages)

Measured against the headless reference renderer + `pdftoppm -r 150` via [`scripts/visual_parity_writer.py`](../scripts/visual_parity_writer.py) on 25 real upstream corpus fixtures (self-generated artifacts excluded by default):

| Document (150 DPI) | Page | Pages (`docx4` / Ref) | Whole Exact | Whole `<=16` | Whole MAE | Whole SSIM | FG Exact | FG `<=16` | FG `+/-1px` | Ink IoU | FG SSIM |
| :--- | :---: | :---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `61745.docx` | P1 | **1 vs 1** | 91.70% | 92.02% | 7.30 | 0.7838 | 49.41% | 50.41% | 55.44% | 0.5758 | 0.3247 |
| `chartex.docx` | P1–P3 | **3 vs 3** | 89.07%–94.70% | 89.72%–95.80% | 3.32–9.14 | 0.7538–0.8497 | 1.96%–9.66% | 4.33%–40.22% | 5.40%–44.42% | 0.1629–0.5116 | 0.2516–0.3606 |
| `DiffFirstPageHeadFoot.docx` | P1–P2 | **2 vs 2** | 99.04%–99.33% | 99.23%–99.44% | 0.81–0.92 | 0.9798–0.9840 | 6.39%–9.74% | 19.11%–24.34% | 27.40%–45.50% | 0.3493–0.5277 | 0.3904–0.6142 |
| `spec_shp-inline-shape-access.docx` | P1 | **1 vs 1** | 94.60% | 96.29% | 2.87 | 0.9325 | 2.89% | 20.51% | 25.76% | 0.4517 | 0.2766 |
| `unit_having-images.docx` | P1 | **1 vs 1** | 93.79% | 96.29% | 2.38 | 0.9492 | 1.86% | 33.63% | 43.34% | 0.7641 | 0.3625 |
| `spec_tbl-props.docx` | P1–P2 | **2 vs 2** | 99.49%–99.72% | 99.50%–99.72% | 0.72–1.13 | 0.9541–0.9689 | 24.68%–24.80% | 24.87%–25.32% | 32.39%–41.59% | 0.2482–0.2645 | 0.3186–0.3625 |
| `fixtures__insert_table__insert_table.docx` | P1 | **1 vs 1** | 99.64% | 99.65% | 0.79 | 0.9614 | 3.96% | 4.80% | 5.83% | 0.1282 | 0.0614 |
| `FancyFoot.docx` | P1–P2 | **2 vs 2** | 98.67%–99.02% | 98.80%–99.11% | 1.48–1.87 | 0.9610–0.9679 | 2.74%–4.30% | 8.41%–10.79% | 13.41%–22.07% | 0.1598–0.2297 | 0.2169–0.2662 |
| `Headers.docx` | P1–P3 | **3 vs 3** | 99.98% | 99.99% | 0.01 | 1.0000 | 19.25%–21.57% | 52.13%–54.55% | 63.56%–64.39% | 0.8995–0.9109 | 0.9732–0.9769 |
| `ComplexNumberedLists.docx` | P1 | **1 vs 1** | 99.39% | 99.68% | 0.18 | 0.9988 | 22.54% | 57.10% | 65.52% | 0.9177 | 0.9708 |
| `fixtures__table_border__table_border.docx` | P1 | **1 vs 1** | 99.91% | 99.91% | 0.22 | 0.9860 | 31.39% | 31.39% | 31.67% | 0.3138 | 0.3253 |
| `fixtures__nested_table__nested_table.docx` | P1 | **1 vs 1** | 99.65% | 99.66% | 0.85 | 0.9580 | 12.08% | 12.33% | 18.44% | 0.1295 | 0.1514 |
| `heading123.docx` | P1 | **1 vs 1** | 91.16% | 92.13% | 11.91 | 0.7795 | 0.88% | 5.63% | 13.88% | 0.1463 | 0.0526 |
| `footnotes.docx` | P1 | **1 vs 1** | 99.83% | 99.87% | 0.20 | 0.9939 | 8.43% | 26.34% | 49.53% | 0.4746 | 0.3977 |
| `testComment.docx` | P1 | **1 vs 1** | 99.52% | 99.56% | 0.17 | 0.9953 | 9.03% | 25.66% | 31.20% | 0.4026 | 0.4561 |
| `FldSimple.docx` | P1 | **1 vs 1** | 99.96% | 99.98% | 0.01 | 1.0000 | 21.53% | 55.48% | 62.23% | 0.9276 | 0.9781 |
| `TestTableCellAlign.docx` | P1 | **1 vs 1** | 99.65% | 99.66% | 0.80 | 0.9723 | 12.19% | 13.30% | 39.20% | 0.1628 | 0.1948 |
| `WithTabs.docx` | P1 | **1 vs 1** | 99.99% | 99.99% | 0.01 | 0.9997 | 8.46% | 21.39% | 79.10% | 0.7413 | 0.5900 |
| `spec_par-hyperlinks.docx` | P1 | **1 vs 1** | 99.32% | 99.36% | 0.87 | 0.9832 | 1.07% | 3.59% | 9.94% | 0.1820 | 0.0887 |
| `spec_txt-font-props.docx` | P1 | **1 vs 1** | 98.38% | 98.51% | 2.53 | 0.9561 | 4.54% | 8.50% | 23.64% | 0.2204 | 0.1627 |
| `Lists.doc` | P1–P2 | **2 vs 2** | 98.44%–99.72% | 98.69%–99.87% | 0.09–1.65 | 0.9638–0.9992 | 10.00%–21.27% | 20.83%–62.06% | 59.96%–72.31% | 0.5390–0.8931 | 0.5329–0.9528 |
| `47304.doc` | P1 | **1 vs 1** | 99.94% | 99.94% | 0.09 | 0.9980 | 1.46% | 5.47% | 17.71% | 0.2217 | 0.1310 |
| `52420.doc` | P1 | **1 vs 1** | 94.07% | 94.60% | 9.97 | 0.6801 | 2.20% | 4.82% | 9.97% | 0.0965 | 0.0638 |
| `56880.doc` | P1 | **1 vs 1** | 99.90% | 99.91% | 0.12 | 0.9989 | 27.36% | 34.19% | 53.73% | 0.6490 | 0.6983 |
| `Bug44603.doc` | P1 | **1 vs 1** | 99.48% | 99.56% | 0.95 | 0.9642 | 0.18% | 2.00% | 26.92% | 0.0747 | -0.0121 |
| **Aggregate (25 real docs, 33 pages)** | **33 pp** | **25 / 25 (100%)** | **97.79%** | **98.21%** | — | **0.9430** | **12.29%** | **25.18%** | **37.49%** | **0.4349** | **0.4173** |

Per-document minimum floors observed:
- **Min doc Whole SSIM**: `0.6801` (`52420.doc`)
- **Min doc Whole `<=16`**: `92.02%` (`61745.docx`)
- **Min doc FG `<=16`**: `2.00%` (`Bug44603.doc`)
- **Min doc Ink IoU**: `0.0747` (`Bug44603.doc`)

Apples-to-apples delta across the 17 real-corpus documents (25 pages) present in the prior 19-doc suite:
- **FG `<=16`**: `15.37%` → **`26.84%`** (`+11.47pp`, `+74.6%` relative)
- **FG `+/-1px`**: `22.86%` → **`37.13%`** (`+14.27pp`, `+62.4%` relative)
- **Ink IoU**: `0.2590` → **`0.4438`** (`+0.1848`, `+71.4%` relative)
- **FG SSIM**: `0.2151` → **`0.4340`** (`+0.2189`, `+101.8%` relative)

## 4. Reproducing Locally

```bash
# Fast self-contained visual & determinism gate
DOCX4_FONT_DIR=assets/fonts ./target/release/docx4 init-sample -o /tmp/sample.docx
DOCX4_FONT_DIR=assets/fonts ./target/release/docx4 convert /tmp/sample.docx /tmp/sample_rt.docx
DOCX4_FONT_DIR=assets/fonts ./target/release/docx4 render /tmp/sample.docx /tmp/png_a --dpi 120
DOCX4_FONT_DIR=assets/fonts ./target/release/docx4 render /tmp/sample_rt.docx /tmp/png_b --dpi 120
./target/release/docx4 render-diff /tmp/png_a/page_001.png /tmp/png_b/page_001.png --threshold 2.0 --diff-out /tmp/diff.png

# Full 150-DPI external headless reference suite (25 real corpus docs + per-doc floors)
DOCX4_FONT_DIR=assets/fonts python3 scripts/visual_parity_writer.py \
  --cli ./target/release/docx4 --dpi 150 --strict-pages \
  --min-ssim 0.92 --min-w16 97.5 --min-fg-w16 22.0 --min-ink-iou 0.38 \
  --min-doc-ssim 0.65 --min-doc-w16 90.0 --min-doc-fg-w16 1.5 --min-doc-ink-iou 0.06
```
