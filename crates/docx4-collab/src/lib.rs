// SPDX-License-Identifier: MIT OR Apache-2.0
//! Pure-Rust real-time collaborative Operational Transformation (`CollabOp` TP1 diamond algebra,
//! Jupiter client-server `CollabHub`, active Korean IME anchor & selection transformation) and
//! non-destructive LCA `UndoTree` (`#![forbid(unsafe_code)]`, zero external crates).

#![forbid(unsafe_code)]

mod crdt_clock;
#[doc(hidden)]
pub mod crdt_network;
mod crdt_peritext;
mod crdt_rga;
mod structural_ot;

pub use crdt_clock::{
    CausalDeliveryBuffer, CausalEnvelope, ElemId, LamportClock, LwwRegister, SiteId, VectorClock,
};
pub use crdt_network::{
    compute_cluster_stability_horizon, verify_rga_permutation_convergence, CrdtAnchoredSelection,
    CrdtPeerNode, DeterministicMeshSim, PeerAwarenessState, PeerSelection, PresenceTracker,
};
pub use crdt_peritext::{
    CrdtParagraphProps, FormatMark, MarkAnchor, MarkAttr, MarkExpandPolicy, MarkValue,
    ParaPropUpdate, RichCrdtDocument, RichCrdtOp, RichCrdtParagraph, StyledSpan,
};
pub use crdt_rga::{RgaNode, RgaOp, RgaTextCrdt, TombstoneGcStats};
pub use structural_ot::{
    transform_doc_pos_structural, transform_structural_pair, FormatPatch, ParagraphPropsPatch,
    StructuralOp, StructuralOtClient, StructuralOtHub, TableCellPatch, TableOp,
};

use std::collections::{BTreeMap, VecDeque};

use docx4_model::{
    Block, InlineNode, Paragraph, RevisionMeta, Run, RunItem, RunProps, WordDocument,
};

/// Bit-packed 64-bit operation identifier:
/// - `[63..48]` (`16` bits): `replica_id: u16`
/// - `[47..16]` (`32` bits): `seq: u32`
/// - `[15..0]`  (`16` bits): `flags: u16`
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OpId(pub u64);

impl OpId {
    pub const FLAG_IME_COMMIT: u16 = 1 << 0;
    pub const FLAG_SUGGESTING: u16 = 1 << 1;
    pub const FLAG_UNDO_COMPENSATING: u16 = 1 << 2;

    #[inline]
    pub const fn pack(replica_id: u16, seq: u32, flags: u16) -> Self {
        Self(((replica_id as u64) << 48) | ((seq as u64) << 16) | (flags as u64))
    }

    #[inline]
    pub const fn replica_id(self) -> u16 {
        (self.0 >> 48) as u16
    }

    #[inline]
    pub const fn seq(self) -> u32 {
        ((self.0 >> 16) & 0xFFFF_FFFF) as u32
    }

    #[inline]
    pub const fn flags(self) -> u16 {
        (self.0 & 0xFFFF) as u16
    }
}

/// 2D document coordinate (`block` index in `WordDocument.body.blocks` + UTF-8 byte offset).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct DocPos {
    pub block: u32,
    pub utf8_offset: u32,
}

impl DocPos {
    #[inline]
    pub const fn new(block: u32, utf8_offset: u32) -> Self {
        Self { block, utf8_offset }
    }
}

/// Invertible multi-paragraph algebraic document operation closed under TP1 Operational Transformation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CollabOp {
    NoOp,
    InsertText {
        pos: DocPos,
        text: String,
    },
    DeleteText {
        block: u32,
        start: u32,
        deleted_text: String,
    },
    SplitParagraph {
        pos: DocPos,
    },
    JoinParagraph {
        block: u32,
        split_offset: u32,
    },
    Batch(Vec<CollabOp>),
}

impl CollabOp {
    pub fn is_noop(&self) -> bool {
        match self {
            CollabOp::NoOp => true,
            CollabOp::InsertText { text, .. } => text.is_empty(),
            CollabOp::DeleteText { deleted_text, .. } => deleted_text.is_empty(),
            CollabOp::Batch(ops) => ops.iter().all(CollabOp::is_noop),
            CollabOp::SplitParagraph { .. } | CollabOp::JoinParagraph { .. } => false,
        }
    }

    pub fn normalize(self) -> Self {
        match self {
            CollabOp::InsertText { text, .. } if text.is_empty() => CollabOp::NoOp,
            CollabOp::DeleteText { deleted_text, .. } if deleted_text.is_empty() => CollabOp::NoOp,
            CollabOp::Batch(ops) => {
                let mut flat = Vec::new();
                flatten_non_noop(ops, &mut flat);
                match flat.len() {
                    0 => CollabOp::NoOp,
                    1 => flat.into_iter().next().unwrap_or(CollabOp::NoOp),
                    _ => CollabOp::Batch(flat),
                }
            }
            other => other,
        }
    }

    /// Computes the exact algebraic inverse `!op` such that `apply(apply(doc, op), op.inverse()) == doc`.
    pub fn inverse(&self) -> Self {
        match self {
            CollabOp::NoOp => CollabOp::NoOp,
            CollabOp::InsertText { pos, text } => CollabOp::DeleteText {
                block: pos.block,
                start: pos.utf8_offset,
                deleted_text: text.clone(),
            },
            CollabOp::DeleteText {
                block,
                start,
                deleted_text,
            } => CollabOp::InsertText {
                pos: DocPos::new(*block, *start),
                text: deleted_text.clone(),
            },
            CollabOp::SplitParagraph { pos } => CollabOp::JoinParagraph {
                block: pos.block,
                split_offset: pos.utf8_offset,
            },
            CollabOp::JoinParagraph {
                block,
                split_offset,
            } => CollabOp::SplitParagraph {
                pos: DocPos::new(*block, *split_offset),
            },
            CollabOp::Batch(ops) => {
                let inv: Vec<CollabOp> = ops.iter().rev().map(CollabOp::inverse).collect();
                CollabOp::Batch(inv).normalize()
            }
        }
    }

