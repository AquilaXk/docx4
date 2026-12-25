# docx4 Phase 2 architecture and benchmark reference

This document specifies the bit-level data structures, query optimizer execution paths, 2-pass layout mechanics, pure-Rust image decoders, and 149-document pure-Rust conformance suite in `docx4` Phase 2.

## 1. Bit-level and low-level data structures

- `BitChunk64` (`crates/docx4-units/src/lib.rs`): Roaring-style sparse 64-bit block bitmap storing sorted `(chunk_idx: u32, bits: u64)` pairs. Hardware `u64::count_ones` (`POPCNT`) computes exact posting cardinality in one register loop, two-pointer merges compute `AND`, `OR`, and `AND NOT` without touching empty 64-block spans, and `u64::trailing_zeros` (`TZCNT`) with `bits &= bits - 1` enumerates matching block indices without 64-way bit branches.
- `ScanlineIntervalSet` (`crates/docx4-units/src/lib.rs`): Stack-friendly 1D horizontal interval algebra that subtracts padded floating `wp:anchor` boxes (`wrapSquare`, `wrapTight`, `wrapTopAndBottom`) from column spans to yield exact per-line origin and available width in Twips.
- `FieldDirtyMask` (`crates/docx4-units/src/lib.rs`): Bit-packed `u32` mask tracking `NEEDS_TOTAL_PAGES`, `NEEDS_BOOKMARK_PAGES`, `NEEDS_TOC`, and `NEEDS_SEQ`. Documents with mask `0` finish pagination in 1 pass; documents with non-zero forward page references run Pass 2 automatically.
- `NumberingEvaluator` (`crates/docx4-numbering/src/lib.rs`): Stack-allocated 9-level counter registers (`[i32; 9]` plus `u16` active level bitmask) implementing `lvlOverride`, `startOverride`, `lvlRestart`, `isLgl`, and Korean `ganada` / `chosung` formatting without heap maps on the hot counter path.
- `ToggleBitset16`, `BlockSummaryMask` (`u64` zone map + 32-bit 2-hash Bloom filter), Slicing-by-4 CRC-32 (`4 × 256` lookup tables), `[u8; 256]` XML byte-class LUT, and `O(log N)` Fenwick trees (`FenwickIndex`).

## 2. Cost-based query optimizer (`docx4-query`)

`DocumentIndex::plan` evaluates candidate access paths in ascending estimated cost:

1. `StoryProjectionOnly`: Skips parsing untouched OPC stories (`headers`, `footers`, `footnotes`, `endnotes`, `comments`) when `Query::select_stories` excludes them.
2. `SecondaryHashIndex`: `O(1)` lookup for single selective `style_id`, `bookmark_name`, or `revision_author` predicates.
3. `CardinalityOrderedBitmapJoin`: Intersects `InvertedBitmapIndex` `BitChunk64` postings across structural flags, style IDs, revision authors, list `numId` values, and folded lexical tokens. Before intersecting, the planner sorts postings by ascending `POPCNT` cardinality so the rarest posting short-circuits empty 64-block spans immediately.
4. `ZoneMapAndBloomScan`: Single-instruction bitwise `(summary.0 & required) == required` test across contiguous 8-byte block summaries.
5. `FullLinearScan`: Fallback when no selective predicate is supplied.

## 3. Pure-Rust image decoding and 150-DPI visual parity

- `docx4-image` decodes PNG (`IHDR`, `PLTE`, `tRNS`, `IDAT`, all 5 scanline filters including `Paeth`, bit depths 1/2/4/8/16, color types 0/2/3/4/6) and Baseline JPEG (`SOF0`/`SOF1`, `DQT`, `DHT` with 256-entry 8-bit prefix LUT, `DRI`/`RSTn`, `0xFF 0x00` byte-unstuffing, `Q13` fixed-point 2D Integer IDCT, BT.601 YCbCr to RGBA8 across `4:4:4`, `4:2:2`, and `4:2:0`) under `#![forbid(unsafe_code)]`, plus area-box downsampling and premultiplied bilinear upsampling.
- `docx4-layout` and `docx4-render` render multi-section, multi-column (`w:cols` + `w:sep`), 2-pass `TOC`/`PAGE`/`NUMPAGES`/`PAGEREF`, multi-level Korean `ganada` numbering, inline (`wp:inline`) and floating (`wp:anchor`) images, `vMerge` vertically merged tables, redlines, and footnotes to `1240 × 1754 px` A4 PNGs at 150 DPI, achieving `88.55%` (Page 1, ink `9.95%` vs `10.11%`) and `94.02%` (Page 2, ink `4.91%` vs `5.04%`) pixel canvas agreement against the headless reference renderer.

## 4. Five-iteration interleaved release benchmarks

Measured with `cargo run --release -p docx4 --example phase2_verify_and_bench` (5 interleaved runs per workload):

| Workload | Baseline median | Optimized median | Speedup | Verification invariant |
| :--- | ---: | ---: | ---: | :--- |
| 4 MiB CRC-32 checksum | 33,593 us (bit-by-bit) | 3,293 us (Slicing-by-4) | 10.20x | IEEE 802.3 digest `0xed909e0e` |
| 8,000-block selective multi-predicate query | 27 us (full AST scan) | 12 us (`BitChunk64` POPCNT join) | 2.25x | `3 / 8,000` candidates checked (99.96% pruned) |
| 4,000-block (211-page) single-paragraph edit relayout | 192.86 ms (cold pagination) | 35.93 ms (`Arc` cache + Fenwick) | 5.37x | `3,999` hits, `1` miss, identical 211 pages |
| Pure-Rust PNG decode (`220 × 150` RGBA chart) | n/a | 211 us | n/a | Exact pixel dimensions and RGBA buffer |
| 149-document conformance corpus 4-stage pipeline | n/a | 1,242.11 ms total | n/a | 131 roundtrips + 18 corrupt caught + 155 pages |
