# docx4 Pixel Parity & Determinism Report

This report records verified visual parity and deterministic rendering measurements for `docx4` across native CLI PNG/SVG/PDF outputs, WebAssembly RGBA8 outputs, external 150-DPI headless reference comparisons, and external headless roundtrip reopen checks.

## 1. Summary Gates

| Gate | Target | Verified Result | Command |
| :--- | :--- | :--- | :--- |
| **Native CLI vs WASM RGBA8 (`0-LSB`)** | `0` differing pixels | **100.000% exact (`0-LSB`)** across real `.docx` renders | `DOCX4_FONT_DIR=assets/fonts npm test` (`web/tests/wasm-runtime.test.mjs`) |
| **Native Multi-Thread Tile Pool (`1T`/`4T`/`8T`)** | `0` differing pixels | **100.000% exact (`0-LSB`)** | `DOCX4_FONT_DIR=assets/fonts cargo test --workspace --locked` |
| **Self-Roundtrip Visual Gate (`init-sample`)** | `mismatch_percent <= 2.0%` | **`0.0000%` mismatch**, SSIM **`1.000000`**, PSNR **`100.0 dB`** | `docx4 init-sample` → `convert` → `render` → `render-diff --threshold 2.0` |
| **PDF 1.7 Byte Reproducibility** | `cmp -s out1.pdf out2.pdf` | **Byte-identical** across repeated exports | `docx4 pdf sample.docx out1.pdf && docx4 pdf sample.docx out2.pdf && cmp -s` |
| **External Headless Roundtrip Reopen (52 stratified real docs)** | `0` core-part XML diff errors, `100%` page match, `pdftotext` + `pdftoppm` SSIM/IoU + post-edit `docx4 run` reopen | **52/52 PASS** (`44` `.docx` + `8` `.doc`), `0` semantic canonical XML diff errors (core parts non-exempt), `min .docx SSIM = 0.9953`, `min .docx IoU = 0.9809`, `3/3` post-edit reopens PASS | `scripts/corpus_roundtrip_reopen.py --cli ./target/release/docx4 --workers 4` |
| **External Headless Reference Ratchet (150 DPI, 52 stratified real docs / 68 pp)** | **Linux CI floors (`regression.yml`)**: `pages 100%`, `dim_mismatches <= 5`, `SSIM >= 0.95`, `W16 >= 98.5%`, `FG-W16 >= 28.0%`, `IoU >= 0.46`, per-doc floors (`doc-SSIM >= 0.60`, `doc-W16 >= 91.0%`, `doc-FG >= 2.2%`, `doc-IoU >= 0.07`) + monotonic baseline ratchet (`-0.015` SSIM / `-0.5pp` W16 / `-1.5pp` FG / `-0.02` IoU) | **Linux CI measured (Ubuntu run `51874961617`, `profiles.linux`)**: `52/52` pages, **`98.74%` exact**, **`98.98%` W16**, **`0.9670` SSIM**, **`28.08%` FG `<=16`**, **`48.78%` FG `+/-1px`**, **`0.5068` Ink IoU**, **`0.5089` FG SSIM** (`min FG 2.42%`, `min IoU 0.0734`)<br>**macOS local (`profiles.macos`, CoreText `hhea` delta on 12 Carlito docs)**: `52/52` pages, **`63/68` (`92.65%`) exact dims**, **`0/68` true 0-LSB pages**, **`0` blank pages**, `98.73%` exact / `98.96%` W16 / `1.2799` MAE / `0.9651` SSIM, **`14.18%` FG exact**, **`24.48%` FG `<=16`**, **`38.42%` FG `+/-1px`**, **`0.4181` Ink IoU**, **`0.3914` FG SSIM** (`min FG 3.90%`, `min IoU 0.0931`) | `scripts/visual_parity_writer.py --strict-pages --max-dim-mismatches 5 --baseline docs/visual-baseline.json` |