    /// Applies `self` to a `WordDocument` in direct editing mode (or recorded redline mode when `tracked_meta` is given).
    pub fn apply_to_document(
        &self,
        doc: &mut WordDocument,
        tracked_meta: Option<(&str, &str, &str)>,
    ) -> Result<(), &'static str> {
        match self {
            CollabOp::NoOp => Ok(()),
            CollabOp::InsertText { pos, text } => {
                if text.is_empty() {
                    return Ok(());
                }
                let b_idx = pos.block as usize;
                let p = match doc
                    .body
                    .blocks
                    .get_mut(b_idx)
                    .ok_or("InsertText block index out of bounds")?
                {
                    Block::Paragraph(p) => p,
                    _ => return Err("InsertText target block is not a Paragraph"),
                };
                if let Some((rev_id, author, ts)) = tracked_meta {
                    apply_tracked_insert_in_para(
                        p,
                        pos.utf8_offset as usize,
                        text,
                        rev_id,
                        author,
                        ts,
                    );
                } else {
                    apply_plain_insert_in_para(p, pos.utf8_offset as usize, text)?;
                }
                Ok(())
            }
            CollabOp::DeleteText {
                block,
                start,
                deleted_text,
            } => {
                if deleted_text.is_empty() {
                    return Ok(());
                }
                let b_idx = *block as usize;
                let p = match doc
                    .body
                    .blocks
                    .get_mut(b_idx)
                    .ok_or("DeleteText block index out of bounds")?
                {
                    Block::Paragraph(p) => p,
                    _ => return Err("DeleteText target block is not a Paragraph"),
                };
                let s = *start as usize;
                let e = s + deleted_text.len();
                if let Some((rev_id, author, ts)) = tracked_meta {
                    apply_tracked_delete_in_para(p, s, e, rev_id, author, ts);
                } else {
                    apply_plain_delete_in_para(p, s, e)?;
                }
                Ok(())
            }
            CollabOp::SplitParagraph { pos } => {
                let b_idx = pos.block as usize;
                let p = match doc
                    .body
                    .blocks
                    .get_mut(b_idx)
                    .ok_or("SplitParagraph block index out of bounds")?
                {
                    Block::Paragraph(p) => p,
                    _ => return Err("SplitParagraph target block is not a Paragraph"),
                };
                let full = p.plain_text();
                let split_at = snap_utf8_boundary(&full, pos.utf8_offset as usize);
                let left_txt = full[..split_at].to_string();
                let right_txt = full[split_at..].to_string();
                let rpr = first_run_props(p);
                let mut right_para = Paragraph {
                    attrs: p.attrs.clone(),
                    props: p.props.clone(),
                    inlines: Vec::new(),
                    summary_mask: Default::default(),
                    content_hash: 0,
                };
                right_para.props.sect_pr = None;
                set_para_plain_text(p, &left_txt, rpr.clone());
                set_para_plain_text(&mut right_para, &right_txt, rpr);
                doc.body
                    .blocks
                    .insert(b_idx + 1, Block::Paragraph(right_para));
                Ok(())
            }
            CollabOp::JoinParagraph {
                block,
                split_offset: _,
            } => {
                let b_idx = *block as usize;
                if b_idx + 1 >= doc.body.blocks.len() {
                    return Err("JoinParagraph missing successor block");
                }
                let right_txt = match &doc.body.blocks[b_idx + 1] {
                    Block::Paragraph(rp) => rp.plain_text(),
                    _ => return Err("JoinParagraph successor is not a Paragraph"),
                };
                let lp = match &mut doc.body.blocks[b_idx] {
                    Block::Paragraph(lp) => lp,
                    _ => return Err("JoinParagraph target is not a Paragraph"),
                };
                let mut combined = lp.plain_text();
                combined.push_str(&right_txt);
                let rpr = first_run_props(lp);
                set_para_plain_text(lp, &combined, rpr);
                doc.body.blocks.remove(b_idx + 1);
                Ok(())
            }
            CollabOp::Batch(ops) => {
                for sub in ops {
                    sub.apply_to_document(doc, tracked_meta)?;
                }
                Ok(())
            }
        }
    }
}

fn flatten_non_noop(ops: Vec<CollabOp>, out: &mut Vec<CollabOp>) {
    for op in ops {
        match op {
            CollabOp::NoOp => {}
            CollabOp::InsertText { ref text, .. } if text.is_empty() => {}
            CollabOp::DeleteText {
                ref deleted_text, ..
            } if deleted_text.is_empty() => {}
            CollabOp::Batch(inner) => flatten_non_noop(inner, out),
            other => out.push(other),
        }
    }
}

/// Transforms concurrent `(op_a, op_b)` defined on the same document state into `(op_a_prime, op_b_prime)`
/// satisfying the TP1 convergence diamond: `apply(apply(S, op_a), op_b_prime) == apply(apply(S, op_b), op_a_prime)`.
pub fn transform_pair(op_a: &CollabOp, op_b: &CollabOp, tie_a_lt_b: bool) -> (CollabOp, CollabOp) {
    let (ra, rb) = transform_raw(op_a, op_b, tie_a_lt_b);
    (ra.normalize(), rb.normalize())
}

