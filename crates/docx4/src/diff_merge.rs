// SPDX-License-Identifier: MIT OR Apache-2.0
//! Structural Word document diff (Myers LCS) and 3-way merge engine with FNV-1a block fingerprinting.

use docx4_model::{
    Block, InlineNode, Paragraph, ParagraphProps, Run, RunItem, RunProps, Table, WordDocument,
};

/// Single edit operation in a structural block-level diff.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BlockDiffOp {
    Equal {
        left_idx: usize,
        right_idx: usize,
    },
    Delete {
        left_idx: usize,
        text: String,
    },
    Insert {
        right_idx: usize,
        text: String,
    },
    Modify {
        left_idx: usize,
        right_idx: usize,
        inline_ops: Vec<WordDiffOp>,
    },
}

/// Word/token-level diff operation inside a modified paragraph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WordDiffOp {
    Equal(String),
    Delete(String),
    Insert(String),
}

/// Summary of structural differences between two `WordDocument` instances.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentDiffReport {
    pub ops: Vec<BlockDiffOp>,
    pub equal_blocks: usize,
    pub inserted_blocks: usize,
    pub deleted_blocks: usize,
    pub modified_blocks: usize,
}

impl DocumentDiffReport {
    pub fn is_identical(&self) -> bool {
        self.inserted_blocks == 0 && self.deleted_blocks == 0 && self.modified_blocks == 0
    }
}

/// Conflict record emitted during 3-way merge when both `ours` and `theirs` diverge on the same block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeConflict {
    pub base_index: usize,
    pub base_text: String,
    pub ours_text: String,
    pub theirs_text: String,
}

/// Policy for resolving 3-way merge conflicts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictPolicy {
    PreferOurs,
    PreferTheirs,
    EmitConflictMarkers,
}