> **Honest Interpretation of Whole-Page vs Foreground 0-LSB Metrics**:
> - **Internal determinism is 100.000% `0-LSB` exact**: Native CLI vs WebAssembly RGBA8 (`host-fonts-v1`), multi-thread tile pools (`1T`/`4T`/`8T`), and repeated PDF 1.7 exports are bit-identical.
> - **External cross-engine parity is NOT 1:1 `0-LSB` exact (`0/68` pages have `exact_diff_px == 0`)**: Whole-page `Exact` (`~98.7%`) and `<=16` (`~99.0%`) are heavily dominated by white page background (mean reference ink coverage is `1.047%` and median is `0.226%` across the 68 pages). Foreground metrics (`FG Exact`, `FG <=16`, `FG +/-1px`, `Ink IoU`, `FG SSIM`) are the real parity signal.
> - **Canvas dimensions (`63/68` exact, `5` mismatches)**: Ceiling rounding (`ceil(twip * dpi / 1440)`) matches 100% of all 21 standard ISO A4 (`11906x16838` twips → `1241x1754` px) and all US Letter (`12240x15840` → `1275x1650` px) pages. The remaining 5 pages (`fixtures__table_border`, `heading123`, `47304.doc`, `fixtures__footer`, `57603-seven_columns.doc`) declare non-standard near-A4 `<w:pgSz>` (`11900x16840` or `11906x16840` twips → `1240x1755` / `1241x1755` px) that the headless reference snaps to ISO A4 (`1241x1754`).

## 2. Font Baseline & Cross-Platform Determinism

`docx4` bundles three permissively licensed metric-compatible font families in `assets/fonts/` so that native CLI renders, WebAssembly renders, and headless reference renders share identical OpenType glyph metrics across macOS and Linux CI runners:

- `Carlito-{Regular,Bold,Italic,BoldItalic}.ttf` (OFL-1.1, v1.103)
- `Caladea-{Regular,Bold,Italic,BoldItalic}.ttf` (Apache-2.0, v1.002)
- `LiberationSerif-{Regular,Bold,Italic,BoldItalic}.ttf` (OFL-1.1, v2.1.5)

In `.github/workflows/regression.yml`, these bundled `.ttf` binaries are installed into `/usr/local/share/fonts/docx4/` together with `/etc/fonts/conf.d/09-docx4-metric-aliases.conf` (aliasing standard sans/serif/monospace document families to the bundled metric-compatible faces ahead of distro packages) and refreshed via `fc-cache -f`, eliminating OS-package font version drift between macOS and Ubuntu runners. `docx4` resolves `assets/fonts` independent of working directory (`DOCX4_FONT_DIR` → executable ancestors → `CARGO_MANIFEST_DIR` ancestors → CWD ancestors → system directories), supports ECMA-376 Part 2 embedded `.odttf` de-obfuscation, and exposes `host-fonts-v1` (`docx4_register_font_bytes`) in WebAssembly.

> **Why Linux CI and macOS Local Metrics Differ on 12 `Carlito` Documents (OpenType `usWinAscent` vs CoreText `hhea`)**:
> `Carlito-*.ttf` clears `OS/2.USE_TYPO_METRICS` and declares `usWinAscent = 1950` vs `hhea.ascender = 1536` (`414` font units = `4.63px` at 11pt 150 DPI). `docx4` renders identically (`0-LSB`) on all operating systems using OpenType `usWinAscent` when `USE_TYPO_METRICS` is clear, matching Linux FreeType and Windows WordprocessingML engines. macOS CoreText uses `hhea.ascender` regardless, causing a predictable ~4.6px vertical offset on `Carlito` documents in local macOS reference runs while `Caladea` and `LiberationSerif` (`usWinAscent == hhea.ascender`) match identically across both OSes. See [docs/QUALITY_QUEUE.md](QUALITY_QUEUE.md) for the complete root-cause analysis and prioritized worst-case queue.

## 3. External 150-DPI Visual Parity Ratchet (52 Stratified Real Corpus Documents, 68 Pages)

Measured against the headless reference renderer + `pdftoppm -r 150` via [`scripts/visual_parity_writer.py`](../scripts/visual_parity_writer.py) and pinned per document in [`docs/visual-baseline.json`](visual-baseline.json) (self-generated artifacts excluded by default; `linux` CI-enforced baseline shown first, side-by-side with local `macos` measurement):