fn transform_raw(op_a: &CollabOp, op_b: &CollabOp, tie_a_lt_b: bool) -> (CollabOp, CollabOp) {
    if op_a.is_noop() || op_b.is_noop() {
        return (op_a.clone(), op_b.clone());
    }
    if let CollabOp::Batch(list_a) = op_a {
        let mut cur_b = op_b.clone();
        let mut out_a = Vec::with_capacity(list_a.len());
        for item_a in list_a {
            let (ia_p, next_b) = transform_raw(item_a, &cur_b, tie_a_lt_b);
            out_a.push(ia_p);
            cur_b = next_b;
        }
        return (CollabOp::Batch(out_a), cur_b);
    }
    if let CollabOp::Batch(list_b) = op_b {
        let mut cur_a = op_a.clone();
        let mut out_b = Vec::with_capacity(list_b.len());
        for item_b in list_b {
            let (next_a, ib_p) = transform_raw(&cur_a, item_b, tie_a_lt_b);
            out_b.push(ib_p);
            cur_a = next_a;
        }
        return (cur_a, CollabOp::Batch(out_b));
    }

    match (op_a, op_b) {
        (
            CollabOp::InsertText { pos: p1, text: t1 },
            CollabOp::InsertText { pos: p2, text: t2 },
        ) => {
            if p1.block != p2.block {
                return (op_a.clone(), op_b.clone());
            }
            let l1 = t1.len() as u32;
            let l2 = t2.len() as u32;
            if p1.utf8_offset < p2.utf8_offset || (p1.utf8_offset == p2.utf8_offset && tie_a_lt_b) {
                (
                    op_a.clone(),
                    CollabOp::InsertText {
                        pos: DocPos::new(p2.block, p2.utf8_offset + l1),
                        text: t2.clone(),
                    },
                )
            } else {
                (
                    CollabOp::InsertText {
                        pos: DocPos::new(p1.block, p1.utf8_offset + l2),
                        text: t1.clone(),
                    },
                    op_b.clone(),
                )
            }
        }

        (
            CollabOp::InsertText { pos, text: ins },
            CollabOp::DeleteText {
                block,
                start,
                deleted_text: del,
            },
        ) => transform_insert_vs_delete(*pos, ins, *block, *start, del),

        (
            CollabOp::DeleteText {
                block,
                start,
                deleted_text: del,
            },
            CollabOp::InsertText { pos, text: ins },
        ) => {
            let (ins_p, del_p) = transform_insert_vs_delete(*pos, ins, *block, *start, del);
            (del_p, ins_p)
        }

        (
            CollabOp::DeleteText {
                block: b1,
                start: s1,
                deleted_text: d1,
            },
            CollabOp::DeleteText {
                block: b2,
                start: s2,
                deleted_text: d2,
            },
        ) => {
            if b1 != b2 {
                return (op_a.clone(), op_b.clone());
            }
            let l1 = d1.len() as u32;
            let l2 = d2.len() as u32;
            let e1 = *s1 + l1;
            let e2 = *s2 + l2;
            if e1 <= *s2 {
                (
                    op_a.clone(),
                    CollabOp::DeleteText {
                        block: *b2,
                        start: *s2 - l1,
                        deleted_text: d2.clone(),
                    },
                )
            } else if e2 <= *s1 {
                (
                    CollabOp::DeleteText {
                        block: *b1,
                        start: *s1 - l2,
                        deleted_text: d1.clone(),
                    },
                    op_b.clone(),
                )
            } else {
                let mut rem1 = String::new();
                if *s1 < *s2 {
                    rem1.push_str(&d1[..(*s2 - *s1) as usize]);
                }
                if e1 > e2 {
                    rem1.push_str(&d1[(e2 - *s1) as usize..]);
                }
                let mut rem2 = String::new();
                if *s2 < *s1 {
                    rem2.push_str(&d2[..(*s1 - *s2) as usize]);
                }
                if e2 > e1 {
                    rem2.push_str(&d2[(e1 - *s2) as usize..]);
                }
                let anchor = (*s1).min(*s2);
                let a_p = if rem1.is_empty() {
                    CollabOp::NoOp
                } else {
                    CollabOp::DeleteText {
                        block: *b1,
                        start: anchor,
                        deleted_text: rem1,
                    }
                };
                let b_p = if rem2.is_empty() {
                    CollabOp::NoOp
                } else {
                    CollabOp::DeleteText {
                        block: *b2,
                        start: anchor,
                        deleted_text: rem2,
                    }
                };
                (a_p, b_p)
            }
        }

        (CollabOp::SplitParagraph { pos: sp }, CollabOp::InsertText { pos: ip, text: ins }) => {
            transform_split_vs_insert(*sp, *ip, ins, tie_a_lt_b)
        }
        (CollabOp::InsertText { pos: ip, text: ins }, CollabOp::SplitParagraph { pos: sp }) => {
            let (sp_p, ins_p) = transform_split_vs_insert(*sp, *ip, ins, !tie_a_lt_b);
            (ins_p, sp_p)
        }

        (
            CollabOp::SplitParagraph { pos: sp },
            CollabOp::DeleteText {
                block: db,
                start: ds,
                deleted_text: del,
            },
        ) => transform_split_vs_delete(*sp, *db, *ds, del),
        (
            CollabOp::DeleteText {
                block: db,
                start: ds,
                deleted_text: del,
            },
            CollabOp::SplitParagraph { pos: sp },
        ) => {
            let (sp_p, del_p) = transform_split_vs_delete(*sp, *db, *ds, del);
            (del_p, sp_p)
        }

        (CollabOp::SplitParagraph { pos: p1 }, CollabOp::SplitParagraph { pos: p2 }) => {
            if p1.block < p2.block {
                (
                    op_a.clone(),
                    CollabOp::SplitParagraph {
                        pos: DocPos::new(p2.block + 1, p2.utf8_offset),
                    },
                )
            } else if p1.block > p2.block {
                (
                    CollabOp::SplitParagraph {
                        pos: DocPos::new(p1.block + 1, p1.utf8_offset),
                    },
                    op_b.clone(),
                )
            } else if p1.utf8_offset < p2.utf8_offset
                || (p1.utf8_offset == p2.utf8_offset && tie_a_lt_b)
            {
                (
                    op_a.clone(),
                    CollabOp::SplitParagraph {
                        pos: DocPos::new(p1.block + 1, p2.utf8_offset - p1.utf8_offset),
                    },
                )
            } else {
                (
                    CollabOp::SplitParagraph {
                        pos: DocPos::new(p2.block + 1, p1.utf8_offset - p2.utf8_offset),
                    },
                    op_b.clone(),
                )
            }
        }

        (
            CollabOp::JoinParagraph {
                block: jb,
                split_offset: joff,
            },
            CollabOp::InsertText { pos: ip, text: ins },
        ) => transform_join_vs_insert(*jb, *joff, *ip, ins),
        (
            CollabOp::InsertText { pos: ip, text: ins },
            CollabOp::JoinParagraph {
                block: jb,
                split_offset: joff,
            },
        ) => {
            let (j_p, i_p) = transform_join_vs_insert(*jb, *joff, *ip, ins);
            (i_p, j_p)
        }

        (
            CollabOp::JoinParagraph {
                block: jb,
                split_offset: joff,
            },
            CollabOp::DeleteText {
                block: db,
                start: ds,
                deleted_text: del,
            },
        ) => transform_join_vs_delete(*jb, *joff, *db, *ds, del),
        (
            CollabOp::DeleteText {
                block: db,
                start: ds,
                deleted_text: del,
            },
            CollabOp::JoinParagraph {
                block: jb,
                split_offset: joff,
            },
        ) => {
            let (j_p, d_p) = transform_join_vs_delete(*jb, *joff, *db, *ds, del);
            (d_p, j_p)
        }

        (
            CollabOp::JoinParagraph {
                block: jb,
                split_offset: joff,
            },
            CollabOp::SplitParagraph { pos: sp },
        ) => transform_join_vs_split(*jb, *joff, *sp),
        (
            CollabOp::SplitParagraph { pos: sp },
            CollabOp::JoinParagraph {
                block: jb,
                split_offset: joff,
            },
        ) => {
            let (j_p, s_p) = transform_join_vs_split(*jb, *joff, *sp);
            (s_p, j_p)
        }

        (
            CollabOp::JoinParagraph {
                block: b1,
                split_offset: off1,
            },
            CollabOp::JoinParagraph {
                block: b2,
                split_offset: off2,
            },
        ) => {
            if b1 == b2 {
                (CollabOp::NoOp, CollabOp::NoOp)
            } else if *b1 + 1 < *b2 {
                (
                    op_a.clone(),
                    CollabOp::JoinParagraph {
                        block: *b2 - 1,
                        split_offset: *off2,
                    },
                )
            } else if *b2 + 1 < *b1 {
                (
                    CollabOp::JoinParagraph {
                        block: *b1 - 1,
                        split_offset: *off1,
                    },
                    op_b.clone(),
                )
            } else if *b1 + 1 == *b2 {
                (
                    CollabOp::JoinParagraph {
                        block: *b1,
                        split_offset: *off1,
                    },
                    CollabOp::JoinParagraph {
                        block: *b1,
                        split_offset: *off1 + *off2,
                    },
                )
            } else {
                (
                    CollabOp::JoinParagraph {
                        block: *b2,
                        split_offset: *off2 + *off1,
                    },
                    CollabOp::JoinParagraph {
                        block: *b2,
                        split_offset: *off2,
                    },
                )
            }
        }

        _ => (op_a.clone(), op_b.clone()),
    }
}

fn transform_insert_vs_delete(
    pos: DocPos,
    ins: &str,
    del_block: u32,
    del_start: u32,
    del: &str,
) -> (CollabOp, CollabOp) {
    if pos.block != del_block {
        return (
            CollabOp::InsertText {
                pos,
                text: ins.to_string(),
            },
            CollabOp::DeleteText {
                block: del_block,
                start: del_start,
                deleted_text: del.to_string(),
            },
        );
    }
    let ins_len = ins.len() as u32;
    let del_len = del.len() as u32;
    let del_end = del_start + del_len;
    if pos.utf8_offset <= del_start {
        (
            CollabOp::InsertText {
                pos,
                text: ins.to_string(),
            },
            CollabOp::DeleteText {
                block: del_block,
                start: del_start + ins_len,
                deleted_text: del.to_string(),
            },
        )
    } else if pos.utf8_offset >= del_end {
        (
            CollabOp::InsertText {
                pos: DocPos::new(pos.block, pos.utf8_offset - del_len),
                text: ins.to_string(),
            },
            CollabOp::DeleteText {
                block: del_block,
                start: del_start,
                deleted_text: del.to_string(),
            },
        )
    } else {
        let cut = (pos.utf8_offset - del_start) as usize;
        let left_del = del[..cut].to_string();
        let right_del = del[cut..].to_string();
        (
            CollabOp::InsertText {
                pos: DocPos::new(pos.block, del_start),
                text: ins.to_string(),
            },
            CollabOp::Batch(vec![
                CollabOp::DeleteText {
                    block: del_block,
                    start: del_start,
                    deleted_text: left_del,
                },
                CollabOp::DeleteText {
                    block: del_block,
                    start: del_start + ins_len,
                    deleted_text: right_del,
                },
            ]),
        )
    }
}