/// Outcome of a 3-way structural merge.
#[derive(Debug, Clone)]
pub struct ThreeWayMergeResult {
    pub merged_blocks: Vec<Block>,
    pub conflicts: Vec<MergeConflict>,
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

/// Extract plain text from a single `Paragraph`.
pub fn paragraph_plain_text(p: &Paragraph) -> String {
    let mut out = String::new();
    for node in &p.inlines {
        match node {
            InlineNode::Run(r) => {
                for it in &r.items {
                    match it {
                        RunItem::Text(t) => out.push_str(t),
                        RunItem::Tab => out.push('\t'),
                        RunItem::Break(_) => out.push('\n'),
                        _ => {}
                    }
                }
            }
            InlineNode::Inserted { runs, .. } => {
                for r in runs {
                    for it in &r.items {
                        if let RunItem::Text(t) = it {
                            out.push_str(t);
                        }
                    }
                }
            }
            InlineNode::MovedTo { runs, .. } => {
                for r in runs {
                    for it in &r.items {
                        if let RunItem::Text(t) = it {
                            out.push_str(t);
                        }
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// Extract plain text representation of any `Block`.
pub fn block_plain_text(b: &Block) -> String {
    match b {
        Block::Paragraph(p) => paragraph_plain_text(p),
        Block::Table(t) => table_plain_text(t),
        Block::Opaque(_) => String::new(),
    }
}

fn table_plain_text(t: &Table) -> String {
    let mut out = String::new();
    for (ri, row) in t.rows.iter().enumerate() {
        if ri > 0 {
            out.push('\n');
        }
        for (ci, cell) in row.cells.iter().enumerate() {
            if ci > 0 {
                out.push('\t');
            }
            for cb in &cell.blocks {
                out.push_str(&block_plain_text(cb));
            }
        }
    }
    out
}

/// Compute a fast 64-bit structural fingerprint for a `Block` enabling O(1) equality checks.
pub fn block_fingerprint(b: &Block) -> u64 {
    match b {
        Block::Paragraph(p) => {
            let mut key = String::from("P:");
            if let Some(st) = &p.props.style_id {
                key.push_str(st);
            }
            key.push('|');
            key.push_str(&paragraph_plain_text(p));
            fnv1a_64(key.as_bytes())
        }
        Block::Table(t) => {
            let mut key = format!("T:{}x{}|", t.rows.len(), t.tbl_grid.len());
            key.push_str(&table_plain_text(t));
            fnv1a_64(key.as_bytes())
        }
        Block::Opaque(el) => fnv1a_64(el.qname.as_bytes()),
    }
}

/// Compute word-level LCS diff between two strings.
pub fn diff_words(left: &str, right: &str) -> Vec<WordDiffOp> {
    let a: Vec<&str> = left.split_whitespace().collect();
    let b: Vec<&str> = right.split_whitespace().collect();
    let n = a.len();
    let m = b.len();
    let mut dp = vec![vec![0usize; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            if a[i] == b[j] {
                dp[i][j] = dp[i + 1][j + 1] + 1;
            } else {
                dp[i][j] = dp[i + 1][j].max(dp[i][j + 1]);
            }
        }
    }
    let mut ops = Vec::new();
    let mut i = 0;
    let mut j = 0;
    while i < n && j < m {
        if a[i] == b[j] {
            ops.push(WordDiffOp::Equal(a[i].to_string()));
            i += 1;
            j += 1;
        } else if dp[i + 1][j] >= dp[i][j + 1] {
            ops.push(WordDiffOp::Delete(a[i].to_string()));
            i += 1;
        } else {
            ops.push(WordDiffOp::Insert(b[j].to_string()));
            j += 1;
        }
    }
    while i < n {
        ops.push(WordDiffOp::Delete(a[i].to_string()));
        i += 1;
    }
    while j < m {
        ops.push(WordDiffOp::Insert(b[j].to_string()));
        j += 1;
    }
    ops
}

fn similarity_score(a: &str, b: &str) -> f64 {
    let wa: Vec<&str> = a.split_whitespace().collect();
    let wb: Vec<&str> = b.split_whitespace().collect();
    if wa.is_empty() && wb.is_empty() {
        return 1.0;
    }
    if wa.is_empty() || wb.is_empty() {
        return 0.0;
    }
    let ops = diff_words(a, b);
    let eq = ops
        .iter()
        .filter(|op| matches!(op, WordDiffOp::Equal(_)))
        .count();
    (2.0 * eq as f64) / ((wa.len() + wb.len()) as f64)
}

/// Compute a structural block-level diff between two `WordDocument` trees using prefix/suffix
/// stripping + LCS + paragraph-level similarity pairing.
pub fn diff_documents(left: &WordDocument, right: &WordDocument) -> DocumentDiffReport {
    let lb = &left.body.blocks;
    let rb = &right.body.blocks;
    let lf: Vec<u64> = lb.iter().map(block_fingerprint).collect();
    let rf: Vec<u64> = rb.iter().map(block_fingerprint).collect();

    let mut prefix = 0usize;
    while prefix < lf.len() && prefix < rf.len() && lf[prefix] == rf[prefix] {
        prefix += 1;
    }
    let mut suffix = 0usize;
    while suffix < (lf.len() - prefix)
        && suffix < (rf.len() - prefix)
        && lf[lf.len() - 1 - suffix] == rf[rf.len() - 1 - suffix]
    {
        suffix += 1;
    }

    let mut raw_ops: Vec<BlockDiffOp> = Vec::new();
    for i in 0..prefix {
        raw_ops.push(BlockDiffOp::Equal {
            left_idx: i,
            right_idx: i,
        });
    }

    let l_mid = &lf[prefix..(lf.len() - suffix)];
    let r_mid = &rf[prefix..(rf.len() - suffix)];
    let n = l_mid.len();
    let m = r_mid.len();

    if n * m <= 250_000 {
        let mut dp = vec![vec![0usize; m + 1]; n + 1];
        for i in (0..n).rev() {
            for j in (0..m).rev() {
                if l_mid[i] == r_mid[j] {
                    dp[i][j] = dp[i + 1][j + 1] + 1;
                } else {
                    dp[i][j] = dp[i + 1][j].max(dp[i][j + 1]);
                }
            }
        }
        let mut i = 0;
        let mut j = 0;
        while i < n && j < m {
            if l_mid[i] == r_mid[j] {
                raw_ops.push(BlockDiffOp::Equal {
                    left_idx: prefix + i,
                    right_idx: prefix + j,
                });
                i += 1;
                j += 1;
            } else if dp[i + 1][j] >= dp[i][j + 1] {
                raw_ops.push(BlockDiffOp::Delete {
                    left_idx: prefix + i,
                    text: block_plain_text(&lb[prefix + i]),
                });
                i += 1;
            } else {
                raw_ops.push(BlockDiffOp::Insert {
                    right_idx: prefix + j,
                    text: block_plain_text(&rb[prefix + j]),
                });
                j += 1;
            }
        }
        while i < n {
            raw_ops.push(BlockDiffOp::Delete {
                left_idx: prefix + i,
                text: block_plain_text(&lb[prefix + i]),
            });
            i += 1;
        }
        while j < m {
            raw_ops.push(BlockDiffOp::Insert {
                right_idx: prefix + j,
                text: block_plain_text(&rb[prefix + j]),
            });
            j += 1;
        }
    } else {
        for i in 0..n {
            raw_ops.push(BlockDiffOp::Delete {
                left_idx: prefix + i,
                text: block_plain_text(&lb[prefix + i]),
            });
        }
        for j in 0..m {
            raw_ops.push(BlockDiffOp::Insert {
                right_idx: prefix + j,
                text: block_plain_text(&rb[prefix + j]),
            });
        }
    }

    for k in 0..suffix {
        raw_ops.push(BlockDiffOp::Equal {
            left_idx: lf.len() - suffix + k,
            right_idx: rf.len() - suffix + k,
        });
    }

    // Coalesce adjacent Delete + Insert pairs with >= 0.4 word similarity into Modify ops
    let mut ops: Vec<BlockDiffOp> = Vec::with_capacity(raw_ops.len());
    let mut idx = 0usize;
    while idx < raw_ops.len() {
        if idx + 1 < raw_ops.len() {
            if let (
                BlockDiffOp::Delete { left_idx, text: lt },
                BlockDiffOp::Insert {
                    right_idx,
                    text: rt,
                },
            ) = (&raw_ops[idx], &raw_ops[idx + 1])
            {
                if similarity_score(lt, rt) >= 0.4 {
                    ops.push(BlockDiffOp::Modify {
                        left_idx: *left_idx,
                        right_idx: *right_idx,
                        inline_ops: diff_words(lt, rt),
                    });
                    idx += 2;
                    continue;
                }
            }
        }
        ops.push(raw_ops[idx].clone());
        idx += 1;
    }

    let mut equal_blocks = 0;
    let mut inserted_blocks = 0;
    let mut deleted_blocks = 0;
    let mut modified_blocks = 0;
    for op in &ops {
        match op {
            BlockDiffOp::Equal { .. } => equal_blocks += 1,
            BlockDiffOp::Insert { .. } => inserted_blocks += 1,
            BlockDiffOp::Delete { .. } => deleted_blocks += 1,
            BlockDiffOp::Modify { .. } => modified_blocks += 1,
        }
    }

    DocumentDiffReport {
        ops,
        equal_blocks,
        inserted_blocks,
        deleted_blocks,
        modified_blocks,
    }
}

fn make_plain_paragraph(text: String) -> Block {
    let mut p = Paragraph {
        attrs: Vec::new(),
        props: ParagraphProps::default(),
        inlines: vec![InlineNode::Run(Run {
            attrs: Vec::new(),
            props: RunProps::default(),
            items: vec![RunItem::Text(text)],
        })],
        summary_mask: docx4_units::BlockSummaryMask::default(),
        content_hash: 0,
    };
    p.recompute_summary_mask();
    Block::Paragraph(p)
}

/// Perform a deterministic 3-way structural merge across `(base, ours, theirs)`.
pub fn three_way_merge(
    base: &WordDocument,
    ours: &WordDocument,
    theirs: &WordDocument,
    policy: ConflictPolicy,
) -> ThreeWayMergeResult {
    let max_len = base
        .body
        .blocks
        .len()
        .max(ours.body.blocks.len())
        .max(theirs.body.blocks.len());
    let mut merged = Vec::with_capacity(max_len);
    let mut conflicts = Vec::new();

    for i in 0..max_len {
        let b_opt = base.body.blocks.get(i);
        let o_opt = ours.body.blocks.get(i);
        let t_opt = theirs.body.blocks.get(i);

        let bf = b_opt.map(block_fingerprint);
        let of = o_opt.map(block_fingerprint);
        let tf = t_opt.map(block_fingerprint);

        if of == tf {
            if let Some(blk) = o_opt {
                merged.push(blk.clone());
            }
        } else if of == bf {
            if let Some(blk) = t_opt {
                merged.push(blk.clone());
            }
        } else if tf == bf {
            if let Some(blk) = o_opt {
                merged.push(blk.clone());
            }
        } else {
            let base_text = b_opt.map(block_plain_text).unwrap_or_default();
            let ours_text = o_opt.map(block_plain_text).unwrap_or_default();
            let theirs_text = t_opt.map(block_plain_text).unwrap_or_default();
            conflicts.push(MergeConflict {
                base_index: i,
                base_text,
                ours_text: ours_text.clone(),
                theirs_text: theirs_text.clone(),
            });
            match policy {
                ConflictPolicy::PreferOurs => {
                    if let Some(blk) = o_opt {
                        merged.push(blk.clone());
                    }
                }
                ConflictPolicy::PreferTheirs => {
                    if let Some(blk) = t_opt {
                        merged.push(blk.clone());
                    }
                }
                ConflictPolicy::EmitConflictMarkers => {
                    let marker = format!(
                        "<<<<<<< OURS\n{}\n=======\n{}\n>>>>>>> THEIRS",
                        ours_text, theirs_text
                    );
                    merged.push(make_plain_paragraph(marker));
                }
            }
        }
    }

    ThreeWayMergeResult {
        merged_blocks: merged,
        conflicts,
    }
}