| Platform Profile | Pages Matched | Exact Dims | Blank Pages (`d4/Ref`) | Whole `<=16` | Whole SSIM | FG Exact | FG `<=16` | FG `+/-1px` | Ink IoU | Min Doc FG `<=16` | Min Doc Ink IoU | CI Enforced? |
| :--- | :---: | :---: | :---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| **Linux CI (`profiles.linux`, Ubuntu `51874961617`)** | **52 / 52** | `<= 5` mismatches (`--max-dim-mismatches 5`) | `0 / 0` (post-fix) | **`98.98%`** | **`0.9670`** | `16.13%` | **`28.08%`** (`>= 28.0%` gate) | **`48.78%`** | **`0.5068`** (`>= 0.46` gate) | `2.42%` (`>= 2.2%` gate) | `0.0734` (`>= 0.07` gate) | **Yes (`regression.yml`)** |
| **macOS Local (`profiles.macos` measured)** | **52 / 52** | **63 / 68 (`92.65%`)** | **`0 / 0`** | `98.96%` | `0.9651` | `14.18%` | `24.48%` | `38.42%` | `0.4181` | `3.90%` (`fixtures__insert_table`) | `0.0931` (`fixtures__insert_table`) | Local dev |

### Wave 1 Incremental Lifts (On Top of Round 3 `v0.9.0`)

- **Canvas Dimensions**: `43/68` (`63.24%`) → **`63/68` (`92.65%`)** exact width/height matches (`page_dim_twip_to_px` ceiling rounding across 1T, dirty-region, and parallel tile pool renderers).
- **`spec_hdr-header-footer.docx`**: P2 Ink IoU `0.4393` → **`0.9262`**, doc avg FG `<=16` `47.59%` → **`60.26%`**, Ink IoU `0.6825` → **`0.9259`** (forward-ordered section partitioning + `linkToPrevious` header/footer inheritance).
- **`spec_sct-first-page-hdrftr.docx`**: eliminated blank P5 (`d4` blank pages `1` → **`0`**; P5 IoU `0.0000` → **`0.2961`** on macOS CoreText), doc avg FG `<=16` `10.91%` → **`13.88%`**, Ink IoU `0.2013` → **`0.2796`**.
- **Spacing & Table Fidelity**: preserved `w:spacing`/`w:w`/CJK autospace advances during glyph-cluster coalescing, wired `w:tblStylePr` conditional table formatting + dark-fill (`luma < 100`) auto-contrast into `layout_paragraph_full_with_table_ctx`, and aligned list bullets on tall inline visual lines.

### Round 3 Verified Live Linux CI Lifts (`51874961617`, Same 150-DPI External Harness)