fn transform_split_vs_insert(
    sp: DocPos,
    ip: DocPos,
    ins: &str,
    split_ties_first: bool,
) -> (CollabOp, CollabOp) {
    if ip.block < sp.block {
        (
            CollabOp::SplitParagraph { pos: sp },
            CollabOp::InsertText {
                pos: ip,
                text: ins.to_string(),
            },
        )
    } else if ip.block > sp.block {
        (
            CollabOp::SplitParagraph { pos: sp },
            CollabOp::InsertText {
                pos: DocPos::new(ip.block + 1, ip.utf8_offset),
                text: ins.to_string(),
            },
        )
    } else if ip.utf8_offset < sp.utf8_offset
        || (ip.utf8_offset == sp.utf8_offset && !split_ties_first)
    {
        (
            CollabOp::SplitParagraph {
                pos: DocPos::new(sp.block, sp.utf8_offset + (ins.len() as u32)),
            },
            CollabOp::InsertText {
                pos: ip,
                text: ins.to_string(),
            },
        )
    } else {
        (
            CollabOp::SplitParagraph { pos: sp },
            CollabOp::InsertText {
                pos: DocPos::new(sp.block + 1, ip.utf8_offset - sp.utf8_offset),
                text: ins.to_string(),
            },
        )
    }
}

fn transform_split_vs_delete(sp: DocPos, db: u32, ds: u32, del: &str) -> (CollabOp, CollabOp) {
    if db < sp.block {
        return (
            CollabOp::SplitParagraph { pos: sp },
            CollabOp::DeleteText {
                block: db,
                start: ds,
                deleted_text: del.to_string(),
            },
        );
    }
    if db > sp.block {
        return (
            CollabOp::SplitParagraph { pos: sp },
            CollabOp::DeleteText {
                block: db + 1,
                start: ds,
                deleted_text: del.to_string(),
            },
        );
    }
    let dlen = del.len() as u32;
    let de = ds + dlen;
    if de <= sp.utf8_offset {
        (
            CollabOp::SplitParagraph {
                pos: DocPos::new(sp.block, sp.utf8_offset - dlen),
            },
            CollabOp::DeleteText {
                block: db,
                start: ds,
                deleted_text: del.to_string(),
            },
        )
    } else if ds >= sp.utf8_offset {
        (
            CollabOp::SplitParagraph { pos: sp },
            CollabOp::DeleteText {
                block: db + 1,
                start: ds - sp.utf8_offset,
                deleted_text: del.to_string(),
            },
        )
    } else {
        let cut = (sp.utf8_offset - ds) as usize;
        let left_del = del[..cut].to_string();
        let right_del = del[cut..].to_string();
        (
            CollabOp::SplitParagraph {
                pos: DocPos::new(sp.block, ds),
            },
            CollabOp::Batch(vec![
                CollabOp::DeleteText {
                    block: db,
                    start: ds,
                    deleted_text: left_del,
                },
                CollabOp::DeleteText {
                    block: db + 1,
                    start: 0,
                    deleted_text: right_del,
                },
            ]),
        )
    }
}

fn transform_join_vs_insert(jb: u32, joff: u32, ip: DocPos, ins: &str) -> (CollabOp, CollabOp) {
    if ip.block < jb {
        (
            CollabOp::JoinParagraph {
                block: jb,
                split_offset: joff,
            },
            CollabOp::InsertText {
                pos: ip,
                text: ins.to_string(),
            },
        )
    } else if ip.block == jb {
        (
            CollabOp::JoinParagraph {
                block: jb,
                split_offset: joff + (ins.len() as u32),
            },
            CollabOp::InsertText {
                pos: ip,
                text: ins.to_string(),
            },
        )
    } else if ip.block == jb + 1 {
        (
            CollabOp::JoinParagraph {
                block: jb,
                split_offset: joff,
            },
            CollabOp::InsertText {
                pos: DocPos::new(jb, joff + ip.utf8_offset),
                text: ins.to_string(),
            },
        )
    } else {
        (
            CollabOp::JoinParagraph {
                block: jb,
                split_offset: joff,
            },
            CollabOp::InsertText {
                pos: DocPos::new(ip.block - 1, ip.utf8_offset),
                text: ins.to_string(),
            },
        )
    }
}

fn transform_join_vs_delete(
    jb: u32,
    joff: u32,
    db: u32,
    ds: u32,
    del: &str,
) -> (CollabOp, CollabOp) {
    if db < jb {
        (
            CollabOp::JoinParagraph {
                block: jb,
                split_offset: joff,
            },
            CollabOp::DeleteText {
                block: db,
                start: ds,
                deleted_text: del.to_string(),
            },
        )
    } else if db == jb {
        (
            CollabOp::JoinParagraph {
                block: jb,
                split_offset: joff.saturating_sub(del.len() as u32),
            },
            CollabOp::DeleteText {
                block: jb,
                start: ds,
                deleted_text: del.to_string(),
            },
        )
    } else if db == jb + 1 {
        (
            CollabOp::JoinParagraph {
                block: jb,
                split_offset: joff,
            },
            CollabOp::DeleteText {
                block: jb,
                start: joff + ds,
                deleted_text: del.to_string(),
            },
        )
    } else {
        (
            CollabOp::JoinParagraph {
                block: jb,
                split_offset: joff,
            },
            CollabOp::DeleteText {
                block: db - 1,
                start: ds,
                deleted_text: del.to_string(),
            },
        )
    }
}

fn transform_join_vs_split(jb: u32, joff: u32, sp: DocPos) -> (CollabOp, CollabOp) {
    if sp.block < jb {
        (
            CollabOp::JoinParagraph {
                block: jb + 1,
                split_offset: joff,
            },
            CollabOp::SplitParagraph { pos: sp },
        )
    } else if sp.block == jb {
        (
            CollabOp::JoinParagraph {
                block: jb + 1,
                split_offset: joff.saturating_sub(sp.utf8_offset),
            },
            CollabOp::SplitParagraph { pos: sp },
        )
    } else if sp.block == jb + 1 {
        (
            CollabOp::JoinParagraph {
                block: jb,
                split_offset: joff,
            },
            CollabOp::SplitParagraph {
                pos: DocPos::new(jb, joff + sp.utf8_offset),
            },
        )
    } else {
        (
            CollabOp::JoinParagraph {
                block: jb,
                split_offset: joff,
            },
            CollabOp::SplitParagraph {
                pos: DocPos::new(sp.block - 1, sp.utf8_offset),
            },
        )
    }
}

/// Transforms a live caret, selection endpoint, or active Korean Hangul IME preedit anchor
/// across an applied `CollabOp`. When `bias_right` is true, an insertion at the exact same offset
/// pushes the cursor right; when false (e.g., an active IME preedit anchor when a remote user inserts
/// strictly after it vs at it), ties resolve predictably without splitting UTF-8 codepoints.
pub fn transform_doc_pos(pos: DocPos, against: &CollabOp, bias_right: bool) -> DocPos {
    match against {
        CollabOp::NoOp => pos,
        CollabOp::InsertText { pos: ip, text } => {
            if pos.block != ip.block {
                return pos;
            }
            let ilen = text.len() as u32;
            if ip.utf8_offset < pos.utf8_offset || (ip.utf8_offset == pos.utf8_offset && bias_right)
            {
                DocPos::new(pos.block, pos.utf8_offset + ilen)
            } else {
                pos
            }
        }
        CollabOp::DeleteText {
            block,
            start,
            deleted_text,
        } => {
            if pos.block != *block {
                return pos;
            }
            let dlen = deleted_text.len() as u32;
            let dend = *start + dlen;
            if pos.utf8_offset <= *start {
                pos
            } else if pos.utf8_offset >= dend {
                DocPos::new(pos.block, pos.utf8_offset - dlen)
            } else {
                DocPos::new(pos.block, *start)
            }
        }
        CollabOp::SplitParagraph { pos: sp } => {
            if pos.block < sp.block {
                pos
            } else if pos.block > sp.block {
                DocPos::new(pos.block + 1, pos.utf8_offset)
            } else if pos.utf8_offset < sp.utf8_offset
                || (pos.utf8_offset == sp.utf8_offset && !bias_right)
            {
                pos
            } else {
                DocPos::new(pos.block + 1, pos.utf8_offset - sp.utf8_offset)
            }
        }
        CollabOp::JoinParagraph {
            block,
            split_offset,
        } => {
            if pos.block <= *block {
                pos
            } else if pos.block == *block + 1 {
                DocPos::new(*block, *split_offset + pos.utf8_offset)
            } else {
                DocPos::new(pos.block - 1, pos.utf8_offset)
            }
        }
        CollabOp::Batch(ops) => {
            let mut cur = pos;
            for sub in ops {
                cur = transform_doc_pos(cur, sub, bias_right);
            }
            cur
        }
    }
}

