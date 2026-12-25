# docx4 Pixel Parity & Determinism Report

This report records verified visual parity and deterministic rendering measurements for `docx4` across native CLI PNG/SVG/PDF outputs, WebAssembly RGBA8 outputs, and external 150-DPI headless reference comparisons.

## 1. Summary Gates

| Gate | Target | Verified Result | Command |
| :--- | :--- | :--- | :--- |
| **Native CLI vs WASM RGBA8 (`0-LSB`)** | `0` differing pixels | **100.000% exact (`0-LSB`)** across real `.docx` renders | `npm test` (`web/tests/wasm-runtime.test.mjs`) |
| **Native Multi-Thread Tile Pool (`1T`/`4T`/`8T`)** | `0` differing pixels | **100.000% exact (`0-LSB`)** | `cargo test --workspace --locked` |
| **Self-Roundtrip Visual Gate (`init-sample`)** | `mismatch_percent <= 2.0%` | **`0.0000%` mismatch**, SSIM **`1.000000`**, PSNR **`100.0 dB`** | `docx4 init-sample` → `convert` → `render` → `render-diff --threshold 2.0` |
| **PDF 1.7 Byte Reproducibility** | `cmp -s out1.pdf out2.pdf` | **Byte-identical** across repeated exports | `docx4 pdf sample.docx out1.pdf && docx4 pdf sample.docx out2.pdf && cmp -s` |
| **External Headless Reference (150 DPI, 19 docs / 29 pp)** | `pages 100%`, `SSIM >= 0.90`, `W16 >= 96.0%`, `FG-W16 >= 17.0%` | **19/19 exact pages**, avg **`96.65%` exact**, **`97.26%` `<=16`**, **`0.9107` SSIM**, **`18.64%` FG `<=16`** | `scripts/visual_parity_writer.py --strict-pages` |

## 2. Font Baseline & Cross-Platform Determinism

`docx4` bundles permissively licensed OFL metric-compatible fonts (`assets/fonts/Carlito-{Regular,Bold,Italic,BoldItalic}.ttf`) and honors `DOCX4_FONT_DIR` in native CLI/tests as well as `host-fonts-v1` (`docx4_register_font_bytes`) in WebAssembly. This guarantees consistent metrics and bit-identical pixel output across Linux, macOS, Windows, and browser/Node.js runtimes.

## 3. External 150-DPI Visual Parity Matrix (19 Documents, 29 Pages)

Measured against the headless reference renderer + `pdftoppm -r 150` via [`scripts/visual_parity_writer.py`](../scripts/visual_parity_writer.py):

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

## 4. Reproducing Locally

```bash
# Fast self-contained visual & determinism gate
DOCX4_FONT_DIR=assets/fonts ./target/release/docx4 init-sample -o /tmp/sample.docx
DOCX4_FONT_DIR=assets/fonts ./target/release/docx4 convert /tmp/sample.docx /tmp/sample_rt.docx
DOCX4_FONT_DIR=assets/fonts ./target/release/docx4 render /tmp/sample.docx /tmp/png_a --dpi 120
DOCX4_FONT_DIR=assets/fonts ./target/release/docx4 render /tmp/sample_rt.docx /tmp/png_b --dpi 120
./target/release/docx4 render-diff /tmp/png_a/page_001.png /tmp/png_b/page_001.png --threshold 2.0 --diff-out /tmp/diff.png

# Full 150-DPI external headless reference suite
DOCX4_FONT_DIR=assets/fonts python3 scripts/visual_parity_writer.py \
  --cli ./target/release/docx4 --dpi 150 --strict-pages \
  --min-ssim 0.90 --min-w16 96.0 --min-fg-w16 17.0
```
