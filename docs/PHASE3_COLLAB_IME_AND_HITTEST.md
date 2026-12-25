# docx4 Phase 3 interactive hit-testing, Korean IME, UndoTree, and OT collaboration

This document specifies the low-level bit representations, inverse coordinate mapping, Korean 2-Beolsik composition automaton, non-destructive `UndoTree`, and multi-peer Operational Transformation protocol implemented in `docx4` Phase 3.

## 1. 64-band `u64` bitboard pixel hit-testing (`PageHitIndex` and `ViewportHitIndex`)

- `ViewportHitIndex` (`crates/docx4-layout/src/lib.rs`) maps arbitrary multi-page scroll coordinates `(px_x, scroll_px_y, dpi)` to `(page_index, local_x_twip, local_y_twip)` in `O(log P)` via `FenwickIndex::find_bucket`.
- `PageHitIndex` partitions page height into 64 horizontal Y-bands tracked by a single `occupied_bands_mask: u64` bitboard and flat CSR arrays (`band_offsets: [u32; 65]`, `band_entries: Vec<u32>`).
- Clicks in empty margin or inter-paragraph bands jump directly to the nearest occupied band above and below using single-cycle `u64::leading_zeros` (`LZCNT`) and `u64::trailing_zeros` (`TZCNT`) instructions.
- Candidate lines are scored by 2D `(y_dist, x_dist)` distance (disambiguating multi-column `w:cols` bands and table cells sharing identical Y coordinates) and carries a bit-packed `HitContainerTag(u32)` (`[31: IS_TABLE_CELL] | [30..20: row] | [19..12: col] | [11..0: cell_block]`).
- Within the winning line, `clusters.partition_point` performs `O(log C)` binary search over monotonic cluster midpoints (`x_twip + advance_twip / 2`) to resolve exact UTF-8 character boundaries and `CaretAffinity`.

## 2. Bit-packed 32-bit Korean 2-Beolsik Hangul automaton (`HangulSyllableBits`)

- `HangulSyllableBits(u32)` (`crates/docx4-session/src/lib.rs`) packs an entire composing Hangul syllable into one 32-bit register with zero heap allocation:
  - `[4..0]`: `cho` (`0..19` or `0x1F`)
  - `[9..5]`: `jung` (`0..21` or `0x1F`)
  - `[14..10]`: `jong` (`0..28`, `0` = none)
  - `[19..15]`: `jung_first` (first vowel of compound vowels `ㅘ, ㅙ, ㅚ, ㅝ, ㅞ, ㅟ, ㅢ`)
  - `[24..20]`: `jong_first` (first consonant of compound batchim `ㄳ, ㄵ, ㄶ, ㄺ, ㄻ, ㄼ, ㄽ, ㄾ, ㄿ, ㅀ, ㅄ`)
- `Hangul2BeolsikAutomaton` implements the KS X 5002 2-Beolsik layout, liaison splitting (`한 + ㅏ -> 하 + 나`, `닭 + ㅏ -> 달 + 가`), and jamo-by-jamo Backspace rollback (`닭 -> 달 -> 다 -> ㄷ -> Idle`) inside the ephemeral IME overlay without polluting `UndoTree`.

## 3. Non-destructive delta `UndoTree` and real-time Jupiter OT (`docx4-collab`)

- `OpId(u64)` packs `[63..48: replica_id (16b)] | [47..16: seq (32b)] | [15..0: flags (16b)]` for single-register deterministic tie-breaking.
- `CollabOp` (`InsertText`, `DeleteText`, `SplitParagraph`, `JoinParagraph`, `Batch`, `NoOp`) forms a total invertible algebra (`op.inverse()`) satisfying the TP1 convergence diamond across all 2D multi-paragraph `(block, utf8_offset)` operation pairs.
- `UndoTree` stores delta operations in an append-only node arena (`Vec<UndoNode>`). Undoing and typing a new edit forks a sibling child without deleting prior redo timelines; `checkout_node` jumps across any two historical branches via Lowest Common Ancestor (LCA) traversal in `O(tree_distance)` delta steps.
- `CollabServerHub` and `CollabClientState` reconcile pipelined multi-operation client bursts, transform remote collaborator presence cursors, shift active local Korean IME `Composing.anchor` offsets in place during concurrent remote edits, and execute Selective Collaborative Undo (`build_selective_undo_op`) without reverting other peers' edits.

## 4. Native Apple Silicon (`arm64`) 5-iteration interleaved benchmarks

Measured natively on macOS (`arm64`) with `cargo run --release -p docx4 --example phase3_verify_and_bench`:

| Workload | Baseline median | Phase 3 median | Speedup or throughput | Verification invariant |
| :--- | ---: | ---: | ---: | :--- |
| 20,000 2D pixel hit-test queries (128-line 2-column page) | 4,533 us (linear scan) | 1,162 us (`u64` bitboard + bsearch) | 3.90x (58 ns/query) | 20,000/20,000 exact `(block, utf8, cell)` match |
| 4,000-block Undo/Redo + 50 branch forks (350 ops) | 105,376 us (`Vec<Block>` clone) | 175 us (delta `UndoTree`) | 602.15x | Both forked timelines preserved via LCA checkout |
| 200,000 Korean 2-Beolsik keystrokes (`HangulSyllableBits`) | n/a | 771 us | 259.40M keys/s (3.86 ns/key) | Compound vowel, batchim, and liaison exactness |
| 3,000 concurrent 3-peer multi-paragraph OT operations | n/a | 12,874 us | 233,028 ops/s | 100% 3-way convergence + active IME preservation |