/// Non-destructive persistent Undo-Tree node index (`NodeId(0)` = initial document root).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct UndoNodeId(pub u32);

#[derive(Debug, Clone)]
pub struct UndoNode {
    pub id: UndoNodeId,
    pub parent: Option<UndoNodeId>,
    pub children: Vec<UndoNodeId>,
    pub active_child: Option<UndoNodeId>,
    pub op_id: OpId,
    pub author: String,
    pub timestamp_utc: String,
    pub forward_op: CollabOp,
    pub inverse_op: CollabOp,
    pub cursor_before: DocPos,
    pub cursor_after: DocPos,
    /// Server/history log index when committed (used for selective collaborative OT Undo).
    pub history_log_index: usize,
}

/// Non-destructive persistent Undo-Tree supporting `O(distance)` Lowest Common Ancestor (LCA)
/// branch checkout without ever discarding historical redo timelines.
#[derive(Debug, Clone)]
pub struct UndoTree {
    nodes: Vec<UndoNode>,
    current: UndoNodeId,
    depths: Vec<u32>,
}

impl Default for UndoTree {
    fn default() -> Self {
        Self::new()
    }
}

impl UndoTree {
    pub fn new() -> Self {
        let root = UndoNode {
            id: UndoNodeId(0),
            parent: None,
            children: Vec::new(),
            active_child: None,
            op_id: OpId::pack(0, 0, 0),
            author: String::new(),
            timestamp_utc: String::new(),
            forward_op: CollabOp::NoOp,
            inverse_op: CollabOp::NoOp,
            cursor_before: DocPos::default(),
            cursor_after: DocPos::default(),
            history_log_index: 0,
        };
        Self {
            nodes: vec![root],
            current: UndoNodeId(0),
            depths: vec![0],
        }
    }

    #[inline]
    pub fn current_id(&self) -> UndoNodeId {
        self.current
    }

    #[inline]
    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    pub fn node(&self, id: UndoNodeId) -> Option<&UndoNode> {
        self.nodes.get(id.0 as usize)
    }

    pub fn branch_children(&self, id: UndoNodeId) -> &[UndoNodeId] {
        self.nodes
            .get(id.0 as usize)
            .map(|n| n.children.as_slice())
            .unwrap_or(&[])
    }

    /// Records a new committed edit under `self.current` without deleting any existing sibling redo branch.
    #[allow(clippy::too_many_arguments)]
    pub fn record_edit(
        &mut self,
        op_id: OpId,
        author: impl Into<String>,
        timestamp_utc: impl Into<String>,
        forward_op: CollabOp,
        cursor_before: DocPos,
        cursor_after: DocPos,
        history_log_index: usize,
    ) -> UndoNodeId {
        let new_id = UndoNodeId(self.nodes.len() as u32);
        let parent_id = self.current;
        let parent_depth = self.depths[parent_id.0 as usize];
        let inverse_op = forward_op.inverse();
        self.nodes.push(UndoNode {
            id: new_id,
            parent: Some(parent_id),
            children: Vec::new(),
            active_child: None,
            op_id,
            author: author.into(),
            timestamp_utc: timestamp_utc.into(),
            forward_op,
            inverse_op,
            cursor_before,
            cursor_after,
            history_log_index,
        });
        self.depths.push(parent_depth + 1);
        let pnode = &mut self.nodes[parent_id.0 as usize];
        pnode.children.push(new_id);
        pnode.active_child = Some(new_id);
        self.current = new_id;
        new_id
    }

    /// Steps one edge up to parent, returning `(inverse_op, cursor_before, undone_node_id)`.
    pub fn step_undo(&mut self) -> Option<(CollabOp, DocPos, UndoNodeId)> {
        let cur = &self.nodes[self.current.0 as usize];
        let parent_id = cur.parent?;
        let inv = cur.inverse_op.clone();
        let c_before = cur.cursor_before;
        let undone_id = cur.id;
        self.current = parent_id;
        Some((inv, c_before, undone_id))
    }

    /// Steps down along `active_child`, returning `(forward_op, cursor_after, redone_node_id)`.
    pub fn step_redo(&mut self) -> Option<(CollabOp, DocPos, UndoNodeId)> {
        let cur = &self.nodes[self.current.0 as usize];
        let child_id = cur.active_child?;
        let child = &self.nodes[child_id.0 as usize];
        let fwd = child.forward_op.clone();
        let c_after = child.cursor_after;
        self.current = child_id;
        Some((fwd, c_after, child_id))
    }

    /// Selects a specific non-destructive sibling branch (`child_ordinal` on `current`) and steps into it.
    pub fn step_redo_branch(
        &mut self,
        child_ordinal: usize,
    ) -> Option<(CollabOp, DocPos, UndoNodeId)> {
        let child_id = *self.nodes[self.current.0 as usize]
            .children
            .get(child_ordinal)?;
        self.nodes[self.current.0 as usize].active_child = Some(child_id);
        self.step_redo()
    }

    /// Computes and executes the exact delta sequence from `self.current` to ANY historical `target` node
    /// across alternate branches via Lowest Common Ancestor (LCA) traversal in `O(tree_distance)`.
    pub fn checkout_node(
        &mut self,
        target: UndoNodeId,
    ) -> Result<(Vec<CollabOp>, DocPos), &'static str> {
        if (target.0 as usize) >= self.nodes.len() {
            return Err("UndoNodeId out of bounds");
        }
        if target == self.current {
            let cur_pos = self.nodes[self.current.0 as usize].cursor_after;
            return Ok((Vec::new(), cur_pos));
        }

        let mut up_a = self.current;
        let mut up_b = target;
        let mut undo_ops = Vec::new();
        let mut redo_nodes = Vec::new();

        while self.depths[up_a.0 as usize] > self.depths[up_b.0 as usize] {
            let n = &self.nodes[up_a.0 as usize];
            undo_ops.push(n.inverse_op.clone());
            match n.parent {
                Some(pid) => up_a = pid,
                None => break,
            }
        }
        while self.depths[up_b.0 as usize] > self.depths[up_a.0 as usize] {
            redo_nodes.push(up_b);
            match self.nodes[up_b.0 as usize].parent {
                Some(pid) => up_b = pid,
                None => break,
            }
        }
        while up_a != up_b {
            let na = &self.nodes[up_a.0 as usize];
            undo_ops.push(na.inverse_op.clone());
            let next_a = match na.parent {
                Some(pid) => pid,
                None => break,
            };
            redo_nodes.push(up_b);
            let next_b = match self.nodes[up_b.0 as usize].parent {
                Some(pid) => pid,
                None => break,
            };
            up_a = next_a;
            up_b = next_b;
        }

        let mut delta_seq = undo_ops;
        for &rn_id in redo_nodes.iter().rev() {
            let (pid_opt, fwd_op) = {
                let rn = &self.nodes[rn_id.0 as usize];
                (rn.parent, rn.forward_op.clone())
            };
            if let Some(pid) = pid_opt {
                self.nodes[pid.0 as usize].active_child = Some(rn_id);
            }
            delta_seq.push(fwd_op);
        }
        self.current = target;
        let landed_pos = if target == UndoNodeId(0) {
            DocPos::default()
        } else {
            self.nodes[target.0 as usize].cursor_after
        };
        Ok((delta_seq, landed_pos))
    }
}