| Document | Before (R2 Linux) FG `<=16` / Ink IoU | After (R3 Live Linux CI) FG `<=16` / Ink IoU | Delta | Root Cause Fixed |
| :--- | :---: | :---: | :---: | :--- |
| `FldSimple.docx` | `10.46%` / `0.2564` | **`55.48%`** / **`0.9276`** | **`+45.02pp` / `+0.6712`** | OpenType `usWinAscent` baseline restoration (`Carlito`) |
| `spec_num-having-numbering-part.docx` | `6.78%` / `0.2518` | **`47.74%`** / **`0.8741`** | **`+40.96pp` / `+0.6223`** | Style-inherited `<w:numPr>` cascade (`StyleSheet::resolve_paragraph_num_pr`) |
| `WithTabs.docx` | `7.22%` / `0.2780` | **`31.09%`** / **`0.8342`** | **`+23.87pp` / `+0.5562`** | OpenType `usWinAscent` baseline restoration (`Carlito`) |
| `ComplexNumberedLists.docx` | `10.48%` / `0.2545` | **`33.59%`** (`64.96%` `+/-1px`) / **`0.7270`** | **`+23.11pp` / `+0.4725`** | OpenType `usWinAscent` baseline restoration (`Carlito`) |
| `spec_tbl-col-props.docx` | `6.56%` / `0.0650` | **`29.31%`** (`62.50%` `+/-1px`) / **`0.2909`** | **`+22.75pp` / `+0.2259`** | Empty `<w:gridCol/>` preserved as `Twip(0)` in `parse_table_depth` |
| `Lists.doc` | `13.11%` / `0.2669` | **`34.74%`** (`69.17%` `+/-1px`) / **`0.6780`** | **`+21.64pp` / `+0.4111`** | OpenType `usWinAscent` baseline restoration (`Carlito`) |
| `fixtures__footnotes__footnotes.docx` | `2.54%` / `0.0719` | **`21.77%`** (`49.94%` `+/-1px`) / **`0.3682`** | **`+19.23pp` / `+0.2963`** | Footnote separator stroke/color (`14` twip `#000000`) & vertical offset (`+95`/`+180`) |
| `omml_equations.docx` | `8.84%` / `0.1605` | **`25.20%`** / **`0.4360`** | **`+16.36pp` / `+0.2755`** | OpenType `usWinAscent` baseline restoration (`Carlito`) |
| `DiffFirstPageHeadFoot.docx` | `12.32%` / `0.2771` | **`28.41%`** (`62.47%` `+/-1px`) / **`0.6555`** | **`+16.08pp` / `+0.3784`** | OpenType `usWinAscent` baseline restoration (`Carlito`) |
| `fixtures__grid_after__grid_after.docx` | `7.24%` / `0.0721` | **`23.27%`** (`82.67%` `+/-1px`) / **`0.2319`** | **`+16.03pp` / `+0.1598`** | Floating table `<w:tblpPr>` positioning (`tblpY`, `tblpX`, anchors) |
| `Headers.docx` | `8.59%` / `0.2070` | **`22.71%`** (`59.50%` `+/-1px`) / **`0.6217`** | **`+14.12pp` / `+0.4147`** | OpenType `usWinAscent` baseline restoration (`Carlito`) |
| `Bug44603.doc` | `2.79%` / `0.0893` | **`9.50%`** (`41.35%` `+/-1px`) / **`0.1977`** | **`+6.71pp` / `+0.1084`** | `[MS-DOC]` `PICF` scaled EMU extents + `Thorndale AMT` serif alias (LO reopen IoU `0.0420 -> 0.5914`) |
| `fixtures__footer__footer.docx` | `3.92%` / `0.1706` | **`6.38%`** (`24.32%` `+/-1px`) / **`0.2720`** | **`+2.46pp` / `+0.1014`** | OpenType `usWinAscent` baseline alignment in footer layout |
| `52420.doc` | `5.44%`, LO reopen `1 vs 2` pp | **`5.12%`**, **LO reopen `1 vs 1` pp** | Exact page match | Empty-para `<w:pPr><w:rPr>` sizing, style-indent reset, `para_mark_chp` tab inheritance |

See [docs/visual-baseline.json](visual-baseline.json) for all 52 per-document Linux CI and macOS local baseline entries and [docs/QUALITY_QUEUE.md](QUALITY_QUEUE.md) for the tracked remaining quality queue.

## 4. Reproducing Locally

```bash
# Fast self-contained visual & determinism gate
DOCX4_FONT_DIR=assets/fonts ./target/release/docx4 init-sample -o /tmp/sample.docx
DOCX4_FONT_DIR=assets/fonts ./target/release/docx4 convert /tmp/sample.docx /tmp/sample_rt.docx
DOCX4_FONT_DIR=assets/fonts ./target/release/docx4 render /tmp/sample.docx /tmp/png_a --dpi 120
DOCX4_FONT_DIR=assets/fonts ./target/release/docx4 render /tmp/sample_rt.docx /tmp/png_b --dpi 120
./target/release/docx4 render-diff /tmp/png_a/page_001.png /tmp/png_b/page_001.png --threshold 2.0 --diff-out /tmp/diff.png

# Full 150-DPI external headless reference suite (52 stratified real corpus docs + monotonic baseline ratchet)
DOCX4_FONT_DIR=assets/fonts python3 scripts/visual_parity_writer.py \
  --cli ./target/release/docx4 --dpi 150 --workers 4 --strict-pages --max-dim-mismatches 5 \
  --baseline docs/visual-baseline.json --baseline-profile auto \
  --max-ssim-drop 0.015 --max-w16-drop 0.5 --max-fg-drop 1.5 --max-iou-drop 0.02

# Full 52-doc 3-layer external headless roundtrip reopen, core-part semantic XML diff & post-edit gate
DOCX4_FONT_DIR=assets/fonts python3 scripts/corpus_roundtrip_reopen.py \
  --cli ./target/release/docx4 --workers 4
```
