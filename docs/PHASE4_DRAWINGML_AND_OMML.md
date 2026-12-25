# docx4 Phase 4 DrawingML vector shapes, ECMA-376 Office Math, and unified 2D hit-testing

This document specifies the Q16 fixed-point DrawingML vector scene graph, TeX-style ECMA-376 Office Math (`m:oMath` / `m:oMathPara`) typesetting engine, unified 4-domain `HitContainerTag(u32)` 2D hit-testing, and 4x sub-scanline anti-aliased rasterizer implemented in `docx4` Phase 4.

## 1. Q16 fixed-point DrawingML scene graph (`docx4-drawing` and `docx4-units`)

- `Affine2dQ16` (`crates/docx4-units/src/lib.rs`) composes hierarchical `<wpg:wgp>` child coordinate frames (`chOff` / `chExt` -> `off` / `ext`), `<a:xfrm rot="..."/>` 60,000th-degree rotations (`sin_cos_deg60k_q16`), and `flipH` / `flipV` reflections using pure 64-bit Q16.16 fixed-point matrix multiplication with zero floating-point drift.
- `docx4-drawing` (`crates/docx4-drawing/src/lib.rs`) tessellates preset geometries (`rect`, `roundRect`, `ellipse`, `diamond`, `hexagon`, `parallelogram`, `rightArrow`, `chevron`, `flowChartProcess`, `flowChartDecision`), stepped/straight connectors (`straightConnector1`, `bentConnector3`), and `<a:custGeom>` cubic/quadratic Bezier paths into flat `FlattenedShape` contours, preserving OOXML `<wps:cNvPr id="..."/>` non-visual shape identifiers (`1..=0x0FFF`).
- `DashPatternBits(u16)` (`crates/docx4-units/src/lib.rs`) encodes `prstDash` styles (`solid`, `dot`, `dash`, `lgDash`, `dashDot`, `lgDashDot`) in a single 16-slot bitmask evaluated via `(((step % period) * 16) / period) & 15`, paired with rotated `triangle`, `stealth`, `diamond`, and `oval` connector arrowheads and stroke endpoint trimming.
- Every `FlattenedShape` carries an 8x8 `u64` spatial bitboard (`grid_mask64` inflated by `Twip(90)` stroke tolerance) over the `DrawingScene` extent so `DrawingScene::hit_test_local` skips non-overlapping polygons and polylines in `O(1)` bit tests before running exact non-zero winding or segment-distance checks.

## 2. ECMA-376 Office Math typesetting and sub-atom hit-testing (`docx4-omml`)

- `docx4-omml` (`crates/docx4-omml/src/lib.rs`) parses `<m:oMathPara>` and inline `<m:oMath>` trees (`Fraction`, `Radical`, `Superscript`, `Subscript`, `SubSup`, `Nary`, `Delimiter`, `Matrix`, `Accent`, `Bar`, `Boxed`) without external crates.
- `layout_math_expr` recursively computes TeX-style `ascent`, `descent`, math-axis alignment (`0.25 em`), script scale-downs (`70%` / `55%`), stretchable radical vinculums and surds, `undOvr` vs `subSup` n-ary limits (`∑`, `∏`, `∫`), matrix column widths, and circumflex/overline accents (`y_acc = -base.ascent - 0.18 em`).
- All `MathAtomHitBox` records (16 `MathAtomRole` variants) are pre-sorted at layout time by descending `(depth, -area, orig_idx)` specificity and indexed in an 8x8 `u64` `grid_mask64` bitboard (inflated by `Twip(24)`). `LaidOutMath::hit_test_local_fast` returns zero-allocation `MathSubAtomFastHit` results in `27.6 ns/query`.

## 3. Unified 4-domain `HitContainerTag(u32)` and 4x AA vector rasterizer (`docx4-layout` and `docx4-render`)

- `HitContainerTag(u32)` (`crates/docx4-layout/src/lib.rs`) reserves bits `[31..30]` to distinguish four interactive hit domains in one 32-bit word:
  - `00`: body/column paragraph text
  - `01`: `wps:txbx` rich textbox paragraphs (`[29..18: shape_id] | [17..6: txbx_para] | [5..0: group_depth]`)
  - `10`: `w:tbl` table cells (`[29..20: row] | [19..12: col] | [11..0: cell_block]`)
  - `11`: `m:oMath` sub-atoms (`[29..22: eq_idx] | [21..6: atom_id] | [5..0: MathAtomRole]`)
- `PlacedMathBoxRef::top_y()` (`baseline_y - math.ascent`) anchors equation hit-boxes to the top-left `(0, 0)` origin of `LaidOutMath`, and `PageHitIndex::hit_test_twip` uses deterministic 4-tuple tie-breaking `(y_dist, x_dist, layer_priority, line_idx)` across 64-band `LZCNT`/`TZCNT` lookups.
- `BlockSummaryMask` (`crates/docx4-units/src/lib.rs`) adds `HAS_VECTOR_SHAPE`, `HAS_GROUP_SHAPE`, `HAS_TEXTBOX`, `HAS_INLINE_MATH`, and `HAS_DISPLAY_MATH` predicate bits plus delimiter-normalized `insert_bloom_text`, feeding `docx4-query`'s `CardinalityOrderedBitmapJoin` over `BitChunk64` postings.
- `docx4-render` (`crates/docx4-render/src/lib.rs`) rasterizes filled polygons and arrowheads with 4x vertical sub-scanline anti-aliasing, strokes dashed polylines via `DashPatternBits`, renders `MathPrimitive` glyphs/rules/radicals, and draws `HitProbeOverlay` verification crosshairs and margin callout pills.

## 4. Native Apple Silicon (`arm64`) 5-iteration interleaved benchmarks

Measured natively on Apple M4 Pro (12 cores, macOS `arm64`) with `cargo run --release -p docx4 --example phase4_verify_and_bench`:

| Workload | Baseline median (min..max) | Phase 4 median (min..max) | Speedup or latency | Verification invariant |
| :--- | :--- | :--- | :--- | :--- |
| 40,000 2D DrawingML shape hit-tests (36 grouped shapes) | 16,436 us (16,246..16,456 us) | 2,152 us (2,127..2,211 us) | 7.64x (53.8 ns/query) | 40,000/40,000 exact `(shape_id, depth, txbx)` match (`0x5ce920`) |
| 40,000 2D `m:oMath` sub-atom hit-tests (40 nested atoms) | 1,598 us (1,590..1,637 us) | 1,104 us (1,099..1,169 us) | 1.45x (27.6 ns/query) | 40,000/40,000 exact `(atom_id, role, utf8)` match (`0x51e102a`) |
| 8,000-block multi-modal `m:oMath` + token query | 27 us (26..33 us) full scan | 6 us (6..7 us) `BitChunk64` join | 4.50x (ZoneMap+Bloom 21 us) | 4/8,000 candidates checked, 4/4 exact hits |
| 20,000 unified page 2D hit-tests (Body + Textbox + Table + oMath) | 1,004 us (1,001..1,007 us) | 617 us (538..716 us) | 1.63x (30.9 ns/query) | 20,000/20,000 exact 4-domain `HitContainerTag` match |
| End-to-end showcase layout + 150-DPI 4x AA render (`1240 x 1754`) | 6.28 ms cold render (6.23..6.89 ms) | 0.87 ms layout + 2.90 ms warm render | 3.77 ms warm frame | 5-tier ECMA-376 conformance clean (`0` findings) |