/// Wire packet transmitted between a Jupiter OT client replica and the central/mesh `CollabServerHub`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WireCollabMsg {
    pub op_id: OpId,
    pub base_server_rev: u64,
    pub author: String,
    pub color_hex: String,
    pub op: CollabOp,
    pub cursor_after: DocPos,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerBroadcast {
    pub server_rev: u64,
    pub origin_op_id: OpId,
    pub author: String,
    pub color_hex: String,
    pub transformed_op: CollabOp,
    pub transformed_cursor: DocPos,
}

/// Authoritative Jupiter OT Sequencing Hub reconciling concurrent client operations in `O(concurrent_window)`.
#[derive(Debug, Clone, Default)]
pub struct CollabServerHub {
    pub server_rev: u64,
    pub log: Vec<ServerBroadcast>,
}

impl CollabServerHub {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn receive_client_op(&mut self, msg: WireCollabMsg) -> ServerBroadcast {
        let start_idx = (msg.base_server_rev as usize).min(self.log.len());
        let mut op = msg.op;
        let mut cur = msg.cursor_after;
        for past in &self.log[start_idx..] {
            if past.origin_op_id.replica_id() == msg.op_id.replica_id() {
                continue;
            }
            let tie = msg.op_id.replica_id() < past.origin_op_id.replica_id();
            let (op_prime, _past_prime) = transform_pair(&op, &past.transformed_op, tie);
            cur = transform_doc_pos(cur, &past.transformed_op, true);
            op = op_prime;
        }
        self.server_rev += 1;
        let bcast = ServerBroadcast {
            server_rev: self.server_rev,
            origin_op_id: msg.op_id,
            author: msg.author,
            color_hex: msg.color_hex,
            transformed_op: op,
            transformed_cursor: cur,
        };
        self.log.push(bcast.clone());
        bcast
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemotePeerPresence {
    pub replica_id: u16,
    pub author: String,
    pub color_hex: String,
    pub cursor: DocPos,
    pub last_server_rev: u64,
}

/// Per-client Jupiter OT State Machine bridging local edits, in-flight unacknowledged operations,
/// selective collaborative OT Undo, and remote collaborator presence cursors.
#[derive(Debug, Clone)]
pub struct CollabClientState {
    pub replica_id: u16,
    pub author: String,
    pub color_hex: String,
    pub synced_server_rev: u64,
    local_seq: u32,
    in_flight: VecDeque<(OpId, CollabOp)>,
    /// Full causal operation log at this replica (both local & transformed remote ops) for selective collaborative Undo.
    causal_history: Vec<(OpId, CollabOp)>,
    pub remote_peers: BTreeMap<u16, RemotePeerPresence>,
}

impl CollabClientState {
    pub fn new(replica_id: u16, author: impl Into<String>, color_hex: impl Into<String>) -> Self {
        Self {
            replica_id,
            author: author.into(),
            color_hex: color_hex.into(),
            synced_server_rev: 0,
            local_seq: 0,
            in_flight: VecDeque::new(),
            causal_history: Vec::new(),
            remote_peers: BTreeMap::new(),
        }
    }

    #[inline]
    pub fn causal_history_len(&self) -> usize {
        self.causal_history.len()
    }

    pub fn stage_local_op(
        &mut self,
        op: CollabOp,
        cursor_after: DocPos,
        flags: u16,
    ) -> WireCollabMsg {
        self.local_seq += 1;
        let op_id = OpId::pack(self.replica_id, self.local_seq, flags);
        self.in_flight.push_back((op_id, op.clone()));
        self.causal_history.push((op_id, op.clone()));

        for peer in self.remote_peers.values_mut() {
            peer.cursor = transform_doc_pos(peer.cursor, &op, false);
        }

        WireCollabMsg {
            op_id,
            base_server_rev: self.synced_server_rev,
            author: self.author.clone(),
            color_hex: self.color_hex.clone(),
            op,
            cursor_after,
        }
    }

    /// Reconciles an incoming `ServerBroadcast`.
    /// - If it acknowledges our oldest `in_flight` op, pops it and returns `None` (already applied locally!).
    /// - If it originated from a remote replica, transforms it across all local `in_flight` ops, updates
    ///   `in_flight` entries in place, updates remote cursor presence, and returns `Some(local_op_to_apply)`.
    pub fn receive_server_broadcast(&mut self, bcast: &ServerBroadcast) -> Option<CollabOp> {
        self.synced_server_rev = bcast.server_rev;
        if bcast.origin_op_id.replica_id() == self.replica_id {
            if let Some((front_id, _)) = self.in_flight.front() {
                if *front_id == bcast.origin_op_id {
                    self.in_flight.pop_front();
                }
            }
            return None;
        }

        let mut incoming = bcast.transformed_op.clone();
        let mut r_cursor = bcast.transformed_cursor;
        for (loc_id, loc_op) in &mut self.in_flight {
            let tie_loc_first = loc_id.replica_id() < bcast.origin_op_id.replica_id();
            let (loc_prime, inc_prime) = transform_pair(loc_op, &incoming, tie_loc_first);
            r_cursor = transform_doc_pos(r_cursor, loc_op, false);
            *loc_op = loc_prime;
            incoming = inc_prime;
        }

        for (rid, peer) in &mut self.remote_peers {
            if *rid != bcast.origin_op_id.replica_id() {
                peer.cursor = transform_doc_pos(peer.cursor, &incoming, false);
            }
        }

        let remote_rid = bcast.origin_op_id.replica_id();
        self.remote_peers.insert(
            remote_rid,
            RemotePeerPresence {
                replica_id: remote_rid,
                author: bcast.author.clone(),
                color_hex: bcast.color_hex.clone(),
                cursor: r_cursor,
                last_server_rev: bcast.server_rev,
            },
        );

        self.causal_history
            .push((bcast.origin_op_id, incoming.clone()));
        Some(incoming)
    }

    /// Computes a Selective Collaborative Undo compensating operation for the local operation logged
    /// at `causal_idx`, transforming `!op` forward across all subsequent local & remote operations in
    /// `causal_history[(causal_idx + 1)..]` so remote peers' concurrent work is preserved intact!
    pub fn build_selective_undo_op(&self, causal_idx: usize) -> Option<CollabOp> {
        let (orig_id, orig_op) = self.causal_history.get(causal_idx)?;
        let mut inv = orig_op.inverse();
        for (later_id, later_op) in &self.causal_history[(causal_idx + 1)..] {
            let tie = orig_id.replica_id() <= later_id.replica_id();
            let (inv_prime, _) = transform_pair(&inv, later_op, tie);
            inv = inv_prime;
        }
        Some(inv)
    }
}

fn snap_utf8_boundary(s: &str, idx: usize) -> usize {
    let bytes = s.as_bytes();
    let mut pos = idx.min(bytes.len());
    while pos > 0 && pos < bytes.len() && (bytes[pos] & 0xC0) == 0x80 {
        pos -= 1;
    }
    pos
}

fn first_run_props(p: &Paragraph) -> RunProps {
    for n in &p.inlines {
        if let InlineNode::Run(r) = n {
            return r.props.clone();
        }
    }
    RunProps::default()
}

fn make_text_run(s: &str, props: RunProps) -> Run {
    Run {
        attrs: Vec::new(),
        props,
        items: vec![RunItem::Text(s.to_string())],
    }
}

fn set_para_plain_text(p: &mut Paragraph, new_text: &str, rpr: RunProps) {
    let mut kept: Vec<InlineNode> = p
        .inlines
        .iter()
        .filter(|n| {
            matches!(
                n,
                InlineNode::Opaque(_) | InlineNode::Deleted { .. } | InlineNode::MovedFrom { .. }
            )
        })
        .cloned()
        .collect();
    if !new_text.is_empty() {
        kept.push(InlineNode::Run(make_text_run(new_text, rpr)));
    }
    p.inlines = kept;
    p.recompute_summary_mask();
}

fn apply_plain_insert_in_para(
    p: &mut Paragraph,
    utf8_offset: usize,
    inserted: &str,
) -> Result<(), &'static str> {
    let full = p.plain_text();
    if utf8_offset > full.len() || !full.is_char_boundary(utf8_offset) {
        return Err("InsertText offset is not on a valid UTF-8 character boundary");
    }
    let rpr = first_run_props(p);
    let mut out = String::with_capacity(full.len() + inserted.len());
    out.push_str(&full[..utf8_offset]);
    out.push_str(inserted);
    out.push_str(&full[utf8_offset..]);
    set_para_plain_text(p, &out, rpr);
    Ok(())
}

fn apply_plain_delete_in_para(
    p: &mut Paragraph,
    start_utf8: usize,
    end_utf8: usize,
) -> Result<(), &'static str> {
    let full = p.plain_text();
    if start_utf8 > end_utf8
        || end_utf8 > full.len()
        || !full.is_char_boundary(start_utf8)
        || !full.is_char_boundary(end_utf8)
    {
        return Err("DeleteText span is not on valid UTF-8 character boundaries");
    }
    let rpr = first_run_props(p);
    let mut out = String::with_capacity(full.len() - (end_utf8 - start_utf8));
    out.push_str(&full[..start_utf8]);
    out.push_str(&full[end_utf8..]);
    set_para_plain_text(p, &out, rpr);
    Ok(())
}

fn apply_tracked_insert_in_para(
    p: &mut Paragraph,
    utf8_offset: usize,
    inserted: &str,
    rev_id: &str,
    author: &str,
    timestamp_utc: &str,
) {
    let full = p.plain_text();
    let split_at = snap_utf8_boundary(&full, utf8_offset);
    let rpr = first_run_props(p);
    let mut new_inlines: Vec<InlineNode> = p
        .inlines
        .iter()
        .filter(|n| matches!(n, InlineNode::Opaque(_)))
        .cloned()
        .collect();
    if !full[..split_at].is_empty() {
        new_inlines.push(InlineNode::Run(make_text_run(
            &full[..split_at],
            rpr.clone(),
        )));
    }
    new_inlines.push(InlineNode::Inserted {
        meta: RevisionMeta {
            id: rev_id.to_string(),
            author: author.to_string(),
            date: Some(timestamp_utc.to_string()),
            extra_attrs: Vec::new(),
            child_order: Vec::new(),
        },
        runs: vec![make_text_run(inserted, rpr.clone())],
        residual: Vec::new(),
    });
    if !full[split_at..].is_empty() {
        new_inlines.push(InlineNode::Run(make_text_run(&full[split_at..], rpr)));
    }
    p.inlines = new_inlines;
    p.recompute_summary_mask();
}

fn apply_tracked_delete_in_para(
    p: &mut Paragraph,
    start_utf8: usize,
    end_utf8: usize,
    rev_id: &str,
    author: &str,
    timestamp_utc: &str,
) {
    let mut cursor = 0usize;
    let mut out = Vec::new();
    for node in &p.inlines {
        match node {
            InlineNode::Inserted {
                meta,
                runs,
                residual,
            } if meta.author == author => {
                let seg: String = runs
                    .iter()
                    .flat_map(|r| &r.items)
                    .filter_map(|i| match i {
                        RunItem::Text(t) => Some(t.as_str()),
                        _ => None,
                    })
                    .collect();
                let seg_end = cursor + seg.len();
                if end_utf8 <= cursor || start_utf8 >= seg_end {
                    out.push(node.clone());
                } else {
                    let ls = snap_utf8_boundary(&seg, start_utf8.saturating_sub(cursor));
                    let le = snap_utf8_boundary(&seg, end_utf8.saturating_sub(cursor));
                    let mut kept = String::new();
                    kept.push_str(&seg[..ls]);
                    kept.push_str(&seg[le..]);
                    if !kept.is_empty() {
                        let rpr = runs.first().map(|r| r.props.clone()).unwrap_or_default();
                        out.push(InlineNode::Inserted {
                            meta: meta.clone(),
                            runs: vec![make_text_run(&kept, rpr)],
                            residual: residual.clone(),
                        });
                    }
                }
                cursor = seg_end;
            }
            InlineNode::Run(r) => {
                let seg: String = r
                    .items
                    .iter()
                    .filter_map(|i| match i {
                        RunItem::Text(t) => Some(t.as_str()),
                        _ => None,
                    })
                    .collect();
                let seg_end = cursor + seg.len();
                if end_utf8 <= cursor || start_utf8 >= seg_end {
                    out.push(node.clone());
                } else {
                    let ls = snap_utf8_boundary(&seg, start_utf8.saturating_sub(cursor));
                    let le = snap_utf8_boundary(&seg, end_utf8.saturating_sub(cursor));
                    if !seg[..ls].is_empty() {
                        out.push(InlineNode::Run(make_text_run(&seg[..ls], r.props.clone())));
                    }
                    if !seg[ls..le].is_empty() {
                        out.push(InlineNode::Deleted {
                            meta: RevisionMeta {
                                id: rev_id.to_string(),
                                author: author.to_string(),
                                date: Some(timestamp_utc.to_string()),
                                extra_attrs: Vec::new(),
                                child_order: Vec::new(),
                            },
                            runs: vec![Run {
                                attrs: Vec::new(),
                                props: r.props.clone(),
                                items: vec![RunItem::DeletedText(seg[ls..le].to_string())],
                            }],
                            residual: Vec::new(),
                        });
                    }
                    if !seg[le..].is_empty() {
                        out.push(InlineNode::Run(make_text_run(&seg[le..], r.props.clone())));
                    }
                }
                cursor = seg_end;
            }
            _ => out.push(node.clone()),
        }
    }
    p.inlines = out;
    p.recompute_summary_mask();
}

#[cfg(test)]
mod tests {
    use super::*;
    use docx4_xml::XmlLimits;

    fn make_doc(paras: &[&str]) -> WordDocument {
        let mut body = String::from(
            r#"<?xml version="1.0" encoding="UTF-8"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>"#,
        );
        for p in paras {
            body.push_str(&format!("<w:p><w:r><w:t>{}</w:t></w:r></w:p>", p));
        }
        body.push_str("</w:body></w:document>");
        docx4_model::parse_document_xml(body.as_bytes(), &XmlLimits::default()).unwrap()
    }

    fn doc_paragraphs(doc: &WordDocument) -> Vec<String> {
        doc.body
            .blocks
            .iter()
            .filter_map(|b| match b {
                Block::Paragraph(p) => Some(p.plain_text()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn tp1_diamond_holds_across_korean_utf8_inserts_deletes_splits_and_joins() {
        let base = make_doc(&["가나다라마바", "사아자차"]);
        let ops = [
            CollabOp::InsertText {
                pos: DocPos::new(0, "가나".len() as u32),
                text: "한글".to_string(),
            },
            CollabOp::InsertText {
                pos: DocPos::new(0, "가나".len() as u32),
                text: "협업".to_string(),
            },
            CollabOp::DeleteText {
                block: 0,
                start: "가".len() as u32,
                deleted_text: "나다라".to_string(),
            },
            CollabOp::DeleteText {
                block: 0,
                start: "가나다".len() as u32,
                deleted_text: "라마".to_string(),
            },
            CollabOp::SplitParagraph {
                pos: DocPos::new(0, "가나다".len() as u32),
            },
            CollabOp::JoinParagraph {
                block: 0,
                split_offset: "가나다라마바".len() as u32,
            },
            CollabOp::InsertText {
                pos: DocPos::new(1, "사".len() as u32),
                text: "실시간".to_string(),
            },
            CollabOp::SplitParagraph {
                pos: DocPos::new(1, "사아".len() as u32),
            },
        ];

        for (i, op_a) in ops.iter().enumerate() {
            let mut inv_doc = base.clone();
            op_a.apply_to_document(&mut inv_doc, None).unwrap();
            op_a.inverse()
                .apply_to_document(&mut inv_doc, None)
                .unwrap();
            assert_eq!(
                doc_paragraphs(&inv_doc),
                doc_paragraphs(&base),
                "inverse failed for op #{}: {:?}",
                i,
                op_a
            );

            for (j, op_b) in ops.iter().enumerate() {
                let tie = i < j;
                let (a_p, b_p) = transform_pair(op_a, op_b, tie);

                let mut d_ab = base.clone();
                op_a.apply_to_document(&mut d_ab, None).unwrap();
                b_p.apply_to_document(&mut d_ab, None).unwrap();

                let mut d_ba = base.clone();
                op_b.apply_to_document(&mut d_ba, None).unwrap();
                a_p.apply_to_document(&mut d_ba, None).unwrap();

                assert_eq!(
                    doc_paragraphs(&d_ab),
                    doc_paragraphs(&d_ba),
                    "TP1 diamond mismatch for ({}, {}): a={:?}, b={:?}, a'={:?}, b'={:?}",
                    i,
                    j,
                    op_a,
                    op_b,
                    a_p,
                    b_p
                );
            }
        }
    }

    #[test]
    fn three_peer_jupiter_ot_fuzz_converges_and_selective_undo_preserves_remote_edits() {
        let init = make_doc(&[
            "초기 순수 Rust 워드 협업 엔진 테스트 문장입니다.",
            "두 번째 문단입니다.",
        ]);
        let mut d1 = init.clone();
        let mut d2 = init.clone();
        let mut d3 = init.clone();

        let mut c1 = CollabClientState::new(1, "Kim", "2563EB");
        let mut c2 = CollabClientState::new(2, "Park", "16A34A");
        let mut c3 = CollabClientState::new(3, "Lee", "DC2626");
        let mut server = CollabServerHub::new();

        let op1 = CollabOp::InsertText {
            pos: DocPos::new(0, 0),
            text: "[Kim] ".to_string(),
        };
        let op2 = CollabOp::InsertText {
            pos: DocPos::new(0, "초기 ".len() as u32),
            text: "실시간 ".to_string(),
        };
        let op3 = CollabOp::SplitParagraph {
            pos: DocPos::new(0, "초기 순수 Rust ".len() as u32),
        };

        op1.apply_to_document(&mut d1, None).unwrap();
        let m1 = c1.stage_local_op(op1, DocPos::new(0, "[Kim] ".len() as u32), 0);

        op2.apply_to_document(&mut d2, None).unwrap();
        let m2 = c2.stage_local_op(op2, DocPos::new(0, "초기 실시간 ".len() as u32), 0);

        op3.apply_to_document(&mut d3, None).unwrap();
        let m3 = c3.stage_local_op(op3, DocPos::new(1, 0), 0);

        for msg in [m2, m3, m1] {
            let bcast = server.receive_client_op(msg);
            if let Some(loc1) = c1.receive_server_broadcast(&bcast) {
                loc1.apply_to_document(&mut d1, None).unwrap();
            }
            if let Some(loc2) = c2.receive_server_broadcast(&bcast) {
                loc2.apply_to_document(&mut d2, None).unwrap();
            }
            if let Some(loc3) = c3.receive_server_broadcast(&bcast) {
                loc3.apply_to_document(&mut d3, None).unwrap();
            }
        }

        assert_eq!(doc_paragraphs(&d1), doc_paragraphs(&d2));
        assert_eq!(doc_paragraphs(&d2), doc_paragraphs(&d3));
        assert_eq!(doc_paragraphs(&d1)[0], "[Kim] 초기 실시간 순수 Rust ");
        assert_eq!(doc_paragraphs(&d1)[1], "워드 협업 엔진 테스트 문장입니다.");

        let undo1 = c1.build_selective_undo_op(0).unwrap();
        undo1.apply_to_document(&mut d1, None).unwrap();
        let mu = c1.stage_local_op(undo1, DocPos::new(0, 0), OpId::FLAG_UNDO_COMPENSATING);
        let bu = server.receive_client_op(mu);
        for (client, doc) in [(&mut c1, &mut d1), (&mut c2, &mut d2), (&mut c3, &mut d3)] {
            if let Some(rem) = client.receive_server_broadcast(&bu) {
                rem.apply_to_document(doc, None).unwrap();
            }
        }
        assert_eq!(doc_paragraphs(&d1), doc_paragraphs(&d2));
        assert_eq!(doc_paragraphs(&d2), doc_paragraphs(&d3));
        assert_eq!(doc_paragraphs(&d1)[0], "초기 실시간 순수 Rust ");
    }

    #[test]
    fn non_destructive_undo_tree_preserves_alternate_branches_via_lca_checkout() {
        let mut doc = make_doc(&["초기"]);
        let mut tree = UndoTree::new();

        let op_a = CollabOp::InsertText {
            pos: DocPos::new(0, "초기".len() as u32),
            text: "A".to_string(),
        };
        op_a.apply_to_document(&mut doc, None).unwrap();
        let node_a = tree.record_edit(
            OpId::pack(1, 1, 0),
            "Kim",
            "2026-12-22T15:00:00Z",
            op_a,
            DocPos::new(0, 6),
            DocPos::new(0, 7),
            0,
        );

        let op_b = CollabOp::InsertText {
            pos: DocPos::new(0, 7),
            text: "B".to_string(),
        };
        op_b.apply_to_document(&mut doc, None).unwrap();
        let node_b = tree.record_edit(
            OpId::pack(1, 2, 0),
            "Kim",
            "2026-12-22T15:00:01Z",
            op_b,
            DocPos::new(0, 7),
            DocPos::new(0, 8),
            1,
        );
        assert_eq!(doc_paragraphs(&doc)[0], "초기AB");

        let (inv_b, _, _) = tree.step_undo().unwrap();
        inv_b.apply_to_document(&mut doc, None).unwrap();
        assert_eq!(doc_paragraphs(&doc)[0], "초기A");

        let op_c = CollabOp::InsertText {
            pos: DocPos::new(0, 7),
            text: "C".to_string(),
        };
        op_c.apply_to_document(&mut doc, None).unwrap();
        let node_c = tree.record_edit(
            OpId::pack(1, 3, 0),
            "Kim",
            "2026-12-22T15:00:02Z",
            op_c,
            DocPos::new(0, 7),
            DocPos::new(0, 8),
            2,
        );
        assert_eq!(doc_paragraphs(&doc)[0], "초기AC");
        assert_eq!(tree.branch_children(node_a).len(), 2);

        let (lca_ops, _) = tree.checkout_node(node_b).unwrap();
        for op in lca_ops {
            op.apply_to_document(&mut doc, None).unwrap();
        }
        assert_eq!(doc_paragraphs(&doc)[0], "초기AB");

        let (lca_ops_back, _) = tree.checkout_node(node_c).unwrap();
        for op in lca_ops_back {
            op.apply_to_document(&mut doc, None).unwrap();
        }
        assert_eq!(doc_paragraphs(&doc)[0], "초기AC");
    }
}
